"""Use generated binary fixtures only. A path hit should never echo the original path."""
from io import BytesIO
from pathlib import Path
import os
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch
from zipfile import ZipFile

import audit_paths as check


class AuditTests(unittest.TestCase):
    def test_paths_with_different_encodings_and_case(self):
        tests = [b"Z:\\Work\\Kit\\lib", b"z:/work/kit/a", "z:\\\\work\\\\kit\\\\a".encode("utf-16le")]
        self.assertEqual(check.count_paths(tests, check.patterns("z:/work/Kit")),
                         {"scanned": 3, "possible_paths": {"workspace": 3}})
        with self.assertRaises(ValueError):
            check.patterns("Z:/")

    def test_count_members_without_personal_data(self):
        p = check.patterns("z:/build/src")
        data = [b"test", b"A:/" + b"Users/" + b"example/" * 3,
                ("/home/" + "fixture/build").encode("utf-16le"), b"test/users/example/and/users/example"]
        result = check.count_paths(data, p)
        self.assertEqual(result["possible_paths"], {"windows_profile": 1, "unix_home": 1})
        self.assertNotIn("example", str(result))

    def test_generic_fragments_are_not_home_directories(self):
        parts = [b"/home/", b"/users/", b"https://example.org/users/resource/",
                 b"Z:/" + b"Users/", b"Z:/" + b"Users/" + b"\x00foo/path", b"\x00/home/\x00",
                 b"/home/" + b"ps -u  -f | grep 'Xorg' | grep -v 'grep'" + b"/src/platform/linux.rs"]
        self.assertEqual(check.count_paths(parts, check.patterns("z:/build/local"))["possible_paths"], {})
        profiles = ["Y:/" + "Users/" + "test user/x", "Y:" + "\\Users" + "\\試用者\\x", "/home/" + "測試/one"]
        data = [p.encode(encoding) for encoding in ("utf8", "utf-16le") for p in profiles]
        self.assertEqual(check.count_paths(data, check.patterns("z:/build/local"))["possible_paths"],
                         {"windows_profile": 4, "unix_home": 2})

    @unittest.skipUnless(sys.platform == "win32" and os.environ.get("FIELD_TEST_LINK_PATHS") == "1",
                         "Opt-in x64 Native Tools linker check")
    def test_rust_and_linker_paths_separately(self):
        # Link a disposable, no-entry DLL. Never load or execute the output.
        with tempfile.TemporaryDirectory() as folder:
            here = Path(folder).resolve()
            source = here / "probe.rs"
            source.write_text(
                '#![no_std]\n#[no_mangle]\n'
                'pub extern "C" fn fixture_path() -> *const u8 { file!().as_ptr() }\n', encoding="utf8")
            for rust, pdb in ((False, False), (True, False), (False, True), (True, True)):
                with self.subTest(rust=rust, pdb=pdb):
                    dll = here / f"fixture{int(rust)}{int(pdb)}.dll"
                    obj = dll.with_suffix(".obj")
                    symbols = dll.with_suffix(".pdb")
                    compiler = ["rustc", "--edition=2021", "--crate-type=lib", "--emit=obj", str(source),
                                "-C", "debuginfo=0", "-C", "panic=abort", "-o", str(obj)]
                    linker = ["link.exe", "/NOLOGO", "/DLL", "/NOENTRY", "/NODEFAULTLIB", "/DEBUG:FULL",
                              "/EXPORT:fixture_path", "/INCREMENTAL:NO", "/OUT:" + str(dll),
                              "/PDB:" + str(symbols), str(obj)]
                    if rust:
                        compiler.extend(["--remap-path-prefix", str(here) + "=/src"])
                    if pdb:
                        linker.append("/PDBALTPATH:%_PDB%")
                    for command in (compiler, linker):
                        run = subprocess.run(command, cwd=here, capture_output=True, timeout=60)
                        self.assertEqual(run.returncode, 0, command[0] + " failed")
                    binary = dll.read_bytes().lower()
                    self.assertEqual(str(source).encode().lower() in binary, not rust)
                    self.assertEqual(str(symbols).encode().lower() in binary, not pdb)
                    self.assertTrue(symbols.name.encode() in binary and symbols.is_file())
                    counts = check.count_paths([binary], check.patterns(here))["possible_paths"]
                    self.assertEqual("workspace" in counts, not (rust and pdb))

    def test_check_inner_members_versus_outer_update(self):
        with tempfile.TemporaryDirectory() as folder:
            update = Path(folder) / "trial.exe"
            payload = Path(folder) / "payload.zip"
            data = BytesIO()
            with ZipFile(data, "w") as z:
                for i in range(91):
                    z.writestr(str(i), b"Z:/BUILD/HERE/app" if i == 3 else b"nothing")
            payload.write_bytes(data.getvalue())
            update.write_bytes(b"MZ" + data.getvalue() + b"end")
            known = {"windows-x64": ("offline-updater", update.name, check.sha(update.read_bytes()))}
            with patch.object(check, "PREVIEW_FILES", known):
                result = check.audit(update, payload, None, "z:/build/here")
                self.assertFalse(result["updater"]["possible_paths"])
                self.assertEqual(result["windows-x64"]["possible_paths"], {"workspace": 1})
                payload.write_bytes(b"a different zip")
                with self.assertRaises(ValueError):
                    check.audit(update, payload, None)
                update.write_bytes(b"unknown")
                with self.assertRaisesRegex(ValueError, "differs"):
                    check.audit(update, payload, None)


if __name__ == "__main__":
    unittest.main()

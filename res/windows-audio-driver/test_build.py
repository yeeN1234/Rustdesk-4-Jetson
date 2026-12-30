# SPDX-License-Identifier: MS-PL
"""Offline checks of build validation. Operates on throwaway copies only."""
from io import BytesIO
from pathlib import Path
import struct
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch
from subprocess import CompletedProcess
from zipfile import ZipFile

import build
import review_cab
import verify_signatures as signatures


class GuardTests(unittest.TestCase):
    def test_kit_integrity_catches_equal_size_change(self):
        with TemporaryDirectory() as tmp, ZipFile(BytesIO(), "w") as kit:
            original = bytes(1048580)
            kit.writestr("c/test", original)
            info = kit.getinfo("c/test")
            target = Path(tmp) / "sample"
            for data in (original, original[1:], original[:-1] + b"X", b""):
                target.write_bytes(data)
                self.assertEqual(build.matches(target, kit, info), data == original)

    @unittest.skipUnless((build.OUT / "RdVirtual.sys").is_file(), "Build locally first")
    def test_public_symbols_must_match_and_have_no_private_paths(self):
        guid = bytes(range(16))
        age = struct.pack("<I", 1)
        sample = ((build.OUT / "RdVirtual.sys").read_bytes()
                  + b"RSDS" + guid + age + b"RdVirtual.pdb\0")
        symbols = b"Microsoft C/C++ MSF 7.00\r\n\x1aDS\x00" + age + guid
        review_cab.check_symbols(sample, symbols)
        for changed in [symbols[:-1], symbols + age + guid, b"not symbols",
                        symbols + b"C:\\Users\\name\\build", symbols + b"D:\\work\\driver",
                        symbols + "D:\\work\\driver".encode("utf-16le")]:
            with self.assertRaises(ValueError):
                review_cab.check_symbols(sample, changed)
        with self.assertRaises(ValueError):
            review_cab.check_symbols(sample.replace(b"RdVirtual.pdb", b"bad.pdb"), symbols)
        with self.assertRaises(ValueError):
            build.check_binary(sample)

    def test_signature_gate_requires_catalog_and_both_members(self):
        with TemporaryDirectory() as tmp:
            directory = Path(tmp)
            with self.assertRaisesRegex(ValueError, "three regular"):
                signatures.verify(directory)
            paths = [directory / ("RdVirtual." + ext) for ext in ("cat", "inf", "sys")]
            for path in paths:
                path.touch()
            tool = Path("sdk/signtool.exe")
            with patch.object(build, "check_binary"), patch.object(signatures, "sdk_tool", return_value=tool):
                for failure in (None, 0, 1, 2):
                    outcomes = [CompletedProcess([], 2 if n == failure else 0) for n in range(3)]
                    with patch.object(signatures.subprocess, "run", side_effect=outcomes) as run:
                        if failure is None:
                            signatures.verify(directory)
                        else:
                            with self.assertRaisesRegex(ValueError, paths[failure].name):
                                signatures.verify(directory)
                        self.assertEqual(run.call_count, 3)
                        for i, call in enumerate(run.call_args_list):
                            expected = [tool, "verify", "/kp"] + (["/c", paths[0]] if i else [])
                            self.assertEqual(call.args[0], expected + [paths[i]])

    def test_reject_wrong_source_without_fetching(self):
        with TemporaryDirectory() as tmp:
            target = Path(tmp) / "input"
            with self.assertRaisesRegex(SystemExit, "Missing"):
                build.checked(target, "0" * 64, "", False)
            target.write_bytes(b"not the expected source")
            with self.assertRaisesRegex(SystemExit, "Unexpected file content"):
                build.checked(target, "0" * 64, "", False)

    @unittest.skipUnless((build.OUT / "RdVirtual.sys").is_file(), "Build locally first")
    def test_mitigations_and_unwanted_imports(self):
        data = (build.OUT / "RdVirtual.sys").read_bytes()
        build.check_binary(data)
        pe, = struct.unpack_from("<I", data, 60)
        size, = struct.unpack_from("<H", data, pe + 20)
        opt = pe + 24
        for fmt, pos, value in [("H", pe + 4, 0), ("H", pe + 6, 0), ("H", opt, 0),
                                ("I", opt + 32, 512), ("H", opt + 68, 2), ("H", opt + 70, 0),
                                ("I", opt + size + 36, 0xa0000000)]:
            with self.subTest(position=pos), self.assertRaises(ValueError):
                changed = bytearray(data)
                struct.pack_into("<" + fmt, changed, pos, value)
                build.check_binary(changed)
        for suffix in (b"ZwCreateFile", b"ZwWriteFile", b"ZwReadFile", b".pdb"):
            with self.subTest(suffix=suffix), self.assertRaises(ValueError):
                build.check_binary(data + suffix)


if __name__ == "__main__":
    unittest.main()

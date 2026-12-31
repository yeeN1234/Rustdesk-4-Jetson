"""Exercise macOS package discovery without starting the app or using a signing identity."""
import os
import plistlib
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import mac_preflight


class SignedEntitlements(unittest.TestCase):
    def test_monterey_xml_terminator_and_plain_xml(self):
        expected = {"com.apple.security.device.audio-input": True}
        for suffix in (b"", b"\0"):
            with self.subTest(suffix=suffix), patch.object(
                subprocess, "check_output", return_value=plistlib.dumps(expected) + suffix
            ) as command:
                self.assertEqual(mac_preflight.signed_entitlements("Test.app"), expected)
                self.assertIn("--xml", command.call_args.args[0])

    def test_unreadable_or_wrong_type_still_blocks(self):
        for payload in (b"[Dict]", plistlib.dumps({}) + b"junk", plistlib.dumps([])):
            with self.subTest(payload=payload), patch.object(
                subprocess, "check_output", return_value=payload
            ):
                with self.assertRaises(ValueError):
                    mac_preflight.signed_entitlements("Test.app")


class BundleLayout(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.base = Path(tmp.name).resolve()
        self.app = self.base / "Remote.app"
        self.contents = self.app / "Contents"
        self.lib = self.contents / "Frameworks/Audio.framework/Audio"
        self.dylib = self.contents / "Frameworks/liblibrustdesk.dylib"
        self.service = self.contents / "MacOS/service"
        self.bins = [self.lib, self.dylib, self.service, self.bundle(self.app, "Remote"),
                     self.bundle(self.contents / "XPCServices/Audio.xpc", "Process"),
                     self.bundle(self.contents / "Helpers/Tool.app", "Tool"),
                     self.bundle(self.contents / "PlugIns/Voice.appex", "Voice"),
                     self.bundle(self.contents / "PlugIns/Call.plugin", "Call"),
                     self.bundle(self.contents / "PlugIns/Audio.bundle", "Extension")]
        self.bundle(self.contents / "Resources/Words.bundle", None)
        for path in self.bins:
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(b"metadata-only")
        self.service.chmod(0o755)

    def bundle(self, path, name):
        meta = {} if name is None else {"CFBundleExecutable": name}
        folder = path / "Contents"
        folder.mkdir(parents=True)
        (folder / "Info.plist").write_bytes(plistlib.dumps(meta))
        if name:
            return folder / "MacOS" / name

    def test_includes_nested_binaries_ignores_resource_bundles(self):
        info, files = mac_preflight.bundle_files(self.app)
        self.assertEqual(info["CFBundleExecutable"], "Remote")
        self.assertEqual(set(files), set(self.bins))

    def test_missing_service(self):
        self.service.unlink()
        with self.assertRaisesRegex(ValueError, "Missing RustDesk service"):
            mac_preflight.bundle_files(self.app)

    def test_missing_embedded_core(self):
        self.dylib.unlink()
        with self.assertRaisesRegex(ValueError, "Missing RustDesk core"):
            mac_preflight.bundle_files(self.app)

    def test_single_arch_service_in_universal_app(self):
        def archs(command, text):
            return "x86_64" if command[-1] == self.service else "arm64 x86_64"
        with patch("mac_preflight.subprocess.check_output", side_effect=archs):
            _, files = mac_preflight.bundle_files(self.app)
            mac_preflight.check_architectures(files, "x86_64")
            with self.assertRaisesRegex(ValueError, "architecture"):
                mac_preflight.check_architectures(files, "universal")

    def test_missing_framework_binary(self):
        self.lib.unlink()
        with self.assertRaises(FileNotFoundError):
            mac_preflight.bundle_files(self.app)

    def test_bad_executable_name(self):
        (self.contents / "Info.plist").write_bytes(plistlib.dumps({"CFBundleExecutable": "../helper"}))
        with self.assertRaisesRegex(ValueError, "Invalid bundle executable"):
            mac_preflight.bundle_files(self.app)

    def test_incomplete_framework_in_universal_build(self):
        def archs(command, text):
            return "arm64" if command[-1] == self.lib else "arm64 x86_64"
        with patch("mac_preflight.subprocess.check_output", side_effect=archs):
            _, files = mac_preflight.bundle_files(self.app)
            mac_preflight.check_architectures(files, "arm64")
            with self.assertRaisesRegex(ValueError, "architecture"):
                mac_preflight.check_architectures(files, "universal")

    @unittest.skipIf(os.name == "nt", "Virtual bundles with macOS symlinks require a POSIX host")
    def test_versioned_framework_cannot_point_outside_app(self):
        folder = self.lib.parent
        version = folder / "Versions/A"
        version.mkdir(parents=True)
        self.lib.rename(version / "Audio")
        (folder / "Versions/Current").symlink_to("A")
        self.lib.symlink_to("Versions/Current/Audio")
        _, files = mac_preflight.bundle_files(self.app)
        self.assertIn(version / "Audio", files)
        self.lib.unlink()
        (self.base / "unrelated").touch()
        self.lib.symlink_to(self.base / "unrelated")
        with self.assertRaisesRegex(ValueError, "outside app"):
            mac_preflight.bundle_files(self.app)

    @unittest.skipUnless(os.environ.get("RD_TEST_MAC_OBJECTS"), "Optional real Mach-O object test")
    def test_fixture_with_actual_audio_objects(self):
        # Test the CPU check with real objects. No linked program, code signing
        # claim, operating system emulation or attempted execution is involved.
        objects = Path(os.environ["RD_TEST_MAC_OBJECTS"]).resolve(strict=True)
        tool = os.environ.get("LIPO", "llvm-lipo-18")
        arm = objects / "dsp-aarch64.o"
        x64 = objects / "dsp-x86_64.o"
        both = self.base / "dsp-universal.o"
        subprocess.run([tool, "-create", arm, x64, "-output", both], check=True)
        for path in self.bins:
            shutil.copyfile(both, path)
        _, files = mac_preflight.bundle_files(self.app)
        self.assertEqual(len(files), 9)
        mac_preflight.check_architectures(files, "universal", tool)
        for index, path in enumerate(files):
            shutil.copyfile(arm if index % 2 else x64, path)
            with self.assertRaisesRegex(ValueError, "architecture"):
                mac_preflight.check_architectures(files, "universal", tool)
            shutil.copyfile(both, path)


if __name__ == "__main__":
    unittest.main()

"""Offline negative checks for the local release preview. No installer is launched."""
from io import BytesIO
from pathlib import Path
import re
import tarfile
import struct
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch
from zipfile import ZipFile

import mac_preflight
import verify_preview as v


class Preview(unittest.TestCase):
    def test_nexus_release_and_compatibility_versions(self):
        nexus = (v.ROOT / "VERSION").read_text().strip()
        self.assertRegex(nexus, r"^\d+\.\d+\.\d+$")
        pubspec = (v.ROOT / "flutter/pubspec.yaml").read_text(encoding="utf-8")
        version = re.search(r"^version: (\d+\.\d+\.\d+)\+(\d+)$", pubspec, re.M)
        self.assertIsNotNone(version)
        self.assertEqual(version[1], nexus)
        # Flutter adds 2000 for a split arm64-v8a APK. The previous .81 was 2081.
        self.assertGreater(int(version[2]) + 2000, 2081)
        cargo = (v.ROOT / "Cargo.toml").read_text(encoding="utf-8")
        upstream = re.search(r'^version = "([\d.]+)"', cargo, re.M)[1]
        self.assertIn("RustDesk " + upstream, (v.ROOT / "flutter/lib/branding.dart").read_text(encoding="utf-8"))

    def test_android_rejects_changed_registrant_uri_even_with_same_size(self):
        with TemporaryDirectory() as tmp:
            original = Path(tmp) / "libapp.so"
            apk = Path(tmp) / "app.apk"
            data = (b"\x7fELF\x02\x01" + bytes(10) + struct.pack("<HH", 3, 183)
                    + b"file:///build1/.dart_tool/flutter_build/dart_plugin_registrant.dart")
            original.write_bytes(data)
            with ZipFile(apk, "w") as archive:
                archive.writestr("lib/arm64-v8a/libapp.so", data)
            self.assertEqual(v.android_arm64(apk, original)["flutter_aot_sha256"], v.sha(data))
            with ZipFile(apk, "w") as archive:
                archive.writestr("lib/arm64-v8a/libapp.so", data.replace(b"build1", b"build2"))
            with self.assertRaisesRegex(ValueError, "Flutter AOT differs"):
                v.android_arm64(apk, original)
            with ZipFile(apk, "w") as archive:
                archive.writestr("lib/x86_64/libapp.so", data)
            with self.assertRaisesRegex(ValueError, "one ARM64"):
                v.android_arm64(apk, original)

    def test_preview_notes_list_only_the_reviewed_artifacts(self):
        builds = [dict(platform=p, kind=k, file=f, sha256=h)
                  for p, (k, f, h) in v.PREVIEW_FILES.items()]
        builds.append(dict(platform="macos-x64", kind="audio-object-only", file="test.o"))
        builds.append(dict(platform="jetson-arm64", kind="deb", file="candidate.deb"))
        text = v.preview_notes({"builds": builds})
        self.assertTrue(text.startswith("# RustDesk Nexus "))
        self.assertIn("基於 RustDesk 1.5.5 的非官方社群分支", text)
        self.assertIn("限內部測試", text)
        self.assertIn("未重新編譯 Nexus 介面", text)
        for build in builds[:2]:
            self.assertTrue(build["file"].startswith("rustdesk-nexus-"))
            self.assertIn("](" + build["file"] + ")", text)
            self.assertIn(build["sha256"] + "  " + build["file"], text)
        for build in builds[2:]:
            self.assertNotIn(build["file"], text)

    def test_preview_notes_reject_partial_duplicate_or_new_packages(self):
        win, linux = [dict(platform=p, kind=k, file=f, sha256=h)
                      for p, (k, f, h) in v.PREVIEW_FILES.items()]
        for rows in [[win], [linux], [win, win, linux],
                     [win, dict(linux, file="wrong.tar.xz")],
                     [win, dict(linux, kind="shared-library")],
                     [win, dict(linux, sha256=v.LEGACY_PREVIEW_FILES["ubuntu-x64"][2])],
                     [dict(win, sha256=v.LEGACY_PREVIEW_FILES["windows-x64"][2]), linux],
                     [dict(win, sha256="f" * 64), linux]]:
            with self.assertRaises(ValueError):
                v.preview_notes({"builds": rows})

    def test_jetson_download_prefix_is_independent_of_package_id(self):
        nexus = (v.ROOT / "VERSION").read_text().strip()
        legacy = "1.5.5-jetson.0.4.1.6"
        core = (b"\x7fELF\x02\x01" + bytes(10) + struct.pack("<HH", 3, 183)
                + b"rustdesk_core_main\0wire_session_toggle_option\0GLIBC_2.27\0"
                + b"nvv4l2h265enc nvv4l2h264enc nvv4l2vp8enc nvvidconv")
        data = BytesIO()
        with tarfile.open(fileobj=data, mode="w") as archive:
            item = tarfile.TarInfo("./usr/share/rustdesk/lib/librustdesk.so")
            item.size = len(core)
            archive.addfile(item, BytesIO(core))
        for version, name in [(nexus, f"rustdesk-nexus-{nexus}-jetson-arm64.deb"),
                              (legacy, f"rustdesk-nexus-{legacy}-arm64.deb"),
                              (legacy, f"rustdesk-{legacy}-arm64.deb")]:
            with (self.subTest(name=name),
                  patch.object(v.subprocess, "check_output", side_effect=["arm64", "rustdesk", version]),
                  patch.object(v.subprocess, "Popen") as popen):
                proc = popen.return_value.__enter__.return_value
                proc.stdout = BytesIO(data.getvalue())
                proc.wait.return_value = 0
                result = v.jetson(Path(name))
                self.assertEqual(result["version"], version)
                self.assertEqual(result["core_sha256"], v.sha(core))
        with patch.object(v.subprocess, "check_output", side_effect=["arm64", "rustdesk", nexus]):
            with self.assertRaisesRegex(ValueError, "filename"):
                v.jetson(Path(f"rustdesk-nexus-{nexus}-arm64.deb"))
        with patch.object(v.subprocess, "check_output", side_effect=["arm64", "rustdesk-nexus"]):
            with self.assertRaisesRegex(ValueError, "Not RustDesk"):
                v.jetson(Path(f"rustdesk-nexus-{nexus}-jetson-arm64.deb"))

    def test_mac_permissions_depend_on_capture_mode(self):
        info = {"CFBundlePackageType": "APPL", "NSMicrophoneUsageDescription": "Test microphone"}
        ent = {"com.apple.security.device.audio-input": True}
        self.assertFalse(mac_preflight.metadata(info, ent)["process_tap_usage_text"])
        with self.assertRaisesRegex(ValueError, "process taps"):
            mac_preflight.metadata(info, ent, True)
        info["NSAudioCaptureUsageDescription"] = "Test program output"
        self.assertTrue(mac_preflight.metadata(info, ent, True)["process_tap_usage_text"])
        with self.assertRaisesRegex(ValueError, "entitlement"):
            mac_preflight.metadata(info, {})
        for value in (None, "", "  ", "$(TBD)"):
            info["NSMicrophoneUsageDescription"] = value
            with self.assertRaisesRegex(ValueError, "microphone usage"):
                mac_preflight.metadata(info, ent)

    def test_mach_object_and_application_are_not_interchangeable(self):
        def macho(cpu, kind):
            return struct.pack("<IIII", 0xfeedfacf, cpu, 0, kind) + bytes(32) + b"mic_audio"
        v.darwin_object(macho(0x0100000c, 1), 0x0100000c)
        for cpu, kind in [(0x01000007, 1), (0x0100000c, 2), (0x0100000c, 6)]:
            with self.assertRaises(ValueError):
                v.darwin_object(macho(cpu, kind), 0x0100000c)

    def test_linux_identity_and_architecture(self):
        sample = b"\x7fELF\x02\x01" + bytes(10) + struct.pack("<HH", 3, 183)
        with self.assertRaises(ValueError):
            v.core(sample, 183)
        sample += b"rustdesk_core_main\0wire_session_toggle_option\0GLIBC_2.9\0GLIBC_2.27\0"
        self.assertEqual(v.core(sample, 183), "2.27")
        with self.assertRaises(ValueError):
            v.core(sample, 62)
        self.assertEqual(v.core(sample + b"GLIBC_2.38", 183), "2.38")

    def test_two_arm64_cores_with_the_same_glibc_are_distinguished(self):
        arm = (b"\x7fELF\x02\x01" + bytes(10) + struct.pack("<HH", 3, 183)
               + b"rustdesk_core_main\0wire_session_toggle_option\0GLIBC_2.27\0")
        tegra = arm + b"nvv4l2h265enc nvv4l2h264enc nvv4l2vp8enc nvvidconv"
        self.assertEqual(v.core(tegra, 183, jetson_build=True), "2.27")
        with self.assertRaisesRegex(ValueError, "generic"):
            v.core(tegra, 183)
        for wrong in (arm, tegra + b"drmtap", tegra.replace(b"nvvidconv", b"")):
            with self.assertRaisesRegex(ValueError, "pipeline"):
                v.core(wrong, 183, jetson_build=True)

    def test_jetson_version_not_generic_arm(self):
        for values in (["amd64"], ["arm64", "another"], ["arm64", "rustdesk", "1.5.5"],
                       ["arm64", "rustdesk", "1.5.5-jetson.0.4.1.2.3"]):
            with patch.object(v.subprocess, "check_output", side_effect=values):
                with self.assertRaises(ValueError):
                    v.jetson(Path("rustdesk-" + values[-1] + "-arm64.deb"))

    def check_ubuntu_entry(self, name, *, mode=0o644, kind=tarfile.REGTYPE, blob=b"sample", count=1):
        with TemporaryDirectory() as tmp:
            path = Path(tmp) / (v.UBUNTU_ROOT + ".tar.xz")
            with tarfile.open(path, "w:xz", preset=0) as archive:
                for _ in range(count):
                    item = tarfile.TarInfo(v.UBUNTU_ROOT + "/" + name)
                    item.mode, item.size, item.type = mode, len(blob), kind
                    archive.addfile(item, BytesIO(blob))
            return v.ubuntu(path)

    def test_ubuntu_repack_preserves_paths_and_strict_hash_pairing(self):
        self.assertTrue(v.UBUNTU_ARCHIVE.startswith("rustdesk-nexus-"))
        self.assertEqual(v.UBUNTU_ROOT, "rustdesk-1.5.5-ubuntu-x64-preview.2")
        self.assertIn("rustdesk", v.UBUNTU_ELF)
        script = (v.ROOT / "res/release/wayland/kwin6/boot.sh").read_text(encoding="utf8")
        for files in (v.PREVIEW_FILES, v.LEGACY_PREVIEW_FILES):
            with self.subTest(name=files["ubuntu-x64"][1]):
                self.assertIn(files["ubuntu-x64"][2], script)

    def test_ubuntu_rejects_renamed_legacy_metadata(self):
        version, root = v.ubuntu_release()
        self.assertEqual(root, f"rustdesk-nexus-{version}-ubuntu-x64")
        with TemporaryDirectory() as tmp:
            path = Path(tmp) / (root + ".tar.xz")
            with tarfile.open(path, "w:xz", preset=0) as archive:
                old = b'{"version":"1.5.5"}'
                item = tarfile.TarInfo(root + "/" + v.UBUNTU_METADATA)
                item.size = len(old)
                archive.addfile(item, BytesIO(old))
            with self.assertRaisesRegex(ValueError, "Flutter version does not match"):
                v.ubuntu(path)

    def test_archive_excludes_links_traversal_and_private_data(self):
        with self.assertRaisesRegex(ValueError, "regular files"):
            self.check_ubuntu_entry("data/icon.png", kind=tarfile.SYMTYPE, blob=b"")
        for name in ("../x", "data/../../x.json", "data//empty.svg", "data/x:y.json",
                     "data/local.toml", "data/secret.key", "data/log.txt", "data/a\\b.ico"):
            with self.subTest(name=name), self.assertRaisesRegex(ValueError, "bundle member"):
                self.check_ubuntu_entry(name)

    def test_archive_completeness_permissions_and_duplicates(self):
        with self.assertRaisesRegex(ValueError, "Incomplete"):
            self.check_ubuntu_entry("data/icudtl.dat")
        with self.assertRaisesRegex(ValueError, "permissions"):
            self.check_ubuntu_entry("rustdesk", mode=0o4755)
        with self.assertRaisesRegex(ValueError, "Duplicate"):
            self.check_ubuntu_entry("LICENCE", count=2)

    def test_desktop_rejects_wrong_cpu_or_runtime_vpx(self):
        header = b"\x7fELF\x02\x01" + bytes(10) + struct.pack("<H", 3)
        with self.assertRaisesRegex(ValueError, "x64"):
            self.check_ubuntu_entry("lib/libapp.so", blob=header + struct.pack("<H", 183))
        with self.assertRaisesRegex(ValueError, "libvpx"):
            self.check_ubuntu_entry("lib/libapp.so", blob=header + struct.pack("<H", 62) + b"libvpx.so.7")

    def test_wrong_payload_is_rejected_before_reading_executable(self):
        with TemporaryDirectory() as tmp:
            payload = Path(tmp) / "bad.zip"
            payload.write_bytes(b"not the reviewed archive")
            for builds in (v.PREVIEW_FILES, v.LEGACY_PREVIEW_FILES):
                with self.assertRaisesRegex(ValueError, "Unreviewed updater payload"):
                    v.windows_updater(Path(builds["windows-x64"][1]), payload)


if __name__ == "__main__":
    unittest.main()

"""Check macOS project metadata offline. On a Mac, optionally inspect a built app."""
import argparse
import json
import plistlib
import subprocess
import sys
from pathlib import Path
from xml.parsers.expat import ExpatError

from verify_preview import ROOT, require


def metadata(info, entitlements, process_audio=False):
    def explained(key):
        value = info.get(key)
        return isinstance(value, str) and bool(value.strip()) and "$(" not in value

    require(info.get("CFBundlePackageType") == "APPL", "Not a macOS app plist")
    require(explained("NSMicrophoneUsageDescription"), "Missing microphone usage text")
    require(entitlements.get("com.apple.security.device.audio-input") is True,
            "Missing microphone input entitlement")
    capture = explained("NSAudioCaptureUsageDescription")
    if process_audio:
        require(capture, "Missing usage text for Core Audio process taps")
    return dict(microphone_usage_text=True, audio_input_entitlement=True, process_tap_usage_text=capture)


def project():
    root = ROOT / "flutter/macos"
    project_file = (root / "Runner.xcodeproj/project.pbxproj").read_text(encoding="utf8")
    require("CODE_SIGN_ENTITLEMENTS = Runner/Release.entitlements;" in project_file,
            "Check the current Release entitlements path in Xcode")
    info = plistlib.loads((root / "Runner/Info.plist").read_bytes())
    entitlements = plistlib.loads((root / "Runner/Release.entitlements").read_bytes())
    return info, entitlements


def bundle_files(app):
    """Collect the declared macOS executables, including extensionless frameworks."""
    app = app.resolve(strict=True)
    require(app.suffix.lower() == ".app" and app.is_dir(), "Expected an app bundle")
    binaries = set()

    def local(path):
        resolved = path.resolve(strict=True)
        require(resolved.is_relative_to(app), "Bundle path outside app")
        return resolved

    def add(path):
        binary = local(path)
        require(binary.is_file(), "Missing binary in app")
        binaries.add(binary)

    def executable(bundle):
        contents = local(bundle / "Contents")
        meta = plistlib.loads(local(contents / "Info.plist").read_bytes())
        require(isinstance(meta, dict), "Invalid bundle plist")
        name = meta.get("CFBundleExecutable")
        if name is None and bundle.suffix.lower() == ".bundle":
            return meta  # resource-only bundle
        require(isinstance(name, str) and name not in ("", ".", "..") and Path(name).name == name,
                "Invalid bundle executable")
        add(contents / "MacOS" / name)
        return meta

    info = executable(app)
    # Flutter's Mac packaging copies a second executable next to the GUI.
    # It has no separate plist and won't be discovered by the suffix scan.
    service = app / "Contents/MacOS/service"
    core = app / "Contents/Frameworks/liblibrustdesk.dylib"
    require(service.is_file(), "Missing RustDesk service")
    require(core.is_file(), "Missing RustDesk core")
    add(service)
    add(core)
    for item in (app / "Contents").rglob("*"):
        if item.is_symlink():
            local(item)
        suffix = item.suffix.lower()
        if suffix == ".dylib":
            add(item)
        elif suffix == ".framework" and item.is_dir():
            # A conventional versioned framework exposes this via Versions/Current.
            add(item / item.stem)
        elif suffix in {".app", ".appex", ".xpc", ".plugin", ".bundle"} and item.is_dir():
            if suffix != ".bundle" or (item / "Contents/Info.plist").is_file():
                executable(item)
    return info, sorted(binaries)


def check_architectures(files, arch, lipo="/usr/bin/lipo"):
    required = {"arm64", "x86_64"} if arch == "universal" else {arch}
    for binary in files:
        cpus = subprocess.check_output([lipo, "-archs", binary], text=True).split()
        require(required <= set(cpus), "A bundled binary lacks a requested architecture")


def signed_entitlements(app):
    # Monterey prints a human-readable [Dict] without --xml and the XML
    # payload may include a trailing C string terminator.
    data = subprocess.check_output(
        ["/usr/bin/codesign", "--display", "--entitlements", "-", "--xml", app],
        stderr=subprocess.DEVNULL,
    )
    try:
        result = plistlib.loads(data.removesuffix(b"\0"))
    except (plistlib.InvalidFileException, ExpatError) as err:
        raise ValueError("Cannot read signed app entitlements") from err
    require(isinstance(result, dict), "Expected a signed entitlement dictionary")
    return result


def mac_app(path, arch):
    require(sys.platform == "darwin", "Built app checks require macOS developer tools")
    app = path.resolve(strict=True)
    info, files = bundle_files(app)
    # Only system tools run. Do not launch the candidate, sign it or submit anything.
    subprocess.run(["/usr/bin/codesign", "--verify", "--deep", "--strict", app], check=True)
    entitlements = signed_entitlements(app)
    check_architectures(files, arch)
    return info, entitlements


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--require-process-taps", action="store_true")
    parser.add_argument("--app", type=Path)
    parser.add_argument("--arch", choices=["arm64", "x86_64", "universal"])
    args = parser.parse_args()
    try:
        require(bool(args.app) == bool(args.arch), "Select --app and --arch together")
        data = mac_app(args.app, args.arch) if args.app else project()
        result = metadata(*data, process_audio=args.require_process_taps)
        result["scope"] = "bundle-signature-architectures-and-metadata" if args.app else "source-metadata-only"
        if args.app:
            result["arch"] = args.arch
    except (OSError, RuntimeError, ValueError, plistlib.InvalidFileException, subprocess.CalledProcessError) as err:
        parser.exit(1, f"BLOCKED {err}\n")
    print(json.dumps(result, indent=2))

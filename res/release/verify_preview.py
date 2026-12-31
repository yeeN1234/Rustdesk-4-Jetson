"""Inspect RustDesk Nexus local builds, without executing or publishing them.

Python 3.10+. dpkg-deb is only necessary for Jetson candidates. The report
separates installable formats from libraries and compiler output. It never
confers production status or tests signing, hardware, or permissions.
"""
import argparse
import ast
import hashlib
import json
from pathlib import Path
import re
import struct
import subprocess
import tarfile
from zipfile import BadZipFile, ZipFile

ROOT = Path(__file__).resolve().parents[2]


def require(ok, message):
    if not ok:
        raise ValueError(message)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def android_arm64(apk, compiled_aot):
    # Flutter looks up its Dart plugin registrant by URI. Changing even a
    # same-length path in read-only data can break path_provider at startup.
    # Use Gradle's final stripped output, never a file extracted from the APK.
    name = "lib/arm64-v8a/libapp.so"
    reference = compiled_aot.read_bytes()
    require(reference[:6] == b"\x7fELF\x02\x01" and len(reference) >= 20
            and struct.unpack_from("<HH", reference, 16) == (3, 183),
            "Expected a compiled ARM64 Flutter library")
    with ZipFile(apk) as archive:
        names = archive.namelist()
        require(names.count(name) == 1, "Expected one ARM64 Flutter library")
        require(archive.getinfo(name).file_size == len(reference) and archive.read(name) == reference,
                "Flutter AOT differs from Gradle output. Rebuild in a clean directory without editing libapp.so")
    return dict(flutter_aot_sha256=sha(reference))


def windows_updater(path, payload):
    # Read constants, never run a build script or the updater in this check.
    script = ROOT / "res/windows-mic-update/build.py"
    defines = {n.targets[0].id: n.value.value for n in ast.parse(script.read_text(encoding="utf8")).body
               if isinstance(n, ast.Assign) and isinstance(n.targets[0], ast.Name)
               and isinstance(n.value, ast.Constant)}
    _, legacy_name, legacy_hash = LEGACY_PREVIEW_FILES["windows-x64"]
    require(path.name in {defines["PRODUCT"], legacy_name}, "Unexpected updater name")
    archive = payload.read_bytes()
    require(sha(archive) == defines["HASH"], "Unreviewed updater payload")
    binary = path.read_bytes()
    if path.name == legacy_name:
        require(sha(binary) == legacy_hash, "Unexpected legacy updater")
    require(binary[:2] == b"MZ", "Missing executable header")
    header, = struct.unpack_from("<I", binary, 60)
    require(binary[header:header+6] == b"PE\0\0\x64\x86", "Expected a Windows x64 executable")
    require(binary.count(archive) == 1, "Embedded ZIP differs from reviewed payload")
    with ZipFile(payload) as z:
        names = z.namelist()
        require(len(names) == 91 and len(set(n.lower() for n in names)) == 91
                and not z.testzip(), "Unexpected or damaged ZIP")
        for name in names:
            require(name.startswith(defines["PREFIX"]) and "\\" not in name and ":" not in name
                    and not set(name.split("/")).intersection({"", ".", ".."}), "Unsafe package member")
            require(Path(name).suffix.lower() not in {".log", ".toml", ".ini", ".dmp", ".pdb", ".sys",
                                                       ".cat", ".inf", ".pem", ".key"}, "Unexpected private or driver file")
    return dict(version=defines["VERSION"], payload_sha256=sha(archive), files=len(names))


def core(data, machine, jetson_build=False):
    require(data[:6] == b"\x7fELF\x02\x01" and struct.unpack_from("<HH", data, 16) == (3, machine),
            "Wrong Linux library format or CPU")
    require(all(n + b"\x00" in data for n in (b"rustdesk_core_main", b"wire_session_toggle_option")),
            "RustDesk Flutter entry points missing")
    # The two arm64 targets can have the same ELF machine and GLIBC ceiling.
    # Check the Tegra pipeline names used by this branch as a packaging guard.
    tegra = [n in data for n in (b"nvv4l2h265enc", b"nvv4l2h264enc", b"nvv4l2vp8enc", b"nvvidconv")]
    if jetson_build:
        require(machine == 183 and all(tegra) and b"drmtap" not in data, "Wrong Jetson pipeline or DRM tap")
    else:
        require(not any(tegra), "Jetson build labeled as generic Linux")
    tags = re.findall(rb"GLIBC_([0-9]+(?:\.[0-9]+)+)", data)
    require(tags, "No versioned GLIBC reference")
    highest = max(tuple(int(n) for n in t.split(b".")) for t in tags)
    return ".".join(map(str, highest))


def jetson(path):
    def field(name):
        return subprocess.check_output(["dpkg-deb", "-f", path, name], text=True).strip()

    require(field("Architecture") == "arm64" and field("Package") == "rustdesk", "Not RustDesk arm64")
    version = field("Version")
    nexus = (ROOT / "VERSION").read_text().strip()
    if version == nexus and re.fullmatch(r"\d+\.\d+\.\d+", nexus):
        names = {f"rustdesk-nexus-{version}-jetson-arm64.deb"}
    else:
        # Keep validating the original Jetson previews under their published names.
        require(re.fullmatch(r"1\.5\.5-jetson\.0\.4\.1(?:\.\d+)?", version),
                "Unexpected Nexus or legacy Jetson version")
        names = {f"rustdesk-nexus-{version}-arm64.deb", f"rustdesk-{version}-arm64.deb"}
    require(path.name in names, "Debian filename and version disagree")
    library = None
    # Stream just the library into memory. Do not extract files or invoke maintainer scripts.
    with subprocess.Popen(["dpkg-deb", "--fsys-tarfile", path], stdout=subprocess.PIPE) as proc:
        with tarfile.open(fileobj=proc.stdout, mode="r|") as archive:
            for member in archive:
                if member.name.removeprefix("./") != "usr/share/rustdesk/lib/librustdesk.so":
                    continue
                require(library is None and member.isfile() and 0 < member.size < 256 * 1024 ** 2,
                        "Duplicate or invalid RustDesk core")
                library = archive.extractfile(member).read()
        proc.stdout.read()
        require(proc.wait() == 0 and library is not None, "Could not read Debian contents")
    glibc = core(library, 183, jetson_build=True)
    require(tuple(map(int, glibc.split("."))) <= (2, 27), "Jetson Nano requires GLIBC <= 2.27")
    return dict(version=version, max_glibc=glibc, core_sha256=sha(library))


# Distribution names change independently from paths in existing bundles.
UBUNTU_ROOT = "rustdesk-1.5.5-ubuntu-x64-preview.2"
UBUNTU_ARCHIVE = UBUNTU_ROOT.replace("rustdesk-", "rustdesk-nexus-", 1) + ".tar.xz"
UBUNTU_METADATA = "data/flutter_assets/version.json"
UBUNTU_PLUGINS = {"desktop_drop", "desktop_multi_window", "file_selector_linux", "flutter_custom_cursor",
                  "screen_retriever", "texture_rgba_renderer", "url_launcher_linux", "window_manager", "window_size"}
UBUNTU_ELF = {"rustdesk", "lib/librustdesk.so", "lib/libapp.so", "lib/libflutter_linux_gtk.so"}
UBUNTU_ELF.update(f"lib/lib{plugin}_plugin.so" for plugin in UBUNTU_PLUGINS)
UBUNTU_EXTRA = {"LICENCE", "NOTICE-libvpx.txt", "README.zh-TW.md"}


def ubuntu_member(name):
    require(name in UBUNTU_ELF or name in UBUNTU_EXTRA
            or (name.startswith("data/") and "\\" not in name and ":" not in name
                and not set(name.split("/")).intersection({"", ".", ".."})
                and Path(name).suffix.lower() in {".dat", ".svg", ".png", ".json", ".ttf",
                                                  ".bin", ".z", ".otf", ".frag", ".js"}),
            "Unexpected Ubuntu bundle member")


def ubuntu_release():
    version = (ROOT / "VERSION").read_text(encoding="ascii").strip()
    require(re.fullmatch(r"\d+\.\d+\.\d+", version), "Unexpected Nexus version")
    return version, f"rustdesk-nexus-{version}-ubuntu-x64"


def ubuntu(path):
    version, root = ubuntu_release()
    legacy = path.name in {UBUNTU_ARCHIVE, UBUNTU_ROOT + ".tar.xz"}
    if legacy:
        root = UBUNTU_ROOT
    require(path.name == root + ".tar.xz" or legacy, "Unexpected Ubuntu archive name")
    names = set()
    total = 0
    details = {}
    with tarfile.open(path, "r|xz") as stream:
        for item in stream:
            require(item.isfile() and item.name.startswith(root + "/"),
                    "Expected only regular files under one Ubuntu root")
            rel = item.name[len(root) + 1:]
            ubuntu_member(rel)
            require(rel not in names and 0 < item.size < 128 * 1024 ** 2, "Duplicate or invalid file")
            names.add(rel)
            total += item.size
            require(total <= 192 * 1024 ** 2 and len(names) < 512, "Unexpected bundle size")
            require(item.mode == (0o755 if rel == "rustdesk" else 0o644), "Unexpected permissions")
            if rel == UBUNTU_METADATA and not legacy:
                require(item.size < 4096, "Unexpected Flutter metadata size")
                manifest = json.loads(stream.extractfile(item).read())
                require(isinstance(manifest, dict) and manifest.get("version") == version,
                        "Flutter version does not match Nexus version")
                details.update(version=version)
            if rel not in UBUNTU_ELF:
                continue
            blob = stream.extractfile(item).read()
            require(blob[:6] == b"\x7fELF\x02\x01" and struct.unpack_from("<HH", blob, 16) == (3, 62),
                    "Expected x64 Linux ELF binary")
            require(b"libvpx.so." not in blob, "Ubuntu 22.04 and 24.04 use incompatible dynamic libvpx")
            if rel == "lib/librustdesk.so":
                glibc = core(blob, 62)
                require(tuple(map(int, glibc.split("."))) <= (2, 35), "Core exceeds Jammy GLIBC")
                details.update(max_glibc=glibc, core_sha256=sha(blob))
    require(legacy or UBUNTU_METADATA in names, "Missing Flutter version metadata")
    require(UBUNTU_ELF | UBUNTU_EXTRA | {"data/icudtl.dat", "data/flutter_assets/NOTICES.Z"} <= names,
            "Incomplete Ubuntu application")
    return dict(files=len(names), **details)


def darwin_object(data, cpu):
    require(len(data) > 32 and struct.unpack_from("<II", data) == (0xfeedfacf, cpu)
            and struct.unpack_from("<I", data, 12)[0] == 1, "Expected a matching Mach-O object")
    require(b"mic_audio" in data, "Not the microphone signal processing object")


def inspect(args):
    rows = []

    def append(kind, platform, path, **extra):
        require(re.fullmatch(r"[A-Za-z0-9._+-]+", path.name), "Use an ordinary build filename")
        data = path.read_bytes()
        rows.append(dict(platform=platform, kind=kind, file=path.name,
                         bytes=len(data), sha256=sha(data), **extra))

    if args.windows or args.payload:
        require(args.windows and args.payload, "Pass the Windows updater and its reviewed ZIP together")
        append("offline-updater", "windows-x64", args.windows, **windows_updater(args.windows, args.payload))
    if args.jetson:
        append("deb", "jetson-arm64", args.jetson, **jetson(args.jetson))
    if args.android_arm64 or args.android_aot:
        require(args.android_arm64 and args.android_aot, "Pass both Android APK and original Gradle libapp.so")
        append("apk", "android-arm64", args.android_arm64,
               **android_arm64(args.android_arm64, args.android_aot))
    if args.ubuntu_x64:
        append("desktop-preview", "ubuntu-x64", args.ubuntu_x64, **ubuntu(args.ubuntu_x64))
    for name, arch in (("x64", 62), ("arm64", 183)):
        path = getattr(args, f"linux_{name}")
        if path:
            append("shared-library", f"linux-{name}", path, max_glibc=core(path.read_bytes(), arch))
    for name, cpu in (("x64", 0x01000007), ("arm64", 0x0100000c)):
        path = getattr(args, f"mac_{name}")
        if path:
            darwin_object(path.read_bytes(), cpu)
            append("audio-object-only", f"macos-{name}", path)
    require(rows, "Select at least one candidate")
    return dict(scope="local-structural-inspection-only", builds=rows)


# Retain the original filenames and hashes for offline verification, never for new releases.
LEGACY_PREVIEW_FILES = {
    "windows-x64": ("offline-updater", "RustDesk-Audio-Update-1.5.5-r12-x64.exe",
                    "dc18665752227b51be942fbd6ab536e8dbbb797e3110f1381055236ddf3ef8c0"),
    "ubuntu-x64": ("desktop-preview", UBUNTU_ROOT + ".tar.xz",
                   "7994e08a61513e3ba241ba54c3b3b904d0b13591fbb899d7235c2a9dd7e1ba66"),
}

# Pin both Nexus archives separately. The R12 payload is the same but the
# Windows wrapper and Ubuntu README have changed, so hashes are not aliases.
PREVIEW_FILES = {
    "windows-x64": ("offline-updater", "rustdesk-nexus-1.5.5-r12-windows-x64-audio-update.exe",
                    "07ad4573bfdd657245e49bcb39133b22894f7d1477182195a4499a54e1027445"),
    "ubuntu-x64": ("desktop-preview", UBUNTU_ARCHIVE,
                   "39e27da1d1fb12f9034f4bf6bfe5faac30a7a2e910b07e0bb511b426b0184e5a"),
}


def preview_notes(report):
    rows = {r["platform"]: r for r in report["builds"]}
    require(len(rows) == len(report["builds"]), "Duplicate platform in report")
    for platform, pinned in PREVIEW_FILES.items():
        require(platform in rows, "Supply the tested Windows and Ubuntu builds together")
        entry = rows[platform]
        require((entry["kind"], entry["file"], entry["sha256"]) == pinned,
                "Update preview notes and review new builds before changing the allowlist")
    win, linux = rows["windows-x64"], rows["ubuntu-x64"]
    return f"""# RustDesk Nexus · 跨平台桌面預覽 R12

RustDesk Nexus 是基於 RustDesk 1.5.5 的非官方社群分支。這份本機預覽沿用 Windows R12 與 Ubuntu 預覽 2 的客戶端，未重新編譯 Nexus 介面。程式仍可能顯示 RustDesk，服務、ID 與設定沿用原有識別。

**限內部測試，請勿外傳。** Windows 更新檔的舊版內容仍有 3 個檔案含建置工作區路徑，另有 2 個檔案命中使用者目錄規則，兩組可能重疊。對外發布前需重新建置並查驗。壓縮包內的量測來自先前測試，本次只更新封裝與說明。

這兩份檔案都還沒簽章，限測試使用。請先確認來源，解壓整包後可用瀏覽器開啟 [離線說明](index.html)。更新前請完成重要操作，保留另一條可以回到被控電腦的方式。

| 你要做什麼 | 選擇檔案 | 使用範圍 |
|---|---|---|
| 更新兩台已有 RustDesk 服務的 Windows x64 電腦 | [{win['file']}]({win['file']}) | 新增選麥、低延遲傳送和兩路混音。更新會中斷連線。[更新與回復](guide/windows.html) |
| 在 Ubuntu 22.04 或 24.04 的 x64 桌面試連線 | [{linux['file']}]({linux['file']}) | 使用獨立測試帳號，解壓執行。沒有麥克風直通。[使用限制](guide/ubuntu.html) |

## Windows 使用順序

1. 先在被控端更新，等服務恢復。確認保留原本的 ID、設定及音訊預設，並允許音訊和麥克風直通。
2. 被控端需另裝 VB-CABLE。只在接收聲音的應用程式選 CABLE Output。
3. 操控端更新後從工具列選麥克風。要分享另一支麥克風或指定程式的聲音，請打開混音選單核對來源再傳送。
4. 任一端都能停止。斷線後不會自行重開。更新程式不含虛擬驅動。[延遲與音量](guide/audio.html)

## 目前限制

- Ubuntu 的靜止畫面可能黑屏。巢狀 GNOME 的首次遠端點擊可能偏移。請在本機空白畫面先試滑鼠，再於遠端核對座標。
- 本包沒有 Windows 首次安裝版、ARM64 桌面安裝檔、macOS 應用程式或未簽章驅動。Jetson 另走板端驗證流程。[平台排程](guide/platforms.html)

## SHA-256

同一版號可能對應不同內容。校驗值用於核對檔案，無法代替簽章。

```text
{win['sha256']}  {win['file']}
{linux['sha256']}  {linux['file']}
```
"""


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for flag in ("windows", "payload", "jetson", "android-arm64", "android-aot",
                 "ubuntu-x64", "linux-x64", "linux-arm64", "mac-x64", "mac-arm64"):
        parser.add_argument("--" + flag, type=Path)
    parser.add_argument("--notes", type=Path, help="Also write the reviewed local preview Markdown to a new file")
    args = parser.parse_args()
    try:
        result = inspect(args)
        if args.notes:
            require(args.notes.suffix.lower() == ".md", "Specify a new .md file")
            notes = preview_notes(result)
            with args.notes.open("x", encoding="utf-8", newline="\n") as output:
                output.write(notes)
    except (ValueError, OSError, struct.error, tarfile.TarError, BadZipFile, subprocess.CalledProcessError) as err:
        parser.error(str(err))
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()

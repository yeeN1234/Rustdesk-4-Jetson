# SPDX-License-Identifier: MS-PL
"""Build and validate a *non-installable*, unsigned Windows 11 WaveRT package.

No elevation, registry, system driver store, signing key or machine policy changes.
Only --fetch may access the network. All downloads are pinned by digest.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import struct
import subprocess
import urllib.request
import zipfile

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
LAB = REPO / "target/audio-lab"
WORK = LAB / "driver"
SOURCE = WORK / "Source"
OUT = WORK / "unsigned"
SAMPLE = LAB / "sample"
KITS = LAB / "packages"
KIT = "10.0.26100.0"
PKG_VERSION = "10.0.26100.6584"
PKGS = {
    "microsoft.windows.sdk.cpp": "5d31b38205bdd9ac761b4cb39fbbc6b7209b01c11194324afc674d7d119483a0",
    "microsoft.windows.wdk.x64": "c393d03dfb640b5c92f546b32f6770ef68cd3aaf691956e7d66d8e2c28a1b55e",
}
SDK = KITS / "microsoft.windows.sdk.cpp/c"
WDK = KITS / "microsoft.windows.wdk.x64/c"
WDF = "1.33"


def run(*args, cwd=WORK, env=None):
    subprocess.run([str(a) for a in args], check=True, cwd=cwd, env=env)


def checked(path, digest, url, fetch):
    if not path.exists() and fetch:
        path.parent.mkdir(parents=True, exist_ok=True)
        tmp = path.with_suffix(path.suffix + ".part")
        print("Downloading", path.name)
        with urllib.request.urlopen(url, timeout=120) as response, tmp.open("wb") as out:
            shutil.copyfileobj(response, out)
        if hashlib.sha256(tmp.read_bytes()).hexdigest() != digest:
            raise SystemExit("Download failed verification: " + path.name)
        tmp.replace(path)
    if not path.is_file():
        raise SystemExit("Missing " + path.name + ". Use --fetch to populate the verified build cache.")
    with path.open("rb") as f:
        h = hashlib.sha256()
        for chunk in iter(lambda: f.read(1048576), b""):
            h.update(chunk)
    if h.hexdigest() != digest:
        raise SystemExit("Unexpected file content: " + path.name)


def kits(fetch):
    for package, digest in PKGS.items():
        filename = f"{package}.{PKG_VERSION}.nupkg"
        path = KITS / filename
        url = f"https://api.nuget.org/v3-flatcontainer/{package}/{PKG_VERSION}/{filename}"
        checked(path, digest, url, fetch)
        root = KITS / package
        # Only the 'c/' subtree of the verified Microsoft NuGet package is used.
        with zipfile.ZipFile(path) as package_file:
            for info in package_file.infolist():
                if info.filename.startswith("c/") and not info.is_dir():
                    target = root / info.filename
                    # Some cached files are executables. Matching only their
                    # length does not authenticate their contents.
                    if not target.exists():
                        package_file.extract(info, root)
                    elif not matches(target, package_file, info):
                        raise SystemExit("Changed file in extracted kit: " + info.filename)


def matches(target, package_file, info):
    if not target.is_file() or target.stat().st_size != info.file_size:
        return False
    with target.open("rb") as local, package_file.open(info) as original:
        for block in iter(lambda: original.read(1048576), b""):
            if local.read(len(block)) != block:
                return False
        return not local.read(1)


def prepare(fetch):
    pinned = json.loads((HERE / "sample.json").read_text(encoding="utf8"))
    base = f"https://raw.githubusercontent.com/microsoft/Windows-driver-samples/{pinned['commit']}"
    files = []
    for name, digest in pinned["files"].items():
        part = "LICENSE" if name == "LICENSE" else "audio/simpleaudiosample/Source/" + name
        src = SAMPLE / part
        checked(src, digest, base + "/" + part, fetch)
        if name == "LICENSE":
            continue
        dst = SOURCE / name
        dst.parent.mkdir(parents=True, exist_ok=True)
        lines = src.read_text(encoding="utf-8-sig").splitlines()
        dst.write_text("".join(line.rstrip() + "\n" for line in lines), encoding="utf8", newline="\n")
        if dst.suffix == ".cpp":
            files.append(dst)
    patch = HERE / "wavert.patch"
    run("git", "apply", "--no-index", "--directory=" + SOURCE.relative_to(REPO).as_posix(), patch, cwd=REPO)
    for header in ("wiring.h", "route.h"):
        shutil.copyfile(HERE / header, SOURCE / "Inc" / header)
    code = (SOURCE / "Main/minwavertstream.cpp").read_text(encoding="utf8")
    if "m_pRoute->Transfer(true" not in code or "m_SaveData" in code or "m_ToneGenerator" in code:
        raise SystemExit("WaveRT overlay missing")
    return files


def compiler():
    if os.environ.get("VCToolsInstallDir"):
        return Path(os.environ["VCToolsInstallDir"])
    finder = Path(os.environ["ProgramFiles(x86)"]) / "Microsoft Visual Studio/Installer/vswhere.exe"
    install = subprocess.check_output([finder, "-latest", "-products", "*", "-requires",
                                       "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
                                       "-property", "installationPath"], text=True).strip()
    if not install:
        raise SystemExit("Install the Visual C++ x64 build tools.")
    root = Path(install) / "VC"
    version = (root / "Auxiliary/Build/Microsoft.VCToolsVersion.default.txt").read_text().strip()
    return root / "Tools/MSVC" / version


def build(files, output=OUT, symbols=None, link_dir=WORK):
    vc = compiler()
    tools = vc / "bin/Hostx64/x64"
    env = os.environ.copy()
    env["PATH"] = str(tools) + os.pathsep + env["PATH"]
    for key in ("CL", "_CL_", "LINK", "_LINK_"):
        env.pop(key, None)
    k = WDK / "Include" / KIT
    s = SDK / "Include" / KIT
    inc = [SOURCE / folder for folder in ("Inc", "Main", "Filters", "Utilities")]
    inc += [k / "km", k / "km/crt", k / "shared", WDK / "Include/wdf/kmdf" / WDF,
            s / "shared", s / "ucrt", vc / "include"]
    defines = ("_AMD64_ AMD64 _WIN64 _WIN32 WINNT=1 WINVER=0x0A00 _WIN32_WINNT=0x0A00 "
               "NTDDI_VERSION=0x0A00000C UNICODE _UNICODE PC_IMPLEMENTATION "
               "DEBUG_LEVEL=DEBUGLVL_TERSE _USE_WAVERT_ _USE_IPortClsRuntimePower "
               "_NEW_DELETE_OPERATORS_ KMDF_VERSION_MAJOR=1 KMDF_VERSION_MINOR=33 NDEBUG")
    compile_flags = []
    link_flags = []
    if symbols is not None:
        # Keep the private PDB in the temporary build directory. Only the stripped PDB belongs in a test CAB.
        symbols.mkdir(parents=True, exist_ok=True)
        compile_flags = ["/Z7"]
        link_flags = ["/debug:full", "/incremental:no", "/pdbaltpath:RdVirtual.pdb",
                      "/pdb:" + str(symbols / "private.pdb"),
                      "/pdbstripped:" + str(symbols / "RdVirtual.pdb")]
    run(tools / "cl.exe", "/nologo", "/c", "/std:c++17", "/kernel", "/GS", "/Zl", "/Zp8",
        "/GR-", "/Gz", "/O2", "/Gy", "/W3", "/utf-8", "/X", "/guard:cf",
        *compile_flags, *("/I" + str(p) for p in inc), *("/D" + d for d in defines.split()), *files, env=env)
    run(SDK / "bin" / KIT / "x64/rc.exe", "/nologo", "/foRdVirtual.res", HERE / "RdVirtual.rc", env=env)
    output.mkdir(parents=True, exist_ok=True)
    libraries = ["wdfdriverentry.lib", "wdfldr.lib", "portcls.lib", "stdunk.lib", "ntoskrnl.lib",
                 "hal.lib", "wmilib.lib", "bufferoverflowfastfailk.lib", "libcntpr.lib"]
    inputs = [f.stem + ".obj" for f in files] + ["RdVirtual.res"]
    libdirs = [WDK / "Lib" / KIT / "km/x64", WDK / "Lib/wdf/kmdf/x64" / WDF]
    if link_dir != WORK:
        # Even a stripped MSVC PDB may retain absolute .obj/.lib names.
        # Do not put local account or project names in the public symbol file.
        for name in inputs:
            shutil.copyfile(WORK / name, link_dir / name)
        for name in libraries:
            source = next(folder / name for folder in libdirs if (folder / name).is_file())
            shutil.copyfile(source, link_dir / name)
        libdirs = [link_dir]
    run(tools / "link.exe", "/nologo", "/driver", "/subsystem:native,10.00", "/entry:FxDriverEntry",
        "/nodefaultlib", "/machine:x64", "/integritycheck", "/dynamicbase", "/nxcompat",
        "/opt:ref", "/opt:icf", "/guard:cf", "/Brepro", "/out:" + str(output / "RdVirtual.sys"),
        *link_flags, *("/libpath:" + str(p) for p in libdirs), *inputs, *libraries, cwd=link_dir, env=env)
    inf = (HERE / "RdVirtual.inf").read_text(encoding="ascii")
    (output / "RdVirtual.inf").write_text(inf, encoding="ascii", newline="\r\n")


def check_binary(blob, symbols=False):
    pe, = struct.unpack_from("<I", blob, 60)
    if blob[:2] != b"MZ" or blob[pe:pe + 6] != b"PE\0\0\x64\x86":
        raise ValueError("Expected an x64 driver")
    sections, = struct.unpack_from("<H", blob, pe + 6)
    size, = struct.unpack_from("<H", blob, pe + 20)
    optional = pe + 24
    magic, = struct.unpack_from("<H", blob, optional)
    alignment, = struct.unpack_from("<I", blob, optional + 32)
    subsystem, flags = struct.unpack_from("<HH", blob, optional + 68)
    # PE32+, native, ASLR, integrity check, NX and Control Flow Guard.
    if (magic != 0x20b or subsystem != 1 or flags & 0x41c0 != 0x41c0
            or not sections or alignment < 4096 or alignment % 4096):
        raise ValueError("Unexpected driver header or mitigation flags")
    for i in range(sections):
        attr, = struct.unpack_from("<I", blob, optional + size + i * 40 + 36)
        if attr & 0xa0000000 == 0xa0000000:
            raise ValueError("Writable executable section")
    if symbols:
        # Only permit the fixed basename in a single CodeView RSDS record.
        position = blob.find(b"RSDS")
        if (position < 0 or blob.count(b"RSDS") != 1 or blob.count(b".pdb") != 1
                or not blob[position + 24:].startswith(b"RdVirtual.pdb\x00")):
            raise ValueError("Unexpected CodeView record")
    elif b".pdb" in blob:
        raise ValueError("Unexpected symbol path")
    if any(name in blob for name in (b"ZwCreateFile", b"ZwWriteFile", b"ZwReadFile", b"\\Users\\")):
        raise ValueError("Unexpected file import or build path in audio driver")


def validate(output=OUT, symbols=False):
    check_binary((output / "RdVirtual.sys").read_bytes(), symbols=symbols)
    for mode in ("/u", "/w", "/h"):
        run(WDK / "tools" / KIT / "x64/infverif.exe", mode, output / "RdVirtual.inf")
    run(WDK / "bin" / KIT / "x64/apivalidator.exe", "-BinaryPath:" + str(output / "RdVirtual.sys"),
        "-SupportedApiXmlFiles:" + str(WDK / "build" / KIT / "universalDDIs/x64/UniversalDDIs.xml"))
    run(WDK / "bin" / KIT / "x86/Inf2Cat.exe", "/driver:" + str(output), "/os:10_NI_X64,10_GE_X64")
    if {p.name.lower() for p in output.iterdir()} != {"rdvirtual.inf", "rdvirtual.sys", "rdvirtual.cat"}:
        raise SystemExit("Unexpected package contents")
    print("Unsigned artifacts only. No driver was staged or installed.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--fetch", action="store_true", help="fetch missing pinned Microsoft inputs")
    parser.add_argument("--prepare-only", action="store_true", help="check and patch the sample sources only")
    args = parser.parse_args()
    WORK.mkdir(parents=True, exist_ok=True)
    sources = prepare(args.fetch)
    if not args.prepare_only:
        kits(args.fetch)
        build(sources)
        validate()

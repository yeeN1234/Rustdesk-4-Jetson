# SPDX-License-Identifier: MS-PL
"""Read-only local preflight for a returned driver package. Never signs or installs."""
import argparse
from pathlib import Path
import struct
import subprocess
import zipfile

import build


def sdk_tool():
    package = "microsoft.windows.sdk.cpp"
    source = build.KITS / f"{package}.{build.PKG_VERSION}.nupkg"
    build.checked(source, build.PKGS[package], "", False)
    tool = build.SDK / "bin" / build.KIT / "x64" / "signtool.exe"
    with zipfile.ZipFile(source) as archive:
        info = archive.getinfo(tool.relative_to(build.SDK.parent).as_posix())
        if not build.matches(tool, archive, info):
            raise ValueError("Unexpected SignTool binary in SDK cache")
    return tool


def verify(directory):
    directory = directory.resolve(strict=True)
    entries = list(directory.iterdir())
    files = {p.name.lower(): p for p in entries}
    if (len(entries) != 3 or set(files) != {"rdvirtual.cat", "rdvirtual.inf", "rdvirtual.sys"}
            or any(p.is_symlink() or not p.is_file() for p in files.values())):
        raise ValueError("Expected one RdVirtual package with exactly three regular files")
    sys_file, inf, cat = (files["rdvirtual." + ext] for ext in ("sys", "inf", "cat"))
    binary = sys_file.read_bytes()
    build.check_binary(binary, symbols=b"RSDS" in binary)
    tool = sdk_tool()
    failed = []
    # Evaluate the catalog and explicitly specify it for BOTH member files.
    # Do not fall back to an embedded signature or a system catalog.
    for member in (cat, inf, sys_file):
        args = [tool, "verify", "/kp"]
        if member != cat:
            args.extend(["/c", cat])
        result = subprocess.run([*args, member], cwd=tool.parent, capture_output=True, timeout=60)
        if result.returncode != 0:
            failed.append(member.name)
    if failed:
        raise ValueError("Kernel policy or catalog membership check failed for " + ", ".join(failed))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("package", type=Path)
    args = parser.parse_args()
    try:
        verify(args.package)
    except (OSError, struct.error, ValueError, subprocess.TimeoutExpired, zipfile.BadZipFile) as exc:
        parser.exit(1, f"BLOCKED {exc}\n")
    print("PASS local kernel policy and explicit file membership. Verify publisher and product before deployment.")

# SPDX-License-Identifier: MS-PL
"""Stage a local, unsigned test CAB. Never installs, submits or signs a driver."""
import os
from pathlib import Path
import re
import shutil
import struct
from tempfile import TemporaryDirectory

import build

CAB = "RdVirtual-0.1.0.0-UNSIGNED-test.cab"
FILES = ("RdVirtual.sys", "RdVirtual.inf", "rdvirtual.cat", "RdVirtual.pdb")


def check_symbols(driver, symbols):
    build.check_binary(driver, symbols=True)
    if not symbols.startswith(b"Microsoft C/C++ MSF 7.00\r\n\x1aDS\x00"):
        raise ValueError("Expected a public PDB")
    index = driver.index(b"RSDS")
    guid, age = struct.unpack_from("<16sI", driver, index + 4)
    # The PDB information stream has a 32-bit age immediately before this GUID.
    if symbols.count(struct.pack("<I", age) + guid) != 1:
        raise ValueError("SYS and public PDB do not match")
    for blob in (driver, symbols):
        for content in (blob, blob.replace(b"\0", b"")):
            # Microsoft's pinned WDK libraries retain their own build-machine prefix.
            if re.search(rb"(?i)[a-z]:[\\/](?!RdLink[a-z0-9_]+[\\/]|os\\obj\\amd64fre\\)", content):
                raise ValueError("Unexpected absolute path in public package")
            if any(item in content.lower() for item in
                   (b"\\users\\", b"/home/", b"_projects", b"private.pdb", b"\\appdata\\")):
                raise ValueError("Unexpected local information in public package")


def cabinet(package, symbols, stage):
    check_symbols((package / FILES[0]).read_bytes(), symbols.read_bytes())
    for name in FILES:
        shutil.copyfile(symbols if name == FILES[-1] else package / name, stage / name)
    ddf = [".OPTION EXPLICIT", ".Set Cabinet=on", ".Set Compress=on", ".Set CompressionType=MSZIP",
           ".Set CabinetNameTemplate=" + CAB, ".Set DiskDirectoryTemplate=out",
           ".Set MaxDiskSize=0", ".Set MaxCabinetSize=0", ".Set DestinationDir=RdVirtual", *FILES]
    (stage / "package.ddf").write_text("\n".join(ddf) + "\n", encoding="ascii", newline="\r\n")
    tools = Path(os.environ["SystemRoot"]) / "System32"
    build.run(tools / "makecab.exe", "/F", "package.ddf", cwd=stage)
    test = stage / "readback"
    test.mkdir()
    archive = stage / "out" / CAB
    build.run(tools / "expand.exe", "-F:*", archive, test, cwd=stage)
    expected = {"RdVirtual/" + name for name in FILES}
    actual = {p.relative_to(test).as_posix() for p in test.rglob("*") if p.is_file()}
    if actual != expected:
        raise ValueError("Unexpected cabinet contents")
    for name in FILES:
        if (test / "RdVirtual" / name).read_bytes() != (stage / name).read_bytes():
            raise ValueError("Changed file in cabinet")
    return archive


def main():
    build.WORK.mkdir(parents=True, exist_ok=True)
    sources = build.prepare(False)
    build.kits(False)
    # A fresh directory also avoids old paths in an incremental PDB.
    anchor = Path(build.WORK.anchor)
    with TemporaryDirectory(dir=build.WORK) as temp, TemporaryDirectory(dir=anchor, prefix="RdLink") as link:
        base = Path(temp).resolve(strict=True)
        link_dir = Path(link).resolve(strict=True)
        if (base.parent != build.WORK or link_dir.parent != anchor
                or not link_dir.name.startswith("RdLink")):
            raise ValueError("Unexpected temporary directory")
        package, symbols, stage = (base / name for name in ("package", "symbols", "stage"))
        stage.mkdir()
        build.build(sources, package, symbols, link_dir=link_dir)
        build.validate(package, symbols=True)
        checked = cabinet(package, symbols / FILES[-1], stage)
        # Keep the matching build and stripped PDB for read-only review. The
        # private PDB stays in the temporary directory, never in the handoff.
        (stage / "out" / "package").mkdir()
        for name in FILES[:3]:
            shutil.copyfile(package / name, stage / "out" / "package" / name)
        shutil.copyfile(symbols / FILES[-1], stage / "out" / FILES[-1])
        destination = build.WORK / ("review-" + base.name)
        if destination.parent.resolve() != build.WORK or destination.exists():
            raise ValueError("Review folder already exists")
        checked.parent.rename(destination)
    print("Verified unsigned review CAB in", destination.name)
    print("Not a signed or installable driver. No submission performed.")


if __name__ == "__main__":
    main()

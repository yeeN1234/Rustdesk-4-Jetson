"""Package a reviewed P0.4 Windows core with the pinned R12 Flutter client."""
import argparse
from hashlib import sha256
from io import BytesIO
from pathlib import Path
from zipfile import ZipFile

import pefile

from build import HASH, PACKAGE, PREFIX, ROOT, build


CORE = ROOT / 'target/nexus-p04/release79.dll'
CORE_HASH = '5b192ac4c9acc70c47d39de871ec90dd7795994a2d74a72bbfd3a71738aec6bd'
WORK = ROOT / 'target/nexus-p04/windows-updater'
OUT = ROOT / 'build/RustDesk-Nexus-P04-Windows'
PRODUCT = 'rustdesk-nexus-1.5.5-p04-windows-x64-update.exe'


def reviewed(path, expected):
    data = path.read_bytes()
    if sha256(data).hexdigest() != expected.lower():
        raise ValueError(f'{path.name} does not match the reviewed SHA-256')
    return data


def interface(data):
    with pefile.PE(data=data, fast_load=True) as pe:
        if pe.FILE_HEADER.Machine != pefile.MACHINE_TYPE['IMAGE_FILE_MACHINE_AMD64']:
            raise ValueError('Expected a Windows x64 core')
        pe.parse_data_directories(directories=[
            pefile.DIRECTORY_ENTRY['IMAGE_DIRECTORY_ENTRY_EXPORT'],
            pefile.DIRECTORY_ENTRY['IMAGE_DIRECTORY_ENTRY_IMPORT'],
        ])
        return ({s.name for s in pe.DIRECTORY_ENTRY_EXPORT.symbols if s.name},
                {s.dll.lower() for s in pe.DIRECTORY_ENTRY_IMPORT})


def payload(dll, digest):
    core = reviewed(dll, digest)
    if any(flag in core for flag in (b'NexusLab04', b'P04_FAULT', b'LABDIP', b'LABLOAD', b'P04_BUSY',
                                     b'LABPRIORITY', b'LABPIXEL', b'P04_NORMAL')):
        raise ValueError('Do not package an instrumented or fault-injection build')
    if not all(flag in core for flag in (b'RUSTDESK_LOW_LATENCY', b'RUSTDESK_MOUSE_COALESCE')):
        raise ValueError('Missing P0 controls')
    # Only the reviewed core may differ. Never package a mutable installation tree.
    archive = BytesIO()
    name = PREFIX + 'librustdesk.dll'
    with ZipFile(BytesIO(reviewed(PACKAGE, HASH))) as old:
        exports, imports = interface(old.read(name))
        new_exports, new_imports = interface(core)
        if exports - new_exports or new_imports - imports:
            raise ValueError('Lost R12 exports or new DLL dependencies require review')
        with ZipFile(archive, 'w') as new:
            for item in old.infolist():
                new.writestr(item, core if item.filename == name else old.read(item))
    return archive.getvalue()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--dll', type=Path, help='Use a reviewed replacement release DLL')
    parser.add_argument('--sha256', help='Independently verified SHA-256 for --dll')
    parser.add_argument('--test-only', action='store_true')
    args = parser.parse_args()
    if (args.dll is None) != (args.sha256 is None):
        parser.error('--dll and --sha256 must be supplied together')
    digest = CORE_HASH if args.sha256 is None else args.sha256
    data = payload(args.dll or CORE, digest)
    package = WORK / 'p04.zip'
    WORK.mkdir(parents=True, exist_ok=True)
    package.write_bytes(data)
    print('Core SHA-256', digest.lower(), flush=True)
    build(package=package, digest=sha256(data).hexdigest(), version='1.5.5.79',
          product_name=PRODUCT, out=OUT, checks=WORK / 'checks',
          test_only=args.test_only, p04=True)


if __name__ == '__main__':
    main()

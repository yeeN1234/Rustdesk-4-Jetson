"""Build the Windows update with integrated phone status and Android microphone support."""
import argparse
from hashlib import sha256
from io import BytesIO
from pathlib import Path
from zipfile import ZipFile

from build import PREFIX, ROOT, build
from build_p04 import payload


CORE = ROOT / 'target/nexus-android/win80.dll'
WORK = ROOT / 'target/nexus-android/windows-updater'
OUT = ROOT / 'build/RustDesk-Nexus-Mobile-Windows'
PRODUCT = 'rustdesk-nexus-1.5.5.80-mobile-windows-x64-update.exe'


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--dll', type=Path, default=CORE)
    parser.add_argument('--sha256', required=True, help='Independently reviewed Windows x64 release SHA-256')
    parser.add_argument('--test-only', action='store_true')
    args = parser.parse_args()
    archive = payload(args.dll, args.sha256)
    with ZipFile(BytesIO(archive)) as release:
        core = release.read(PREFIX + 'librustdesk.dll')
        if not all(mark in core for mark in (b'RustDesk.iOSInput.Tray.v3', b'rustdesk-ios-chat-input.on')):
            raise ValueError('Missing built-in phone input tray')
    WORK.mkdir(parents=True, exist_ok=True)
    package = WORK / 'mobile.zip'
    package.write_bytes(archive)
    print('Core SHA-256', args.sha256.lower(), flush=True)
    build(package=package, digest=sha256(archive).hexdigest(), version='1.5.5.80',
          product_name=PRODUCT, out=OUT, checks=WORK / 'checks', test_only=args.test_only,
          p04=True, mobile=True)


if __name__ == '__main__':
    main()

"""Build the Windows update with integrated phone status and Android microphone support."""
import argparse
from hashlib import sha256
from io import BytesIO
from pathlib import Path
from zipfile import ZipFile

from build import LEGACY_MOBILE, PREFIX, ROOT, build, nexus_version
from build_p04 import payload, reviewed


CORE = ROOT / 'target/nexus-android/win80.dll'
WORK = ROOT / 'target/nexus-android/windows-updater'
OUT = ROOT / 'build/RustDesk-Nexus-Mobile-Windows'
LEGACY_CORES = {
    '9433dbb822fe59424ed8c1d97a5508fa51eddebf9e3f879efb30168d1f4e04bf': '1.5.5.80',
    'bc57b7af0e472baef02ffeaaa3a36769b10f0c8bb7b562673677433c5731e59f': '1.5.5.80',
    '98522e33aabc2d239bf20ceb0b10834ae1eea2a3fc1d75a99ee2f3a4615324d6': '1.5.5.82',
}


def desktop_payload(bundle, digest, baseline, version):
    """Use a verified, newly built Flutter bundle instead of relabeling the R12 UI."""
    import pefile

    data = reviewed(bundle, digest)
    with ZipFile(BytesIO(baseline)) as old, ZipFile(BytesIO(data)) as new:
        if sorted(old.namelist()) != sorted(new.namelist()) or new.testzip():
            raise ValueError('Unexpected Windows bundle layout or CRC')
        for file in ('librustdesk.dll', 'dylib_virtual_display.dll'):
            if new.read(PREFIX + file) != old.read(PREFIX + file):
                raise ValueError(f'Unexpected {file}')
        if new.read(PREFIX + 'data/app.so') == old.read(PREFIX + 'data/app.so'):
            raise ValueError('Expected a fresh Nexus Flutter build')
        with pefile.PE(data=new.read(PREFIX + 'rustdesk.exe')) as exe:
            info = exe.VS_FIXEDFILEINFO[0]
            actual = (info.FileVersionMS >> 16, info.FileVersionMS & 0xffff, info.FileVersionLS >> 16)
            if '.'.join(map(str, actual)) != version:
                raise ValueError('Desktop launcher does not match the Nexus release')
    return data


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--legacy', choices=LEGACY_MOBILE, help='Reproduce a historical updater recipe')
    parser.add_argument('--dll', type=Path, help='Reviewed Windows x64 core for this release')
    parser.add_argument('--sha256', required=True, help='Independently reviewed Windows x64 release SHA-256')
    parser.add_argument('--bundle', type=Path, help='Complete reviewed Nexus Flutter ZIP')
    parser.add_argument('--bundle-sha256', help='Independently reviewed SHA-256 for --bundle')
    parser.add_argument('--test-only', action='store_true')
    args = parser.parse_args()
    if not args.dll and args.legacy != '1.5.5.80':
        parser.error('Provide --dll for the new release, or --legacy 1.5.5.80 for win80.dll')
    if args.legacy != LEGACY_CORES.get(args.sha256.lower()):
        parser.error('The reviewed core and --legacy version do not match')
    if args.legacy and (args.bundle or args.bundle_sha256):
        parser.error('Legacy builds use the original Flutter bundle')
    if not args.legacy and not (args.bundle and args.bundle_sha256):
        parser.error('Provide --bundle and --bundle-sha256 for the Nexus desktop build')
    version = args.legacy or nexus_version()
    suffix = '-mobile' if version == '1.5.5.80' else ''
    product = f'rustdesk-nexus-{version}{suffix}-windows-x64-update.exe'
    archive = payload(args.dll or CORE, args.sha256)
    if not args.legacy:
        archive = desktop_payload(args.bundle, args.bundle_sha256, archive, version)
    with ZipFile(BytesIO(archive)) as release:
        core = release.read(PREFIX + 'librustdesk.dll')
        if not all(mark in core for mark in (b'RustDesk.iOSInput.Tray.v3', b'rustdesk-ios-chat-input.on')):
            raise ValueError('Missing built-in phone input tray')
    work = WORK if version == '1.5.5.80' else WORK / version
    work.mkdir(parents=True, exist_ok=True)
    package = work / 'mobile.zip'
    package.write_bytes(archive)
    print('Core SHA-256', args.sha256.lower(), flush=True)
    build(package=package, digest=sha256(archive).hexdigest(), version=version,
          product_name=product, out=OUT if args.legacy else ROOT / 'build' / f'RustDesk-Nexus-{version}' / 'windows',
          checks=work / 'checks', test_only=args.test_only,
          p04=True, mobile=True)


if __name__ == '__main__':
    main()

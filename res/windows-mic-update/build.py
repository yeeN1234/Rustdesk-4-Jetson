"""Build the RustDesk Nexus Windows x64 updater with the reviewed R12 payload."""
import argparse
import hashlib
import os
from pathlib import Path
import re
import struct
import subprocess
from zipfile import ZipFile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
WORK = ROOT / 'target' / 'win-mic'
OUT = WORK / 'updater'
PREFIX = 'RustDesk-1.5.5-win-x64-microphone/'
VERSION = '1.5.5.75'
PACKAGE = WORK / 'flutter-work' / (PREFIX[:-1] + '.zip')
HASH = '3d4519de369930399e95bafcc77dc8e0023abdd5ab291d0f7d410f3ec7e53f75'
PRODUCT = 'rustdesk-nexus-1.5.5-r12-windows-x64-audio-update.exe'
LEGACY_MOBILE = ('1.5.5.80', '1.5.5.82')


def nexus_version():
    version = (ROOT / 'VERSION').read_text(encoding='ascii').strip()
    if (not re.fullmatch(r'(?:0|[1-9][0-9]*)(?:\.(?:0|[1-9][0-9]*)){2}', version)
            or any(int(part) > 65534 for part in version.split('.'))):
        raise ValueError('Expected a three-part Nexus version suitable for a Windows assembly')
    return version


def check_payload(package=PACKAGE, digest=HASH):
    if hashlib.sha256(package.read_bytes()).hexdigest() != digest:
        raise ValueError('Release does not match the reviewed ZIP')
    with ZipFile(package) as z:
        items = z.namelist()
        if (len(items) != 91 or len(set(x.lower() for x in items)) != 91
                or not all(x.startswith(PREFIX) for x in items) or z.testzip()):
            raise ValueError('Unexpected archive layout')
        for name in items:
            rel = name[len(PREFIX):]
            if not (rel.startswith('data/') or '/' not in rel and
                    (rel.endswith('.dll') or rel == 'rustdesk.exe')):
                raise ValueError('Unexpected file')
            if rel.endswith(('.exe', '.dll')):
                binary = z.read(name)
                pe = struct.unpack_from('<I', binary, 60)[0]
                if binary[pe:pe+6] != b'PE\0\0\x64\x86':
                    raise ValueError('Expected x64 binaries')
        core = z.read(PREFIX + 'librustdesk.dll')
        dates = set(re.findall(rb'20\d\d-\d\d-\d\d \d\d:\d\d', core))
        if len(dates) != 1 or b'allow-microphone-redirection' not in core:
            raise ValueError('Missing feature or ambiguous build date')
        ui = z.read(PREFIX + 'data/app.so')
        if not all(token in ui for token in (
                b'allow-microphone-redirection', b'microphone-redirection-inputs',
                b'microphone-redirection-active-input', b'microphone-redirection-apps',
                b'microphone-redirection-start-mix', b'native-microphone-driver',
                b'native-microphone-available', b'RustDesk Mix Input')):
            raise ValueError('Missing microphone selector or mixer UI')
        if not all(token in core for token in (
                b'microphone-redirection-input', b'microphone-redirection-active-input',
                b'Selected microphone unavailable', b'ActivateAudioInterfaceAsync',
                b'native-microphone-driver', b'RustDesk Microphone', b'RustDesk Mix Input')):
            raise ValueError('Missing native microphone or mixer support')
        return dates.pop().decode('ascii'), len(items)


def build(*, package=PACKAGE, digest=HASH, version=VERSION, product_name=PRODUCT,
          out=OUT, checks=WORK / 'updater-checks', test_only=False, p04=False, mobile=False):
    date, count = check_payload(package, digest)
    out.mkdir(parents=True, exist_ok=True)
    checks.mkdir(parents=True, exist_ok=True)
    gen = checks / 'Build.cs'
    manifest = HERE / 'updater.manifest'
    pins = ''
    file_version = desktop_version = version
    if mobile:
        if not p04 or (version not in LEGACY_MOBILE and version != nexus_version()):
            raise ValueError('Mobile updates require the P0.4 baseline and a known release version')
        with ZipFile(package) as zip_file:
            if version not in LEGACY_MOBILE:
                import pefile
                file_version = version + '.0'
                # A Nexus update can still carry an upstream 1.x desktop launcher.
                with pefile.PE(data=zip_file.read(PREFIX + 'rustdesk.exe')) as exe:
                    info = exe.VS_FIXEDFILEINFO[0]
                    desktop_version = '.'.join(str(n) for pair in (info.FileVersionMS, info.FileVersionLS)
                                               for n in (pair >> 16, pair & 0xffff))
            for field, filename in [('Core', 'librustdesk.dll'), ('Desktop', 'rustdesk.exe')]:
                pin = hashlib.sha256(zip_file.read(PREFIX + filename)).hexdigest().upper()
                pins += f'        public const string {field}Hash = "{pin}";\n'
        metadata = manifest.read_text(encoding='utf-8').replace(
            'version="1.5.5.75"', f'version="{file_version}"', 1).replace(
            'RustDesk.Microphone.Updater', 'RustDesk.Nexus.Mobile.Updater', 1)
        manifest = checks / 'mobile.manifest'
        manifest.write_text(metadata, encoding='utf-8')
    gen.write_text(f'''namespace RdUpdate {{
    static class Build {{
        public const string Date = "{date}", Sha256 = "{digest.upper()}",
            Prefix = "{PREFIX}", Version = "{file_version}",
            DisplayVersion = "{version}", DesktopVersion = "{desktop_version}";
        public const int Count = {count};
{pins}    }}
}}
''', encoding='utf-8')
    csc = Path(os.environ['SystemRoot']) / 'Microsoft.NET/Framework64/v4.0.30319/csc.exe'
    base = [str(csc), '/nologo', '/optimize+', '/platform:x64', '/warn:4',
            '/codepage:65001', '/reference:System.IO.Compression.dll',
            '/reference:System.ServiceProcess.dll', '/reference:System.Management.dll',
            '/reference:System.Windows.Forms.dll', '/reference:System.Drawing.dll',
            '/resource:' + str(package) + ',payload.zip']
    if p04:
        base.append('/define:P04')
    sources = [str(gen), str(HERE/'Engine.cs'), str(HERE/'WindowsHost.cs')]
    if mobile:
        base.append('/define:MOBILE')
        if version not in LEGACY_MOBILE:
            base.append('/define:NEXUS')
        sources.append(str(HERE / 'MobileMigration.cs'))
    test_sources = [str(HERE / 'Tests.cs')]
    if mobile:
        test_sources.append(str(HERE / 'MobileTests.cs'))
    test = checks / 'Updater.Tests.exe'
    subprocess.run(base + ['/target:exe', '/define:TEST', '/out:' + str(test)] +
                   test_sources + sources, cwd=out, check=True)
    subprocess.run([str(test)], cwd=out, check=True)
    if test_only:
        return
    product = out / product_name
    subprocess.run(base + ['/target:winexe', '/out:' + str(product),
                           '/win32manifest:' + str(manifest),
                           '/win32icon:' + str(ROOT/'res/icon.ico'),
                           str(HERE/'Program.cs')] + sources, cwd=out, check=True)
    # This verb does not request elevation or stop/open RustDesk.
    subprocess.run([str(product), '--verify-package'], cwd=out, check=True, timeout=60)
    digest = hashlib.sha256(product.read_bytes()).hexdigest()
    (out / (product.name + '.sha256')).write_text(
        digest + '  ' + product.name + '\n', encoding='ascii')
    print('Built', product.name, date, product.stat().st_size, 'bytes', digest)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--test-only', action='store_true')
    args = parser.parse_args()
    build(test_only=args.test_only)


if __name__ == '__main__':
    main()

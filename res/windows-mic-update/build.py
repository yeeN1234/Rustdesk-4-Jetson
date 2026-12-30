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


def check_payload():
    if hashlib.sha256(PACKAGE.read_bytes()).hexdigest() != HASH:
        raise ValueError('Release does not match the reviewed ZIP')
    with ZipFile(PACKAGE) as z:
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


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--test-only', action='store_true')
    args = parser.parse_args()
    date, count = check_payload()
    OUT.mkdir(parents=True, exist_ok=True)
    checks = WORK / 'updater-checks'
    checks.mkdir(parents=True, exist_ok=True)
    gen = checks / 'Build.cs'
    gen.write_text(f'''namespace RdUpdate {{
    static class Build {{
        public const string Date = "{date}", Sha256 = "{HASH.upper()}",
            Prefix = "{PREFIX}", Version = "{VERSION}";
        public const int Count = {count};
    }}
}}
''', encoding='utf-8')
    csc = Path(os.environ['SystemRoot']) / 'Microsoft.NET/Framework64/v4.0.30319/csc.exe'
    base = [str(csc), '/nologo', '/optimize+', '/platform:x64', '/warn:4',
            '/codepage:65001', '/reference:System.IO.Compression.dll',
            '/reference:System.ServiceProcess.dll', '/reference:System.Management.dll',
            '/reference:System.Windows.Forms.dll', '/reference:System.Drawing.dll',
            '/resource:' + str(PACKAGE) + ',payload.zip']
    sources = [str(gen), str(HERE/'Engine.cs'), str(HERE/'WindowsHost.cs')]
    test = checks / 'Updater.Tests.exe'
    subprocess.run(base + ['/target:exe', '/define:TEST', '/out:' + str(test),
                           str(HERE/'Tests.cs')] + sources, cwd=OUT, check=True)
    subprocess.run([str(test)], cwd=OUT, check=True)
    if args.test_only:
        return
    product = OUT / PRODUCT
    subprocess.run(base + ['/target:winexe', '/out:' + str(product),
                           '/win32manifest:' + str(HERE/'updater.manifest'),
                           '/win32icon:' + str(ROOT/'res/icon.ico'),
                           str(HERE/'Program.cs')] + sources, cwd=OUT, check=True)
    # This verb does not request elevation or stop/open RustDesk.
    subprocess.run([str(product), '--verify-package'], cwd=OUT, check=True, timeout=60)
    digest = hashlib.sha256(product.read_bytes()).hexdigest()
    (OUT / (product.name + '.sha256')).write_text(
        digest + '  ' + product.name + '\n', encoding='ascii')
    print('Built', product.name, date, product.stat().st_size, 'bytes', digest)


if __name__ == '__main__':
    main()

#!/bin/sh
# Only from the non-root VM builder in this directory.
set -eu
test -f /.dockerenv
test "$(id -u)" = 2928
test "$(ls /sys/class/net)" = lo
test -s /vm/guest.sfs
test -s /probe-rustdesk
cd /tmp
ver=$(basename /vm/boot/usr/lib/modules/*)
mkdir -p dep rd/bin rd/dev rd/proc rd/sys rd/root rd/etc
depmod -b /vm/boot -m /usr/lib/modules -o /tmp/dep "$ver"
cp /usr/bin/busybox rd/bin/
ln -s busybox rd/bin/sh
cp /case/init.sh rd/init
cp /case/guest.sh rd/guest
cp /case/desktop.py /case/controller.py /peer.py /gnome.py rd/
cp /probe-rustdesk rd/probe-rustdesk
touch rd/.rd-private-guest
chmod 0755 rd/init rd/guest rd/probe-rustdesk
if [ -f /app.tar.xz ]; then
    # The Nexus repack changes only README.zh-TW.md in the reviewed archive.
    case "$(sha256sum /app.tar.xz)" in
        '39e27da1d1fb12f9034f4bf6bfe5faac30a7a2e910b07e0bb511b426b0184e5a  /app.tar.xz'|\
        '7994e08a61513e3ba241ba54c3b3b904d0b13591fbb899d7235c2a9dd7e1ba66  /app.tar.xz') ;;
        *) echo "Unexpected Ubuntu preview" >&2; exit 1 ;;
    esac
    python3 -B - <<'UNPACK'
from pathlib import Path
import tarfile
import shutil
with tarfile.open('/app.tar.xz') as archive:
    for item in archive:
        path = Path(item.name)
        if not item.isfile() or '..' in path.parts or path.parts[0] != "rustdesk-1.5.5-ubuntu-x64-preview.2":
            raise SystemExit("Unexpected archive entry")
        target = Path("rd/app", *path.parts[1:])
        target.parent.mkdir(exist_ok=True, parents=True)
        with target.open("xb") as f:
            shutil.copyfileobj(archive.extractfile(item), f)
UNPACK
    chmod 0755 rd/app/rustdesk
fi
python3 -B - <<'MOD'
from pathlib import Path
import lzma
directory,=Path('/vm/boot/usr/lib/modules').glob('*')
depfile,=Path('dep').rglob('modules.dep')
deps={}
for line in depfile.read_text().splitlines():
    name,items=line.split(':',1)
    deps[name]=items.split()
seen=set()
def get(p):
    if p in seen:
        return
    for need in deps[p]:
        get(need)
    name=Path(p).name.removesuffix('.xz')
    data=(directory/p).read_bytes()
    Path('rd',name).write_bytes(lzma.decompress(data) if p.endswith('.xz') else data)
    print('insmod /'+name,file=fd)
    seen.add(p)
with Path('rd/modules').open('w') as fd:
    for m in ('virtio_blk','squashfs','overlay','vgem'):
        fname,=[p for p in deps if Path(p).name.split('.')[0]==m]
        get(fname)
MOD
(cd rd && find . -print0 | cpio -0 -H newc -o --owner=0:0 --quiet) > early.cpio
echo "LAB START $ver"
timeout 810 qemu-system-x86_64 -machine pc,accel=tcg -cpu max -smp 3 -m 3800M \
     -nic none -no-user-config -nodefaults -display none -serial stdio -no-reboot \
     -monitor none -kernel /vm/boot/boot/vmlinuz-"$ver" -initrd /tmp/early.cpio \
    -drive file=/vm/guest.sfs,if=virtio,format=raw,readonly=on \
    -append 'console=ttyS0 rd.synthetic.kde=1 loglevel=3 panic=-1 quiet rdinit=/init'

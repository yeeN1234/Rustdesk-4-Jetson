#!/bin/sh
set -eu
# Only the initramfs in the disposable, offline guest.
test "$$" -eq 1
test -f /.rd-private-guest
test -s /modules
export PATH=/bin
/bin/busybox --install -s /bin
mount -t proc proc /proc
grep -q 'rd.synthetic.kde=1' /proc/cmdline
mount -t sysfs sys /sys
mount -t devtmpfs dev /dev
echo 'LAB virtual boot'
. /modules
test -b /dev/vda
test -c /dev/dri/card0
test -c /dev/dri/renderD128
echo 'LAB drivers present'
mkdir -p /guest-os /cow
mount -t squashfs -o ro /dev/vda /guest-os
test -f /guest-os/.synthetic-rd-kde-test
mount -t tmpfs tmpfs /cow
mkdir /cow/up /cow/work
mount -t overlay overlay -o lowerdir=/guest-os,upperdir=/cow/up,workdir=/cow/work /root
mount -t proc proc /root/proc
mount -t sysfs sysfs /root/sys
mount -t devtmpfs dev /root/dev
mkdir -p /root/dev/pts /root/dev/shm
mount -t devpts devpts /root/dev/pts
mount -t tmpfs tmpfs /root/dev/shm
mount -t tmpfs tmpfs /root/run
mount -t tmpfs -o mode=1777 tmpfs /root/tmp
cp /guest /root/run/guest
cp /desktop.py /controller.py /gnome.py /peer.py /root/run/
if test -f /app/rustdesk; then cp -R /app /root/app; fi
/bin/busybox ip link set lo up
cp /probe-rustdesk /root/probe-rustdesk
echo 'LAB isolated filesystem ready'
rc=0
chroot /root /bin/sh /run/guest || rc=$?
echo "LAB TEST EXIT $rc"
test -e /root/.synthetic-rd-kde-test && test "$$" = 1 && /bin/busybox poweroff -f

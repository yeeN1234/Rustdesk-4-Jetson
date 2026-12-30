#!/bin/sh
# Chrooted inside the QEMU guest. No host users, buses or hardware.
set -eu
test -f /.synthetic-rd-kde-test
grep -q 'rd.synthetic.kde=1' /proc/cmdline
test "$(ls /sys/class/net)" = lo
test "$(readlink -f /sys/class/drm/card0|grep /vgem/)" != ""
chown 2928:2928 /dev/dri/card0 /dev/dri/renderD128
mkdir -p /run/dbus
dbus-uuidgen --ensure=/etc/machine-id
export PATH=/usr/local/bin:/usr/sbin:/usr/bin:/bin:/sbin
if [ -x /app/rustdesk ]; then
/usr/sbin/useradd -u 2929 -U -M -d /tmp/client -s /bin/sh controller
setpriv --reuid=controller --regid=controller --clear-groups --no-new-privs env -i \
    PATH=/bin:/usr/bin HOME=/tmp/client LOGNAME=controller USER=controller XDG_SESSION_ID=2 XDG_SESSION_TYPE=x11 \
    RUSTDESK_FORCED_DISPLAY_SERVER=x11 XDG_RUNTIME_DIR=/tmp/client/run XDG_CONFIG_HOME=/tmp/client/.config \
    NO_AT_BRIDGE=1 TEST_RENDER=software DISPLAY=:92 LIBGL_ALWAYS_SOFTWARE=1 LANG=C.UTF-8 \
    DBUS_SYSTEM_BUS_ADDRESS=unix:path=/tmp/client/run/seat GDK_BACKEND=x11 \
    sh -c 'cd /tmp && mkdir -m700 -p /tmp/client/run && dbus-daemon --session --fork --address="$DBUS_SYSTEM_BUS_ADDRESS" && exec dbus-run-session -- python3 -Bu /run/controller.py' 2>&1 &
fi

export HOME=/tmp/home USER=demo LOGNAME=demo XDG_RUNTIME_DIR=/tmp/home/run XDG_CONFIG_HOME=/tmp/home/.config
export XDG_SESSION_ID=1 XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=KDE KDE_FULL_SESSION=true KDE_SESSION_VERSION=6 XDG_MENU_PREFIX=plasma-
export QT_QPA_PLATFORM=wayland LIBGL_ALWAYS_SOFTWARE=1 GDK_BACKEND=wayland GSK_RENDERER=cairo LANG=C.UTF-8
export QT_LINUX_ACCESSIBILITY_ALWAYS_ON=1 GTK_A11Y=atspi
export DBUS_SYSTEM_BUS_ADDRESS=unix:path=/tmp/home/run/seat
cd /tmp
exec setpriv --reuid=demo --regid=demo --clear-groups --no-new-privs \
    sh -c 'mkdir -p -m 700 /tmp/home/run && dbus-daemon --session --fork --address="$DBUS_SYSTEM_BUS_ADDRESS" && exec dbus-run-session -- python3 -Bu /run/desktop.py'

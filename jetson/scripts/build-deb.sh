#!/bin/bash
# 需要 dpkg-deb 1.19 以上（Ubuntu 18.04 即可）。
set -euo pipefail

if [ $# -lt 3 ]; then
    echo "用法：build-deb.sh <官方.deb> <liblibrustdesk.so> <版本> [輸出目錄]" >&2
    exit 2
fi
official=$1
lib=$2
version=$3
out=${4:-.}

if [[ $version =~ ^[0-9]+(\.[0-9]+){2}-jetson\.[0-9]+(\.[0-9]+){2,3}$ ]]; then
    upstream=${version%%-jetson.*}
    filename=rustdesk-nexus-$version-arm64.deb
elif [[ $version =~ ^[0-9]+(\.[0-9]+){2}$ ]]; then
    repo=$(cd "$(dirname "$0")/../.." && pwd)
    if [[ $version != "$(tr -d '\r' < "$repo/VERSION")" ]]; then
        echo "Nexus 版本須與專案的 VERSION 一致" >&2
        exit 2
    fi
    upstream=$(sed -n 's/^version = "\([0-9.]*\)".*/\1/p' "$repo/Cargo.toml")
    filename=rustdesk-nexus-$version-jetson-arm64.deb
else
    echo "請使用 Nexus 的三段版本號或舊版 <官方版本>-jetson.<大>.<中>.<小>[.<測試版次>]" >&2
    exit 2
fi

if [[ $(dpkg-deb -f "$official" Package) != rustdesk || $(dpkg-deb -f "$official" Architecture) != arm64 ]]; then
    echo "需要官方 RustDesk arm64 安裝包" >&2
    exit 1
fi
if [[ $(dpkg-deb -f "$official" Version) != "$upstream" ]]; then
    echo "官方安裝包不是 $upstream 版" >&2
    exit 1
fi
file -b -- "$lib" | grep -q 'ELF 64-bit LSB shared object, ARM aarch64' || { echo "$lib 不是 aarch64 共享函式庫" >&2; exit 1; }
# src/platform/linux.rs 的安裝流程本來就含有 /root/ 這個目的地。
if [[ -n ${HOME:-} && $HOME != / && $HOME != /root ]] && grep -aFq -- "${HOME%/}/" "$lib"; then
    echo "函式庫含有建置者家目錄路徑，請先依 jetson/BUILD.md 重映射" >&2
    exit 1
fi
if objdump -T "$lib" 2>/dev/null | grep -o 'GLIBC_[0-9.]*' | sort -Vu | tail -1 | grep -qv -E '^GLIBC_2\.(1[0-9]|2[0-7])$'; then
    echo "$lib 需要比 2.27 新的 GLIBC，Ubuntu 18.04 無法載入" >&2
    exit 1
fi
if grep -aq drmtap "$lib"; then
    echo "$lib 會載入 libdrmtap，但安裝包已拿掉它；請用不含 drm 功能的版本" >&2
    exit 1
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
root=$work/root

dpkg-deb -x "$official" "$root"
dpkg-deb -e "$official" "$root/DEBIAN"

# 只更新系統選單顯示名稱，保留啟動命令、圖示、視窗類別與 rustdesk:// 連結。
for launcher in rustdesk rustdesk-link; do
    desktop=$root/usr/share/applications/$launcher.desktop
    if [ -f "$desktop" ]; then
        sed -i -e 's/^Name=RustDesk$/Name=RustDesk Nexus/' \
            -e 's/^Comment=Remote Desktop$/Comment=Unofficial community fork based on RustDesk/' "$desktop"
    fi
done

# 官方 prerm 會刪兩個位置的服務檔，但 postinst 只裝到 /usr/lib/systemd/system；
# 另一個位置沒有檔案時 rm 會印「cannot remove」，改用 rm -f。
svc='/etc/systemd/system/rustdesk.service /usr/lib/systemd/system/rustdesk.service'
sed -i "s#^\([[:space:]]*\)rm $svc || true\$#\1rm -f $svc || true#" "$root/DEBIAN/prerm"
grep -q "rm -f $svc" "$root/DEBIAN/prerm" || { echo "官方 prerm 的內容和預期不同，未能改成 rm -f" >&2; exit 1; }

# 升級時舊版的 prerm 已停止服務並刪掉服務檔，preinst 再停一次會印
# 「Failed to stop rustdesk.service: Unit rustdesk.service not loaded」；照樣執行，只把訊息收掉。
sed -i 's#^\([[:space:]]*\)service rustdesk stop || true$#\1service rustdesk stop >/dev/null 2>\&1 || true#' "$root/DEBIAN/preinst"
grep -q 'service rustdesk stop >/dev/null 2>&1 || true' "$root/DEBIAN/preinst" || { echo "官方 preinst 的內容和預期不同，未能收掉停止服務的訊息" >&2; exit 1; }

# prerm 的 systemctl disable 與 postinst 的 systemctl enable 各印一行
# 「Removed …rustdesk.service」「Created symlink …」；照樣執行，用 --quiet 收掉訊息。
sed -i 's#^\([[:space:]]*\)systemctl disable rustdesk || true$#\1systemctl --quiet disable rustdesk || true#' "$root/DEBIAN/prerm"
grep -q 'systemctl --quiet disable rustdesk || true' "$root/DEBIAN/prerm" || { echo "官方 prerm 的內容和預期不同，未能把 systemctl disable 改成 --quiet" >&2; exit 1; }
sed -i 's#^\([[:space:]]*\)systemctl enable rustdesk$#\1systemctl --quiet enable rustdesk#' "$root/DEBIAN/postinst"
grep -q 'systemctl --quiet enable rustdesk$' "$root/DEBIAN/postinst" || { echo "官方 postinst 的內容和預期不同，未能把 systemctl enable 改成 --quiet" >&2; exit 1; }

# 升級時不先停服務。官方的做法是舊版 prerm 停、新版 postinst 裝完才啟動，中間解包十幾秒沒有服務，
# 遠端連線的客戶端重試幾次後就放棄，不會自己連回。改成：prerm 在升級時什麼都不做，preinst 在升級時
# 不停服務，postinst 最後用 restart，舊的 --server 這時才通知客戶端重連，新的隨即啟動。
# 從沒有這項修改的版本（0.3.0 以前、官方版）升上來的那一次，舊版的 prerm 仍會先停服務。
sed -i '0,/^set -e$/s//set -e\n\n# Jetson build: keep the service running during an upgrade; the new postinst restarts it.\nif [ "$1" = upgrade ]; then exit 0; fi/' "$root/DEBIAN/prerm"
grep -q '^if \[ "\$1" = upgrade \]; then exit 0; fi$' "$root/DEBIAN/prerm" || { echo "官方 prerm 的內容和預期不同，未能加上升級時不停服務" >&2; exit 1; }
sed -i 's#^\([[:space:]]*\)service rustdesk stop >/dev/null 2>&1 || true$#\1[ "$1" = upgrade ] || service rustdesk stop >/dev/null 2>\&1 || true#' "$root/DEBIAN/preinst"
grep -q '\[ "\$1" = upgrade \] || service rustdesk stop >/dev/null 2>&1 || true' "$root/DEBIAN/preinst" || { echo "官方 preinst 的內容和預期不同，未能改成升級時不停服務" >&2; exit 1; }
sed -i 's#^\([[:space:]]*\)systemctl start rustdesk$#\1systemctl restart rustdesk#' "$root/DEBIAN/postinst"
grep -q '^[[:space:]]*systemctl restart rustdesk$' "$root/DEBIAN/postinst" || { echo "官方 postinst 的內容和預期不同，未能把 systemctl start 改成 restart" >&2; exit 1; }

# 官方的服務檔沒有 Restart，服務異常結束後要有人到機器前重開，遠端才連得上。
# 用 systemctl stop 停止不算異常，不會被重開。
unit=$root/usr/share/rustdesk/files/systemd/rustdesk.service
sed -i 's/^Description=RustDesk$/Description=RustDesk Nexus/' "$unit"
sed -i 's/^Type=simple$/Type=simple\nRestart=on-failure\nRestartSec=3/' "$unit"
[ "$(grep '^Restart' "$unit" | tr '\n' ' ')" = "Restart=on-failure RestartSec=3 " ] || { echo "官方服務檔的內容和預期不同，未能加上自動重開" >&2; exit 1; }

# 安裝包只應含 usr/ 底下的程式與資源。
extra=$(cd "$root" && find . -mindepth 1 -maxdepth 1 ! -name usr ! -name DEBIAN)
[ -z "$extra" ] || { echo "官方安裝包含有 usr/ 以外的檔案：$extra" >&2; exit 1; }
[ -f "$root/usr/share/rustdesk/lib/librustdesk.so" ] || { echo "找不到 usr/share/rustdesk/lib/librustdesk.so" >&2; exit 1; }

install -m 0644 "$lib" "$root/usr/share/rustdesk/lib/librustdesk.so"

# 官方 1.5.5 起附 DRM 擷取用的 libdrmtap（由 librustdesk.so 以 dlopen 載入）。它要 GLIBC 2.34，
# 18.04 載入不了；本版的 librustdesk.so 沒有開 drm 功能，不會載入它，所以拿掉。
if [ -e "$root/usr/lib/rustdesk" ]; then
    rm -f "$root"/usr/lib/rustdesk/libdrmtap.so*
    rmdir "$root/usr/lib/rustdesk" "$root/usr/lib" 2>/dev/null || true
fi

doc=$root/usr/share/doc/rustdesk
mkdir -p "$doc"
cat > "$doc/README.jetson" <<EOF
RustDesk Nexus for Jetson ($version)
Unofficial community fork based on RustDesk $upstream.
Source: https://github.com/yeeN1234/Rustdesk-4-Jetson

librustdesk.so is rebuilt for L4T R32.7 (Ubuntu 18.04, GLIBC 2.27) with Tegra
hardware encoding (nvv4l2vp8enc / nvv4l2h264enc / nvv4l2h265enc through GStreamer);
the user interface files are those of the official RustDesk $upstream arm64 package.
Tested on the Jetson Nano (L4T R32.7) and the Jetson Orin NX (L4T R36.4).

Runtime switches (environment of the rustdesk service):
  RUSTDESK_JETSON_VP8=0       VP8 uses libvpx instead of the hardware encoder
  RUSTDESK_JETSON_H26X=0      do not offer H.264 / H.265
  RUSTDESK_MOUSE_COALESCE=0   do not coalesce queued mouse moves
  RUSTDESK_LOW_LATENCY=0      use legacy desktop feedback, FPS and presentation scheduling
  RUSTDESK_JETSON_CLOCKS=0    do not raise the encoder clocks while encoding (Orin NX)
  RUSTDESK_X11_NO_FLIP=0      leave OpenGL flipping on while the screen is captured
  RUSTDESK_X11_REPAINT_NUDGE=0
                              no extra repaints when flipping stays on
  RUSTDESK_X11_CAPTURE_AHEAD=0
                              read the screen in the capture loop, not on its own thread
Set them with "sudo systemctl edit rustdesk", for example:
  [Service]
  Environment=RUSTDESK_JETSON_H26X=0
EOF
chmod 0644 "$doc/README.jetson"

# 18.04 沒有 gstreamer1.0-pipewire（只有 Wayland 擷取用得到），curl 程式本身沒有呼叫，
# 這兩個拿掉，離線也能安裝。其餘是 librustdesk.so 與 Flutter 介面實際連結到的函式庫。
# fuse 提供 fusermount，檔案的複製貼上要用；缺了只影響這項功能，所以放在 Recommends，不擋安裝。
# fuse3 排在前面：22.04 上裝 fuse 會移除 fuse3。
cat > "$root/DEBIAN/control" <<EOF
Package: rustdesk
Section: net
Priority: optional
Version: $version
Architecture: arm64
Maintainer: yeeN1234 <92346271+yeeN1234@users.noreply.github.com>
Homepage: https://github.com/yeeN1234/Rustdesk-4-Jetson
Depends: libgtk-3-0t64 | libgtk-3-0, libxcb-randr0, libxdo3 | libxdo4, libxfixes3, libxcb-shape0, libxcb-xfixes0, libasound2t64 | libasound2, libsystemd0, libva2, libva-drm2, libva-x11-2, libpulse0, libxtst6, libxcursor1, libgstreamer1.0-0, libgstreamer-plugins-base1.0-0, gstreamer1.0-plugins-base
Recommends: nvidia-l4t-gstreamer, fuse3 | fuse, libayatana-appindicator3-1 | libappindicator3-1
Description: RustDesk Nexus for Jetson
 Unofficial community fork based on RustDesk $upstream.
 Official RustDesk $upstream user interface with librustdesk.so rebuilt for
 L4T R32.7 (Ubuntu 18.04), using the Tegra hardware encoders for VP8, H.264
 and H.265, coalescing queued mouse moves and showing animated cursors.
 Tested on the Jetson Nano (L4T R32.7) and the Jetson Orin NX (L4T R36.4).
 Without the L4T GStreamer encoders it falls back to software encoding.
EOF

(cd "$root" && find usr -type f -print0 | sort -z | xargs -0 md5sum) > "$root/DEBIAN/md5sums"
chmod 0644 "$root/DEBIAN/control" "$root/DEBIAN/md5sums"
chmod 0755 "$root/DEBIAN"/preinst "$root/DEBIAN"/postinst "$root/DEBIAN"/prerm "$root/DEBIAN"/postrm

mkdir -p "$out"
deb=$out/$filename
dpkg-deb --root-owner-group -Zxz --build "$root" "$deb" >/dev/null
dpkg-deb -I "$deb" | sed -n '/Package:/,$p'
sha256sum "$deb"

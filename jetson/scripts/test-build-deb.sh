#!/bin/bash
# Exercise the repacker without installing a package or running any maintainer scripts.
set -euo pipefail
builder=$(realpath "$(dirname "$0")/build-deb.sh")
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
cd "$work"
mkdir -p input/{DEBIAN,usr/share/applications,usr/share/rustdesk/{lib,files/systemd},usr/lib/rustdesk}
cat > input/DEBIAN/control <<'EOF'
Package: rustdesk
Version: 1.5.5
Architecture: arm64
Maintainer: Test <test@example.invalid>
Description: Offline fixture
EOF
cat > input/DEBIAN/prerm <<'EOF'
#!/bin/sh
set -e
rm /etc/systemd/system/rustdesk.service /usr/lib/systemd/system/rustdesk.service || true
systemctl disable rustdesk || true
EOF
printf '#!/bin/sh\nservice rustdesk stop || true\n' > input/DEBIAN/preinst
printf '#!/bin/sh\nsystemctl enable rustdesk\nsystemctl start rustdesk\n' > input/DEBIAN/postinst
printf '#!/bin/sh\n' > input/DEBIAN/postrm
chmod 0755 input/DEBIAN/{prerm,preinst,postinst,postrm}
unit=usr/share/rustdesk/files/systemd/rustdesk.service
printf '[Unit]\nDescription=RustDesk\n[Service]\nType=simple\nExecStart=/usr/bin/rustdesk --service\n' > "input/$unit"
desktop=usr/share/applications/rustdesk.desktop
link=usr/share/applications/rustdesk-link.desktop
printf '[Desktop Entry]\nName=RustDesk\nComment=Remote Desktop\nExec=rustdesk %%u\nStartupWMClass=rustdesk\n[Desktop Action new-window]\nName=Open a New Window\n' > "input/$desktop"
printf '[Desktop Entry]\nName=RustDesk\nMimeType=x-scheme-handler/rustdesk;\nExec=rustdesk %%u\n' > "input/$link"
touch input/usr/share/rustdesk/lib/librustdesk.so input/usr/lib/rustdesk/libdrmtap.so.0
dpkg-deb --build input upstream.deb >/dev/null

# A real AArch64 ELF with no system headers, sysroot or board required.
echo 'int probe(void) { return 1; }' | clang --target=aarch64-linux-gnu -fPIC -c -x c - -o probe.o
linker="$(rustc --print target-libdir)/../bin/rust-lld"
"$linker" -flavor gnu -shared probe.o -o probe.so
version=1.5.5-jetson.0.4.1.4
bash "$builder" upstream.deb probe.so "$version" out >/dev/null
deb="out/rustdesk-nexus-$version-arm64.deb"
test "$(dpkg-deb -f "$deb" Package)" = rustdesk
test "$(dpkg-deb -f "$deb" Version)" = "$version"
test "$(dpkg-deb -f "$deb" Architecture)" = arm64
dpkg-deb --raw-extract "$deb" actual
grep -Fxq 'Description: RustDesk Nexus for Jetson' actual/DEBIAN/control
grep -Fxq ' Unofficial community fork based on RustDesk 1.5.5.' actual/DEBIAN/control
grep -Fxq "RustDesk Nexus for Jetson ($version)" actual/usr/share/doc/rustdesk/README.jetson
grep -Fq 'RUSTDESK_LOW_LATENCY=0' actual/usr/share/doc/rustdesk/README.jetson
grep -Fxq 'Description=RustDesk Nexus' "actual/$unit"
grep -Fxq 'ExecStart=/usr/bin/rustdesk --service' "actual/$unit"
for launcher in "$desktop" "$link"; do
    grep -Fxq 'Name=RustDesk Nexus' "actual/$launcher"
    grep -Fxq 'Exec=rustdesk %u' "actual/$launcher"
done
grep -Fxq 'Comment=Unofficial community fork based on RustDesk' "actual/$desktop"
grep -Fxq 'StartupWMClass=rustdesk' "actual/$desktop"
grep -Fxq 'Name=Open a New Window' "actual/$desktop"
grep -Fxq 'MimeType=x-scheme-handler/rustdesk;' "actual/$link"
cmp probe.so actual/usr/share/rustdesk/lib/librustdesk.so
test ! -e actual/usr/lib/rustdesk/libdrmtap.so.0
grep -qx 'Restart=on-failure' "actual/$unit"
grep -qx 'RestartSec=3' "actual/$unit"
grep -qx 'systemctl restart rustdesk' actual/DEBIAN/postinst
(cd actual && md5sum -c --quiet DEBIAN/md5sums)

# Nexus uses its own package version while the bundled UI stays on the upstream version.
nexus=$(tr -d '\r' < "$(dirname "$builder")/../../VERSION")
bash "$builder" upstream.deb probe.so "$nexus" out >/dev/null
deb="out/rustdesk-nexus-$nexus-jetson-arm64.deb"
test "$(dpkg-deb -f "$deb" Package)" = rustdesk
test "$(dpkg-deb -f "$deb" Version)" = "$nexus"
test "$(dpkg-deb -f "$deb" Architecture)" = arm64
dpkg --compare-versions "$nexus" gt 1.5.5-jetson.0.4.1.7
dpkg-deb --raw-extract "$deb" nexus
grep -Fxq "RustDesk Nexus for Jetson ($nexus)" nexus/usr/share/doc/rustdesk/README.jetson
grep -Fxq ' Unofficial community fork based on RustDesk 1.5.5.' nexus/DEBIAN/control

reject_package() {
    if bash "$builder" "$@" invalid > log 2>&1; then
        echo "Expected rejection of $*" >&2
        return 1
    fi
    test ! -d invalid
}

reject_package upstream.deb probe.so 1.5.6-jetson.0.4.1
reject_package upstream.deb probe.so 1.5.5-jetson.0.4.1oops
reject_package upstream.deb probe.so 1.5.5
reject_package upstream.deb probe.so "$nexus.1"
sed -i 's/Version: 1.5.5/Version: 1.5.6/' input/DEBIAN/control
dpkg-deb --build input wrong-base.deb >/dev/null
reject_package wrong-base.deb probe.so "$nexus"
sed -i 's/Version: 1.5.6/Version: 1.5.5/' input/DEBIAN/control
sed -i 's/Package: rustdesk/Package: other/' input/DEBIAN/control
dpkg-deb --build input other.deb >/dev/null
reject_package other.deb probe.so "$version"
sed -i 's/Package: other/Package: rustdesk/' input/DEBIAN/control
sed -i 's/Architecture: arm64/Architecture: amd64/' input/DEBIAN/control
dpkg-deb --build input amd64.deb >/dev/null
reject_package amd64.deb probe.so "$version"
echo 'GLIBC_2.34 { global: probe; };' > versions
"$linker" -flavor gnu -shared probe.o --version-script=versions -o newer.so
reject_package upstream.deb newer.so "$version"
cp probe.so drm.so
printf 'drmtap' >> drm.so
reject_package upstream.deb drm.so "$version"
cp probe.so path.so
export HOME="$work/test-home"
printf '%s/project/lib.rs' "$HOME" >> path.so
reject_package upstream.deb path.so "$version"

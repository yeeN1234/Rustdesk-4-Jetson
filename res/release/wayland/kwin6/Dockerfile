# Build from res/release. This image contains a read-only Debian root and a
# kernel for the guest. Nothing is loaded into the Docker host.
FROM debian:trixie-slim AS nested
RUN --mount=type=secret,id=trust,required=true,mode=0444,target=/tmp/ca.crt \
    set -eu; export DEBIAN_FRONTEND=noninteractive; \
    sed -i 's|http://|https://|g' /etc/apt/sources.list.d/debian.sources; \
    apt-get -o Acquire::https::CaInfo=/tmp/ca.crt -o Acquire::Retries=3 -o APT::Update::Error-Mode=any update; \
    apt-get -o Acquire::https::CaInfo=/tmp/ca.crt -o Acquire::Retries=3 install -y --no-install-recommends \
    ca-certificates libaom3 libopus0 libyuv0 libpulse0 libgstreamer1.0-0 libgstreamer-plugins-base1.0-0 \
    libxcb-randr0 libxcb-shm0 libxtst6 libxdo3 libxfixes3 libxkbcommon0 libwayland-client0 libgtk-3-0t64 \
    libgl1-mesa-dri libgl1 libegl1 libepoxy0 fonts-dejavu-core dbus-x11 \
    xvfb xauth x11-utils x11-xserver-utils xdotool openbox procps python3 python3-gi python3-dbus python3-xlib \
    python3-pil gir1.2-gtk-3.0 pipewire pipewire-bin wireplumber xdg-desktop-portal gstreamer1.0-pipewire \
    gstreamer1.0-plugins-base gstreamer1.0-plugins-good qt6-wayland plasma-workspace kwin-wayland \
    xdg-desktop-portal-kde xwayland; \
    useradd -u 2928 -U -s /bin/bash -d /tmp/home -M demo; \
    install -m 0755 /usr/bin/kwin_wayland /usr/local/bin/kwin_wayland
RUN --mount=type=secret,id=trust,required=true,mode=0444,target=/tmp/ca.crt \
    DEBIAN_FRONTEND=noninteractive apt-get -o Acquire::https::CaInfo=/tmp/ca.crt -o Acquire::Retries=3 install -y --no-install-recommends \
    python3-pyatspi gir1.2-atspi-2.0 at-spi2-core libglib2.0-bin libayatana-appindicator3-1 mesa-utils
COPY --chmod=0755 x11/seat.sh /usr/bin/loginctl
RUN sed -i 's/Type=x11/Type=wayland/g' /usr/bin/loginctl
RUN test -x /usr/bin/setpriv && touch /.synthetic-rd-kde-test

FROM debian:trixie-slim
RUN --mount=type=secret,id=trust,required=true,mode=0444,target=/tmp/ca.crt \
    set -eu; export DEBIAN_FRONTEND=noninteractive; \
    sed -i 's|http://|https://|g' /etc/apt/sources.list.d/debian.sources; \
    apt-get -o Acquire::https::CaInfo=/tmp/ca.crt -o Acquire::Retries=3 -o APT::Update::Error-Mode=any update; \
    apt-get -o Acquire::https::CaInfo=/tmp/ca.crt -o Acquire::Retries=3 install -y --no-install-recommends \
        qemu-system-x86 qemu-utils busybox-static cpio kmod squashfs-tools python3 ca-certificates; \
    mkdir -p /vm/kernel /vm/boot; cd /vm/kernel; \
    target=$(apt-cache depends linux-image-amd64 | awk '/Depends: linux-image-[0-9].*-amd64$/ {print $2;exit}'); \
    test -n "$target"; apt-get -o Acquire::https::CaInfo=/tmp/ca.crt -o Acquire::Retries=3 download "$target"; \
    dpkg-deb -x linux-image-*.deb /vm/boot; \
    useradd -u 2928 -U -s /bin/sh -M -d /tmp/home demo

RUN --mount=type=bind,from=nested,source=/,target=/mnt/guest,ro \
    test -e /mnt/guest/.synthetic-rd-kde-test && \
    mksquashfs /mnt/guest /vm/guest.sfs -b 128K -noappend -processors 4 -comp lz4 -no-xattrs -no-progress -e etc/machine-id var/lib/dbus/machine-id var/cache/apt var/lib/apt/lists var/log/apt root/.bash_history
USER demo
WORKDIR /vm

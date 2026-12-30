# Disposable X11 test desktop. The application is mounted only at test time.
ARG RELEASE=22.04
FROM ubuntu:${RELEASE}
ARG RELEASE
RUN --mount=type=secret,id=trust,required=true,mode=0444,target=/tmp/ca.crt \
    set -eu; \
    case "$RELEASE" in \
        22.04) gtk=libgtk-3-0 ;; \
        24.04) gtk=libgtk-3-0t64 ;; \
        *) exit 2 ;; \
    esac; \
    export DEBIAN_FRONTEND=noninteractive; \
    for f in /etc/apt/sources.list /etc/apt/sources.list.d/ubuntu.sources; do \
        if [ -f "$f" ]; then sed -i 's|http://|https://|g' "$f"; fi; \
    done; \
    apt-get -o Acquire::https::CaInfo=/tmp/ca.crt -o Acquire::Retries=3 -o APT::Update::Error-Mode=any update; \
    apt-get -o Acquire::https::CaInfo=/tmp/ca.crt -o Acquire::Retries=3 install -y --no-install-recommends \
       ca-certificates libaom3 libopus0 libyuv0 libpulse0 libgstreamer1.0-0 \
       libgstreamer-plugins-base1.0-0 libxcb-randr0 libxcb-shm0 libxtst6 libxdo3 \
       libxfixes3 libxkbcommon0 libwayland-client0 libayatana-appindicator3-1 "$gtk" \
       libgl1-mesa-dri libgl1 libegl1 libepoxy0 fonts-dejavu-core dbus-x11 \
       xvfb xauth x11-utils x11-xserver-utils xdotool openbox procps \
       python3 python3-gi gir1.2-gtk-3.0 python3-xlib; \
    useradd -u 2928 -U -s /bin/bash -d /tmp/home -M demo; \
    test ! -e /usr/bin/loginctl
# Xvfb in a container has no logind daemon. Describe its single synthetic seat.
COPY --chmod=0755 seat.sh /usr/bin/loginctl
USER demo
WORKDIR /tmp

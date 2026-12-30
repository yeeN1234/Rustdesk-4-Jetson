# Only extends the project's disposable X11 fixture image.
ARG TEST_DESKTOP=rustdesk-local:x11-22.04
FROM ${TEST_DESKTOP}
USER root
RUN cp /usr/bin/loginctl /tmp/seat.sh && \
    apt-get -o Acquire::Retries=3 -o APT::Update::Error-Mode=any update && \
    DEBIAN_FRONTEND=noninteractive apt-get -o Acquire::Retries=3 install -y --no-install-recommends \
       sway grim python3-pil xdg-desktop-portal xdg-desktop-portal-wlr \
       pipewire pipewire-bin wireplumber gstreamer1.0-plugins-base gstreamer1.0-pipewire && \
    sed -e 's/Type=x11/Type=wayland/g' /tmp/seat.sh > /usr/bin/loginctl && \
    chmod 0755 /usr/bin/loginctl
USER demo

#!/bin/sh
# Only the disposable synthetic display is present inside these containers.
set -eu
here=$(realpath "$(dirname "$0")")
image=${1:?image with Mutter and GNOME portal}
probe=$(realpath "${2:?probe-rustdesk}")
test -x "$probe"
output=$(mktemp)
trap 'unlink "$output"' EXIT
for mode in view control screen; do
    if ! timeout 65 docker run --rm --pull=never --network=none --user demo:demo --read-only \
            --cap-drop=ALL --security-opt=no-new-privileges --cpus=3 --memory=2200m --pids-limit=480 \
            --shm-size=196m --tmpfs /tmp:rw,nosuid,nodev,size=350m -e XDG_SESSION_ID=1 -e USER=demo \
            -e HOME=/tmp/home -e XDG_RUNTIME_DIR=/tmp/home/run -e XDG_CONFIG_HOME=/tmp/home/.config \
            -e XDG_SESSION_TYPE=wayland -e XDG_CURRENT_DESKTOP=GNOME -e NO_AT_BRIDGE=1 \
            -e LIBGL_ALWAYS_SOFTWARE=1 -e GDK_BACKEND=wayland -e GSK_RENDERER=cairo -e LANG=C.UTF-8 \
            -v "$here/gnome.py:/gnome.py:ro" -v "$probe:/probe-rustdesk:ro" -w /tmp "$image" sh -c \
            'mkdir -m700 -p /tmp/home/run && exec dbus-run-session -- python3 -Bu /gnome.py "$1"' \
            shell "$mode" > "$output" 2>&1; then
        grep -E '^(PASS|RuntimeError|AssertionError|ValueError|FileNotFoundError|Traceback|  File "/gnome.py")' "$output" || true
        echo "GNOME $mode check failed" >&2
        exit 1
    fi
    grep '^PASS' "$output"
done

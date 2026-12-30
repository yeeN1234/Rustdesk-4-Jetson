#!/bin/sh
# Native startup, Wayland controller, or independent ScreenCast check.
set -eu
bundle=$(realpath "${1:?bundle}")
image=${2:?test image}
mode=${3:-startup}
network=none
here=$(realpath "$(dirname "$0")")
test -x "$bundle/rustdesk"
case "$mode" in
    startup) set -- ;;
    control)
        server=${4:?isolated X11 test container}
        test "$(docker inspect -f '{{.HostConfig.NetworkMode}}' "$server")" = none
        network="container:$server"
        set -- ;;
    portal)
        test -x "${4:?compiled probe-rustdesk}"
        set -- -v "$(realpath "$4"):/probe-rustdesk:ro" ;;
    *) exit 2 ;;
esac
output=$(mktemp)
trap 'unlink "$output"' EXIT
if ! docker run --rm --pull=never --network="$network" --cpus=3 --memory=2300m \
        --pids-limit=512 --shm-size=192m --read-only --tmpfs /tmp:rw,nosuid,nodev,size=384m \
        --cap-drop=ALL --security-opt=no-new-privileges --user demo:demo \
        -e TEST_PEER="${TEST_PEER:-x11}" -e TEST_RENDER="${TEST_RENDER:-default}" -e USER=demo -e XDG_SESSION_ID=1 -e HOME=/tmp/home -e XDG_RUNTIME_DIR=/tmp/home/run \
        -e XDG_CONFIG_HOME=/tmp/home/.config -e XDG_SESSION_TYPE=wayland -e NO_AT_BRIDGE=1 \
        -e GDK_BACKEND=wayland -e XDG_CURRENT_DESKTOP=sway -e WLR_BACKENDS=headless -e WLR_RENDERER=pixman \
        -e WLR_LIBINPUT_NO_DEVICES=1 -e LIBGL_ALWAYS_SOFTWARE=1 -e LANG=C.UTF-8 \
        -v "$bundle:/app:ro" -v "$here/../x11/peer.py:/peer.py:ro" -v "$here/desktop.py:/waytest.py:ro" \
        "$@" -w /tmp "$image" sh -c \
        'mkdir -m700 -p /tmp/home/run && exec dbus-run-session -- python3 -B /waytest.py "$1"' \
        shell "$mode" > "$output" 2>&1; then
    grep -E '^(PASS|RuntimeError|AssertionError|ValueError|FileNotFoundError|Traceback|  File "/(waytest|peer).py")' "$output" || true
    echo "Wayland $mode check failed" >&2
    exit 1
fi
grep '^PASS' "$output"

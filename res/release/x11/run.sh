#!/bin/sh
# Two disposable desktops, one loopback interface and no external services.
# The first image is the controlled desktop. No host sockets are shared.
set -eu
bundle=$(realpath "${1:?path to bundle}")
fixture=$(realpath "$(dirname "$0")/peer.py")
server_image=${2:?target test image}
control_image=${3:?controller test image}
test -x "$bundle/rustdesk"
test -f "$bundle/lib/librustdesk.so"
here=$(dirname "$fixture")/../wayland
controller=${CONTROLLER:-x11}
target=${TEST_PEER:-x11}
if [ "$target" = gnome ]; then export TEST_RENDER=software; fi
run_role() {
    docker run --rm --pull=never --detach --network="$1" --cpus=3 --memory=2300m \
        --pids-limit=512 --shm-size=192m --read-only --tmpfs /tmp:rw,nosuid,nodev,size=384m \
        --cap-drop=ALL --security-opt=no-new-privileges --user demo:demo \
        -e USER=demo -e XDG_SESSION_ID=1 -e HOME=/tmp/home -e XDG_RUNTIME_DIR=/tmp/home/run \
        -e XDG_CONFIG_HOME=/tmp/home/.config -e XDG_SESSION_TYPE=x11 -e NO_AT_BRIDGE=1 \
        -e TEST_RENDER="${TEST_RENDER:-default}" -e DISPLAY="$2" -e LIBGL_ALWAYS_SOFTWARE=1 -e LANG=C.UTF-8 \
        -v "$bundle:/app:ro" -v "$fixture:/test.py:ro" -w /tmp "$3" \
        sh -c 'mkdir -m700 -p /tmp/home/run && exec dbus-run-session -- python3 -B /test.py start'
}
gnome_role() {
    desktop=GNOME
    if [ "$controller" = kwin ] && [ "$2" = controller ]; then desktop=KDE; fi
    docker run --rm --pull=never --detach --network="$1" --user demo:demo --read-only \
        --cap-drop=ALL --security-opt=no-new-privileges --cpus=3 --memory=2200m --pids-limit=480 \
        --shm-size=196m --tmpfs /tmp:rw,nosuid,nodev,size=350m -e XDG_SESSION_ID=1 -e USER=demo \
        -e HOME=/tmp/home -e XDG_RUNTIME_DIR=/tmp/home/run -e XDG_CONFIG_HOME=/tmp/home/.config \
        -e XDG_SESSION_TYPE=wayland -e XDG_CURRENT_DESKTOP="$desktop" -e NO_AT_BRIDGE=1 \
        -e LIBGL_ALWAYS_SOFTWARE=1 -e GDK_BACKEND=wayland -e GSK_RENDERER=cairo -e LANG=C.UTF-8 \
        -e TEST_GNOME="$2" -e CONTROLLER="$controller" -e TEST_RENDER=software \
        -e TEST_FIRST_CLICK="${TEST_FIRST_CLICK:-active}" \
        -v "$bundle:/app:ro" -v "$fixture:/peer.py:ro" -v "$here/gnome.py:/gnome.py:ro" \
        -v "$here/gnome_session.py:/session.py:ro" -w /tmp "$3" sh -ec '
            mkdir -m700 -p /tmp/home/run
            if [ "$TEST_GNOME" = controller ]; then
                export DBUS_SYSTEM_BUS_ADDRESS=unix:path=/tmp/home/run/seat
                dbus-daemon --session --fork --address="$DBUS_SYSTEM_BUS_ADDRESS"
            fi
            exec dbus-run-session -- python3 -Bu /session.py'
}
report() {
    docker logs "$1" 2>&1 | grep -E '^(PASS|Measured batch |RuntimeError|AssertionError|Traceback|  File "/(session|gnome|peer).py")' || true
}
cleanup() {
    if [ -n "${client:-}" ]; then docker stop -t 1 "$client" >/dev/null 2>&1 || true; fi
    if [ -n "${host:-}" ]; then docker stop -t 1 "$host" >/dev/null 2>&1 || true; fi
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM
probe() {
    docker exec "$1" python3 -B /test.py "$2"
}
wait_for() {
    for _ in $(seq 1 86); do
        if ! docker inspect "$1" >/dev/null 2>&1; then break; fi
        if [ "$target" = gnome ] && docker exec "$1" test -f /tmp/failed; then
            report "$1"
            return 1
        fi
        if docker exec "$1" test -f "/tmp/${2:-ready}"; then return; fi
        sleep .4
    done
    echo "Test endpoint did not start" >&2
    return 1
}
if [ "$target" = gnome ]; then
    host=$(gnome_role none host "$server_image")
    wait_for "$host"
    case "$controller" in
        x11)
            client=$(run_role "container:$host" :92 "$control_image")
            wait_for "$client"
            wait_for "$host" approved
            probe "$client" geometry
            ;;
        wayland)
            sh "$here/run.sh" "$bundle" "$control_image" control "$host"
            ;;
        gnome|kwin)
            client=$(gnome_role "container:$host" controller "$control_image")
            wait_for "$client" done
            report "$client"
            ;;
        *) exit 2 ;;
    esac
    if [ -n "${client:-}" ]; then
        docker stop -t 1 "$client" >/dev/null
        client=
    fi
    wait_for "$host" done
    report "$host"
    exit 0
fi
host=$(run_role none :91 "$server_image")
wait_for "$host"
if [ "${CONTROLLER:-x11}" = wayland ]; then
    (probe "$host" approve && docker exec --detach "$host" python3 -B /test.py draw) &
    approval=$!
    sh "$(dirname "$0")/../wayland/run.sh" "$bundle" "$control_image" control "$host"
    wait "$approval"
    probe "$host" verify
    probe "$host" closed
    exit 0
fi
client=$(run_role "container:$host" :92 "$control_image")
wait_for "$client"
probe "$host" approve
docker exec --detach "$host" python3 -B /test.py draw
probe "$client" control
probe "$host" verify
docker stop -t 1 "$client" >/dev/null
client=
probe "$host" closed

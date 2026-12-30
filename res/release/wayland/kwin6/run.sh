#!/bin/sh
# Only use with a local disposable image built from the associated Dockerfile.
set -eu
if [ "$#" -lt 2 ] || [ "$#" -gt 3 ]; then
    echo 'Usage: sh run.sh IMAGE PATH-TO-PROBE [UBUNTU-PREVIEW.tar.xz]' >&2
    exit 2
fi
case "$1" in -*) exit 2;; esac
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
image=$1
probe=$(realpath "$2")
test -f "$probe"
if [ "$#" = 3 ]; then
    preview=$(realpath "$3")
    test -f "$preview"
    set -- -v "$preview:/app.tar.xz:ro"
else
    set --
fi
# Filter in memory. Do not retain guest logs, random IDs or keys.
events=$(timeout 850 docker run --rm --pull=never --network=none --user demo:demo --read-only \
    --cap-drop=ALL --security-opt=no-new-privileges --log-driver=none \
    --cpus=3 --memory=5060m --pids-limit=160 --tmpfs /tmp:rw,nodev,nosuid,size=605m \
    -v "$here:/case:ro" -v "$probe:/probe-rustdesk:ro" -v "$here/../gnome.py:/gnome.py:ro" \
    -v "$here/../../x11/peer.py:/peer.py:ro" "$@" "$image" sh /case/boot.sh 2>&1 \
    | tr -d '\r' | grep -E '^(PASS |LAB (TEST EXIT|START |virtual boot|drivers present|isolated filesystem|host (key|click)|client |KWin |RustDesk )|VM closing frame counts |RuntimeError: [A-Za-z 0-9.]+$|  File "/run/[a-z_]+.py", line [0-9]+)' | cut -c1-146)
printf '%s\n' "$events"
printf '%s\n' "$events" | grep -q '^PASS KWin 6 cancel$'
if [ "$#" = 0 ]; then
    printf '%s\n' "$events" | grep -q '^PASS KWin control,'
    printf '%s\n' "$events" | grep -Fq 'VM closing frame counts (old, first change, second change, black, other) [0, 0, 0, 0, 0]'
else
    printf '%s\n' "$events" | grep -q '^PASS X11 to KWin VM,'
    printf '%s\n' "$events" | grep -q '^PASS VM controller 10 color changes$'
fi
printf '%s\n' "$events" | grep -q '^LAB TEST EXIT 0$'

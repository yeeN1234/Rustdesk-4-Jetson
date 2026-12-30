#!/usr/bin/env python3
"""Exchange synthetic microphone packets between two local builds. No physical audio I/O."""
import argparse
import csv
import os
import re
import subprocess
import sys
from pathlib import Path, PurePosixPath

FIELDS = [
    "sender", "receiver", "mode", "frames", "packet_ms", "opus_bytes",
    "level_950", "level_1550", "level_2350",
]


PW_FIELDS = [f"pw_{route}_{hz}" for route in ("mic", "mix") for hz in (950, 1550, 2350)]


def run_pair(first, second, mode, readback=False):
    # Feed the same one-off test material to both peers via private pipes.
    # The test doesn't print, log or persist it. No TCP listener is needed.
    fds = []
    children = []
    results = []
    try:
        a_in, b_out = os.pipe()
        fds.extend((a_in, b_out))
        b_in, a_out = os.pipe()
        fds.extend((b_in, a_out))
        data = os.urandom(96)
        for output in (a_out, b_out):
            if os.write(output, data) != len(data):
                raise RuntimeError("Could not initialize the fixture")
        for cmd, role, src, dest in [(first, "sender", a_in, a_out), (second, "receiver", b_in, b_out)]:
            children.append(subprocess.Popen(
                [*cmd, mode, "--test-" + role], stdin=src, stdout=dest,
                stderr=subprocess.PIPE, close_fds=True,
            ))
        for fd in fds:
            os.close(fd)
        fds.clear()
        for child in children:
            _, report = child.communicate(timeout=35)
            if child.returncode:
                raise RuntimeError(f"{mode} probe failed with status {child.returncode}")
            results.append(report.decode("ascii", errors="replace").strip())
    finally:
        for fd in fds:
            os.close(fd)
        for child in children:
            if child.poll() is None:
                child.kill()
            child.wait()
            child.stderr.close()
    frames, ms = (1600, 5) if mode == "single" else (800, 10)
    prefix = rf"{mode} frames={frames} packet_ms={ms} opus_bytes=([1-9]\d*)"
    sent = re.fullmatch("SENT " + prefix, results[0])
    wire = r" levels=(0\.\d{6}),(0\.\d{6}),(0\.\d{6})"
    extra = " pw=" + ",".join([r"(0\.\d{6})"] * len(PW_FIELDS)) if readback else ""
    got = re.fullmatch("PASS " + prefix + wire + extra, results[1])
    if not sent or not got or sent[1] != got[1]:
        raise RuntimeError(f"Incomplete {mode} result or byte count mismatch")
    return [mode, frames, ms, *got.groups()]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("native", type=Path, help="local mic_loopback executable")
    parser.add_argument("other", help="second mic_loopback executable, in WSL if --wsl is used")
    parser.add_argument("--image", help="offline Linux container image containing the runtime libraries")
    parser.add_argument("--wsl", help="WSL distribution containing Docker and the second build")
    parser.add_argument("--arm64", nargs=2, metavar=("QEMU_DIR", "SYSROOT"),
                        help="use qemu-aarch64 with a target sysroot in the offline x64 image")
    parser.add_argument("--label-a", default="native")
    parser.add_argument("--label-b", default="other")
    parser.add_argument("--out", type=Path, help="new CSV file, stdout by default")
    parser.add_argument("--pipewire", help="Linux path of pipewire_smoke.py in the Docker host, A to B only")
    args = parser.parse_args()
    if args.pipewire and not args.image:
        parser.error("--pipewire requires an offline Linux receiver container")
    if (args.wsl or args.arm64) and not args.image:
        parser.error("--wsl and --arm64 require --image")
    if args.label_a == args.label_b or not all(
            re.fullmatch(r"[a-zA-Z][a-zA-Z0-9_.-]{0,30}", label)
            for label in (args.label_a, args.label_b)):
        parser.error("Use distinct short platform labels")
    first = [str(args.native.resolve(strict=True))]
    if args.image:
        for path in [args.other, *(args.arm64 or []), *([args.pipewire] if args.pipewire else [])]:
            if not PurePosixPath(path).is_absolute() or "," in path or ".." in PurePosixPath(path).parts:
                parser.error("Use absolute container host paths without commas or parent references")
        if args.image.startswith("-"):
            parser.error("Expected an image name")
        second = (["wsl.exe", "-d", args.wsl, "--exec"] if args.wsl else []) + [
            "docker", "run", "--rm", "-i", "--pull=never", "--network=none", "--read-only",
            "--log-driver=none", "--cap-drop=ALL", "--security-opt=no-new-privileges",
            "--user=65534:65534", "--workdir=/tmp", "--tmpfs=/tmp:rw,nosuid,nodev,size=32m",
            "--mount", f"type=bind,source={args.other},target=/probe,readonly",
        ]
        if args.arm64:
            qemu, sysroot = args.arm64
            second += [
                "--mount", f"type=bind,source={qemu},target=/qemu,readonly",
                "--mount", f"type=bind,source={sysroot},target=/sysroot,readonly",
            ]
        if args.pipewire:
            second += [
                "--mount", f"type=bind,source={args.pipewire},target=/pw.py,readonly",
                "--entrypoint", "python3", args.image, "-B", "/pw.py", "--wire-probe", "/probe",
            ]
            if args.arm64:
                second.append("--arm64-receiver")
            second.append("--incoming")
        elif args.arm64:
            second += [
                "--env", "LD_LIBRARY_PATH=/qemu", "--entrypoint", "/qemu/qemu-aarch64", args.image,
                "-L", "/sysroot", "-U", "LD_LIBRARY_PATH", "/sysroot/lib/ld-linux-aarch64.so.1",
                "--library-path", ("/lib/aarch64-linux-gnu:/usr/lib/aarch64-linux-gnu:"
                "/usr/lib/aarch64-linux-gnu/pulseaudio"), "/probe",
            ]
        else:
            second += ["--entrypoint", "/probe", args.image]
    else:
        second = [str(Path(args.other).resolve(strict=True))]
    peers = [(first, args.label_a), (second, args.label_b)]
    rows = []
    directions = [peers] if args.pipewire else [peers, peers[::-1]]
    fields = FIELDS + (PW_FIELDS if args.pipewire else [])
    for (sender, a), (receiver, b) in directions:
        for mode in ("single", "mix"):
            rows.append([a, b, *run_pair(sender, receiver, mode, bool(args.pipewire))])
    out = args.out.open("x", encoding="ascii", newline="") if args.out else sys.stdout
    try:
        csv.writer(out, lineterminator="\n").writerows([fields, *rows])
    finally:
        if args.out:
            out.close()


if __name__ == "__main__":
    main()

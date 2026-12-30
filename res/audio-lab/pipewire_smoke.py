#!/usr/bin/env python3
"""Private PipeWire graph for an offline Linux preflight. No physical devices."""
import argparse
import array
import json
import math
import os
import shutil
import statistics
import struct
import subprocess
import sys
import tempfile
import time
from contextlib import ExitStack
from pathlib import Path

RATE = 48000
FREQUENCIES = [950, 1550, 2350]
CONFIG = r"""
context.properties = {
    core.daemon = true
    core.name = @REMOTE@
    default.clock.rate = 48000
    default.clock.quantum = 240
    default.clock.min-quantum = 240
    default.clock.max-quantum = 240
}
context.spa-libs = {
    audio.convert.* = audioconvert/libspa-audioconvert
    support.* = support/libspa-support
}
context.modules = [
    { name = libpipewire-module-protocol-native }
    { name = libpipewire-module-metadata }
    { name = libpipewire-module-spa-node-factory }
    { name = libpipewire-module-client-node }
    { name = libpipewire-module-access }
    { name = libpipewire-module-adapter }
    { name = libpipewire-module-link-factory }
    { name = libpipewire-module-loopback
      args = {
        audio.position = [ MONO ]
        capture.props = {
            node.name = "RD_Mic_Feed"
            media.class = "Audio/Sink"
            node.virtual = true
            node.always-process = true
            node.dont-reconnect = true
            adapter.auto-port-config = { mode = dsp monitor = false position = preserve }
        }
        playback.props = {
            node.name = "RD_Mic_Input"
            media.class = "Audio/Source"
            node.virtual = true
            node.always-process = true
            node.dont-reconnect = true
            adapter.auto-port-config = { mode = dsp monitor = false position = preserve }
        }
      }
    }
    { name = libpipewire-module-loopback
      args = {
        audio.position = [ MONO ]
        capture.props = {
            node.name = "RD_Mix_Feed"
            media.class = "Audio/Sink"
            node.virtual = true
            node.always-process = true
            node.dont-reconnect = true
            adapter.auto-port-config = { mode = dsp monitor = false position = preserve }
        }
        playback.props = {
            node.name = "RD_Mix_Input"
            media.class = "Audio/Source"
            node.virtual = true
            node.always-process = true
            node.dont-reconnect = true
            adapter.auto-port-config = { mode = dsp monitor = false position = preserve }
        }
      }
    }
]
context.objects = [
    { factory = spa-node-factory
      args = {
        factory.name = support.node.driver
        node.name = Dummy-Driver
        node.group = pipewire.dummy
        priority.driver = 20000
      }
    }
]
"""


def signal(file, hz):
    cycle = array.array("f", (0.12 * math.sin(2 * math.pi * hz * i / RATE) for i in range(RATE)))
    for _ in range(8):
        cycle.tofile(file)
    file.seek(0)


def prepare_wav(file):
    file.seek(0)
    body = file.read()
    # Float32 mono RIFF for pw-cat 0.3.48, which treats '-' as a filename.
    file.seek(0)
    file.write(struct.pack("<4sI4s4sIHHIIHH4sI", b"RIFF", len(body) + 36, b"WAVE", b"fmt ",
                           16, 3, 1, RATE, RATE * 4, 4, 32, b"data", len(body)))
    file.write(body)
    file.seek(0)


def samples(blob):
    if not blob.startswith(b"RIFF"):
        return blob
    offset = 12
    while offset + 8 <= len(blob):
        kind, size = struct.unpack_from("<4sI", blob, offset)
        offset += 8
        if kind == b"fmt " and struct.unpack_from("<HHI", blob, offset) != (3, 1, RATE):
            raise RuntimeError("Unexpected WAV format")
        if kind == b"data":
            return blob[offset:offset + size] if size else blob[offset:]
        offset += size + (size & 1)
    raise RuntimeError("Missing audio data")


def measure(file):
    file.seek(0)
    data = array.array("f")
    data.frombytes(samples(file.read()))
    window = RATE // 25  # 40 ms. Integer number of cycles for each test tone.
    if len(data) < RATE // 2:
        raise RuntimeError(f"PipeWire delivered only {len(data)} samples")
    values = []
    for hz in FREQUENCIES:
        coeff = [complex(math.cos(t), math.sin(t)) for t in
                 (2 * math.pi * hz * i / RATE for i in range(window))]
        values.append(statistics.median(
            2 * abs(sum(c * x for c, x in zip(coeff, data[i:i + window]))) / window
            for i in range(window * 3, len(data) - window, window)
        ))
    return values


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--wire-probe", type=Path, help="built mic_loopback example in an isolated test image")
    parser.add_argument("--incoming", choices=("single", "mix"), help="one test stream from wire_compat.py")
    parser.add_argument("--arm64-receiver", action="store_true", help=argparse.SUPPRESS)
    parser.add_argument("--test-receiver", action="store_true", help=argparse.SUPPRESS)
    args = parser.parse_args()
    incoming = args.incoming
    if args.arm64_receiver and not incoming:
        parser.error("ARM64 mode needs an incoming test stream")
    if bool(incoming) != args.test_receiver or (incoming and not args.wire_probe):
        parser.error("Cross-platform input requires wire_compat.py and a Linux wire probe")
    reports = {}
    levels = {}

    def detail(*items):
        if not incoming:
            print(*items)
    wire = args.wire_probe
    if wire:
        wire = wire.resolve(strict=True)
        receiver = [wire]
        if args.arm64_receiver:
            # The PipeWire daemon stays native x64. Only the audio example
            # uses the read-only ARM root and the user-space emulator.
            receiver = ["/qemu/qemu-aarch64", "-L", "/sysroot", "-U", "LD_LIBRARY_PATH",
                        "/sysroot/lib/ld-linux-aarch64.so.1", "--library-path",
                        ("/lib/aarch64-linux-gnu:/usr/lib/aarch64-linux-gnu:"
                        "/usr/lib/aarch64-linux-gnu/pulseaudio"), wire]
        if (not Path("/.dockerenv").exists() or os.getuid() == 0
                or set(os.listdir("/sys/class/net")) != {"lo"}):
            raise RuntimeError("Use a disposable non-root --network=none container for the wire probe")
    with tempfile.TemporaryDirectory(prefix="rd-audio-") as root, ExitStack() as lifetime:
        remote = f"rd-audio-test-{os.getpid()}"
        conf = Path(root) / "rd-test.conf"
        conf.write_text(CONFIG.replace("@REMOTE@", remote), encoding="ascii")
        env = os.environ.copy()
        for key in ("PIPEWIRE_CORE", "PIPEWIRE_PROPS", "PIPEWIRE_CONFIG_NAME", "PULSE_SERVER"):
            env.pop(key, None)
        env.update(XDG_RUNTIME_DIR=root, PIPEWIRE_RUNTIME_DIR=root, PIPEWIRE_REMOTE=remote,
                   XDG_CONFIG_HOME=root, XDG_STATE_HOME=root, HOME=root)

        probe_env = dict(env, LD_LIBRARY_PATH="/qemu") if args.arm64_receiver else env

        def run(*cmd):
            return subprocess.check_output(cmd, env=env, text=True, timeout=4)

        def stop(child):
            if child.poll() is None:
                child.terminate()
                try:
                    child.wait(timeout=2)
                except subprocess.TimeoutExpired:
                    child.kill()
                    child.wait()

        def start(*cmd, **kwargs):
            if incoming:
                # stdin/stdout are reserved for the peer. Never let helpers
                # consume protocol bytes or mix diagnostics into its replies.
                for key in ("stdin", "stdout", "stderr"):
                    kwargs.setdefault(key, subprocess.DEVNULL)
            child = subprocess.Popen(cmd, env=env, **kwargs)
            lifetime.callback(stop, child)
            return child

        daemon = start("pipewire", "-c", str(conf))
        for _ in range(100):
            if daemon.poll() is not None:
                raise RuntimeError("Private PipeWire service failed to start")
            if (Path(root) / remote).is_socket():
                break
            time.sleep(.03)
        else:
            raise RuntimeError("Missing private socket")

        def nodes():
            return {o["info"]["props"]["node.name"]: o for o in json.loads(run("pw-dump"))
                    if o["type"] == "PipeWire:Interface:Node"}

        expected = {"RD_Mic_Feed", "RD_Mic_Input", "RD_Mix_Feed", "RD_Mix_Input"}
        for _ in range(50):
            current = nodes()
            if expected.issubset(current):
                break
            time.sleep(.04)
        if set(current) != expected | {"Dummy-Driver"}:
            raise RuntimeError("Unexpected nodes. No stream started")
        for label in sorted(expected):
            node = current[label]
            sink = label.endswith("Feed")
            if node["info"]["props"]["media.class"] != ("Audio/Sink" if sink else "Audio/Source"):
                raise RuntimeError("Unexpected node class")
            direction = "Input" if sink else "Output"
            run("pw-cli", "set-param", str(node["id"]), "PortConfig",
                "{ direction: " + direction + " mode: dsp format: { mediaType: audio "
                "mediaSubtype: raw format: F32P rate: 48000 channels: 1 position: [ MONO ] } }")

        legacy = "--properties" not in run("pw-cat", "--help")

        def stream(name, hz=None, wire_mode=None):
            paired = incoming and wire_mode == incoming
            label = "rd-synthetic-receive" if paired else name
            file = lifetime.enter_context(os.fdopen(os.memfd_create(label), "w+b"))
            if wire_mode:
                # Isolate wire correctness from sound-device timing. Only
                # generated audio enters this anonymous in-memory descriptor.
                if paired:
                    fd = file.fileno()
                    result = subprocess.run(
                        [*receiver, wire_mode, "--test-receiver-pcm"], env=dict(probe_env, RD_TEST_PCM_FD=str(fd)),
                        pass_fds=(fd,), timeout=20, check=False, stderr=subprocess.PIPE)
                else:
                    result = subprocess.run([*receiver, wire_mode, "--pipe-f32"], env=probe_env, timeout=20,
                                            stdin=subprocess.DEVNULL, stdout=file, stderr=subprocess.PIPE, check=False)
                stats = result.stderr.decode("ascii", errors="replace").strip()
                packets = 1600 if wire_mode == "single" else 800
                if (result.returncode or file.seek(0, 2) != RATE * 8 * 4
                        or not stats.startswith(f"PASS {wire_mode} frames={packets} ") or "\n" in stats):
                    raise RuntimeError("Unexpected encrypted probe result")
                reports[wire_mode] = stats
                detail(stats)
                file.seek(0)
                if incoming and not paired:
                    # Label the *local* control by its level. The two native
                    # senders otherwise generate nearly identical signals.
                    if sys.byteorder != "little":
                        raise RuntimeError("Expected little-endian float samples")
                    control = array.array("f")
                    control.fromfile(file, RATE * 8)
                    file.seek(0)
                    array.array("f", (x * .5 for x in control)).tofile(file)
                    file.seek(0)
            elif hz:
                signal(file, hz)
            args = ("pw-cat", "-p" if hz or wire_mode else "-r", "--target", "0", "--latency", "240",
                    "--rate", "48000", "--channels", "1", "--channel-map", "MONO",
                    "--format", "f32", "-P", "{ node.name = " + name +
                    " adapter.auto-port-config = {mode = dsp position = preserve} }", "-")
            if legacy:
                # PipeWire 0.3.48 names its node after the executable and
                # lacks --properties. Give each private test stream a label.
                prog = Path(root) / ("pw-cat-" + name)
                prog.symlink_to(shutil.which("pw-cat"))
                if hz or wire_mode:
                    prepare_wav(file)
                args = (str(prog), *args[1:-3], f"/proc/self/fd/{file.fileno()}")
                child = start(*args, pass_fds=(file.fileno(),))
            else:
                child = start(*args, **({"stdin": file} if hz or wire_mode else {"stdout": file}))
            return file, child

        recordings = [stream(name) for name in ("MicReader", "MixReader")]
        if wire:
            generators = [stream("Gen0", wire_mode="single"), stream("Gen1", wire_mode="mix")]
        else:
            generators = [stream("Gen" + str(i), hz) for i, hz in enumerate(FREQUENCIES)]
        links = [
            ("RD_Mic_Input:capture_MONO", "MicReader:input_MONO"),
            ("RD_Mix_Input:capture_MONO", "MixReader:input_MONO"),
            ("Gen0:output_MONO", "RD_Mic_Feed:playback_MONO"),
            ("Gen1:output_MONO", "RD_Mix_Feed:playback_MONO"),
        ]
        if not wire:
            links.append(("Gen2:output_MONO", "RD_Mix_Feed:playback_MONO"))
        if legacy:
            def alias(name):
                return "pw-cat-" + name if not name.startswith("RD_") else name

            links = [(alias(a), alias(b)) for a, b in links]
            clients = [("pw-cat-MicReader", "Input"), ("pw-cat-MixReader", "Input")]
            clients += [("pw-cat-Gen" + str(i), "Output") for i in range(len(generators))]
            for _ in range(60):
                discover = nodes()
                if all(label in discover for label, _ in clients):
                    break
                time.sleep(.05)
            else:
                raise RuntimeError("Missing private pw-cat clients")
            for label, direction in clients:
                run("pw-cli", "set-param", str(discover[label]["id"]), "PortConfig",
                    "{ direction: " + direction + " mode: dsp format: { mediaType: audio "
                    "mediaSubtype: raw format: F32P rate: 48000 channels: 1 position: [ MONO ] } }")
        for _ in range(100):
            ports = set(run("pw-link", "-o").splitlines() + run("pw-link", "-i").splitlines())
            if all(a in ports and b in ports for a, b in links):
                break
            time.sleep(.03)
        else:
            raise RuntimeError("Missing isolated test ports")
        for a, b in links:
            run("pw-link", a, b)
        time.sleep(6 if wire else 1.5)
        for _, child in recordings + generators:
            if child.poll() is not None:
                raise RuntimeError("Stream ended early")
            stop(child)
        for (file, _), name, selected in zip(recordings, ("microphone", "mix"), ({0}, {1, 2})):
            if wire and file.seek(0, 2) < RATE * 4 * 5:
                raise RuntimeError("Incomplete virtual audio capture")
            values = measure(file)
            route = "single" if name == "microphone" else "mix"
            levels[route] = values
            detail(name, "950/1550/2350 Hz", [round(x, 6) for x in values])
            for i, value in enumerate(values):
                limits = (0.09, 0.14) if i in selected else (-0.002, 0.002)
                if wire and i in selected:
                    target = 0.06 if i == 2 else 0.12
                    if incoming and route != incoming:
                        target *= .5
                    limits = (target * .9, target * 1.1)
                if not limits[0] < value < limits[1]:
                    raise RuntimeError("Level or isolation check failed")
            if wire and name == "mix":
                ratio = values[2] / values[1]
                detail(f"Second-source amplitude ratio {ratio:.5f}, {20 * math.log10(ratio):.3f} dB")
                if not .47 < ratio < .53:
                    raise RuntimeError("Unexpected mixed channel ratio")
        if incoming:
            # Both input nodes have been checked. Return only fixed-format
            # aggregates, in the same order regardless of the external source.
            readback = ",".join(f"{v:.6f}" for mode in ("single", "mix") for v in levels[mode])
            print(reports[incoming], "pw=" + readback, file=sys.stderr)
        else:
            print("PASS dual virtual routes and two-source mix in private PipeWire")


if __name__ == "__main__":
    main()

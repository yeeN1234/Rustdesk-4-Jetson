"""Check a local GTK Flutter bundle on a disposable, network-isolated Xvfb.

Only run inside a throwaway Linux test container with --network=none, no
desktop sockets or user home mounted. Logs and pixel data stay in memory.
"""
from pathlib import Path
import os
import re
import subprocess as sp
import sys
import tempfile
import time


def require(value, reason):
    if not value:
        raise RuntimeError(reason)


def inspect_window(app, display):
    import gi
    gi.require_version('Gdk', '3.0')
    from gi.repository import Gdk
    root = Gdk.get_default_root_window()
    require(root and root.get_width() == 1366 and root.get_height() == 768,
            "Not the requested disposable display")
    stable = 0
    start = time.monotonic()
    while time.monotonic() - start < 30:
        if app.poll() is not None:
            raise RuntimeError(f"Application exited early with {app.returncode}")
        time.sleep(.5)
        tree = sp.check_output(["xwininfo", "-display", display, "-root", "-tree"], text=True)
        windows = []
        for line in tree.splitlines():
            m = re.search(r"(\d+)x(\d+)\+(-?\d+)\+(-?\d+)", line)
            if m and 'rustdesk' in line.lower():
                windows.append(tuple(int(p) for p in m.groups()))
        if not windows:
            continue
        width, height, x, y = max(windows, key=lambda rect: rect[0] * rect[1])
        if width < 500 or height < 280:
            continue
        # Only evaluate coarse color diversity on this empty test display.
        pix = Gdk.pixbuf_get_from_window(root, max(x, 0), max(y, 0),
                                         min(width, 1366 - max(x, 0)),
                                         min(height, 768 - max(y, 0)))
        if not pix:
            continue
        data = pix.get_pixels()
        stride = pix.get_rowstride()
        channels = pix.get_n_channels()
        colors = {data[n:n+3] for row in range(0, pix.get_height(), 4)
                  for col in range(0, pix.get_width(), 4)
                  for n in (stride*row + col*channels,)}
        stable = stable + 1 if len(colors) >= 16 else 0
        if stable >= 4:
            print(f"PASS visible GTK window {width}x{height}, nonblank for 4 samples")
            return
    raise RuntimeError("No stable, nonblank RustDesk window")


def run(folder):
    require({p.name for p in Path("/sys/class/net").iterdir()} == {"lo"}, "Requires isolated networking")
    require(not any(os.getenv(k) for k in ("DISPLAY", "WAYLAND_DISPLAY", "PULSE_SERVER")),
            "Refusing an existing display or audio session")
    require(Path("/.dockerenv").exists() and os.getuid() != 0, "Requires a non-root disposable container")
    bundle = folder.resolve(strict=True)
    app = bundle / "rustdesk"
    with tempfile.TemporaryDirectory() as tmp:
        os.chdir(tmp)
        env = dict(PATH=os.defpath, HOME=tmp, XDG_RUNTIME_DIR=tmp,
                   XDG_SESSION_TYPE="x11", XDG_CONFIG_HOME=tmp + "/config",
                   LIBGL_ALWAYS_SOFTWARE="1", LANG="C.UTF-8", NO_AT_BRIDGE="1")
        result = sp.run([app, "--version"], env=env, capture_output=True, timeout=10, check=True)
        require(b"1.5.5" in result.stdout.splitlines(), "Unexpected RustDesk version")
        # This X server has its own temporary filesystem and only accepts local clients.
        with sp.Popen(["Xvfb", "-displayfd", "1", "-screen", "0", "1366x768x24", "-nolisten", "tcp"],
                      env=env, stdout=sp.PIPE, stderr=sp.DEVNULL) as xserver:
            try:
                name = xserver.stdout.readline().strip()
                require(name.isdigit(), "Could not start Xvfb")
                env["DISPLAY"] = os.environ["DISPLAY"] = ":" + name.decode("ascii")
                with sp.Popen(["dbus-run-session", "--", app, "--no-server"], env=env,
                              stdout=sp.DEVNULL, stderr=sp.DEVNULL, start_new_session=True) as proc:
                    try:
                        inspect_window(proc, env["DISPLAY"])
                    finally:
                        if proc.poll() is None:
                            os.killpg(proc.pid, 15)
                        try:
                            proc.wait(5)
                        except sp.TimeoutExpired:
                            os.killpg(proc.pid, 9)
            finally:
                xserver.terminate()
    print("PASS offline version, no user desktop, no public registration")


if __name__ == "__main__":
    run(Path(sys.argv[1]))

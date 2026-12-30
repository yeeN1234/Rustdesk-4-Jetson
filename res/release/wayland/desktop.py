"""Native Wayland startup on a headless disposable Sway, without Xwayland."""
from io import BytesIO
import json
import os
from pathlib import Path
import subprocess as sp
import sys
import time

from PIL import Image

import peer

HOME = Path("/tmp/home")
RUN = HOME / "run"


def require(value, why):
    if not value:
        raise RuntimeError(why)


def until(match, reason):
    deadline = time.monotonic() + 24
    while time.monotonic() < deadline:
        result = match()
        if result:
            return result
        time.sleep(.4)
    raise RuntimeError(reason)


def window(node, pid):
    if node.get("pid") == pid:
        return node
    for item in node.get("nodes", []) + node.get("floating_nodes", []):
        candidate = window(item, pid)
        if candidate:
            return candidate


def check(proc):
    require(proc.poll() is None, f"Process exited with code {proc.returncode}")
    tree = json.loads(sp.check_output(["swaymsg", "-t", "get_tree", "-r"], timeout=3))
    view = window(tree, proc.pid)
    if not view:
        return False
    require(view.get("shell") == "xdg_shell" and "rustdesk" in (view.get("app_id") or "").lower(),
            "Expected the native RustDesk Wayland shell")
    x, y, w, h = [view["rect"][a] for a in ("x", "y", "width", "height")]
    if w < 600 or h < 400:
        return False
    # No images or window labels leave the process.
    frame = sp.check_output(["grim", "-"], stderr=sp.DEVNULL, timeout=3)
    with Image.open(BytesIO(frame)) as im:
        require(im.size == ((1440, 900) if sys.argv[1] == "control" else (1366, 768)),
                "Unexpected size for the synthetic output")
        crop = im.crop((x + 10, y + 45, x + w - 10, y + h - 10))
        if crop.convert("RGB").getcolors(32) is None:
            return w, h
    return False


def control():
    def request(*args):
        sp.run(["swaymsg", "-q", *args], check=True, timeout=4)

    def picture():
        data = sp.check_output(["grim", "-t", "ppm", "-"], timeout=3)
        with Image.open(BytesIO(data)) as im:
            require(im.size == (1440, 900), "Unexpected controller display")
            pixels = im.convert("RGB").load()
        return im.width, im.height, lambda x, y: pixels[x, y]

    with sp.Popen(["/app/rustdesk", "--connect", f"127.0.0.1:{peer.PORT}", "--request-approval",
                   "--no-server"], stdout=sp.DEVNULL, stderr=sp.DEVNULL) as join:
        try:
            gnome = os.getenv("TEST_PEER") == "gnome"
            if gnome:
                until(lambda: peer.red(picture()[2](812, 405)), "No initial GNOME image")
                request("resize", "set", "width", "1434", "px", "height", "892", "px")
                request("move", "position", "0", "0")
                time.sleep(.6)
            size = (1366, 768) if gnome else (1024, 600)
            x, y = until(lambda: peer.view_origin(picture, size), "No remote image")

            if os.environ.get("TEST_RENDER") == "software":
                require(any("use texture render: false" in file.read_text(errors="replace").lower()
                            for file in HOME.rglob("*.log")), "Unable to verify the software rendering setting")

            def virtual_x(*args):
                return sp.check_output(["xdotool", *map(str, args)], env=dict(os.environ, DISPLAY=":94"),
                                       timeout=3).decode("utf-8")

            top = next(i for i in virtual_x("search", "--onlyvisible", "--name", ".*").split()
                       if "Width: 1440" in sp.check_output(["xwininfo", "-display", ":94", "-id", i], text=True))
            virtual_x("windowfocus", top)
            request("seat", "seat0", "cursor", "set", str(x + 350), str(y + 260))
            time.sleep(.2)
            for i, j in (peer.GNOME_TARGETS if gnome else peer.TARGETS):
                virtual_x("mousemove", "--window", top, x + i, y + j)
                time.sleep(.18)
                virtual_x("click", 1)
                peer.wait_until(lambda: peer.green(picture()[2](x + 554, y + 317)), "No click response", 4)
                virtual_x("key", "--delay", "110", "k")
                peer.wait_until(lambda: peer.red(picture()[2](x + 554, y + 317)), "No key response", 4)
            print("PASS native Wayland controller, 5 clicks, 5 keys, 10 frame changes")
        finally:
            join.kill()


def portal():
    from contextlib import ExitStack
    from select import select
    selector = HOME / ".config/xdg-desktop-portal-wlr/config"
    selector.parent.mkdir(parents=True)
    selector.write_text("[screencast]\nchooser_type=simple\nchooser_cmd=/bin/sh /tmp/select.sh\n")
    Path("/tmp/select.sh").write_text(
        "test -e /tmp/disposable-portal-test || exit 1\n"
        "echo call >>/tmp/calls\n"
        "if test -e /tmp/allow; then echo HEADLESS-1; fi\n")
    Path("/tmp/disposable-portal-test").touch()
    sp.run(["dbus-update-activation-environment", "WAYLAND_DISPLAY", "SWAYSOCK", "XDG_CURRENT_DESKTOP",
            "XDG_SESSION_TYPE", "XDG_CONFIG_HOME", "XDG_RUNTIME_DIR", "HOME"], check=True)
    with ExitStack() as stack:
        def start(*args):
            process = stack.enter_context(sp.Popen(args, stdout=sp.DEVNULL, stderr=sp.DEVNULL))
            stack.callback(process.kill)
            return process

        pw = start("pipewire")
        until(lambda: (RUN / "pipewire-0").is_socket(), "PipeWire not ready")
        wm = start("wireplumber")
        wlr = start("/usr/libexec/xdg-desktop-portal-wlr", "-l", "ERROR")
        time.sleep(.9)
        xdg = start("/usr/libexec/xdg-desktop-portal")
        time.sleep(1.4)
        for proc in [pw, wm, wlr, xdg]:
            require(proc.poll() is None, f"Failed to start {proc.args[0]}")
        call = ["/probe-rustdesk", "--server"]
        denied = sp.run(call, timeout=12, capture_output=True)
        if denied.returncode == 0 or not Path("/tmp/calls").is_file():
            raise RuntimeError("The portal did not ask for the test output")
        print("PASS declined synthetic output was not captured")

        Path("/tmp/allow").touch()
        def background(color):
            sp.run(["swaymsg", "output", "HEADLESS-1", "bg", "#" + color, "solid_color"], check=True,
                   stdout=sp.DEVNULL, stderr=sp.DEVNULL)
            time.sleep(.4)
            snap = sp.check_output(["grim", "-"], stderr=sp.DEVNULL, timeout=3)
            with Image.open(BytesIO(snap)) as im:
                require(im.getpixel((95, 80))[:3] == tuple(bytes.fromhex(color)), "background mismatch")

        background("c84025")
        with sp.Popen(call, stdout=sp.PIPE, stderr=sp.PIPE, bufsize=0) as proc:
            try:
                def line():
                    require(select([proc.stdout], [], [], 12)[0], "No frame available after timeout")
                    data = proc.stdout.readline().decode().strip()
                    return data

                require(line() == "ScreenCast connected", "ScreenCast failed")
                for i, color in enumerate(("c84025", "249b58", "3d6fe5")):
                    background("884411")
                    background(color)
                    require(line() == f"Matched {i + 1}", "Pixel mismatch")
                require(proc.wait(5) == 0, "Portal capture exited early")
                print("PASS native RustDesk scrap + XDG ScreenCast + PipeWire, 3 colors x 3 locations")
            finally:
                proc.kill()


def run():
    require(Path("/.dockerenv").exists() and os.getuid() == 2928 and os.getenv("HOME") == str(HOME)
            and os.getenv("XDG_RUNTIME_DIR") == str(RUN)
            and not any(os.getenv(k) for k in ("DISPLAY", "WAYLAND_DISPLAY", "PULSE_SERVER"))
            and set(os.listdir("/sys/class/net")) == {"lo"} and not list(RUN.glob("wayland-*"))
            and b"disposable virtual desktop" in Path("/usr/bin/loginctl").read_bytes(),
            "Use an isolated headless test image")
    config = HOME / ".config" / "rustdesk" / "RustDesk2.toml"
    config.parent.mkdir(parents=True)
    config.write_text("[options]\nstop-service = 'Y'\ncustom-rendezvous-server = '127.0.0.1:29990'\n"
                      "enable-lan-discovery = 'N'\nenable-audio = 'N'\nallow-auto-update = 'N'\n")
    if os.environ.get("TEST_RENDER") == "software":
        (config.parent / "RustDesk_local.toml").write_text("[options]\nuse-texture-render = 'N'\n")
    sway = HOME / "sway.conf"
    mode = sys.argv[1]
    require(mode in ("control", "startup", "portal"), "Unknown Wayland test")
    nested = os.environ.copy()
    parent = None
    if mode == "control":
        # Nested Sway gets an isolated pointer + keyboard from Xvfb. No
        # DISPLAY is given to RustDesk and Xwayland is disabled in Sway.
        sway.write_text('xwayland disable\noutput * mode 1440x900\ndefault_border none\n'
                        'for_window [shell="xdg_shell"] floating enable\n')
    else:
        sway.write_text("xwayland disable\noutput HEADLESS-1 mode 1366x768\ndefault_border none\n")
    sink = dict(stdout=sp.DEVNULL, stderr=sp.DEVNULL)
    if mode == "control":
        parent = sp.Popen(["Xvfb", ":94", "-screen", "0", "1600x1000x24", "-noreset", "-nolisten", "tcp"], **sink)
        until(lambda: Path("/tmp/.X11-unix/X94").exists(), "Private Xvfb unavailable")
        time.sleep(.6)
        nested.update(DISPLAY=":94", WLR_BACKENDS="x11")
    with sp.Popen(["sway", "-c", sway], env=nested, **sink) as desktop:
        try:
            def sockets():
                require(desktop.poll() is None, "Unable to start Sway")
                w = next((p for p in RUN.glob("wayland-*") if p.is_socket()), None)
                sock = next(RUN.glob("sway-ipc.*.sock"), None)
                if w and sock:
                    return w.name, str(sock)
            os.environ["WAYLAND_DISPLAY"], os.environ["SWAYSOCK"] = until(sockets, "No Wayland socket")
            if mode == "portal":
                time.sleep(1)
                portal()
                return
            sp.run(["dbus-update-activation-environment", "WAYLAND_DISPLAY", "SWAYSOCK"], check=True)
            with sp.Popen(["/app/rustdesk", "--no-server"], **sink) as app:
                try:
                    w, h = until(lambda: check(app), "No nonblank Wayland app window")
                    for _ in range(3):
                        time.sleep(.5)
                        require(check(app) == (w, h), "Unstable Wayland app window")
                    print(f"PASS native xdg_shell {w}x{h}, nonblank for 4 samples, no Xwayland")
                    if mode == "control":
                        control()
                finally:
                    app.kill()
        finally:
            desktop.kill()
            if parent:
                parent.kill()
                parent.wait(3)


if __name__ == "__main__":
    run()

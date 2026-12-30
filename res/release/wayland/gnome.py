"""ScreenCast and RemoteDesktop checks inside an empty Ubuntu 24.04 container."""
import os
import subprocess as sp
import sys
import time
from contextlib import ExitStack
from pathlib import Path
from select import select

from Xlib import X, display

HOME = Path("/tmp/home")
RUN = HOME / "run"
SHELL = os.getenv("TEST_GNOME") == "controller"
KWIN = SHELL and os.getenv("CONTROLLER") == "kwin"
DISPLAY_NUMBER = 85 if SHELL else 84
PRIVATE_X = f":{DISPLAY_NUMBER}"
SIZE = (1600, 1000) if SHELL else (1366, 768)
POINTS = [(125, 180), (376, 420), (640, 305), (860, 480), (1180, 645)]


def require(ok, reason):
    if not ok:
        raise RuntimeError(reason)


def until(fn, why, seconds=10):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        val = fn()
        if val:
            return val
        time.sleep(.08)
    raise RuntimeError(why)


def test_seat(lifetime):
    require(Path("/.dockerenv").is_file() and os.getuid() == 2928
            and set(os.listdir("/sys/class/net")) == {"lo"}
            and not any(os.environ.get(k) for k in ("DISPLAY", "WAYLAND_DISPLAY", "PULSE_SERVER"))
            and os.getenv("HOME") == str(HOME) and os.getenv("XDG_RUNTIME_DIR") == str(RUN)
            and not list(RUN.glob("wayland-*")) and not Path("/tmp/.X11-unix").exists()
            and b"disposable virtual desktop" in Path("/usr/bin/loginctl").read_bytes(),
            "Use an isolated compositor test image")

    def start(*cmd, **kw):
        proc = lifetime.enter_context(sp.Popen(cmd, **kw))
        lifetime.callback(proc.kill)
        return proc

    config = HOME / ".config/xdg-desktop-portal"
    config.mkdir(parents=True)
    (config / "portals.conf").write_text("[preferred]\ndefault=gnome;gtk\n"
                                         "org.freedesktop.impl.portal.ScreenCast=gnome\n")
    if KWIN:
        (config / "portals.conf").write_text("[preferred]\ndefault=kde\n")
    Path("/tmp/disposable-portal-test").touch()
    Path("/tmp/isolated-gnome-test").touch()
    parent_size = "1800x1100x24" if SHELL else "1600x1000x24"
    xvfb = start("Xvfb", PRIVATE_X, "-screen", "0", parent_size, "-noreset", "-nolisten", "tcp")
    until(lambda: Path(f"/tmp/.X11-unix/X{DISPLAY_NUMBER}").is_socket(), "Missing private X server")
    pipewire = start("pipewire")
    until(lambda: (RUN / "pipewire-0").is_socket(), "PipeWire did not start")
    manager = start("wireplumber")
    if KWIN:
        backend = dict(os.environ, DISPLAY=PRIVATE_X, QT_QPA_PLATFORM="xcb")
        compositor_process = start("kwin_wayland", "--x11-display", PRIVATE_X, "--width", str(SIZE[0]),
                       "--height", str(SIZE[1]), "--socket", "wayland-0", env=backend)
    else:
        compositor = "gnome-shell" if SHELL else "mutter"
        backend = dict(os.environ, DISPLAY=PRIVATE_X, GDK_BACKEND="x11",
                       MUTTER_DEBUG_DUMMY_MODE_SPECS=f"{SIZE[0]}x{SIZE[1]}")
        compositor_process = start(compositor, "--wayland", "--nested", "--no-x11", "--wayland-display=wayland-0",
                       env=backend)
    until(lambda: (RUN / "wayland-0").is_socket(), "Missing Wayland socket")
    os.environ["WAYLAND_DISPLAY"] = "wayland-0"
    sp.run(["dbus-update-activation-environment", "WAYLAND_DISPLAY", "XDG_CURRENT_DESKTOP",
            "XDG_SESSION_TYPE", "XDG_CONFIG_HOME", "XDG_RUNTIME_DIR", "HOME", "GDK_BACKEND"],
           check=True, timeout=5)
    parent = display.Display(PRIVATE_X)
    lifetime.callback(parent.close)
    root = parent.screen().root

    def monitor():
        for child in root.query_tree().children:
            g = child.get_geometry()
            if (child.get_attributes().map_state == X.IsViewable
                    and (g.x, g.y, g.width, g.height) == (0, 0, *SIZE)):
                return True

    until(monitor, "Expected test monitor at 100% scale")
    xdg = start("/usr/libexec/xdg-desktop-portal")
    time.sleep(2)
    require(all(p.poll() is None for p in [xvfb, pipewire, manager, compositor_process, xdg]), "Startup failed")
    return root, start


def pixel(root, x, y):
    # Read a single pixel of our own disposable X server. Never save a screenshot.
    return tuple(root.get_image(x, y, 1, 1, X.ZPixmap, 0xffffffff).data[:3][::-1])


def blue(root, x, y):
    r, g, b = pixel(root, x, y)
    return r < 110 and g >= 90 and b > 210


def xdo(*args):
    sp.run(["xdotool", *map(str, args)], env=dict(os.environ, DISPLAY=PRIVATE_X),
           check=True, timeout=4)


def click(x, y):
    xdo("mousemove", x, y)
    time.sleep(.12)
    xdo("click", 1)
    time.sleep(.28)


def choose(root, kind, deny):
    # Stock 46.2 chooser at a fixed resolution in a fresh C.UTF-8 test account.
    # ScreenCast shows "Remember this selection". RemoteDesktop has a separate
    # "Allow Remote Interaction" switch. Both tests must start from a fresh dialog.
    def ready():
        return blue(root, 950, 151) and blue(root, 582, 256) == (kind == "screen")

    until(ready, "Unexpected GNOME chooser")
    time.sleep(.35)
    require(ready(), "Unstable chooser")
    if deny:
        xdo("key", "Escape")
    else:
        if kind == "screen":
            click(589, 261)
            require(not blue(root, 582, 256), "Could not clear the persistent grant")
        else:
            require(not blue(root, 925, 239), "Unexpected active input switch")
            if kind == "control":
                click(940, 239)
                require(blue(root, 925, 239), "Could not enable test input")
        click(963, 157)
    until(lambda: not blue(root, 950, 151), "Chooser remained open")


def verify(root, proc, kind, *, virtual=False):
    import gi
    gi.require_version("Gdk", "3.0")
    gi.require_version("Gtk", "3.0")
    from gi.repository import Gdk, Gtk

    def expect(line):
        require(select([proc.stdout], [], [], 38 if virtual else 11)[0], "Probe timed out")
        require(proc.stdout.readline().decode().strip() == line, "Missing " + line)

    def notify(message):
        proc.stdin.write((message + "\n").encode())
        proc.stdin.flush()

    def events():
        while Gtk.events_pending():
            Gtk.main_iteration_do(False)

    def wait_for(items, count):
        def ready():
            events()
            return len(items) >= count
        until(ready, "Missing test event", 12 if virtual else 4)
        require(len(items) == count, "Duplicate input")

    expect(("ScreenCast" if kind == "screen" else "RemoteDesktop") + " connected")
    app = Gtk.Window(title="Temporary test surface")
    app.set_decorated(False)
    app.fullscreen()
    theme = Gtk.CssProvider()
    app.get_style_context().add_provider(theme, Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION)
    points, keys = [], []
    app.add_events(Gdk.EventMask.BUTTON_PRESS_MASK | Gdk.EventMask.KEY_PRESS_MASK)
    app.connect("button-press-event", lambda _, e: points.append((e.x, e.y, int(e.button))) or True)
    app.connect("key-press-event", lambda _, e: keys.append(int(e.keyval)) or True)
    app.show_all()

    def color(value):
        theme.load_from_data(("window {background-color: #" + value + "; background-image: none;}").encode())
        app.queue_draw()
        for _ in range(66 if virtual else 40):
            events()
            time.sleep(.014)
        if virtual:
            # KWin has no nested X11 monitor. The Rust probe still checks
            # the actual PipeWire pixels in all three locations.
            require(app.get_mapped(), "Missing test surface")
            return
        for x, y in [(95, 80), (900, 610), (1230, 700)]:
            require(pixel(root, x, y) == tuple(bytes.fromhex(value)), "GTK color mismatch")

    for i, value in enumerate(("c84025", "249b58", "3d6fe5")):
        color("884411")
        color(value)
        expect(f"Matched {i + 1}")
    if kind == "control":
        for i, (x, y) in enumerate(POINTS, start=1):
            notify("target-ready")
            wait_for(points, i)
            require(points[-1] == (x, y, 1), "Unexpected click location or button")
            notify("clicked")
            wait_for(keys, i)
            require(keys[-1] == 107, "Unexpected key")
            notify("keyed")
        expect("Input complete")
    if kind == "view":
        notify("view-only")
        expect("View-only requests sent")
        color("bbaa55")
        require(not keys and not points, "Received input without interaction permission")
    notify("close")
    expect("Portal closed")
    color("aa7744")
    notify("changed")
    color("770099")
    expect("No new frame")
    events()
    count = len(POINTS) if kind == "control" else 0
    require(len(points) == len(keys) == count, "Extra input after closing")
    require(proc.wait(5) == 0, "Portal probe failed")
    backend = "KWin" if virtual else "GNOME"
    print(f"PASS {backend} {kind}, 3 colors x 3 locations, {count} clicks, {count} keys, closed")


def run(kind):
    with ExitStack() as lifetime:
        root, start = test_seat(lifetime)
        mode = {"screen": "--server", "control": "--remote-test", "view": "--view-only-test"}[kind]
        denied = start("/probe-rustdesk", mode, stdout=sp.PIPE, stderr=sp.PIPE)
        choose(root, kind, True)
        output, error = denied.communicate(timeout=8)
        require(denied.returncode and not output and b"wl-stage:start:declined" in error,
                "Expected explicit denial with no capture")
        print(f"PASS GNOME {kind} denied")
        proc = start("/probe-rustdesk", mode, stdin=sp.PIPE, stdout=sp.PIPE, bufsize=0)
        choose(root, kind, False)
        verify(root, proc, kind)


if __name__ == "__main__":
    run(sys.argv[1])

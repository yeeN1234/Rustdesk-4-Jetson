"""Run one role of a local RustDesk session on a private Wayland display."""
from contextlib import ExitStack
from pathlib import Path
import os
import subprocess as sp
import time

from Xlib import X

import gnome
import peer

QUIET = dict(stdout=sp.DEVNULL, stderr=sp.DEVNULL)


def host(root, start):
    import gi
    gi.require_version("Gtk", "3.0")
    from gi.repository import Gtk, Gdk

    peer.configure(True)
    # Portable mode selects the RemoteDesktop portal for both input and video.
    app = start(peer.APP, **QUIET)
    gnome.until(lambda: "0A" in peer.server_states(), "No isolated listener", 16)
    Path("/tmp/ready").touch()
    gnome.until(lambda: "01" in peer.server_states(), "No test connection", 30)
    # Verify the blue Accept button at the bottom of this test image's
    # connection manager. Only this single loopback connection can reach it.
    time.sleep(2)
    gnome.until(lambda: all(gnome.pixel(root, i, 452) == (0, 113, 255) for i in (25, 35, 130, 135)),
                "Unexpected connection manager layout")
    gnome.require(peer.server_states().count("01") == 1, "Expected one test connection")
    gnome.click(79, 459)
    time.sleep(1)
    gnome.choose(root, "control", False)
    time.sleep(.9)
    gnome.require(app.poll() is None and "01" in peer.server_states(), "Connection ended early")
    surface = Gtk.Window(title="Test interaction")
    surface.set_decorated(False)
    surface.fullscreen()
    theme = Gtk.CssProvider()
    surface.get_style_context().add_provider(theme, Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION)
    clicks = []
    keys = []

    def color(value):
        theme.load_from_data(("window {background-color: #" + value + "; background-image:none;}").encode())
        surface.queue_draw()

    def mouse(_, event):
        clicks.append((event.x, event.y, event.button))
        color("249b58")
        return True

    def key(_, event):
        if event.keyval == 107:
            keys.append(event.keyval)
            color("c84025")
        return True

    surface.add_events(Gdk.EventMask.BUTTON_PRESS_MASK | Gdk.EventMask.KEY_PRESS_MASK)
    surface.connect("button-press-event", mouse)
    surface.connect("key-press-event", key)
    color("c84025")
    surface.show_all()

    def events():
        while Gtk.events_pending():
            Gtk.main_iteration_do(False)

    def visible():
        events()
        return peer.red(gnome.pixel(root, 655, 512))

    gnome.until(visible, "GTK test surface unavailable")
    Path("/tmp/approved").touch()
    end = time.monotonic() + 82
    while time.monotonic() < end and "01" in peer.server_states():
        events()
        time.sleep(.025)
    events()
    gnome.require("01" not in peer.server_states() and "0A" in peer.server_states(), "Not disconnected")
    repeats = 4 if os.environ["CONTROLLER"] == "x11" else 1
    count = len(gnome.POINTS)
    gnome.require(len(keys) == len(clicks) == repeats * count, "Wrong number of events")
    for batch in range(repeats):
        coords = clicks[batch * count: (batch + 1) * count]
        deltas = [(x - u, y - v) for (x, y, _), (u, v) in zip(coords, gnome.POINTS)]
        err_x = max(abs(dx) for dx, _ in deltas)
        err_y = max(abs(dy) for _, dy in deltas)
        gnome.require(all(button == 1 for _, _, button in coords), "Wrong button")
        print(f"Measured batch {batch + 1} max error {err_x:g} x {err_y:g} px")
        gnome.require(max(err_x, err_y) <= 1, "Unexpected pointer error")
    print(f"PASS 1366x768 Wayland host, {len(keys)} keys and clicks, disconnected")


def controller(root, start):
    peer.configure(False)
    gnome.xdo("mousemove", 700, 320)
    gnome.xdo("key", "Escape")
    # A newly created nested Shell may drop *all* pointer motion until its
    # first button event. Exercise the cold path separately. Activate only on
    # the empty local test desktop, before starting the remote client.
    if os.getenv("TEST_FIRST_CLICK") != "cold":
        time.sleep(.6)
        gnome.click(700, 320)
        time.sleep(.55)
    app = start(peer.APP, "--no-server", **QUIET)
    time.sleep(1.8)
    start(peer.APP, "--connect", f"127.0.0.1:{peer.PORT}", "--request-approval", "--no-server", **QUIET)
    gnome.until(lambda: "01" in peer.server_states(), "Connection not established", 20)
    time.sleep(7.5)
    # Dismiss the startup overview when running the disposable GNOME Shell.
    gnome.xdo("key", "Escape")
    time.sleep(1.2)
    gnome.require(any("use texture render: false" in f.read_text(errors="replace").lower()
                      for f in peer.HOME.rglob("*.log")), "Cannot verify software rendering")
    if gnome.KWIN:
        # KWin can focus the main window above the remote window. Check the
        # video edges before maximizing via the Flutter window's title bar.
        gnome.until(lambda: all(peer.red(gnome.pixel(root, x, 400)) for x in (190, 1410)),
                    "Missing edges of remote image")
        gnome.xdo("mousemove", 1160, 151)
        time.sleep(.35)
        gnome.xdo("click", "--repeat", 2, "--delay", 95, 1)
    else:
        gnome.until(lambda: peer.red(gnome.pixel(root, 812, 405)), "Missing initial remote image")
        gnome.xdo("key", "alt+F10")
    time.sleep(1)

    def picture():
        gnome.require(app.poll() is None, "Controller closed")
        w, h = gnome.SIZE
        data = root.get_image(0, 0, w, h, X.ZPixmap, 0xffffffff).data

        def sample(x, y):
            i = 4 * (w * y + x)
            return data[i:i + 3][::-1]
        return w, h, sample

    x, y = gnome.until(lambda: peer.view_origin(picture, (1366, 768)), "No 1:1 target")
    gnome.xdo("mousemove", x + 402, y + 425)
    time.sleep(.3)
    for i, j in gnome.POINTS:
        gnome.click(x + i, y + j)
        gnome.until(lambda: peer.green(gnome.pixel(root, x + 505, y + 420)), "Missing click", 5)
        gnome.xdo("key", "k")
        gnome.until(lambda: peer.red(gnome.pixel(root, x + 505, y + 420)), "Missing key", 5)
    print("PASS", "KWin" if gnome.KWIN else "GNOME Shell", "controller, 10 frame changes")


if __name__ == "__main__":
    with ExitStack() as lifetime:
        try:
            role = controller if gnome.SHELL else host
            role(*gnome.test_seat(lifetime))
        except Exception:
            import traceback
            traceback.print_exc()
            Path("/tmp/failed").touch()
            time.sleep(6)
            raise SystemExit(1)
        Path("/tmp/done").touch()
        time.sleep(6)

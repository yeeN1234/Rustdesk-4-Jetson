"""RemoteDesktop and RustDesk tests for the disposable KWin 6 guest only."""

import os
import subprocess as sp
import time
from contextlib import ExitStack
from pathlib import Path

import dbus
import peer
import pyatspi
from gi.repository import Atspi, GLib
from gnome import HOME, POINTS, RUN, SIZE, require, until, verify


def seat(lifetime):
    require(
        Path("/.synthetic-rd-kde-test").is_file()
        and b"rd.synthetic.kde=1" in Path("/proc/cmdline").read_bytes()
        and os.getuid() == 2928
        and set(os.listdir("/sys/class/net")) == {"lo"}
        and not any(os.environ.get(k) for k in ("DISPLAY", "WAYLAND_DISPLAY", "PULSE_SERVER"))
        and os.getenv("HOME") == str(HOME)
        and os.getenv("XDG_RUNTIME_DIR") == str(RUN)
        and not list(RUN.glob("wayland-*"))
        and not Path("/tmp/.X11-unix").exists()
        and b"disposable virtual desktop" in Path("/usr/bin/loginctl").read_bytes()
        and all("/vgem/" in str(Path("/sys/class/drm", n).resolve()) for n in ("card0", "renderD128")),
        "Use an isolated KWin test image",
    )

    def start(*cmd, **kw):
        proc = lifetime.enter_context(sp.Popen(cmd, **kw))
        lifetime.callback(proc.kill)
        return proc

    config = HOME / ".config/xdg-desktop-portal"
    config.mkdir(parents=True)
    (config / "portals.conf").write_text("[preferred]\ndefault=kde\n")
    Path("/tmp/disposable-portal-test").touch()
    sp.run(
        ["kbuildsycoca6", "--noincremental"],
        env=dict(os.environ, QT_QPA_PLATFORM="offscreen"),
        timeout=45,
        check=True,
    )
    xvfb = start("Xvfb", ":84", "-screen", "0", "1600x1000x24", "-noreset", "-nolisten", "tcp")
    until(lambda: Path("/tmp/.X11-unix/X84").is_socket(), "Missing private X server", 35)
    pw = start("pipewire")
    until(lambda: (RUN / "pipewire-0").is_socket(), "Missing PipeWire", 35)
    manager = start("wireplumber")
    os.environ["WAYLAND_DISPLAY"] = "wayland-0"
    sp.run(
        [
            "dbus-update-activation-environment",
            "WAYLAND_DISPLAY",
            "XDG_CURRENT_DESKTOP",
            "XDG_SESSION_TYPE",
            "XDG_CONFIG_HOME",
            "XDG_RUNTIME_DIR",
            "HOME",
            "GDK_BACKEND",
        ],
        check=True,
        timeout=22,
    )
    compositor = start(
        "kwin_wayland",
        "--virtual",
        "--width",
        str(SIZE[0]),
        "--height",
        str(SIZE[1]),
        "--socket",
        "wayland-0",
        env=dict(os.environ, DISPLAY=":84", QT_QPA_PLATFORM="xcb"),
    )
    until(lambda: (RUN / "wayland-0").is_socket(), "Missing guest Wayland socket", 35)
    time.sleep(1)
    session = dbus.SessionBus()
    if not session.name_has_owner("org.freedesktop.portal.Desktop"):
        session.start_service_by_name("org.freedesktop.portal.Desktop")
    time.sleep(2)
    require(all(p.poll() is None for p in (pw, manager, xvfb, compositor)), "Guest startup failed")
    remote = session.get_object("org.kde.KWin", "/KWin")
    support = remote.supportInformation(dbus_interface="org.kde.KWin")
    require("Compositing Type: OpenGL" in support and "llvmpipe" in support, "Missing VM OpenGL")
    return start


def walk(item, depth=0):
    if depth > 12 or not item:
        return
    yield item
    for ix in range(min(item.childCount, 64)):
        yield from walk(item.getChildAtIndex(ix), depth + 1)


def permission(desktop, deny, app=False):
    def dialog():
        try:
            apps = [w for w in desktop if w and w.name == "xdg-desktop-portal-kde"]
            if not apps:
                return False
            windows = [
                w
                for portal in apps
                for w in portal
                if w
                and w.getRoleName() == "frame"
                and w.name == "Remote control requested"
                and w.getState().contains(pyatspi.STATE_SHOWING)
            ]
            if len(windows) != 1:
                return False
            return windows[0]
        except GLib.Error:
            return False

    def find_dialog():
        ok = dialog()
        if ok:
            return ok
        if app and not deny and not peer.server_states().count("01"):
            raise RuntimeError("Connection ended during portal authorization")

        time.sleep(0.8)

    frame = until(find_dialog, "Missing temporary VM permission dialog", 46)
    time.sleep(0.6)

    def get_nodes():

        try:
            nodes = list(walk(frame))
            buttons = [n for n in nodes if n.getRoleName() == "button" and n.name in ("Cancel", "Share")]
            if len(buttons) == 2 and all(
                n.getState().contains(pyatspi.STATE_SENSITIVE)
                and n.getState().contains(pyatspi.STATE_SHOWING)
                for n in buttons
            ):
                return nodes

        except GLib.Error:
            pass
        time.sleep(0.3)
        return None

    nodes = until(get_nodes, "Controls not accessible", 16)

    def get_one(role, name):
        result = [n for n in nodes if n.getRoleName() == role and n.name == name]
        require(
            len(result) == 1
            and result[0].getState().contains(pyatspi.STATE_SENSITIVE)
            and result[0].getState().contains(pyatspi.STATE_SHOWING),
            "Unknown choice " + name,
        )
        return result[0]

    def action(node, name):
        acc = node.queryAction()
        target = [i for i in range(acc.nActions) if acc.getName(i) == name]
        require(len(target) == 1 and acc.doAction(target[0]), "Cannot " + name)

    cancel = get_one("button", "Cancel")
    share = get_one("button", "Share")
    if deny:
        action(cancel, "Press")
    else:
        opts = [
            n
            for n in nodes
            if n.getRoleName() == "check box"
            and n.name == "Allow restoring on future sessions"
            and n.getState().contains(pyatspi.STATE_SHOWING)
        ]
        require(len(opts) <= 1, "Multiple restore choices")
        if opts:
            opt = opts[0]
            if opt.getState().contains(pyatspi.STATE_CHECKED):
                action(opt, "Toggle")
                time.sleep(0.7)
            require(not opt.getState().contains(pyatspi.STATE_CHECKED), "Persistent grant")
        action(share, "Press")
    until(lambda: not dialog(), "Dialog remained open", 12)


def run_application(start, desktop):
    peer.configure(True)
    app = start(peer.APP, stdout=sp.DEVNULL, stderr=sp.DEVNULL)

    def listening():
        require(app.poll() is None, "KWin host app stopped")
        return "0A" in peer.server_states()

    until(listening, "No isolated listener", 85)
    print("LAB KWin service ready")

    def host_main():
        try:
            for program in desktop:
                if program and "rustdesk" in (program.name or "").lower():
                    # A TCP listener can exist before the Flutter view is ready.
                    if any(item.getRoleName() == "panel" and item.name for item in walk(program)):
                        return True
        except GLib.Error:
            pass
        time.sleep(0.5)
        return False

    until(host_main, "No host UI", 47)
    print("LAB KWin main ready")
    Path("/tmp/start-ui").touch()
    until(lambda: "01" in peer.server_states(), "Missing connection", 138)
    print("LAB KWin isolated connection")

    def accept_connection():
        context = GLib.MainContext.default()
        for _ in range(24):
            if not context.iteration(False):
                break
        if peer.server_states().count("01") != 1 or app.poll() is not None:
            time.sleep(2)
            return False
        # AT-SPI registers unrelated services at different times. Wait for
        # the one complete prompt on this isolated test seat, not an app count.
        matches = []
        try:
            for program in reversed(list(desktop)):
                if not program or "rustdesk" not in (program.name or "").lower():
                    continue
                nodes = [n for n in walk(program) if n.getRoleName() in ("panel", "push button")]
                ready = [n for n in nodes if (n.name or "").lower() == "accept"]
                cancel = sum((n.name or "").lower() == "cancel" for n in nodes)
                require(len(ready) <= 1, "Multiple test prompts")
                if not ready:
                    continue
                if cancel == 0:
                    return False
                require(cancel == 1, "Unknown request")
                matches.append(ready[0])
            if not matches:
                time.sleep(0.5)
                return False
            require(len(matches) == 1, "Multiple test prompts")
            actions = matches[0].queryAction()
            names = [(actions.getName(i) or "").lower() for i in range(actions.nActions)]
        except GLib.Error:
            return False
        primary = [i for i, name in enumerate(names) if name in ("tap", "press", "activate", "click")]
        if not primary or peer.server_states().count("01") != 1:
            return False
        require(len(primary) == 1 and actions.doAction(primary[0]), "No accessible accept")
        return True

    # Give the separate prompt process time to build its accessibility tree.
    time.sleep(12)
    until(accept_connection, "No approval button", 78)
    print("LAB RustDesk permission granted")
    permission(desktop, False, app=True)
    print("LAB KWin permission granted")
    import gi

    gi.require_version("Gdk", "3.0")
    gi.require_version("Gtk", "3.0")
    from gi.repository import Gdk, Gtk

    surface = Gtk.Window(title="Local color test")
    surface.set_decorated(False)
    surface.fullscreen()
    theme = Gtk.CssProvider()
    surface.get_style_context().add_provider(theme, Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION)
    clicks, order = [], []

    def color(value):
        theme.load_from_data(("window{background-color:#" + value + ";background-image:none;}").encode())
        surface.queue_draw()

    def mouse(_, event):
        clicks.append((event.x, event.y, event.button))
        order.append('click')
        color("249b58")
        print("LAB host click", len(clicks), int(event.x), int(event.y))
        return True

    def key(_, event):
        if event.keyval == 107:
            # Count only the fixed synthetic test key. A second press before
            # release is a failed trial, even if the screen still changes.
            order.append("down")
            color("c84025")
            print("LAB host key", order.count("down"), "step", len(order))
        return True

    def release(_, event):
        if event.keyval == 107:
            order.append("up")
            print("LAB host key release", order.count("up"), "step", len(order))
        return True

    surface.add_events(
        Gdk.EventMask.BUTTON_PRESS_MASK | Gdk.EventMask.KEY_PRESS_MASK | Gdk.EventMask.KEY_RELEASE_MASK
    )
    surface.connect("button-press-event", mouse)
    surface.connect("key-press-event", key)
    surface.connect("key-release-event", release)
    color("c84025")
    surface.show_all()

    def events():
        while Gtk.events_pending():
            Gtk.main_iteration_do(False)

    def mapped():
        events()
        return surface.get_mapped() and tuple(surface.get_size()) == tuple(SIZE)

    until(mapped, "Missing full-screen surface", 25)
    print("LAB KWin test surface", *surface.get_size(), "active", surface.is_active())
    require(app.poll() is None and "01" in peer.server_states(), "App disconnected before test")

    Path("/tmp/approved").touch()
    deadline = time.monotonic() + 540
    last = time.monotonic()
    while time.monotonic() < deadline and "01" in peer.server_states() and not Path("/tmp/aborted").exists():
        events()
        if time.monotonic() - last > 3:
            if len(clicks) > order.count("down"):
                color("249b58" if int(last) % 2 else "209450")
            else:
                color("cf4027" if int(last) % 2 else "c84025")
            last = time.monotonic()
        time.sleep(0.04)
    events()
    print("LAB KWin input counts", len(clicks), order.count("down"), order.count("up"))
    print("LAB KWin established =", "01" in peer.server_states(), "listening =", "0A" in peer.server_states())

    until(
        lambda: Path("/tmp/confirmed").exists() or Path("/tmp/aborted").exists(),
        "No controller acknowledgment",
        18,
    )
    require(Path("/tmp/confirmed").exists(), "Missing controller acknowledgment")
    require(not Path("/tmp/aborted").exists(), "Failed controller")
    require(order == ["click", "down", "up"] * 5, "Unexpected guest input order")
    require(all(button == 1 for x, y, button in clicks), "Wrong count")
    err = max(max(abs(x - tx), abs(y - ty)) for (x, y, _), (tx, ty) in zip(clicks, POINTS))
    require(err <= 1, "Unexpected pointer error")
    require("01" not in peer.server_states() and "0A" in peer.server_states(), "Not closed")
    print("PASS X11 to KWin VM, 5 mouse/key sequences, maximum coordinate error", err, "px, disconnected")


def main():
    with ExitStack() as lifetime:
        start = seat(lifetime)
        if hasattr(Atspi, "set_timeout"):
            Atspi.set_timeout(11000, 18000)
        desktop = pyatspi.Registry.getDesktop(0)
        denied = start("/probe-rustdesk", "--remote-test", stdout=sp.PIPE, stderr=sp.PIPE)
        permission(desktop, True)
        out, err = denied.communicate(timeout=25)
        require(denied.returncode and not out and b"wl-stage:start:declined" in err, "Expected refusal")
        print("PASS KWin 6 cancel")
        time.sleep(1)
        if Path(peer.APP).is_file():
            run_application(start, desktop)
        else:
            proc = start("/probe-rustdesk", "--remote-test", stdin=sp.PIPE, stdout=sp.PIPE, bufsize=0)
            permission(desktop, False)
            verify(None, proc, "control", virtual=True)


if __name__ == "__main__":
    try:
        main()
    except Exception as error:
        print("LAB KWin stopped in", type(error).__name__)
        if str(error) in {"No host UI", "Missing full-screen surface", "No approval button", "Multiple test prompts", "Unknown request",
                          "No accessible accept", "Unexpected guest input order", "Wrong count",
                          "No controller acknowledgment", "Missing controller acknowledgment",
                          "Missing temporary VM permission dialog", "Not closed"}:
            print("LAB KWin reason", str(error))
        raise

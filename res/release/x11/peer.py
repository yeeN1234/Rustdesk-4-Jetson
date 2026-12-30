"""One endpoint of the isolated X11 desktop test. Only run via run.sh."""
from pathlib import Path
import os
import subprocess
import sys
import time

HOME = Path("/tmp/home")
APP = "/app/rustdesk"
PORT = 22118
HOST = os.getenv("DISPLAY") == ":91"
TARGETS = ((125, 180), (376, 420), (640, 305), (860, 480), (325, 320))
GNOME_TARGETS = (*TARGETS[:4], (1180, 645))
MOUSE = Path("/tmp/points")
KEYS = Path("/tmp/keys")


def require(ok, reason):
    if not ok:
        raise RuntimeError(reason)


def wait_until(match, reason, seconds=15):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        result = match()
        if result:
            return result
        time.sleep(.12)
    raise RuntimeError(reason)


def read(*args):
    return subprocess.run([str(a) for a in args], stdout=subprocess.PIPE,
                          stderr=subprocess.DEVNULL, timeout=5, text=True).stdout.strip()


def xdo(*args):
    return read("xdotool", *args)


def server_states():
    states = []
    for filename in ("/proc/net/tcp", "/proc/net/tcp6"):
        if Path(filename).exists():
            for line in Path(filename).read_text().splitlines()[1:]:
                row = line.split()
                if row[1].endswith(f":{PORT:X}"):
                    states.append(row[3])
    return states


def windows():
    # Do not read window titles. Only these two test desktops exist.
    visible = []
    for wid in xdo("search", "--onlyvisible", "--class", "rustdesk").split():
        lines = xdo("getwindowgeometry", "--shell", wid).splitlines()
        info = dict(line.split("=", 1) for line in lines if "=" in line)
        if info:
            box = tuple(int(info[k]) for k in ("X", "Y", "WIDTH", "HEIGHT"))
            if box[2] > 80 and box[3] > 40:
                visible.append((wid, box))
    return visible


def screen():
    import gi
    gi.require_version("Gdk", "3.0")
    from gi.repository import Gdk
    root = Gdk.get_default_root_window()
    w, h = root.get_width(), root.get_height()
    require((w, h) == ((1024, 600) if HOST else (1440, 900)), "Unexpected virtual display")
    picture = Gdk.pixbuf_get_from_window(root, 0, 0, w, h)
    data = picture.get_pixels()
    channels, stride = picture.get_n_channels(), picture.get_rowstride()

    def pixel(x, y):
        k = y * stride + x * channels
        return data[k:k + 3]
    return w, h, pixel


def approve_test_request():
    # The guest has one visible window at this stage. Only the bottom-left
    # blue Accept button on its connection manager is a valid target.
    require(HOST, "Wrong test role")
    if "01" not in server_states():
        return False
    for wid, (x, y, a, b) in windows():
        if not (270 <= a <= 365 and 310 <= b <= 580):
            continue
        w, h, pixel = screen()
        rows = []
        for j in range(max(y + b - 100, 0), min(h, y + b)):
            points = [i for i in range(max(0, x + 10), min(w, x + a // 2))
                      if pixel(i, j) == b"\x00\x71\xff"]
            if len(points) >= 60:
                rows.append(((min(points) + max(points)) // 2, j))
        if len(rows) >= 12:
            i, j = rows[len(rows) // 2]
            xdo("windowactivate", "--sync", wid)
            xdo("mousemove", i, j)
            time.sleep(.15)
            xdo("click", 1)
            return True
    return False


def draw_target():
    # A full-screen X11 test surface changes color only after receiving input.
    require(HOST, "Wrong test role")
    from Xlib import X, XK, display
    d = display.Display()
    s = d.screen()
    win = s.root.create_window(0, 0, 1024, 600, 0, s.root_depth, X.InputOutput, X.CopyFromParent,
                               background_pixel=0xc84025, override_redirect=True,
                               event_mask=X.ButtonPressMask | X.KeyPressMask)
    win.map()
    d.sync()
    win.set_input_focus(X.RevertToParent, X.CurrentTime)
    d.sync()
    key = d.keysym_to_keycode(XK.string_to_keysym("k"))
    while True:
        event = d.next_event()
        if event.type == X.ButtonPress and event.detail == 1:
            with MOUSE.open("a") as f:
                f.write(f"{int(event.event_x)} {int(event.event_y)}\n")
            color = 0x249b58
        elif event.type == X.KeyPress and event.detail == key:
            with KEYS.open("a") as f:
                f.write("k")
            color = 0xc84025
        else:
            continue
        win.change_attributes(background_pixel=color)
        win.clear_area()
        d.sync()


def red(rgb):
    r, g, b = rgb
    return r > 155 and g < 105 and b < 80


def green(rgb):
    r, g, b = rgb
    return r < 85 and g > 135 and b < 130


def view_origin(picture=screen, size=(1024, 600)):
    # Locate both edges at single-pixel resolution, independent of the
    # compositor's title bar and focus order. A small overlay is acceptable.
    w, h, px = picture()
    horizontal = [i for i in range(w) if red(px(i, h // 2))]
    vertical = [j for j in range(h) if red(px(w // 3, j))]
    if len(horizontal) < size[0] - 84 or len(vertical) < size[1] - 60:
        return None
    if (abs(horizontal[-1] - horizontal[0] + 1 - size[0]) > 2
            or abs(vertical[-1] - vertical[0] + 1 - size[1]) > 2):
        return None
    return horizontal[0], vertical[0]


def control():
    require(not HOST, "Wrong test role")

    if os.environ.get("TEST_RENDER") == "software":
        require(any("use texture render: false" in file.read_text(errors="replace").lower()
                    for file in HOME.rglob("*.log")), "Unable to verify the software rendering setting")

    def remote():
        return next((wid for wid, box in windows() if box[2] >= 1024 and box[3] >= 600), None)

    xdo("windowactivate", "--sync", wait_until(remote, "No remote session window"))
    try:
        x, y = wait_until(view_origin, "No 1:1 test image on the controller")
    except RuntimeError:
        w, h, px = screen()
        print("Visible window boxes", [box for _, box in windows()], "session", "01" in server_states())
        print("Red spans", [sum(red(px(i, j)) for i in range(w)) for j in range(0, h, 100)],
              [sum(red(px(i, j)) for j in range(h)) for i in range(0, w, 100)])
        raise
    for i, j in TARGETS:
        xdo("mousemove", "--sync", x + i, y + j)
        time.sleep(.15)
        xdo("click", 1)
        wait_until(lambda: green(screen()[2](x + 554, y + 317)), "No frame after click", 5)
        xdo("key", "--clearmodifiers", "k")
        wait_until(lambda: red(screen()[2](x + 554, y + 317)), "No frame after key", 5)
    print("PASS 1024x600 at 1:1, 10 frame changes")


def geometry():
    # A 1366 x 768 GNOME desktop fits inside all four even/odd viewport combinations.
    require(not HOST and os.environ.get("TEST_RENDER") == "software", "Expected software client")
    require(any("use texture render: false" in f.read_text(errors="replace").lower()
                for f in HOME.rglob("*.log")), "Unable to verify software rendering")
    wid = next(i for i, box in windows() if box[2] > 1100)
    xdo("windowactivate", "--sync", wid)
    for width, height in [(1435, 892), (1434, 891), (1435, 891), (1434, 892)]:
        xdo("windowmove", wid, 1, 1)
        xdo("windowsize", wid, width, height)
        time.sleep(.8)
        require((wid, (1, 1, width, height)) in windows(), "Window dimensions changed")
        origin = wait_until(lambda: view_origin(size=(1366, 768)), "No 1:1 GNOME target")
        for i, j in GNOME_TARGETS:
            xdo("mousemove", "--sync", origin[0] + i, origin[1] + j)
            time.sleep(.2)
            xdo("click", 1)
            wait_until(lambda: green(screen()[2](665, 532)), "No GNOME click response", 5)
            xdo("key", "--clearmodifiers", "k")
            wait_until(lambda: red(screen()[2](665, 532)), "No GNOME key response", 5)
    print("PASS X11 to Wayland, 4 window sizes and 40 frame changes")


def confirm_input():
    require(HOST, "Wrong test role")
    received = [tuple(map(int, line.split())) for line in MOUSE.read_text().splitlines()]
    require(len(received) == len(TARGETS) and KEYS.read_text() == "k" * len(TARGETS),
            "Unexpected number of input events")
    error = max(abs(a - b) for actual, target in zip(received, TARGETS) for a, b in zip(actual, target))
    require(error <= 2, "Unexpected X11 coordinate error")
    print(f"PASS {len(TARGETS)} clicks and keys, maximum coordinate error {error} px")


def configure(host):
    profile = HOME / ".config" / "rustdesk"
    profile.mkdir(mode=0o700, parents=True, exist_ok=True)
    settings = ["[options]", "custom-rendezvous-server = '127.0.0.1:29990'",
                "enable-audio = 'N'", "enable-lan-discovery = 'N'", "enable-file-transfer = 'N'",
                "enable-clipboard = 'N'", "enable-tunnel = 'N'", "enable-terminal = 'N'",
                "allow-auto-update = 'N'"]
    if not host and os.environ.get("TEST_RENDER") == "software":
        (profile / "RustDesk_local.toml").write_text("[options]\nuse-texture-render = 'N'\n")
    if host:
        settings.extend(["direct-server = 'Y'", f"direct-access-port = '{PORT}'", "approve-mode = 'click'"])
    else:
        settings.append("stop-service = 'Y'")
    (profile / "RustDesk2.toml").write_text("\n".join(settings) + "\n")


def start():
    configure(HOST)

    def launch(*args):
        return subprocess.Popen(args, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

    dims = "1024x600x24" if HOST else "1440x900x24"
    launch("Xvfb", os.environ["DISPLAY"], "-screen", "0", dims, "-nolisten", "tcp", "-noreset")
    wait_until(lambda: read("xwininfo", "-root"), "Xvfb could not start")
    launch("openbox", "--sm-disable")
    time.sleep(.5)
    if HOST:
        session = launch(APP, "--server")
        wait_until(lambda: "0A" in server_states(), "No test listener")
    else:
        session = launch(APP, "--no-server")
        wait_until(windows, "No client window")
        time.sleep(1)
        launch(APP, "--connect", f"127.0.0.1:{PORT}", "--request-approval", "--no-server")
    Path("/tmp/ready").touch()
    session.wait(timeout=110)


if __name__ == "__main__":
    require(Path("/.dockerenv").is_file() and os.getuid() == 2928
            and os.getenv("HOME") == str(HOME) and os.getenv("DISPLAY") in (":91", ":92")
            and not os.getenv("WAYLAND_DISPLAY") and set(os.listdir("/sys/class/net")) == {"lo"}
            and b"disposable virtual desktop" in Path("/usr/bin/loginctl").read_bytes(),
            "Run only on the disposable X11 fixtures")
    action = sys.argv[1]
    if action == "start":
        start()
    elif action == "approve":
        wait_until(windows, "No connection manager", 20)
        # Wait through the window animation before locating the button.
        time.sleep(2)
        wait_until(approve_test_request, "No approval prompt", 25)
        wait_until(lambda: not windows(), "Approval dialog did not close", 10)
        print("PASS explicit approval")
    elif action == "draw":
        draw_target()
    elif action == "control":
        control()
    elif action == "geometry":
        geometry()
    elif action == "verify":
        confirm_input()
    elif action == "closed":
        wait_until(lambda: "01" not in server_states() and "0A" in server_states(),
                   "Session did not close cleanly")
        print("PASS disconnected, test listener still available")
    else:
        raise RuntimeError("Unknown action")

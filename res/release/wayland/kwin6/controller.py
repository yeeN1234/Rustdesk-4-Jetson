"""X11 peer for the single guest KWin application test."""

import os
import subprocess as sp
import time
from pathlib import Path

import peer


def status(message):
    print("LAB client", message, flush=True)


def live():
    return "01" in peer.server_states()


assert (
    Path("/.synthetic-rd-kde-test").is_file()
    and "rd.synthetic.kde=1" in Path("/proc/cmdline").read_text()
    and os.getuid() == 2929
    and os.listdir("/sys/class/net") == ["lo"]
)
peer.HOME = Path(os.environ["HOME"])
peer.configure(False)
peer.wait_until(lambda: Path("/tmp/start-ui").exists(), "No host marker", 235)
quiet = {"stdout": sp.DEVNULL, "stderr": sp.DEVNULL}
sp.Popen(
    ["Xvfb", os.environ["DISPLAY"], "-screen", "0", "1440x900x24", "-nolisten", "tcp", "-noreset"], **quiet
)
peer.wait_until(lambda: peer.read("xwininfo", "-root"), "Xvfb unavailable", 25)
sp.Popen(["openbox", "--sm-disable"], **quiet)
time.sleep(2)
status("display ready")
app = sp.Popen([peer.APP, "--no-server"], **quiet)


def ready():
    assert app.poll() is None, "Client exited"
    return peer.windows()


peer.wait_until(ready, "Main window not visible", 75)
time.sleep(3)
status("main window")
sp.Popen([peer.APP, "--connect", f"127.0.0.1:{peer.PORT}", "--request-approval", "--no-server"], **quiet)
peer.wait_until(live, "No local client connection", 80)
status("connected")
peer.wait_until(lambda: Path("/tmp/approved").exists(), "No host approval", 165)
status("approved")
time.sleep(3)


def run():
    def target():
        return next((i for i, (_, _, w, h) in peer.windows() if w > 1100 and h > 600), None)

    wid = peer.wait_until(target, "Missing remote window", 28)
    peer.xdo("windowactivate", "--sync", wid)
    peer.xdo("windowmove", wid, 1, 1)
    peer.xdo("windowsize", wid, 1434, 892)
    time.sleep(1)
    assert any(
        "use texture render: false" in f.read_text(errors="replace").lower() for f in peer.HOME.rglob("*.log")
    )
    assert (1434, 892) in [wh[2:] for _, wh in peer.windows()]
    status("geometry ready")
    started = time.monotonic()

    last_pattern = None

    def origin():
        nonlocal last_pattern
        w, h, px = peer.screen()
        origin = peer.view_origin(picture=lambda: (w, h, px), size=(1366, 768))
        if not origin:
            # Only aggregate counts on this fixed synthetic red test pattern.
            # Never log screenshots, program text or window identifiers.
            measured = (
                sum(peer.red(px(i, h // 2)) for i in range(w)),
                sum(peer.red(px(w // 3, j)) for j in range(h)),
            )
            if measured != last_pattern:
                print("LAB client red pixels", *measured)
                last_pattern = measured
            time.sleep(2)
        return origin

    x, y = peer.wait_until(origin, "No 1:1 KWin target", 155)
    print("LAB client 1:1 image", int(time.monotonic() - started))
    for i, j in peer.GNOME_TARGETS:
        peer.xdo("mousemove", x + i, y + j)
        time.sleep(1.4)
        peer.xdo("click", 1)
        peer.wait_until(lambda: peer.green(peer.screen()[2](665, 532)), "No mouse response", 42)
        peer.xdo("key", "--clearmodifiers", "k")
        peer.wait_until(lambda: peer.red(peer.screen()[2](665, 532)), "No key response", 42)
        print("LAB client interaction", i, j, "total wait", int(time.monotonic() - started))
    print("PASS VM controller 10 color changes")
    status("begin close")
    assert live(), "Peer left early"
    peer.xdo("windowactivate", "--sync", wid)
    status("remote foreground")
    # Send WM_DELETE_WINDOW to this guest's one remote window. A key
    # shortcut over the display may be forwarded to the remote instead.
    peer.xdo("mousemove", 1000, 15)
    time.sleep(1)
    from Xlib import X, display, protocol

    connection = display.Display()
    remote = connection.create_resource_object("window", int(wid))
    atom = connection.intern_atom
    assert atom("WM_DELETE_WINDOW") in remote.get_wm_protocols()
    remote.send_event(
        protocol.event.ClientMessage(
            window=remote,
            client_type=atom("WM_PROTOCOLS"),
            data=(32, [atom("WM_DELETE_WINDOW"), X.CurrentTime, 0, 0, 0]),
        )
    )
    # The sender must stay alive through X server processing of this request.
    # Closing the transport after just flushing the socket can race delivery.
    connection.sync()
    connection.close()
    status("close sent")
    close_started = time.monotonic()
    peer.wait_until(lambda: not live(), "Remote not closed", 52)
    status("peer gone after " + str(int(time.monotonic() - close_started)) + " s")
    Path("/tmp/confirmed").touch()
    print("PASS X11 application closed session")


try:
    run()
except Exception as error:
    status("stopped in " + type(error).__name__)
    if str(error) in {"Remote not closed", "No mouse response", "No key response",
                     "Missing remote window", "No 1:1 KWin target"}:
        status(str(error))
    Path("/tmp/aborted").touch()
    raise

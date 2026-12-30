// Link against the release scrap library in a disposable, non-root test
// container with a synthetic desktop. --server selects ScreenCast. The GNOME
// fixture can separately exercise RemoteDesktop on the same blank desktop.
use scrap::wayland::{pipewire, remote_desktop_portal::OrgFreedesktopPortalRemoteDesktop};
use scrap::{Capturer, Display, Frame, Pixfmt, TraitCapturer, TraitPixelBuffer};
use std::{
    io::{self, ErrorKind},
    path::Path,
    time::{Duration, Instant},
};

fn main() -> io::Result<()> {
    let vm = Path::new("/.synthetic-rd-kde-test").is_file();
    if vm {
        assert!(std::fs::read_to_string("/proc/cmdline")?.contains("rd.synthetic.kde=1"));
        assert!(std::fs::canonicalize("/sys/class/drm/card0")?
            .to_string_lossy()
            .contains("/vgem/"));
    } else {
        assert!(Path::new("/.dockerenv").exists());
    }
    let remote_fixture = vm || Path::new("/tmp/isolated-gnome-test").is_file();
    assert!(Path::new("/tmp/disposable-portal-test").exists());
    assert_eq!(std::env::var("XDG_SESSION_TYPE").as_deref(), Ok("wayland"));
    assert_eq!(std::env::var("HOME").as_deref(), Ok("/tmp/home"));
    assert_eq!(
        std::env::var("XDG_RUNTIME_DIR").as_deref(),
        Ok("/tmp/home/run")
    );
    assert_eq!(std::fs::read_dir("/sys/class/net")?.count(), 1);
    assert!(Path::new("/sys/class/net/lo").exists());
    let kind = std::env::args().nth(1);
    let view_only = kind.as_deref() == Some("--view-only-test");
    let remote = match kind.as_deref() {
        Some("--server") => false,
        Some("--remote-test" | "--view-only-test") if remote_fixture => true,
        _ => return Err(ErrorKind::InvalidInput.into()),
    };
    let mut displays = Display::all()?;
    assert_eq!(displays.len(), 1);
    let display = displays.remove(0);
    assert!(matches!(display, Display::WAYLAND(_)));
    let mut capture = Capturer::new(display)?;
    let (w, h) = (capture.width(), capture.height());
    assert_eq!((w, h), (1366, 768));
    println!(
        "{} connected",
        if remote {
            "RemoteDesktop"
        } else {
            "ScreenCast"
        }
    );
    let expected = [[200, 64, 37], [36, 155, 88], [61, 111, 229]];
    for (index, color) in expected.iter().enumerate() {
        let start = Instant::now();
        loop {
            if start.elapsed().as_secs() >= if vm { 30 } else { 8 } {
                return Err(ErrorKind::TimedOut.into());
            }
            let frame = match capture.frame(Duration::from_millis(200)) {
                Ok(Frame::PixelBuffer(buffer)) => buffer,
                Err(e) if e.kind() == ErrorKind::WouldBlock => continue,
                _ => return Err(ErrorKind::InvalidData.into()),
            };
            let stride = frame.stride()[0];
            let data = frame.data();
            let mut good = true;
            for (x, y) in [(95, 80), (900, 610), (1230, 700)] {
                let p = y * stride + 4 * x;
                let rgb = match frame.pixfmt() {
                    Pixfmt::BGRA => [data[p + 2], data[p + 1], data[p]],
                    Pixfmt::RGBA => [data[p], data[p + 1], data[p + 2]],
                    _ => return Err(ErrorKind::InvalidData.into()),
                };
                good &= rgb.iter().zip(color).all(|(a, b)| a.abs_diff(*b) <= 3);
            }
            if good {
                println!("Matched {}", index + 1);
                break;
            }
        }
    }
    if remote_fixture {
        let session = pipewire::RDP_SESSION_INFO.lock().unwrap();
        let info = session.as_ref().ok_or(ErrorKind::NotConnected)?;
        let portal = pipewire::get_portal(&info.conn);
        if view_only {
            expect("view-only")?;
            // Only the disposable GTK target receives these test events.
            // Some backends ignore unapproved events instead of reporting errors.
            for state in [1, 0] {
                let _ =
                    portal.notify_keyboard_keysym(&info.session, Default::default(), 107, state);
                let _ = portal.notify_pointer_button(&info.session, Default::default(), 272, state);
            }
            println!("View-only requests sent");
        } else if remote {
            let stream = info.streams[0].path as u32;
            for (x, y) in [(125, 180), (376, 420), (640, 305), (860, 480), (1180, 645)] {
                expect("target-ready")?;
                portal
                    .notify_pointer_motion_absolute(
                        &info.session,
                        Default::default(),
                        stream,
                        x as f64,
                        y as f64,
                    )
                    .map_err(io::Error::other)?;
                std::thread::sleep(Duration::from_millis(100));
                for state in [1, 0] {
                    portal
                        .notify_pointer_button(&info.session, Default::default(), 272, state)
                        .map_err(io::Error::other)?;
                }
                expect("clicked")?;
                for state in [1, 0] {
                    portal
                        .notify_keyboard_keysym(&info.session, Default::default(), 107, state)
                        .map_err(io::Error::other)?;
                }
                expect("keyed")?;
            }
            println!("Input complete");
        }
        expect("close")?;
        let proxy = info.conn.with_proxy(
            "org.freedesktop.portal.Desktop",
            info.session.clone(),
            Duration::from_secs(3),
        );
        let (): () = proxy
            .method_call("org.freedesktop.portal.Session", "Close", ())
            .map_err(io::Error::other)?;
        std::thread::sleep(Duration::from_millis(350));
        if remote {
            assert!(portal
                .notify_keyboard_keysym(&info.session, Default::default(), 107, 1)
                .is_err());
        }
        // Discard any in-flight frame before prompting a color change.
        for _ in 0..5 {
            if capture.frame(Duration::from_millis(40)).is_err() {
                break;
            }
        }
        println!("Portal closed");
        expect("changed")?;
        let start = Instant::now();
        if vm {
            let mut counts = [0usize; 5];
            while start.elapsed() < Duration::from_millis(4500) {
                if let Ok(frame) = capture.frame(Duration::from_millis(100)) {
                    if let Frame::PixelBuffer(ref buffer) = frame {
                        let stride = buffer.stride()[0];
                        let data = buffer.data();
                        let mut rgb = [[0u8; 3]; 3];
                        for (i, (x, y)) in [(95usize, 80usize), (900, 610), (1230, 700)]
                            .iter()
                            .enumerate()
                        {
                            let p = y * stride + 4 * x;
                            rgb[i] = match buffer.pixfmt() {
                                Pixfmt::BGRA => [data[p + 2], data[p + 1], data[p]],
                                Pixfmt::RGBA => [data[p], data[p + 1], data[p + 2]],
                                _ => return Err(ErrorKind::InvalidData.into()),
                            };
                        }
                        let choices = [
                            [61u8, 111, 229],
                            [0xaa, 0x77, 0x44],
                            [0x77, 0x00, 0x99],
                            [0, 0, 0],
                        ];
                        let class = choices
                            .iter()
                            .position(|c| {
                                rgb.iter().all(|point| {
                                    point
                                        .iter()
                                        .zip(c.iter())
                                        .all(|(v, target)| v.abs_diff(*target) <= 3)
                                })
                            })
                            .unwrap_or(4);
                        if counts[class] == 0 {
                            eprintln!(
                                "First post-close frame class {} at {} ms",
                                class,
                                start.elapsed().as_millis()
                            );
                        }
                        counts[class] += 1;
                    } else {
                        return Err(ErrorKind::InvalidData.into());
                    }
                }
                std::thread::sleep(Duration::from_millis(15));
            }
            eprintln!(
                "VM closing frame counts (old, first change, second change, black, other) {:?}",
                counts
            );
            if counts.iter().sum::<usize>() > 0 {
                return Err(io::Error::other(
                    "Frame delivered after closing the session",
                ));
            }
        } else {
            while start.elapsed() < Duration::from_millis(1200) {
                if capture.frame(Duration::from_millis(100)).is_ok() {
                    return Err(io::Error::other(
                        "Frame delivered after closing the session",
                    ));
                }
                std::thread::sleep(Duration::from_millis(15));
            }
        }
        println!("No new frame");
    }
    Ok(())
}

fn expect(what: &str) -> io::Result<()> {
    let mut step = String::new();
    io::stdin().read_line(&mut step)?;
    if step.trim() != what {
        return Err(ErrorKind::InvalidInput.into());
    }
    Ok(())
}

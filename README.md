<div align="center">

# RustDesk Nexus

**An unofficial community fork based on [RustDesk](https://github.com/rustdesk/rustdesk)**<br>
Hardware encoding for Jetson and microphone redirection with optional mixing on Windows.

[![License: AGPL-3.0](https://img.shields.io/badge/license-AGPL--3.0-blue)](LICENCE)
[![Platform: Jetson Nano | Orin NX](https://img.shields.io/badge/platform-Jetson%20Nano%20%7C%20Orin%20NX-76B900?logo=nvidia&logoColor=white)](#measured-results)
[![L4T R32.7 | R36.4](https://img.shields.io/badge/L4T-R32.7%20%7C%20R36.4-76B900)](#measured-results)
[![Upstream: RustDesk 1.5.5](https://img.shields.io/badge/upstream-RustDesk%201.5.5-orange?logo=rust)](https://github.com/rustdesk/rustdesk/tree/1.5.5)
[![Release](https://img.shields.io/github/v/release/yeeN1234/Rustdesk-4-Jetson?include_prereleases)](https://github.com/yeeN1234/Rustdesk-4-Jetson/releases)
[![GitHub stars](https://img.shields.io/github/stars/yeeN1234/Rustdesk-4-Jetson?style=flat&logo=github)](https://github.com/yeeN1234/Rustdesk-4-Jetson/stargazers)

**English** · [繁體中文](README.zh-TW.md)

</div>

## Releases and platform support

**[RustDesk Nexus 2.0.0 downloads and test coverage](https://github.com/yeeN1234/Rustdesk-4-Jetson/releases/tag/v2.0.0)** · Based on RustDesk 1.5.5. Check the platform, architecture and validation notes before downloading. The [previous preview](https://github.com/yeeN1234/Rustdesk-4-Jetson/releases/tag/v1.5.5-nexus.80) retains Windows .82 and Android .81.

Previously known as RustDesk for Jetson, RustDesk Nexus is maintained independently. Use [this fork’s Releases](https://github.com/yeeN1234/Rustdesk-4-Jetson/releases) for published builds. The repository still uses its original URL. The upstream RustDesk team does not publish or support this fork.

| Platform | Status | Details |
|---|---|---|
| Jetson Nano and Orin NX | Released ARM64 `.deb` | [Install](#install) · [Tegra encoding and benchmarks](#measured-results) |
| Windows x64 | Update preview for existing installations | [Microphone selection and mixing](docs/windows-microphone-redirection.zh-TW.md) · [Latency tests](docs/audio-transport.zh-TW.md) · [Update and rollback](res/windows-mic-update/README.zh-TW.md) |
| Android ARM64 | Controller preview | [ID connections and microphone redirection](docs/android-microphone.zh-TW.md) |
| Ubuntu x64 | Portable preview | [22.04 and 24.04 test coverage and limitations](res/release/UBUNTU.zh-TW.md) |
| macOS | Upstream comparison only, no Nexus installer | [Intel Mac mini results](docs/mac-mini-intel.zh-TW.md) |

**Upgrading after the rename.** New release titles begin with `RustDesk Nexus` and downloadable packages use the `rustdesk-nexus-` prefix. Existing release links and filenames remain valid. The service, executable and configuration paths keep their RustDesk identifiers so an in-place upgrade uses your existing ID and settings. Keep the current installation and configuration in place. [Release and compatibility notes](docs/cross-platform-release.zh-TW.md) are in Traditional Chinese, as are the preview guides.

## Jetson highlights

[Jetson low-latency trials](docs/jetson-p0.zh-TW.md) (Traditional Chinese) separate H.265 decoded frames, VP8 displayed frames, click response times and test limitations.

The benchmarks below cover previous Jetson releases. For a 1080p animation, the Nano reached 42–47 fps and the Orin NX reached 54–59 fps. See [measured results](#measured-results) for the test conditions and versions.

- The official RustDesk arm64 package **does not install** on the Jetson Nano (L4T R32.7, Ubuntu 18.04, GLIBC 2.27):
  it depends on `gstreamer1.0-pipewire`, which 18.04 does not have. With 1.5.3, even when forced in, `librustdesk.so` failed to load with `undefined symbol: fcntl64` (not tried with 1.5.5). It has no Tegra hardware encoding either.
- This project rebuilds `librustdesk.so` for the Nano's system (Ubuntu 18.04), adds Tegra hardware encoding, keeps the official 1.5.5 user interface, and ships it as an installable `.deb`.
- **Jetson Orin NX** (from 0.4.0; JetPack 6.2.1, Ubuntu 22.04): the same `.deb` installs. Measured at 1080p with hardware H.265: 60 Hz animation at **54–59 fps** (0.2.15: 35–37), 7.5 ms to encode a frame (22 ms), RustDesk 3.5% and Xorg 2.3% CPU on an unchanged screen (21% and 24%). See [Measured results](#jetson-orin-nx).
- Measured with 0.2.14 at 1080p, GNOME desktop, hardware H.265 (0.2.15 changes only what happens when the hardware encoder fails; 0.3.0, based on RustDesk 1.5.5, ran the animation at 42–47 fps and used 8.5% CPU on an unchanged screen):

| Situation | Result |
|---|---|
| 60 Hz animation (client custom FPS 60) | **35–46 fps**, three of five runs at 44–46 |
| Unchanged screen | RustDesk **9%**, Xorg 8% CPU (100% = one core; 0.2.13: 42% and 41%) |
| A single repaint, such as a typed character | Captured every time, 31–34 ms after it was drawn on average (up to 0.2.9 it could show up one repaint late) |
| Dragging a window | The remote pointer no longer falls further and further behind |

- The codecs compared (measured with 0.2.0; for what hardware encoding reaches since, see [Measured results](#measured-results)):

| Codec (chosen in the client) | Client FPS | RustDesk process CPU (100% = one core) | Host CPU |
|---|---:|---:|---:|
| **H.265 hardware** (picked by "Auto") | **28–30** | **42%** | 45% |
| **H.264 hardware** | **29** | **42%** | 45% |
| **VP8 hardware** | **28–29** | **42%** | 44–45% |
| VP9 software | 6–7 | 96% | 52% |
| AV1 software | 8–9 | 94% | 51% |

> [!WARNING]
> **Read before using it.** Tested on one Jetson Nano and one Jetson Orin NX. Full list: [Limitations](#limitations).

> [!NOTE]
> Not affiliated with or supported by RustDesk. Licensed under AGPL-3.0, same as upstream (see [LICENCE](LICENCE)).
> Based on RustDesk 1.5.5 (0.2.x: 1.5.3); for the original README, see [upstream at 1.5.5](https://github.com/rustdesk/rustdesk/blob/1.5.5/README.md).

## Contents

- [Install](#install)
- [What changed](#what-changed)
- [Measured results](#measured-results)
- [Limitations](#limitations)
- [Build from source](#build-from-source)
- [Tuning](#tuning)
- [Repository layout](#repository-layout)
- [Versioning](#versioning)

## Install

Download the Jetson DEB and SHA256SUMS from the [2.0.0 release](https://github.com/yeeN1234/Rustdesk-4-Jetson/releases/tag/v2.0.0) into the same directory. Verify the checksum before installing.

```bash
grep '  rustdesk-nexus-2\.0\.0-jetson-arm64\.deb$' SHA256SUMS | sha256sum -c - &&
  sudo apt install ./rustdesk-nexus-2.0.0-jetson-arm64.deb
systemctl is-active rustdesk                        # prints "active" when the install worked
```

- Keep the `./` in front of the file name, or apt looks for a package of that name. Use `apt install`, not `dpkg -i`.
- The package is named `rustdesk`, like the official one, and replaces it; your ID, password and server settings are kept.
- If the installed package has the same version and you want the new desktop label, run `sudo apt install --reinstall ./filename.deb` with the actual file name. Reinstalling briefly interrupts remote sessions. Keep the existing package and settings in place.
- The `rustdesk` system service is enabled and started, so it runs at every boot.
- All dependencies ship with the stock L4T image, so it installs offline (checked on the Nano; the Orin NX tested had the official package installed before, so nothing was downloaded there either, but a fresh JetPack 6 image is untested).
- Remove with `sudo apt remove rustdesk` (`purge` also deletes `/root/.config/rustdesk`).
- To upgrade, download the new `.deb` and run the same `apt install` again. Upgrading from 0.2.4 or older prints one line, `rm: cannot remove '/etc/systemd/system/rustdesk.service'`, from the old version's own removal script; it does not affect the result, and upgrades from 0.2.5 or later do not print it. A remote session open during the upgrade is interrupted for a few seconds at the end of the install and the client reconnects by itself (measured: about 4 s). This holds from 0.3.1 on: the one upgrade that starts from 0.3.0 or older, or from the official package, still stops the service about 15 s before the new one starts, and you have to connect again.
- There is no automatic update; get new versions from Releases. RustDesk's built-in update check looks at official releases, not this project, so from 0.4.1 it does not run and the home page shows no update card (the check-for-updates setting has no effect). The official arm64 package does not install on Ubuntu 18.04 (on the Orin NX it does, but it replaces this build and has no hardware encoding), so do not update from there.

> [!IMPORTANT]
> If you used `install-permanent.sh` from this project's old 1.2.0 line, remove its systemd drop-in first, or the service keeps starting the old binary:
> `sudo rm /etc/systemd/system/rustdesk.service.d/jetson.conf && sudo systemctl daemon-reload`

A self-hosted server and a permanent password can be set in the UI or from the command line:

```bash
sudo rustdesk --option custom-rendezvous-server <your-server>
sudo rustdesk --option key <server-public-key>
sudo rustdesk --password <permanent-password>
```

With 0.2.1 these commands left root-owned files in the user's config directory; see 0.2.2 in the [CHANGELOG](CHANGELOG.md) for what to do after upgrading.

## What changed

| Change | Where | Notes | Disable with |
|---|---|---|---|
| **Hardware VP8 / H.264 / H.265** | `libs/scrap/src/common/jetson.rs`, `codec.rs`, `src/server/video_service.rs` | GStreamer `nvv4l2vp8enc` / `nvv4l2h264enc` / `nvv4l2h265enc`. H264 and H265 appear in the client's codec menu and "Auto" picks H.265; codecs can be switched and bitrate changed during a session | `RUSTDESK_JETSON_VP8=0`, `RUSTDESK_JETSON_H26X=0` |
| **Fallback on errors** | same | A frame that fails or takes longer than 2 s is encoded again by a new hardware pipeline, and the picture goes on from a keyframe. If that fails too, or it is the third time within 60 s, hardware VP8 replaces H.264 / H.265, which are then no longer offered until the process restarts; libvpx replaces hardware VP8 | — |
| **Pointer-move coalescing** | `src/server/connection.rs` | Only the newest of consecutive queued pointer moves is injected; buttons and wheel keep their order. Fixes the remote pointer falling further and further behind while dragging a window | `RUSTDESK_MOUSE_COALESCE=0` |
| **Interactive desktop scheduling** | `libs/base/src/{adaptive_fps,latency,presentation}.rs` | On desktop clients, give input and mic messages a bounded head start, recover the FPS target as the queue drains and skip superseded UI uploads. The host prioritizes queued feedback over video. Set the switch on each process to compare with the original behavior. | `RUSTDESK_LOW_LATENCY=0` |
| **Only half of the frames readable (about 30 fps at best, typed characters showing up late)** | `libs/scrap/src/x11/flipping.rs`, `repaint.rs`, `capturer.rs` | On the Nano's GNOME desktop, while OpenGL swaps by flipping, X returns only every second frame the compositor presents: a capturer gets half of them, and a single repaint (one typed character) could stay invisible until something else repainted. While the screen is captured, flipping is turned off through the driver's NV-CONTROL extension (no root, no configuration file) and turned back on afterwards (also when the service restarts; after a kill, when the next `--server` starts), so every frame can be read. Where that cannot be set, the fallback of 0.2.10 and 0.2.11 runs: after a presented frame one pixel in the bottom-right corner is changed so the compositor presents again | `RUSTDESK_X11_NO_FLIP=0` (use the fallback), `RUSTDESK_X11_REPAINT_NUDGE=0` (no fallback) |
| **Reading the screen overlaps converting and encoding, and happens only when it changed** | `libs/scrap/src/x11/ahead.rs`, `capturer.rs` | Reading a picture from X (about 10 ms at 1080p), converting it and waiting for the hardware encoder ran one after the other, about 31 ms a frame, and an unchanged screen was still read up to 60 times a second (about 0.8 of a core between RustDesk and Xorg, with the encoder running at 25 fps). A second thread with an X connection of its own now reads the screen when the DAMAGE extension reports a change, while the previous picture is converted and encoded; three shared memory segments take turns. An idle desktop is read about four times a second. If changes turn up that were not reported, the reads are timed by the capture loop instead. Not used together with the repaint fallback above | `RUSTDESK_X11_CAPTURE_AHEAD=0` |
| **Encoder clocks (Orin NX)** | `src/platform/jetson_clocks.rs`, `src/platform/linux.rs` | On the Orin NX the clocks of the hardware encoder (NVENC) and of the image compositor it works with (VIC) follow their load; with one frame handed over at a time they stayed at their minimum of 115.2 MHz, and a frame took 22 ms. While a `--server` started by the service has the encoder open, the service sets the minimum of both to their maximum (793.6 and 729.6 MHz), and puts it back 5 s after the encoder was last in use. What is to be put back is also kept in `/run/rustdesk-jetson-clocks`, so a service that was killed puts it back when it starts again; a reboot does anyway. A minimum someone else has raised (`jetson_clocks`, by hand) is left alone. Not active where devfreq has no `.nvenc` node, such as on the Nano | `RUSTDESK_JETSON_CLOCKS=0` |
| **Change reports that come early (Orin NX)** | `libs/scrap/src/x11/ahead.rs` | On the Orin NX, DAMAGE reports a change before the screen is finished: a read at once often got the old picture, and the rest of the change came without a report, so up to 0.3.1 the reports were given up within a minute and an unchanged screen was read 60 times a second again. Once that is seen, the screen is read 4 ms after a report, and once more 4 ms later if nothing had changed; a picture that changed is read again after 16, 32 and 64 ms. Only 3 unreported changes within 60 s make the reads timed again. Never seen on the Nano, which behaves as before | `RUSTDESK_X11_CAPTURE_AHEAD=0` (no reading ahead at all) |
| **Shared memory left behind** | `libs/scrap/src/x11/capturer.rs`, `ahead.rs` | The shared memory segment the screen is read into was only removed on a clean exit; every `--server` that was killed or replaced (service restart, upgrade, logout) left it behind until reboot, 8 MB at 1080p (three of them with 0.2.13). It is now marked for removal as soon as X has attached it | — |
| **Animated cursors** | `src/platform/linux.rs` | Busy pointers (the arrow-and-spinner shown while an app starts) are read frame by frame from the cursor theme through libXcursor. XFixes reports them as a blank 1×1 image, which made the pointer vanish | — |
| **`--cm` runs with the user's HOME** | `src/platform/linux.rs` | The connection manager is started with `sudo -H`; Ubuntu 18.04's sudo otherwise keeps `HOME=/root`, so it could not read the user's settings (such as the UI language) | — |
| **`sudo rustdesk` uses root's HOME** | `src/platform/linux.rs`, `src/core_main.rs` | Ubuntu 18.04's sudo keeps the user's HOME, so `sudo rustdesk --option` / `--password` used to leave root-owned files in the user's config directory; the `--server` running as the user could not read them, stopped saving settings and rejected the permanent password | — |
| **`.deb` dependencies** | `jetson/scripts/build-deb.sh` | Only `librustdesk.so` of the official package is replaced; `gstreamer1.0-pipewire` (missing on 18.04) and the unused `curl` are dropped, and so is `libdrmtap` (DRM capture, new in 1.5.5, needs GLIBC 2.34; this build has no DRM capture) | — |

- Hardware encoding is behind the `jetson` cargo feature. Without the L4T GStreamer encoders it falls back to software encoding.
- The disable switches are mainly for testing. For the system service they have to be set in the service environment (`sudo systemctl edit rustdesk`); that has not been tested with this version.
- The client needs no changes; verified with the official Windows RustDesk client, 1.5.3 for 0.2.x and 1.5.5 for 0.3.0.

## Measured results

**Test machine:** Jetson Nano (Tegra210, 4 GB) · L4T R32.7.1 · Ubuntu 18.04 (Unity desktop) · 1920×1080 · LAN · official Windows 1.5.3 client

**Method:** a 60 Hz animated workload on the desktop (`jetson/scripts/desktop-workload.py`), sampled with tegrastats for 100 s (`jetson/scripts/measure.sh`); client FPS read from the quality monitor. One run per codec.

| Codec | Server encode time per frame | Client FPS | Process CPU | Host CPU | Bandwidth |
|---|---:|---:|---:|---:|---:|
| H.265 hardware | 13.8 ms | 28–30 | 42.4% | 44.7% | ~400 kB/s |
| H.264 hardware | 13.3 ms | 29 | 42.4% | 45.0% | ~450 kB/s |
| VP8 hardware | 15.9 ms | 28–29 | 41.6–42.0% | 44.1–44.8% | ~360–400 kB/s |
| VP9 software | — | 6–7 | 95.5% | 51.7% | — |
| AV1 software | — | 8–9 | 93.5% | 50.8% | ~50 kB/s |

- **The frame rate is limited on the server, not by a client setting.** The table above was measured with 0.2.0. With the client's custom FPS raised to 65, H.265 still ran at 28–31 fps then: capture, conversion and waiting for the hardware encoder (~14 ms) ran one after another, about 33 ms per frame. The table below shows the versions since.

**Frame rate by version** (the same 60 Hz workload, GNOME session, hardware H.265, client custom FPS 60; range over several runs):

| Version | Client FPS | What limited or changed it |
|---|---:|---|
| up to 0.2.11 | 20–29 | X returned only every second frame the compositor presented |
| 0.2.12 | 31–33 | OpenGL flipping off while the screen is captured, every frame readable |
| 0.2.13 | 37–45 | A second thread reads the screen while the previous picture is encoded |
| 0.2.14 | 35–46 (three of five runs at 44–46) | The screen is read when X reports a change; with an unchanged screen, RustDesk plus Xorg went from 83% to 17% of a core |
| 0.3.0 | 42–47 (all five runs) | Based on RustDesk 1.5.5; capture and encoding unchanged |
| 0.4.0 | 42–46 (all five runs; 39–46 with 0.3.0 the same day) | Orin NX support; nothing changes on the Nano |
| **0.4.1** | **31–46** (six of ten runs at 40–46, two at 38–44, two at 31–38) | Capture and encoding at 1080p unchanged, the slower runs were not looked into; widths such as 1366×768 are now hardware-encoded (49–54 fps) |

- What limits it now is the main loop (about 22 ms: conversion plus waiting for the encoder, about 45 fps) and, in the slower runs, the number of different pictures the compositor gives X (37–48 a second).
- Frame rates above 30 need the client's custom FPS raised, and cost CPU and bandwidth accordingly (about 6 Mbit/s in this test).
- **Features tested by hand** (on the Nano): keyboard input character by character (all shifted symbols), clipboard both ways (including Chinese text), file transfer both ways (8 MB random files, sha256 match), switching codecs during a session, busy-cursor display. The audio service starts and captures, but nobody listened to it.
- Measurements and drag-latency data of the old 1.2.0 line are in [`jetson/archive-1.2.0/docs/BENCHMARK.md`](jetson/archive-1.2.0/docs/BENCHMARK.md): against official 1.2.0, FPS 20.6 → 28.0, `--server` CPU 120.8% → 41.2%, pointer lag while dragging 18 s → 10 ms.

### Jetson Orin NX

**Test machine:** Jetson Orin NX 8 GB · JetPack 6.2.1 (L4T R36.4.4) · Ubuntu 22.04, GNOME 42 on Xorg · 1920×1080 at 120 Hz · LAN · Windows client, custom FPS 60 · hardware H.265

**Method:** the same 60 Hz workload, five runs; idle CPU with `top` over 25 s; board power (VDD_IN) from tegrastats.

| | 0.2.15 | 0.4.0 |
|---|---:|---:|
| 60 Hz animation | 35–37 fps | **54–59 fps** |
| Encoding a frame | 22.3 ms | 7.5–7.8 ms |
| Unchanged screen: RustDesk / Xorg CPU | 21% / 24% | **3.5% / 2.3%** |
| Board power: animation / session with an unchanged screen | 6.5 W / 5.6 W | 7.3 W / 5.2 W |

- 0.2.15 is based on RustDesk 1.5.3, with the same capture and encoding code as 0.3.1. 0.4.0 was measured with the test package `1.5.5-jetson.0.3.1.1`, the same library as the release. With no session the board drew 4.8 W.
- The encoder clocks went up within 1 s of connecting and back 5 s after disconnecting. In about 25 minutes of session one unreported change was found, the one that turns on the handling of early reports; the reads were never timed again.

**Other codecs and resolutions (0.4.0, 2026-12-21, same machine, session through the system service):**

| | 60 Hz animation | Encoding a frame |
|---|---:|---:|
| H.264, 1920×1080 at 120 Hz (3 runs) | 53–58 fps | 8.0–8.5 ms |
| H.265, 1920×1080 at 60 Hz (2 runs) | 58–59 fps | 7.3–7.4 ms |
| H.265, 1280×720 at 60 Hz (4 runs) | 56–59 fps | 3.9–4.3 ms |
| H.265, 3840×2160 at 60 Hz (1 run) | 19–20 fps (limited by the client, see below) | 20–21 ms |

- All hardware-encoded. The resolution was switched with `xrandr` during the session; the encoder was rebuilt each time and the session stayed up.
- The 19–20 fps at 4K is not the Orin NX's limit: at 4K the Windows test client lowered the FPS it asks for to 19–22 by itself, while the Orin NX was reading about 37 new pictures per second. The Orin NX's own limit at 4K was not measured.

**Features tested by hand (Orin NX, 0.4.0):**

- Clipboard: text matches in both directions (including Chinese).
- Keyboard: letters, digits, punctuation, Shift / Ctrl / Alt combinations, Enter, Tab, Backspace, Esc, Delete, Home, Page Down, an arrow key and F5, 27 key presses, all arrived correctly. The keys were sent one by one by a program on the Windows client, not typed on a physical keyboard; typing through an input method was not tested.
- File transfer: a 5 MB file each way, SHA-256 equal on both sides.

## Limitations

- Tested on **one** Jetson Nano and **one** Jetson Orin NX; every figure is a **single** run.
- L4T R32.7 (Ubuntu 18.04) on the Nano and L4T R36.4 (Ubuntu 22.04) on the Orin NX; X11 only. No Wayland capture (the library is built on Ubuntu 18.04, which lacks the PipeWire packages it needs).
- Orin NX: tested on one 8 GB module in a GNOME session only. Not tested there: what happens when the client picks VP8 (the Orin NX has no VP8 hardware encoder), the login screen, several monitors, typing through an input method, audio, a fresh JetPack 6 image, other Orin modules (the Orin Nano has no hardware encoder). The frame rate at 4K was limited by the test client; the Orin NX's own limit was not measured. While a session encodes, both clocks stay at their maximum, about 0.8 W more during the animation test; after the minimum is put back, the clocks themselves come down only when their governor next adjusts them to load.
- Hardware encoding needs an even width and height (up to 0.4.0 the width also had to be a multiple of 8, so 1366×768 fell back to software). Widths that are not a multiple of 8: seven sizes are tested on the Orin NX at the encoder; in a session only 1366×768 with H.265, on the Nano.
- The server-side limit of the frame rate, see above.
- Turning OpenGL flipping off while the screen is captured (see [What changed](#what-changed)) is tested in a GNOME session at 1080p only, not in a Unity session, at the login screen, at 4K or with several monitors; whether the locally attached monitor shows tearing during a session has not been checked. If RustDesk is killed during a session, flipping stays off until the service has started the next `--server`; after upgrading from 0.2.12 during a session it stays off until logout or reboot, once. Where the fallback runs instead, one pixel in the bottom-right corner stays close to black, and it has no effect while the GNOME Activities overview is open.
- Reading the screen on a second thread when X reports a change (0.2.13, 0.2.14) is tested in a GNOME session at 1080p with hardware H.265 only, not at 4K, at the login screen, in a Unity session or with the software codecs; the timed fallback for unreported changes was not triggered in testing.
- The release profile disables LTO and uses `codegen-units=16`, unlike upstream (4 GB of memory).
- System service: with 0.2.2 it is tested that the `.deb` upgrades from 0.2.1 without downloads, that the service is enabled and runs, that `--server` and the connection manager start as the desktop user with the user's HOME, and that `sudo rustdesk --option` / `--password` work. In a password-authorized session through the service, H.264, H.265 and VP8 are all hardware-encoded and "Auto" picks H.265; under the 60 Hz workload H.265 runs at about 29 fps with ~14 ms per frame and VP8 at about 29 fps with ~16 ms, the same as when run directly as the desktop user. The other figures and feature tests above come from running it directly as the desktop user.
- Login screen: with 0.3.0, after a logout the client reconnects to the login screen by itself in about 5 s (hardware H.265), and to the desktop about 1.5 s after logging in. Not verified: connecting right after boot before anyone has logged in, reconnecting after a reboot. Hardware-encoder failures are tested only with injected faults, at the encoder level and in a client session (see [BUILD.md](jetson/BUILD.md)). Not measured: end-to-end latency, client decoding load, image quality, long-term stability, power on the Nano (its power sensors need root).

## Build from source

Build `librustdesk.so` on the Nano, or cross-compile it on an x86_64 PC with Docker (`jetson/cross/`), then swap it into the official package with `jetson/scripts/build-deb.sh`. Steps (in Chinese) are in [jetson/BUILD.md](jetson/BUILD.md), including how to generate the Flutter bridge files, which have to be regenerated for every upstream version. A full rebuild of the main crate takes about 20 minutes with `--jobs 2`.

## Tuning

These are system settings on the Jetson, not part of RustDesk, so installing the package does not apply them. The figures come from the 1.2.0 line.

### Switch compton to the xrender backend

JetPack's LXDE desktop starts the compositor as `compton --backend glx -b`; on the Nano the glx backend costs more than the choice of codec (1080p, H.265: glx 29.1 fps, xrender **34.0 fps**, host CPU 48.5% → 37.4%). To use xrender for the current user only:

```bash
mkdir -p ~/.config/autostart
cat > ~/.config/autostart/nvlxde-compton.desktop <<'EOF'
[Desktop Entry]
Type=Application
Name=Compton (X Compositor)
Exec=compton --backend xrender -b
OnlyShowIn=LXDE
EOF
pkill -x compton; compton --backend xrender -b
```

Delete that file and log in again to go back. Details: [`jetson/archive-1.2.0/docs/BENCHMARK.md`](jetson/archive-1.2.0/docs/BENCHMARK.md).

### Chinese text shows as boxes in the UI

RustDesk's Flutter UI on Linux only tries Roboto, Ubuntu, Cantarell, DejaVu Sans and a few others, none of which has CJK glyphs; official 1.5.3 behaves the same. The workaround copies the installed Noto Sans CJK TC font under the name "Cantarell":

```bash
pip3 install --user fonttools
python3 jetson/scripts/make-cjk-font.py ~/rustdesk-cjk-font
sudo jetson/scripts/install-cjk-font.sh ~/rustdesk-cjk-font
```

Side effect: other programs that ask for Cantarell get this font. Undo with `sudo rm -r /usr/share/fonts/opentype/rustdesk-cjk && sudo fc-cache -f`.

## Repository layout

| Path | Contents |
|---|---|
| `libs/scrap/src/common/jetson.rs` | Tegra hardware encoding |
| `libs/scrap/src/x11/flipping.rs`, `ahead.rs`, `repaint.rs` | Screen capture: OpenGL flipping off, reading only when the screen changed, the repaint fallback |
| `src/platform/jetson_clocks.rs` | Encoder clocks while encoding (where devfreq has an `.nvenc` node, such as the Orin NX) |
| `jetson/BUILD.md` | Build, packaging and fallback testing |
| `jetson/scripts/` | Packaging (`build-deb.sh`), measurement, CJK font |
| `jetson/archive-1.2.0/` | Documents, patches, scripts and logs of the old 1.2.0 line (0.1.x) |
| `CHANGELOG.md`, `VERSION` | This project's change log and version |

## Versioning

All platforms share the Nexus version starting at [`2.0.0`](VERSION). Use `2.0.1` for fixes, `2.1.0` for compatible features and `3.0.0` for breaking changes. Release tags follow the form `v2.0.0`. The Rust core retains the upstream version `1.5.5` for peer negotiation.

Earlier releases keep their download links, including the Jetson `-jetson.` and `-nano.` series, [`v0.1.2`](https://github.com/yeeN1234/Rustdesk-4-Jetson/releases/tag/v0.1.2) and the four-part Windows and Android revisions.

## Star history

[![Star History Chart](https://api.star-history.com/svg?repos=yeeN1234/Rustdesk-4-Jetson&type=Date)](https://star-history.com/#yeeN1234/Rustdesk-4-Jetson&Date)

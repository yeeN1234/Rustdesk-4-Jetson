Derived from https://github.com/quadrupleslap/scrap

# scrap

Scrap records your screen! At least it does if you're on Windows, macOS, or Linux.

## Desktop capture

Run `cargo run -p scrap --example list` to enumerate displays. The
[screenshot example](examples/screenshot.rs) writes PNG files for BGRA displays.

Use [`Frame` and `TraitPixelBuffer`](src/common/mod.rs) to distinguish GPU textures
from CPU buffers and check the pixel format and row stride before conversion.
The [X11 backend](src/x11/iter.rs) also supports 16-bit RGB565LE displays.

## System Requirements

OS      | Minimum Requirements
--------|---------------------
macOS   | macOS 10.8
Linux   | XCB + SHM + RandR
Windows | DirectX 11.1

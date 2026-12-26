extern crate repng;
extern crate scrap;

use scrap::{Capturer, Display, Frame, TraitCapturer, TraitPixelBuffer};
use std::{
    fs::File,
    io::{self, ErrorKind},
    thread,
    time::Duration,
};

fn main() -> io::Result<()> {
    for (i, display) in Display::all()?.into_iter().enumerate() {
        record(i, display)?;
    }
    Ok(())
}

fn record(i: usize, display: Display) -> io::Result<()> {
    println!(
        "{:?} {} {}",
        display.origin(),
        display.width(),
        display.height()
    );
    let mut capturer = Capturer::new(display)?;
    let (w, h) = (capturer.width(), capturer.height());

    // Both conversions must see the same frame, even on a changing desktop.
    let frame = loop {
        match capturer.frame(Duration::ZERO) {
            Ok(Frame::PixelBuffer(frame)) => break frame,
            Ok(_) => return Ok(()),
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_secs(1) / 60)
            }
            Err(e) => return Err(e),
        }
    };
    if frame.pixfmt() != scrap::Pixfmt::BGRA {
        eprintln!("This example requires BGRA, got {:?}", frame.pixfmt());
        return Ok(());
    }
    let buffer = frame.data();
    let stride = *frame.stride().first().ok_or(ErrorKind::InvalidData)?;
    if w == 0
        || h == 0
        || w > stride / 4
        || stride > i32::MAX as usize
        || h > buffer.len() / stride
        || h > i32::MAX as usize
    {
        return Err(ErrorKind::InvalidData.into());
    }

    let mut rgba = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let offset = stride * y + 4 * x;
            rgba.extend_from_slice(&[buffer[offset + 2], buffer[offset + 1], buffer[offset], 255]);
        }
    }
    let name = format!("screenshot{}_1.png", i);
    repng::encode(File::create(&name)?, w as u32, h as u32, &rgba)?;
    println!("Image saved to `{}`.", name);

    let mut raw = vec![0; w * h * 3];
    let status = unsafe {
        scrap::ARGBToRAW(
            buffer.as_ptr(),
            stride as _,
            raw.as_mut_ptr(),
            (w * 3) as _,
            w as _,
            h as _,
        )
    };
    if status != 0 {
        return Err(io::Error::other("ARGBToRAW failed"));
    }
    rgba.clear();
    for pixel in raw.chunks(3) {
        rgba.extend_from_slice(pixel);
        rgba.push(255);
    }
    let name = format!("screenshot{}_2.png", i);
    repng::encode(File::create(&name)?, w as u32, h as u32, &rgba)?;
    println!("Image saved to `{}`.", name);
    Ok(())
}

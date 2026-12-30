use magnum_opus::{Application::LowDelay, Bitrate, Channels::Mono, Decoder, Encoder};
use std::io::{Read, Write};
fn main() {
    let args: Vec<_> = std::env::args().collect();
    let samples = args[1].parse::<usize>().unwrap();
    let bitrate = args[2].parse::<i32>().unwrap();
    let policy = args.get(3).map(String::as_str).unwrap_or("complete");
    assert!(matches!(policy, "complete" | "zero" | "plc"));
    assert!(policy == "complete" || matches!(samples, 240 | 480));
    let mut en = Encoder::new(48000, Mono, LowDelay).unwrap();
    let mut de = Decoder::new(48000, Mono).unwrap();
    if bitrate > 0 {
        en.set_bitrate(Bitrate::Bits(bitrate)).unwrap();
        en.set_vbr(true).unwrap();
        en.set_vbr_constraint(true).unwrap();
    }
    let mut input = vec![0; samples * 4];
    let mut obuf = vec![0.; samples];
    let mut read = std::io::stdin().lock();
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    let mut packets = 0;
    let mut bytes = 0;
    let mut max = 0;
    let mut enc = std::time::Duration::ZERO;
    let mut dec = std::time::Duration::ZERO;
    while read.read_exact(&mut input).is_ok() {
        let pcm: Vec<_> = input
            .chunks_exact(4)
            .map(|s| f32::from_le_bytes(s.try_into().unwrap()))
            .collect();
        let t = std::time::Instant::now();
        let buf = en.encode_vec_float(&pcm, 1275).unwrap();
        enc += t.elapsed();
        bytes += buf.len();
        max = max.max(buf.len());
        packets += 1;
        let t = std::time::Instant::now();
        // Erase exactly 10 ms per 500 ms, at the same time for each frame
        // length. Compare the decoder's short-gap recovery to writing zeros.
        let phase = (packets - 1) * samples % 24_000;
        let erase = (12_000..12_480).contains(&phase) && policy != "complete";
        if erase && policy == "zero" {
            obuf.fill(0.);
        } else {
            let data: &[u8] = if erase { &[] } else { &buf };
            assert_eq!(de.decode_float(data, &mut obuf, false).unwrap(), samples);
        }
        dec += t.elapsed();
        for s in &obuf {
            out.write_all(&s.to_le_bytes()).unwrap();
        }
    }
    eprintln!(
        "{} {} {} {} {} {}",
        en.get_lookahead().unwrap(),
        packets,
        bytes,
        max,
        enc.as_micros(),
        dec.as_micros()
    );
}

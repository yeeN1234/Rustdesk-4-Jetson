//! Deterministic ordered-channel benchmark. No audio endpoints or peers.
//! Build with rustc --edition 2021 -O res/audio-lab/route_bench.rs
#[path = "../../libs/base/src/mic_audio.rs"]
#[allow(dead_code)]
mod mic_audio;
use mic_audio::{Block, Playout};
use std::collections::VecDeque;

const MS: usize = 60_000;
const LOOKAHEAD_US: usize = 2500;
const NET_US: usize = 8000;
fn trace(name: &str, ms: usize, seed: u32) -> usize {
    // Delays are functions of time rather than packet count. All profiles
    // observe the same link including the same reliable-stream stalls.
    let mut bits = (ms / 5 + 17) as u32 ^ seed.wrapping_mul(0x9781489d);
    bits ^= bits >> 16;
    bits = bits.wrapping_mul(0x7feb352d);
    bits ^= bits >> 15;
    bits = bits.wrapping_mul(0x846ca68b);
    bits ^= bits >> 16;
    let r = bits as usize;
    match name {
        "clean" => 0,
        "wifi" => r % 13000,
        "burst" => r % 2700 + 1000 * 65usize.saturating_sub(ms % 7000),
        "spikes" => r % 4000 + if ms % 500 < 10 { 14000 } else { 0 },
        "drift" | "early" => r % 1200,
        "recovery" => {
            r % 1500
                + if (5000..5065).contains(&ms) {
                    1000 * (5065 - ms)
                } else {
                    0
                }
        }
        "spread" => r % 9000 + if ms % 3200 < 25 { 18000 } else { 0 },
        _ => unreachable!(),
    }
}

fn run(name: &str, adaptive: bool, packet: usize, device: usize, seed: u32) -> [usize; 6] {
    // A repeating 100 ms tone supplies a non-silent signal for underrun checks.
    let tone: Vec<f32> = (0..4800)
        .map(|i| (i as f32 * 310. * std::f32::consts::TAU / 48000.).sin() * 0.2)
        .collect();
    let mut pending = VecDeque::<(usize, usize)>::new();
    let mut delays = Vec::new();
    let count = packet * 48;
    let mut player = Playout::default();
    let mut dropped = 0;
    let mut late = 0;
    let mut quiet = 0;
    let mut started = false;
    let mut generated = 0;
    let mut offset = count;
    let mut block_len = count;
    let mut last_arrival = 0;
    let mut stream = [0.; 480];
    let mut time = 0;
    let mut output_tick = 0;
    let mut discontinuity = false;
    let cap = if adaptive { 60 / packet } else { 6 };
    // Vary callback phase between trials. The default offset is 1 ms. Drain
    // requested by each callback using the same varying-size policy as the app.
    while time < MS * 1000 {
        let tick = output_tick * device * 1000;
        time = tick
            + (1000 + seed as usize * 3203) % (device * 1000)
            + if name == "drift" {
                tick * 300 / 1_000_000
            } else {
                0
            };
        if name == "early" {
            time = time.saturating_sub(tick * 300 / 1_000_000);
        }
        output_tick += 1;
        while generated < MS {
            let captured = (generated + packet).div_ceil(device) * device;
            let arrive = (captured * 1000 + NET_US + trace(name, captured, seed)).max(last_arrival);
            if arrive > time {
                break;
            }
            last_arrival = arrive;
            if pending.len() == cap {
                pending.pop_front();
                dropped += packet;
                discontinuity = true;
            }
            pending.push_back((generated, arrive));
            generated += packet;
        }
        let mut i = 0;
        while i < device * 48 {
            if offset == block_len {
                let mut skip = 0;
                if adaptive {
                    while pending
                        .front()
                        .is_some_and(|(_, at)| time.saturating_sub(*at) > 60_000)
                    {
                        pending.pop_front();
                        skip += 1;
                    }
                    dropped += skip * packet;
                }
                let depth = pending.len();
                let frame = pending.pop_front().map(|(ms, _)| {
                    started = true;
                    delays.push(time + i * 1000 / 48 + LOOKAHEAD_US - ms * 1000);
                    let mut b: Block = [0.; 480];
                    let begin = (ms % 100) * 48;
                    b[..count].copy_from_slice(&tone[begin..begin + count]);
                    b
                });
                if started && frame.is_none() {
                    late += packet;
                }
                (stream, block_len) = if adaptive {
                    player.render(
                        frame,
                        std::mem::take(&mut discontinuity) || skip > 0,
                        count,
                        depth,
                        (device * 48 - i).div_ceil(count),
                    )
                } else {
                    (frame.unwrap_or([0.; 480]), count)
                };
                if started && stream[..count].iter().all(|x| x.abs() < 1e-6) {
                    quiet += packet;
                }
                offset = 0;
            }
            let consume = (device * 48 - i).min(block_len - offset);
            std::hint::black_box(&stream[offset..(offset + consume)]);
            i += consume;
            offset += consume;
        }
    }
    delays.sort_unstable();
    let p = |pct| delays[(delays.len() - 1) * pct / 100];
    [p(50), p(95), p(100), dropped, late, quiet]
}

fn main() {
    let repeats = if std::env::args().any(|arg| arg == "--sweep") {
        12
    } else {
        1
    };
    println!("profile,packet_ms,callback_ms,policy,seed,median_us,p95_us,max_us,discarded_ms,underrun_ms,silent_ms");
    for name in [
        "clean", "wifi", "burst", "spikes", "drift", "early", "recovery", "spread",
    ] {
        for (packet, device, adaptive) in [
            (10, 10, false),
            (10, 10, true),
            (10, 5, false),
            (10, 5, true),
            (5, 5, true),
        ] {
            for seed in 0..repeats {
                let [p50, p95, max, discard, late, quiet] =
                    run(name, adaptive, packet, device, seed);
                let policy = if adaptive { "adaptive" } else { "baseline" };
                println!("{name},{packet},{device},{policy},{seed},{p50},{p95},{max},{discard},{late},{quiet}");
            }
        }
    }
}

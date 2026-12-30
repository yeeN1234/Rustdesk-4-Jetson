//! Real, encrypted TCP on loopback. Delay when the test peer may read data,
//! leaving encoding, socket writes and the audio callbacks independent.
//! This is a controlled receiver stall, not a measurement of a WAN.
use super::*;
use base::message_proto::Message;
use hbb_common::protobuf::Message as _;

const GAP: usize = 330;
const TOTAL: usize = WARM_MS + GAP * PULSES + TAIL_MS;

#[derive(Debug, Clone, Copy)]
pub(super) enum Profile {
    Fixed,
    Jitter,
    Blocked,
}

impl Profile {
    fn delay(self, ms: usize) -> u64 {
        let extra = match self {
            Self::Fixed => 0,
            Self::Jitter => {
                // Use the same trace at both packet rates. Its time resolution
                // is 10 ms. TCP order is preserved when a later deadline wins.
                let mut x = (ms / 10 + 1) as u32;
                x = (x ^ (x >> 15)).wrapping_mul(0x2c1b3c6d);
                x = (x ^ (x >> 12)).wrapping_mul(0x297a2d39);
                (x ^ (x >> 15)) as u64 % 14
            }
            // Gate the read just before six deliberately selected markers.
            // Count those separately when interpreting the result.
            Self::Blocked if (ms + 10) % (4 * GAP) == WARM_MS + GAP => 65,
            Self::Blocked => 0,
        };
        8 + extra
    }
}

fn send_timed(
    mode: Mode,
    interval: usize,
    runtime: &tokio::runtime::Handle,
    peer: &mut Peer,
    stamps: mpsc::SyncSender<Instant>,
) -> ResultType<()> {
    let mut codec = match mode {
        Mode::Previous => Encoder::new(HZ, Mono, LowDelay)?,
        _ => encoder()?,
    };
    let shape = marker();
    let silence = [0.; SAMPLES];
    let start = Instant::now();
    for (index, ms) in (0..TOTAL).step_by(interval).enumerate() {
        let due = start + Duration::from_millis(ms as u64);
        thread::sleep(due.saturating_duration_since(Instant::now()));
        let offset = ms.saturating_sub(WARM_MS);
        let active = ms >= WARM_MS && offset < GAP * PULSES && offset % GAP < WIDTH_MS;
        let signal = if active {
            &shape[offset % GAP * 48..]
        } else {
            &silence[..]
        };
        let sent = Instant::now();
        let data = codec.encode_vec_float(&signal[..interval * 48], 1275)?;
        let mut msg = message(1, Action::AUDIO, data);
        if !matches!(mode, Mode::Previous) {
            msg.mut_microphone().sequence = index as u64 + 1;
        }
        runtime.block_on(async { hbb_common::timeout(1000, peer.send(&msg)).await })??;
        // A separate test-only channel holds timestamps, never audio. Do
        // not silently change the requested load by blocking on the queue.
        ensure!(
            stamps.try_send(sent).is_ok(),
            "Test timestamp queue unavailable"
        );
    }
    Ok(())
}

pub(super) fn transfer(
    profile: Profile,
    mode: Mode,
    runtime: &tokio::runtime::Handle,
    peer: &mut Peer,
    far: &mut Peer,
    sink: &mut Playback,
    guard: &thread::JoinHandle<ResultType<u128>>,
) -> ResultType<(Vec<Instant>, Vec<u64>)> {
    let interval = if sink.fast() { 5 } else { 10 };
    let mut sent = vec![];
    let mut ingress = vec![];
    thread::scope(|scope| -> ResultType<()> {
        let (tx, rx) = mpsc::sync_channel(64);
        let writer = scope.spawn(move || send_timed(mode, interval, runtime, peer, tx));
        for (index, ms) in (0..TOTAL).step_by(interval).enumerate() {
            let time = rx.recv_timeout(Duration::from_secs(2))?;
            let due = time + Duration::from_millis(profile.delay(ms));
            thread::sleep(due.saturating_duration_since(Instant::now()));
            ensure!(!guard.is_finished(), "Lost exclusive test use");
            let bytes = runtime
                .block_on(async { hbb_common::timeout(1000, far.next()).await })?
                .context("EOF")??;
            let frame = Message::parse_from_bytes(&bytes)?.take_microphone();
            let at = Instant::now();
            let sequence = if matches!(mode, Mode::Previous) {
                0
            } else {
                index as u64 + 1
            };
            ensure!(
                frame.sequence == sequence
                    && frame.stream_id == 1
                    && frame.action.enum_value() == Ok(Action::AUDIO),
                "Unexpected frame"
            );
            if (WARM_MS..WARM_MS + PULSES * GAP).contains(&ms) && (ms - WARM_MS) % GAP == 0 {
                sent.push(time);
                ingress.push(at.duration_since(time).as_micros() as u64);
            }
            sink.push(&Packet {
                at,
                sequence,
                opus: frame.opus.to_vec(),
            })?;
        }
        writer
            .join()
            .map_err(|_| hbb_common::anyhow::anyhow!("Sender stopped"))??;
        Ok(())
    })?;
    ensure!(sent.len() == PULSES, "Incomplete marker trace");
    Ok((sent, ingress))
}

#[test]
fn same_gate_for_both_packet_sizes() {
    for interval in [5, 10] {
        let mut stalled = vec![];
        for ms in (0..TOTAL).step_by(interval) {
            assert!((8..=21).contains(&Profile::Jitter.delay(ms)));
            if Profile::Blocked.delay(ms) == 73 {
                stalled.push((ms + 10 - WARM_MS) / GAP);
                assert_eq!((ms + 10 - WARM_MS) % GAP, 0);
            }
        }
        assert_eq!(stalled, [1, 5, 9, 13, 17, 21]);
    }
}

#[tokio::test]
#[ignore = "Controlled timing on encrypted loopback and a nondefault, idle 48 kHz VB-CABLE"]
async fn gated_delivery() -> ResultType<()> {
    ensure!(
        std::env::var("RUSTDESK_TEST_VIRTUAL_MIC").as_deref() == Ok("1"),
        "Opt-in required"
    );
    let round: usize = std::env::var("RUSTDESK_TEST_LINK_ROUND")?.parse()?;
    ensure!((1..=6).contains(&round), "Round must be 1..6");
    let mut profiles = [Profile::Fixed, Profile::Jitter, Profile::Blocked];
    profiles.rotate_left((round - 1) % 3);
    let mut modes = [Mode::Previous, Mode::Compatible, Mode::Mixed, Mode::Fast];
    if round % 2 == 0 {
        modes.reverse();
    }
    let runtime = tokio::runtime::Handle::current();
    tokio::task::spawn_blocking(move || {
        for profile in profiles {
            for mode in modes {
                let (mut peer, mut far) = runtime.block_on(loopback())?;
                let report = trial(mode, Measure::Link(profile), &runtime, &mut peer, &mut far)?;
                for index in 0..PULSES {
                    let (delay, gain) = match report.positions.iter().position(|p| *p == index) {
                        Some(p) => (report.delays[p], format!("{:.2}", report.levels[p])),
                        None => (0, "NA".to_string()),
                    };
                    println!("gate round={round} profile={profile:?} mode={mode:?} marker={index} ingress_us={} delay_us={delay} gain_db={gain}", report.ingress[index]);
                }
                thread::sleep(Duration::from_millis(400));
            }
        }
        Ok(())
    }).await?
}

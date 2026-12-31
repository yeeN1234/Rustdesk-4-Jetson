//! On-demand, synthetic ONLY. Use a process we started or an encrypted
//! loopback peer and an idle, nondefault VB-CABLE. Never write audio to disk.
use super::tests::{loopback, transmit};
use super::*;
use crate::microphone::{message, Action, Packet};
use hbb_common::{tokio, Stream as Peer};
use std::time::{Duration, Instant};
use windows::Win32::Media::Audio::eAll;

mod network;

const PULSES: usize = 24;
const WIDTH_MS: usize = 10;
const SPACING_MS: usize = 180;
const WARM_MS: usize = 400;
const TAIL_MS: usize = 250;

// Exercise the same chooser, ephemeral key, worker, FIFO, gain and exit
// path as the toolbar. Only our own synthetic child can be selected.
#[test]
#[ignore = "Opt in to the application mixer check. No microphone or desktop capture"]
fn selected_application() -> ResultType<()> {
    use std::process::{Command, Stdio};
    const ENV: &str = "RUSTDESK_TEST_AUDIO_APP";
    const LEVEL: f32 = 1.0e-6;
    const HZ_TEST: f32 = 1100.;
    let _com = Com::init()?;
    let en = enumerator()?;
    if std::env::var(ENV).as_deref() == Ok("tone-child") {
        // Below one 16-bit LSB. Never change any endpoint or volume.
        for adapter in [VB, NATIVE] {
            ensure!(
                !default_for_any_role(&en, eRender, adapter)?,
                "Virtual default speaker"
            );
        }
        let dev = cpal::default_host()
            .default_output_device()
            .context("No local speaker")?;
        let format = dev.default_output_config()?;
        let cfg = config(&format)?;
        ensure!(
            format.sample_format() == SampleFormat::F32,
            "Need float output"
        );
        let mut tick = 0;
        let rate = cfg.sample_rate.0;
        let channels = cfg.channels as usize;
        let sound = dev.build_output_stream(
            &cfg,
            move |data: &mut [f32], _| {
                for frame in data.chunks_exact_mut(channels) {
                    let angle = std::f32::consts::TAU * HZ_TEST * tick as f32 / rate as f32;
                    frame.fill(LEVEL * angle.sin());
                    tick = (tick + 1) % rate;
                }
            },
            |_| (),
            None,
        )?;
        sound.play()?;
        thread::sleep(Duration::from_secs(3));
        return Ok(());
    }
    ensure!(std::env::var(ENV).as_deref() == Ok("1"), "Opt-in required");
    let exe = std::env::current_exe()?;
    let mut child = Command::new(&exe)
        .args([
            "--ignored",
            "--exact",
            "microphone::audio::probe::selected_application",
        ])
        .env(ENV, "tone-child")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .spawn()?;
    let end = Instant::now() + Duration::from_secs(2);
    let app = loop {
        ensure!(child.try_wait()?.is_none(), "Renderer exited");
        if let Some(app) = applications()?.into_iter().find(|a| a.pid == child.id()) {
            break app;
        }
        ensure!(Instant::now() < end, "Synthetic application not listed");
        thread::sleep(Duration::from_millis(25));
    };
    ensure!(
        exe.file_name().and_then(|n| n.to_str()) == Some(app.name.as_str()),
        "Unexpected process"
    );
    let key = app.key();
    let list: Vec<serde_json::Value> = serde_json::from_str(&applications_json()?)?;
    ensure!(
        list.iter().any(|i| i["id"] == key && i["name"] == app.name),
        "Chooser entry missing"
    );
    let mix = crate::microphone::Mix::parse(
        &serde_json::json!({
            "primary": "0".repeat(64), "source": key, "percent": 50
        })
        .to_string(),
    )
    .context("Invalid mixer request")?;
    let failed = Arc::new(AtomicBool::new(false));
    let (mut aux, stream, _) = Auxiliary::start(mix.clone(), "", failed.clone())?;
    let mut peaks = vec![];
    let deadline = Instant::now() + Duration::from_millis(1400);
    while peaks.len() < 80 && Instant::now() < deadline {
        if aux.frames.is_empty() {
            thread::sleep(Duration::from_millis(1));
            continue;
        }
        let mut silent = [0.; SAMPLES];
        aux.combine(&mut silent)?;
        let (mut x, mut y) = (0., 0.);
        for (i, v) in silent.iter().enumerate() {
            let (s, c) = (std::f32::consts::TAU * HZ_TEST * i as f32 / HZ as f32).sin_cos();
            x += c * v;
            y += s * v;
        }
        peaks.push(2. * f32::hypot(x, y) / SAMPLES as f32 / LEVEL);
    }
    peaks.sort_by(f32::total_cmp);
    ensure!(peaks.len() >= 50, "Insufficient process audio");
    let ratio = peaks[peaks.len() / 2];
    println!(
        "synthetic app blocks={} relative_amplitude={ratio:.4}",
        peaks.len()
    );
    ensure!((0.001..0.56).contains(&ratio), "Invalid auxiliary level");
    ensure!(child.wait()?.success(), "Renderer failed");
    for _ in 0..50 {
        if failed.load(Ordering::Relaxed) {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    ensure!(
        failed.load(Ordering::Relaxed),
        "App exit must terminate the route"
    );
    drop(stream);
    ensure!(
        Auxiliary::start(mix, "", Arc::new(AtomicBool::new(false))).is_err(),
        "Stale app was reused"
    );
    Ok(())
}

// 10 ms, 600–4800 Hz, with a raised-cosine envelope.
fn marker() -> Block {
    let cycles = std::f32::consts::TAU;
    std::array::from_fn(|i| {
        let t = i as f32 / HZ as f32;
        (cycles * (600. + 210_000. * t) * t).sin()
            * 0.06
            * (1. - (cycles * i as f32 / SAMPLES as f32).cos())
    })
}

// Reproduce the previous float CPAL queue exactly: read one 10 ms
// block or fill with zeros. Only the benchmark uses this callback.
fn baseline(device: Device) -> ResultType<Playback> {
    let com = Com::init()?;
    let format = device.default_output_config()?;
    let cfg = config(&format)?;
    ensure!(
        format.sample_format() == SampleFormat::F32 && cfg.sample_rate.0 == HZ,
        "Need 48 kHz float"
    );
    let receiver = Receiver::new(HZ)?;
    let ready = receiver.ready.clone();
    let failed = Arc::new(AtomicBool::new(false));
    let error = failed.clone();
    let channels = cfg.channels as usize;
    let mut current = [0.; SAMPLES];
    let mut index = SAMPLES;
    let stream = device.build_output_stream(
        &cfg,
        move |dst: &mut [f32], _| {
            for frame in dst.chunks_exact_mut(channels) {
                if index == SAMPLES {
                    current = ready.pop().map(|f| f.pcm).unwrap_or([0.; SAMPLES]);
                    index = 0;
                }
                frame.fill(current[index].clamp(-1., 1.));
                index += 1;
            }
        },
        move |_| error.store(true, Ordering::Relaxed),
        None,
    )?;
    stream.play()?;
    Ok(Playback {
        _stream: AudioStream::Shared { _stream: stream },
        cable_stop: None,
        receiver,
        failed,
        _com: com,
    })
}

#[derive(Clone, Copy, Debug)]
enum Mode {
    Previous,
    Compatible,
    Mixed,
    Fast,
}

enum Measure {
    Latency,
    Sustained,
    Link(network::Profile),
}

struct Report {
    positions: Vec<usize>,
    ingress: Vec<u64>,
    delays: Vec<u64>,
    levels: Vec<f32>,
    jitter: Vec<u64>,
}

fn analyze(
    captured: Vec<Frame>,
    sent: Vec<Instant>,
    shape: &Block,
    search_ms: usize,
    minimum: usize,
) -> ResultType<Report> {
    let samples: Vec<_> = captured.iter().flat_map(|f| f.pcm).collect();
    let energy: f32 = shape.iter().map(|x| x * x).sum();
    let mut positions = vec![];
    let mut delays = vec![];
    let mut levels = vec![];
    for (position, at) in sent.into_iter().enumerate() {
        // The search window ends before the next marker.
        let near = captured.partition_point(|frame| frame.at < at) * SAMPLES;
        let end = (near + search_ms * 48).min(samples.len().saturating_sub(SAMPLES));
        let mut best = (0., 0);
        for i in near..end {
            let window = &samples[i..i + SAMPLES];
            if window[SAMPLES / 2].abs() < 0.0001 && window[SAMPLES / 2 + 1].abs() < 0.0001 {
                continue;
            }
            let r = window.iter().zip(shape).map(|(x, y)| x * y).sum::<f32>() / energy;
            if r > best.0 {
                best = (r, i);
            }
        }
        if best.0 < 0.3 {
            continue;
        }
        positions.push(position);
        let received = captured[best.1 / SAMPLES].at;
        delays.push(received.saturating_duration_since(at).as_micros() as u64);
        let power = samples[best.1..best.1 + SAMPLES]
            .iter()
            .map(|x| x * x)
            .sum::<f32>();
        levels.push(10. * (power / energy).log10());
    }
    ensure!(
        delays.len() >= minimum,
        "Too few markers detected ({}/{PULSES})",
        delays.len()
    );
    Ok(Report {
        positions,
        ingress: vec![],
        delays,
        levels,
        jitter: vec![],
    })
}

const LEVELS: [i32; 4] = [-48, -30, -18, -6];
const LEVEL_START: usize = WARM_MS + PULSES * SPACING_MS + TAIL_MS;

fn mixed_tones(ms: usize) -> Block {
    let level = 10f32.powf(LEVELS[ms / 1000] as f32 / 20.);
    let generate = |hz: f32| -> Block {
        std::array::from_fn(|i| {
            let seconds = (ms % 20 * 48 + i) as f32 / HZ as f32;
            level * (std::f32::consts::TAU * hz * seconds).sin()
        })
    };
    let mut voice = generate(950.);
    mic_audio::mix(&mut voice, &generate(1550.), 50);
    voice
}

// Twenty milliseconds contains integral cycles of both calibration tones.
fn gain(chunk: &[Frame], hz: f32, level: i32) -> f32 {
    let (mut re, mut im) = (0., 0.);
    for (j, &sample) in chunk.iter().flat_map(|f| f.pcm.iter()).enumerate() {
        let (s, c) = (std::f32::consts::TAU * hz * j as f32 / HZ as f32).sin_cos();
        re += c * sample;
        im += s * sample;
    }
    20. * (f32::hypot(re, im) / SAMPLES as f32).max(1e-9).log10() - level as f32
}

fn check_mix_levels(captured: &[Frame], start: Instant) -> ResultType<()> {
    for (i, level) in LEVELS.into_iter().enumerate() {
        let on = start + Duration::from_millis((LEVEL_START + i * 1000) as u64);
        let mut gains = [vec![], vec![]];
        for chunk in captured.chunks_exact(2) {
            let elapsed = chunk[0].at.saturating_duration_since(on).as_millis();
            // Leave room for the cable delay and both transitions.
            if !(260..=940).contains(&elapsed) {
                continue;
            }
            for (hz, values) in [950., 1550.].into_iter().zip(&mut gains) {
                values.push(gain(chunk, hz, level));
            }
        }
        let mean = |v: &[f32]| v.iter().sum::<f32>() / v.len() as f32;
        ensure!(gains[0].len() >= 20, "Not enough steady-state audio");
        let drift = mean(&gains[0][gains[0].len() - 8..]) - mean(&gains[0][..8]);
        for g in &mut gains {
            g.sort_by(f32::total_cmp);
        }
        let median = |index: usize| gains[index][gains[index].len() / 2];
        let (main, aux) = (median(0), median(1));
        println!(
            "mix level={level}dBFS main_gain={main:.2}dB aux_gain={aux:.2}dB change={drift:.2}dB"
        );
        ensure!(
            main.abs() < 2. && (aux + 6.02).abs() < 2. && drift.abs() < 2.,
            "Unexpected mix level"
        );
    }
    Ok(())
}

// Explicit long-run opt-in. Memory is bounded by the fixed test duration.
const STEADY_MS: usize = 120_000;
const LONG_RUN_MS: usize = 1_800_000;

// A fixed-frequency measurement is sensitive to time compression. Track
// the two-tone energy and phase at 950 Hz independently over the same 20 ms.
fn level_and_shift(frames: &[Frame]) -> (f32, f32) {
    let mut power = 0.;
    let mut parts = [(0., 0.); 2];
    for (t, frame) in frames.iter().enumerate() {
        for (i, &v) in frame.pcm.iter().enumerate() {
            power += v * v;
            let angle = std::f32::consts::TAU * 950. * (t * SAMPLES + i) as f32 / HZ as f32;
            let (sin, cos) = angle.sin_cos();
            parts[t].0 += cos * v;
            parts[t].1 -= sin * v;
        }
    }
    let [(x, y), (a, b)] = parts;
    // The halves start 10 ms apart, giving an unambiguous range of +/-50 Hz.
    let hz = (x * b - y * a).atan2(x * a + y * b) * 100. / std::f32::consts::TAU;
    // -30 dBFS peak at 950 Hz, auxiliary at half amplitude.
    let ratio = power / ((SAMPLES * 2) as f32 * 0.001 * 1.25 * 0.5);
    (10. * ratio.max(1e-12).log10(), hz)
}

#[test]
fn distinguish_time_compression_from_level_loss() {
    let metrics = |speed: f32, amp: f32| {
        let frames: [Frame; 2] = std::array::from_fn(|k| Frame {
            at: Instant::now(),
            sequence: k as u64 + 1,
            count: SAMPLES,
            pcm: std::array::from_fn(|i| {
                let phase = std::f32::consts::TAU * (k * SAMPLES + i) as f32 / HZ as f32 * speed;
                amp * 10f32.powf(-1.5) * ((phase * 950.).sin() + 0.5 * (phase * 1550.).sin())
            }),
        });
        let (db, hz) = level_and_shift(&frames);
        (db, hz, gain(&frames, 1550., -30))
    };
    let (db, hz, aux) = metrics(1., 1.);
    assert!(db.abs() < 0.01 && hz.abs() < 0.1 && (aux + 6.02).abs() < 0.01);
    let (db, hz, aux) = metrics(1.025, 1.);
    assert!(db.abs() < 0.3 && (hz - 23.75).abs() < 2. && aux < -12.);
    let (db, hz, _) = metrics(1., 0.5);
    assert!((db + 6.02).abs() < 0.01 && hz.abs() < 0.1);
}

fn check_sustained(captured: &[Frame], start: Instant, duration: usize) -> ResultType<()> {
    let on = start + Duration::from_millis((LEVEL_START + 500) as u64);
    let mut bins: Vec<Vec<[f32; 4]>> = (0..duration / 10_000).map(|_| vec![]).collect();
    for frames in captured.chunks_exact(2) {
        if let Some(time) = frames[0].at.checked_duration_since(on) {
            if let Some(group) = bins.get_mut(time.as_millis() as usize / 10_000) {
                let (db, hz) = level_and_shift(frames);
                group.push([gain(frames, 950., -30), gain(frames, 1550., -30), db, hz]);
            }
        }
    }
    for (i, group) in bins.iter().enumerate() {
        ensure!(group.len() >= 475, "Too few 20 ms observations");
        let mut values = [vec![], vec![], vec![], vec![]];
        for pair in group {
            for (list, &v) in values.iter_mut().zip(pair) {
                list.push(v);
            }
        }
        for v in &mut values {
            v.sort_by(f32::total_cmp);
        }
        let primary = values[0][group.len() / 2];
        let secondary = values[1][group.len() / 2];
        let dips = group.iter().filter(|g| g[0] < -3. || g[1] < -9.02).count();
        let losses = group.iter().filter(|g| g[2] < -3.).count();
        let shifted = group
            .iter()
            .filter(|g| g[3].abs() > 5. && g[2] >= -3.)
            .count();
        let power_db = values[2][group.len() / 2];
        let power_p05 = values[2][group.len() / 20];
        let offset_p95 = values[3][group.len() * 95 / 100];
        if dips + losses + shifted != 0 {
            let hz = values[3].iter().copied().map(f32::abs).fold(0., f32::max);
            println!("extreme end_s={} min_main_db={:.3} min_aux_db={:.3} min_power_db={:.3} max_abs_hz={hz:.3}", (i+1)*10, values[0][0], values[1][0], values[2][0]);
        }
        println!("steady end_s={} windows={} main_db={primary:.3} aux_db={secondary:.3} main_p05_db={:.3} aux_p05_db={:.3} dips={dips} power_db={power_db:.3} power_p05_db={power_p05:.3} freq_p95_hz={offset_p95:.3} losses={losses} shifted={shifted}",
            (i+1)*10, group.len(), values[0][group.len()/20], values[1][group.len()/20]);
        ensure!(
            primary.abs() < 1. && (secondary + 6.02).abs() < 1.,
            "Sustained gain outside tolerance"
        );
    }
    Ok(())
}

// During an extended test stop if the test cable becomes a default or
// another session joins. Never query or print other processes' identities.
fn cable_test_only(en: &IMMDeviceEnumerator) -> ResultType<()> {
    use windows::core::Interface;
    for flow in [eCapture, eRender] {
        ensure!(
            !default_for_any_role(en, flow, VB)?,
            "Virtual endpoint became default"
        );
    }
    unsafe {
        let devices = en.EnumAudioEndpoints(eAll, DEVICE_STATE_ACTIVE)?;
        for i in 0..devices.GetCount()? {
            let dev = devices.Item(i)?;
            if name(&dev, &PKEY_DeviceInterface_FriendlyName)? != VB {
                continue;
            }
            let manager: IAudioSessionManager2 = dev.Activate(CLSCTX_INPROC_SERVER, None)?;
            let sessions = manager.GetSessionEnumerator()?;
            for j in 0..sessions.GetCount()? {
                let session = sessions.GetSession(j)?;
                if session.GetState()? == AudioSessionStateActive {
                    let session: IAudioSessionControl2 = session.cast()?;
                    ensure!(
                        session.GetProcessId()? == std::process::id(),
                        "Virtual endpoint busy"
                    );
                }
            }
        }
    }
    Ok(())
}

fn trial(
    mode: Mode,
    measure: Measure,
    runtime: &tokio::runtime::Handle,
    peer: &mut Peer,
    far: &mut Peer,
) -> ResultType<Report> {
    let _com = Com::init()?;
    let en = enumerator()?;
    let (_, source) = cable(&en, eCapture, VB)?;
    let (_, sink) = cable(&en, eRender, VB)?;
    for flow in [eCapture, eRender] {
        ensure!(
            !default_for_any_role(&en, flow, VB)?,
            "Refusing a default endpoint"
        );
    }
    ensure!(!cable_in_use(&en, eAll)?, "Virtual device busy");
    let input_device = cpal_device(eCapture, &source)?;
    let format = input_device.default_input_config()?;
    let cfg = config(&format)?;
    ensure!(
        format.sample_format() == SampleFormat::F32 && cfg.sample_rate.0 == HZ,
        "Need 48 kHz float"
    );
    let steady = matches!(measure, Measure::Sustained);
    let duration = if !steady {
        0
    } else if std::env::var("RUSTDESK_TEST_AUDIO_LONG").as_deref() == Ok("1") {
        LONG_RUN_MS
    } else {
        STEADY_MS
    };
    let (tx, rx) = mpsc::sync_channel(1100 + duration / 10);
    let failed = Arc::new(AtomicBool::new(false));
    let stream = input::<f32>(
        &input_device,
        &cfg,
        move |frame| {
            let _ = tx.try_send(frame);
        },
        failed.clone(),
    )?;
    stream.play()?;
    ensure!(!cable_in_use(&en, eRender)?, "Unexpected render session");
    let mut playback = match mode {
        Mode::Previous => baseline(cpal_device(eRender, &sink)?)?,
        _ => playback(
            matches!(mode, Mode::Fast),
            matches!(mode, Mode::Mixed),
            false,
            None,
        )?
        .context("Virtual cable in use")?,
    };
    if matches!(mode, Mode::Fast) && !playback.fast() {
        bail!("Fast 5 ms output unavailable, refusing to mislabel fallback");
    }
    if matches!(mode, Mode::Mixed) {
        ensure!(
            matches!(&playback._stream, AudioStream::Native { .. }) && !playback.fast(),
            "Expected a 10 ms packet and 5 ms render period"
        );
    }
    let mut sent = vec![];
    let mut jitter = vec![];
    let shape = marker();
    let silence = [0.; SAMPLES];
    let packet_ms = if playback.fast() { 5 } else { 10 };
    let mut seq = 0;
    // Poll the device on a separate test thread. COM enumeration can take
    // longer than an entire audio callback, especially under build load.
    let (finish, guard) = mpsc::channel::<()>();
    let watchdog = if !matches!(measure, Measure::Latency) {
        cable_test_only(&en)?;
        Some(thread::spawn(move || -> ResultType<u128> {
            let _com = Com::init()?;
            let en = enumerator()?;
            let mut maximum = 0;
            while matches!(
                guard.recv_timeout(Duration::from_millis(500)),
                Err(mpsc::RecvTimeoutError::Timeout)
            ) {
                let start = Instant::now();
                cable_test_only(&en)?;
                maximum = maximum.max(start.elapsed().as_micros());
            }
            Ok(maximum)
        }))
    } else {
        None
    };
    if let Measure::Link(link) = measure {
        let (times, ingress) = network::transfer(
            link,
            mode,
            runtime,
            peer,
            far,
            &mut playback,
            watchdog.as_ref().context("No guard")?,
        )?;
        ensure!(
            !failed.load(Ordering::Relaxed) && !playback.failed(),
            "Audio device error"
        );
        drop(finish);
        watchdog
            .context("Guard missing")?
            .join()
            .map_err(|_| hbb_common::anyhow::anyhow!("Guard stopped"))??;
        drop(playback);
        drop(stream);
        let mut report = analyze(rx.try_iter().collect(), times, &shape, 300, 1)?;
        report.ingress = ingress;
        return Ok(report);
    }
    let mut codec = match mode {
        Mode::Previous => Encoder::new(HZ, Mono, LowDelay)?,
        _ => encoder()?,
    };
    let start = Instant::now();
    let check_mix = !steady && matches!(mode, Mode::Mixed);
    let total = LEVEL_START
        + if steady {
            duration + 1000
        } else if check_mix {
            LEVELS.len() * 1000 + TAIL_MS
        } else {
            0
        };
    for ms in (0..total).step_by(packet_ms) {
        ensure!(
            !watchdog.as_ref().is_some_and(|t| t.is_finished()),
            "Lost exclusive test use"
        );
        let when = start + Duration::from_millis(ms as u64);
        thread::sleep(when.saturating_duration_since(Instant::now()));
        let now = Instant::now();
        jitter.push(now.saturating_duration_since(when).as_micros() as u64);
        let offset = ms.saturating_sub(WARM_MS);
        let pulse = ms >= WARM_MS && offset < PULSES * SPACING_MS && offset % SPACING_MS < WIDTH_MS;
        let tones;
        let data = if steady && ms >= LEVEL_START {
            tones = mixed_tones(1000 + (ms - LEVEL_START) % 1000);
            &tones[..]
        } else if check_mix && (LEVEL_START..LEVEL_START + LEVELS.len() * 1000).contains(&ms) {
            tones = mixed_tones(ms - LEVEL_START);
            &tones[..]
        } else if pulse {
            let index = (offset % SPACING_MS) * 48;
            if index == 0 {
                sent.push(now);
            }
            &shape[index..]
        } else {
            &silence[..]
        };
        let opus = codec.encode_vec_float(&data[..packet_ms * 48], 1275)?;
        let mut msg = message(1, Action::AUDIO, opus);
        if !matches!(mode, Mode::Previous) {
            seq += 1;
            msg.mut_microphone().sequence = seq;
        }
        let frame = runtime.block_on(transmit(peer, far, msg))?;
        playback.push(&Packet {
            at: Instant::now(),
            sequence: frame.sequence,
            opus: frame.opus.to_vec(),
        })?;
    }
    ensure!(
        !failed.load(Ordering::Relaxed) && !playback.failed(),
        "Audio device error"
    );
    drop(finish);
    if let Some(handle) = watchdog {
        let maximum = handle
            .join()
            .map_err(|_| hbb_common::anyhow::anyhow!("Test guard stopped"))??;
        println!("steady_duration_s={}", duration / 1000);
        let mut wake = jitter.clone();
        wake.sort_unstable();
        println!(
            "route={mode:?} max_guard_us={maximum} wake_p95_us={} wake_max_us={} late_periods={}",
            wake[wake.len() * 95 / 100],
            wake[wake.len() - 1],
            wake.iter()
                .filter(|&&us| us > packet_ms as u64 * 1000)
                .count()
        );
    }
    drop(playback);
    drop(stream);
    let mut captured = rx.try_iter().collect::<Vec<_>>();
    if check_mix {
        check_mix_levels(&captured, start)?;
    } else if steady {
        check_sustained(&captured, start, duration)?;
        // Marker analysis only needs the beginning. Avoid a second long copy.
        captured.truncate(LEVEL_START / 10 + 100);
    }
    let mut report = analyze(captured, sent, &shape, 155, PULSES * 3 / 4)?;
    report.jitter = jitter;
    Ok(report)
}

#[tokio::test]
#[ignore = "Synthetic gain and dropout test, idle nondefault VB-CABLE only"]
async fn sustained_mix() -> ResultType<()> {
    ensure!(
        std::env::var("RUSTDESK_TEST_VIRTUAL_MIC").as_deref() == Ok("1"),
        "Opt-in required"
    );
    let (mut peer, mut far) = loopback().await?;
    let runtime = tokio::runtime::Handle::current();
    tokio::task::spawn_blocking(move || {
        let mode = match std::env::var("RUSTDESK_TEST_AUDIO_MODE").as_deref() {
            Ok("Previous") => Mode::Previous,
            Ok("Fast") => Mode::Fast,
            Ok("Compatible") => Mode::Compatible,
            Ok("Mixed") | Err(_) => Mode::Mixed,
            _ => bail!("Unknown synthetic route"),
        };
        trial(mode, Measure::Sustained, &runtime, &mut peer, &mut far).map(|_| ())
    })
    .await?
}

#[tokio::test]
#[ignore = "Manual synthetic timing test, idle nondefault 48 kHz VB-CABLE only"]
async fn virtual_latency() -> ResultType<()> {
    ensure!(
        std::env::var("RUSTDESK_TEST_VIRTUAL_MIC").as_deref() == Ok("1"),
        "Opt-in required"
    );
    let (mut peer, mut far) = loopback().await?;
    let runtime = tokio::runtime::Handle::current();
    tokio::task::spawn_blocking(move || {
        use Mode::*;
        let mut results = [Previous, Compatible, Mixed, Fast].map(|mode| (mode, vec![], vec![], vec![]));
        for index in [0, 1, 2, 3, 3, 2, 1, 0] {
            let (mode, delays, levels, jitter) = &mut results[index];
            let report = trial(*mode, Measure::Latency, &runtime, &mut peer, &mut far)?;
            delays.extend(report.delays);
            levels.extend(report.levels);
            jitter.extend(report.jitter);
            thread::sleep(Duration::from_millis(400));
        }
        for (mode, mut delays, mut levels, mut jitter) in results {
            delays.sort_unstable();
            levels.sort_by(f32::total_cmp);
            jitter.sort_unstable();
            let percentile = |p| delays[(delays.len()-1) * p / 100];
            println!("{mode:?} markers={}/{} p50_us={} p95_us={} max_us={} median_db={:.2} sender_wake_p95_us={}",
                delays.len(), 2 * PULSES, percentile(50usize), percentile(95usize), percentile(100usize),
                levels[levels.len()/2], jitter[(jitter.len()-1) * 95 / 100]);
        }
        Ok(())
    }).await?
}

// The controller normally opens the microphone on READY. This test deliberately
// substitutes synthetic packets there. The receiving worker, authorization
// change, cable and encrypted transport are all real. No live input is opened.
#[tokio::test]
#[ignore = "Synthetic network interruptions and permission revocation, idle VB-CABLE only"]
async fn stall_and_revoke() -> ResultType<()> {
    use crate::microphone::{Controller, Event, Mix, Target};
    ensure!(
        std::env::var("RUSTDESK_TEST_VIRTUAL_MIC").as_deref() == Ok("1")
            && hbb_common::config::Config::get_option(base::config::keys::OPTION_NATIVE_MICROPHONE)
                != "Y",
        "Requires explicit VB-CABLE test opt-in"
    );
    let (mut peer, mut far) = loopback().await?;
    let runtime = tokio::runtime::Handle::current();
    tokio::task::spawn_blocking(move || {
        let _com = Com::init()?;
        let en = enumerator()?;
        for mixed in [false, true] {
            cable_test_only(&en)?;
            ensure!(!cable_in_use(&en, eAll)?, "Virtual device busy");
            let (_, source) = cable(&en, eCapture, VB)?;
            let device = cpal_device(eCapture, &source)?;
            let format = device.default_input_config()?;
            let cfg = config(&format)?;
            ensure!(format.sample_format() == SampleFormat::F32 && cfg.sample_rate.0 == HZ, "Need 48 kHz float");
            let (tx, rx) = mpsc::sync_channel(1200);
            let failed = Arc::new(AtomicBool::new(false));
            let monitor = input::<f32>(&device, &cfg, move |frame| { let _ = tx.try_send(frame); }, failed.clone())?;
            monitor.play()?;
            let mut sender = Controller::default();
            let mut target = Target::default();
            let request = if mixed {
                Event::StartMix(Mix {primary:"a".repeat(64),source:"b".repeat(64),percent:50})
            } else {
                Event::Toggle("a".repeat(64))
            };
            let open = sender.event(request,true,false).send.context("no OPEN")?;
            let req = runtime.block_on(transmit(&mut peer, &mut far, open))?;
            let id = req.stream_id;
            let resp = runtime.block_on(target.receive(req,true,false)).context("no reply")?;
            let ready = runtime.block_on(transmit(&mut far,&mut peer,resp))?;
            ensure!(ready.action.enum_value() == Ok(Action::READY) && ready.short_frames != mixed, "Unexpected timing mode");
            // Do not call sender.reply(READY). The test source is always synthetic.
            sender.event(Event::Started(id, "synthetic".into()), true, false);
            let slots = Arc::new(tokio::sync::Semaphore::new(1));
            let mut codec = encoder()?;
            let step = if mixed {10} else {5};
            let (done, finish) = mpsc::channel::<()>();
            let monitor_owner = thread::spawn(move || -> ResultType<()> {
                let _com = Com::init()?;
                let en = enumerator()?;
                while matches!(finish.recv_timeout(Duration::from_millis(500)), Err(mpsc::RecvTimeoutError::Timeout)) {
                    cable_test_only(&en)?;
                }
                Ok(())
            });
            let start = Instant::now();
            let mut last = None;
            for ms in (0..8000).step_by(step) {
                ensure!(!monitor_owner.is_finished(), "Unexpected cable use");
                thread::sleep((start+Duration::from_millis(ms as u64)).saturating_duration_since(Instant::now()));
                let pcm = mixed_tones(1000+ms%1000);
                let packet = Packet {
                    at: Instant::now(),
                    sequence: (ms/step + 1) as u64,
                    opus: codec.encode_vec_float(&pcm[..step*48],1275)?,
                };
                // One local packet loss, then two consecutive losses.
                if ms == 2000 || (4000..4000+2*step).contains(&ms) { continue; }
                let event = Event::Packet(id,packet,Arc::new(slots.clone().try_acquire_owned()?));
                let message = sender.event(event,true,false).send.context("missing packet")?;
                let req = runtime.block_on(transmit(&mut peer, &mut far, message))?;
                // Hold delivery, then catch up in order, as on an ordered stream.
                if let Some(delay) = match ms {1000=>Some(15),3000=>Some(30),5000=>Some(65),_=>None} {
                    thread::sleep(Duration::from_millis(delay));
                }
                if ms == 6000 {
                    ensure!(runtime.block_on(target.receive(req.clone(),true,false)).is_none(), "Replay failed");
                }
                if ms+step==8000 {last=Some(req.clone());}
                ensure!(runtime.block_on(target.receive(req,true,false)).is_none() && target.on(), "Early receiver exit");
            }
            let stopped = Instant::now();
            let deny = target.check(false).context("missing revocation")?;
            let reply = runtime.block_on(transmit(&mut far,&mut peer,deny))?;
            ensure!(reply.action.enum_value()==Ok(Action::DENIED),"unexpected reply");
            let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
            ensure!(sender.reply(reply,&tx).state==Some("denied") && !sender.on() && !target.on(), "Permission still active");
            // A stale packet cannot reopen the route even if permission returns.
            let stale = last.context("no stale packet")?;
            for _ in 0..12 {
                ensure!(runtime.block_on(target.receive(stale.clone(),true,false)).is_none() && !target.on(),"Stale data resumed output");
                thread::sleep(Duration::from_millis(40));
            }
            drop(done);
            monitor_owner.join().map_err(|_| hbb_common::anyhow::anyhow!("test guard failed"))??;
            drop(monitor);
            ensure!(!failed.load(Ordering::Relaxed),"monitor failed");
            let frames: Vec<_> = rx.try_iter().collect();
            let mut active = 0;
            let mut weak = 0;
            let mut tail = 0;
            let mut quiet = 0;
            for frame in &frames {
                if frame.at < stopped {continue;}
                let after = frame.at.duration_since(stopped).as_millis();
                if frame.pcm.iter().any(|v| v.abs() >= 0.0001) {tail = after;}
                if after >= 250 {quiet+=1;}
            }
            for pair in frames.chunks_exact(2) {
                if pair[0].at < start + Duration::from_millis(400) || pair[1].at > stopped { continue; }
                let (level,_) = level_and_shift(pair);
                if level < -3. { weak+=1; }
                if gain(pair,950.,-30).abs() < 2. && (gain(pair,1550.,-30)+6.02).abs() < 2. { active+=1; }
            }
            println!("stall packet_ms={step} active={active} weak={weak} last_signal_ms={tail} quiet_blocks={quiet}");
            ensure!(active >= 330 && weak < 20, "Stream failed to recover");
            ensure!(tail < 250 && quiet >= 15, "Signal persisted after revocation or capture incomplete");
        }
        Ok(())
    }).await?
}

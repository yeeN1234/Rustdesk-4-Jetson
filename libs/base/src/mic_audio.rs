//! PCM utilities shared by the Windows redirection path and its offline tests.
//! No device I/O, locks, heap allocation, or wall clock on the render path.
#[cfg(target_os = "android")]
pub mod android;

pub const RATE: u32 = 48_000;
pub const SAMPLES: usize = RATE as usize / 100;
pub type Block = [f32; SAMPLES];
const HISTORY: usize = 2 * SAMPLES;
const FADE_MS: usize = 30;
const SURPLUS_MS: usize = 6_000;
const CUSHION_MS: usize = 35;

/// Adapt to the *minimum* surplus observed at the speaker.
/// No startup prebuffer. A short stall naturally leaves a cushion after the
/// ordered stream catches up. Only recover it if it has stayed unnecessary
/// through six seconds of callbacks. Longer queues drain immediately but
/// gradually, keeping complete packets where possible.
pub struct Playout {
    surplus_ms: usize,
    hold_ms: usize,
    missing_ms: usize,
    started: bool,
    history: [f32; HISTORY],
    last: f32,
    lag: usize,
    trim_budget: usize,
}

impl Default for Playout {
    fn default() -> Self {
        Self {
            surplus_ms: 0,
            hold_ms: 0,
            missing_ms: 0,
            started: false,
            history: [0.; HISTORY],
            last: 0.,
            lag: 0,
            trim_budget: 0,
        }
    }
}

impl Playout {
    /// Count blocks required for the current hardware callback separately.
    /// A 20 ms callback needs two blocks even with perfectly punctual delivery.
    pub fn render(
        &mut self,
        next: Option<Block>,
        skipped: bool,
        n: usize,
        available: usize,
        required: usize,
    ) -> (Block, usize) {
        debug_assert!(matches!(n, 240 | 441 | 480));
        let ms = if n == 240 { 5 } else { 10 };
        let Some(mut pcm) = next else {
            self.surplus_ms = 0;
            self.trim_budget = 0;
            let mut pcm = [0.; SAMPLES];
            if self.started && self.missing_ms < FADE_MS {
                if self.missing_ms == 0 {
                    self.lag = find_period(&self.history, n / ms);
                    self.hold_ms = 10_000;
                }
                let elapsed = self.missing_ms * n / ms;
                let total = n * FADE_MS / ms;
                if self.lag == 0 {
                    if elapsed == 0 {
                        for (i, v) in pcm[..n / 5].iter_mut().enumerate() {
                            *v = self.last * (1. - (i + 1) as f32 / (n / 5) as f32);
                        }
                    }
                } else {
                    for (i, v) in pcm[..n].iter_mut().enumerate() {
                        let index = elapsed + i;
                        let fade = 1. - (index + 1) as f32 / total as f32;
                        *v = self.history[HISTORY - self.lag + index % self.lag] * fade;
                    }
                }
                self.missing_ms += ms;
            }
            self.last = pcm[n - 1];
            return (pcm, n);
        };
        if self.started && (skipped || self.missing_ms != 0) {
            self.history.fill(0.);
            let fade = n / 8;
            for (i, v) in pcm[..fade].iter_mut().enumerate() {
                *v = self.last + (*v - self.last) * (i + 1) as f32 / fade as f32;
            }
        }
        self.started = true;
        self.missing_ms = 0;
        self.history.copy_within(n.., 0);
        self.history[HISTORY - n..].copy_from_slice(&pcm[..n]);
        self.last = pcm[n - 1];
        let extra_ms = available.saturating_sub(required.max(1)) * ms;
        self.hold_ms = self.hold_ms.saturating_sub(ms);
        let goal = if self.hold_ms > 0 { CUSHION_MS } else { 0 };
        self.surplus_ms = if extra_ms > goal {
            (self.surplus_ms + ms).min(SURPLUS_MS)
        } else {
            0
        };
        // Budget at most 1% for clock skew or 2.5% for a long queue.
        // Only spend this budget while there is a measured surplus.
        let shorten = if extra_ms > CUSHION_MS {
            n / 40
        } else if self.surplus_ms == SURPLUS_MS {
            n / 100
        } else {
            0
        };
        if shorten == 0 {
            self.trim_budget = 0;
            return (pcm, n);
        }
        self.trim_budget = (self.trim_budget + shorten).min(n);
        // Overlap closely matching cycles to recover queue time without
        // continuously changing the pitch of voiced audio. Check the last
        // 3 ms for alignment, and blend within this packet for 1.5 ms.
        let overlap = n / ms * 3 / 2;
        let lag = matching_lag(&self.history, 3 * (n / ms), n / ms, n - overlap, 0.96);
        if lag != 0 {
            if lag > self.trim_budget {
                return (pcm, n);
            }
            let begin = n - overlap - lag;
            for i in 0..overlap {
                let w = (i + 1) as f32 / overlap as f32;
                pcm[begin + i] += w * (pcm[begin + i + lag] - pcm[begin + i]);
            }
            self.trim_budget -= lag;
            return (pcm, n - lag);
        }
        // No reliable alignment in this packet. Compress gently instead.
        self.trim_budget -= shorten;
        let len = n - shorten;
        let scale = (n - 1) as f32 / (len - 1) as f32;
        for i in 1..len - 1 {
            let at = scale * i as f32;
            let j = at as usize;
            pcm[i] = pcm[j] + (pcm[j + 1] - pcm[j]) * (at - j as f32);
        }
        pcm[len - 1] = pcm[n - 1];
        (pcm, len)
    }
}

// A 5 ms packet is shorter than a typical voice period. Use the last 20 ms.
// Search only on the first underrun, with a fixed work bound. Unvoiced
// audio uses a short taper rather than repeating an uncorrelated waveform.
fn find_period(last: &[f32], samples_per_ms: usize) -> usize {
    matching_lag(
        last,
        3 * samples_per_ms,
        samples_per_ms,
        14 * samples_per_ms,
        0.8,
    )
}

// Score amplitude as well as phase. Zero denotes no confident alignment.
fn matching_lag(last: &[f32], window: usize, lower: usize, upper: usize, min_score: f32) -> usize {
    let n = last.len();
    let tail = &last[n - window..];
    let energy = tail.iter().step_by(2).map(|v| v * v).sum::<f32>();
    if energy < 1e-8 {
        return 0;
    }
    let (mut lag, mut best) = (0, min_score);
    for k in lower..=upper {
        let candidate = &last[n - window - k..n - k];
        let (mut cross, mut power) = (0., 0.);
        for j in (0..window).step_by(2) {
            cross += tail[j] * candidate[j];
            power += candidate[j] * candidate[j];
        }
        let similarity = 2. * cross / (energy + power + 1e-10);
        if similarity > best {
            best = similarity;
            lag = k;
        }
    }
    lag
}

/// Preserve unity gain on voice when the auxiliary source is silent.
/// Mix only explicitly selected sources. The soft knee limits the combined
/// signal without a gain controller that could turn quiet speech up or down.
pub fn mix(voice: &mut [f32], aux: &[f32], percent: u8) {
    let gain = percent.min(100) as f32 / 100.;
    for (v, &a) in voice.iter_mut().zip(aux) {
        if gain == 0. || a == 0. {
            continue;
        }
        let sum = *v + a * gain;
        let over = sum.abs() - 0.85;
        *v = if !sum.is_finite() {
            0.
        } else if over > 0. {
            (1. - 0.15 * (0.15 / (0.15 + over))).copysign(sum)
        } else {
            sum
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_startup_wait_no_permanent_post_stall_backlog() {
        let mut clock = Playout::default();
        let mut length = |total, need| {
            clock
                .render(Some([0.; SAMPLES]), false, SAMPLES, total, need)
                .1
        };
        assert_eq!(length(1, 1), SAMPLES);
        assert_eq!(length(2, 2), SAMPLES);
        assert!(length(6, 1) < SAMPLES);
        assert_eq!(length(1, 1), SAMPLES);
        for _ in 0..(SURPLUS_MS / 10 - 1) {
            assert_eq!(length(2, 1), SAMPLES);
        }
        assert!(length(2, 1) < SAMPLES);
        assert_eq!(length(1, 1), SAMPLES);
        for _ in 0..500 {
            assert_eq!(length(2, 1), SAMPLES);
            assert_eq!(length(1, 1), SAMPLES);
        }
    }

    #[test]
    fn bridge_is_bounded_and_silence_stays_silent() {
        for n in [240, 441, 480] {
            let mut p = Playout::default();
            let silence = [0.; SAMPLES];
            let mut play = |block| p.render(block, false, n, 1, 1).0;
            assert_eq!(play(None), silence);
            assert_eq!(play(Some(silence)), silence);
            assert_eq!(play(None), silence);
            let tone = std::array::from_fn(|i| (i as f32 * 0.09).sin() * 0.2);
            play(Some(tone));
            let mut bridge = play(None);
            assert!(bridge[..n / 2].iter().any(|x| x.abs() > 0.10));
            for _ in 1..(FADE_MS / if n == 240 { 5 } else { 10 }) {
                bridge = play(None);
            }
            assert_eq!(bridge[n - 1], 0.);
            assert_eq!(play(None), silence);
            assert_eq!(play(Some(tone))[n / 2..], tone[n / 2..]);
        }
    }

    #[test]
    fn short_packets_can_bridge_low_pitched_speech() {
        // Each 5 ms packet contains less than a cycle at 120 Hz.
        let mut output = Playout::default();
        let tone = |i: usize| (std::f32::consts::TAU * 120. * i as f32 / RATE as f32).sin();
        for k in 0..5 {
            let frame = std::array::from_fn(|i| tone(k * 240 + i));
            output.render(Some(frame), false, 240, 1, 1);
        }
        let (fill, count) = output.render(None, false, 240, 0, 1);
        assert_eq!(count, 240);
        for (i, &v) in fill[..count].iter().enumerate() {
            let expected = tone(5 * count + i) * (1. - (i + 1) as f32 / 1440.);
            assert!((v - expected).abs() < 0.001);
        }
        // Never sustain a tone through a prolonged outage.
        for _ in 0..5 {
            output.render(None, false, 240, 0, 1);
        }
        assert_eq!(output.render(None, false, 240, 0, 1).0, [0.; SAMPLES]);
    }

    #[test]
    fn a_stall_preserves_a_small_cushion_but_never_replays_old_audio() {
        let mut player = Playout::default();
        let silence = [0.; SAMPLES];
        player.render(Some([0.2; SAMPLES]), false, SAMPLES, 1, 1);
        player.render(None, false, SAMPLES, 0, 1);
        for _ in 0..800 {
            let (_, n) = player.render(Some(silence), false, SAMPLES, 3, 1);
            assert_eq!(n, SAMPLES);
        }
        assert_eq!(player.render(None, false, SAMPLES, 0, 1).0, silence);
    }

    #[test]
    fn recovering_surplus_keeps_the_mixed_tones_in_tune() {
        use std::f32::consts::TAU;
        for n in [240, 480] {
            let mut p = Playout::default();
            let mut rendered = vec![];
            let mut extra = 2400usize; // 50 ms catch-up after a stall.
            for t in 0..(RATE as usize / n) {
                let frame = std::array::from_fn(|i| {
                    let angle = TAU * (t * n + i) as f32 / RATE as f32;
                    0.16 * (angle * 950.).sin() + 0.08 * (angle * 1550.).sin()
                });
                let (data, len) = p.render(Some(frame), false, n, 1 + extra / n, 1);
                assert!((1..=n).contains(&len));
                extra -= n - len;
                rendered.extend_from_slice(&data[..len]);
            }
            assert!((1400..=1920).contains(&extra));
            for segment in rendered.chunks_exact(960) {
                for (hz, expected) in [(950., 0.16), (1550., 0.08)] {
                    let (mut x, mut y) = (0., 0.);
                    for (i, v) in segment.iter().enumerate() {
                        let (s, c) = (TAU * i as f32 * hz / RATE as f32).sin_cos();
                        x += c * v;
                        y += s * v;
                    }
                    let amplitude = f32::hypot(x, y) / 480.;
                    assert!(amplitude > expected * 0.90 && amplitude < expected * 1.10);
                }
            }
        }
    }

    #[test]
    fn mix_is_bounded_and_has_no_automatic_gain_changes() {
        let mut v = [0.1, 0.2, -0.1, 0.95, 1., -1.];
        mix(&mut v, &[0.; 6], 100);
        assert_eq!(v[3], 0.95);
        mix(&mut v, &[0.2, -0.4, 0., 0., 1., -1.], 50);
        assert_eq!(&v[..4], &[0.2, 0., -0.1, 0.95]);
        assert!(v[4] > 0.9 && v[4] < 1.);
        assert_eq!(v[4], -v[5]);
    }
}

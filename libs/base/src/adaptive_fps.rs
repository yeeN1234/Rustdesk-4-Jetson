//! Viewer-side FPS requests, sampled once per status interval. No peer settings change.

/// Skip the immediate first tick. For interactive desktops, accept the same
/// 90% interval as rustdesk_interval: a 999 ms tick after a late wakeup must
/// not turn two one-second feedback windows into one two-second window.
pub fn sample_due(elapsed_ms: u128, interactive: bool) -> bool {
    elapsed_ms >= if interactive { 900 } else { 1000 }
}

/// Throughput is estimated over as few as ten frames. One low estimate after
/// a settled, empty queue does not show sustained pressure. The caller clears
/// the healthy streak on that sample, so a second low estimate is acted on.
pub fn hold_for_one_sample(
    previous: Option<usize>,
    requested: usize,
    decode_fps: usize,
    queued: usize,
    was_stable: bool,
) -> bool {
    was_stable
        && queued == 0
        && previous == Some(requested)
        && decode_fps < requested
        && decode_fps >= requested.div_ceil(2)
}

/// Start with decoder headroom, then probe up to the user's limit while queues stay empty.
/// The decoder's local throughput does not change when switching to a relay.
pub fn target(
    previous: Option<usize>,
    requested: usize,
    decode_fps: usize,
    queued: usize,
    empty_samples: usize,
) -> usize {
    // Zero means "unset" on the wire. A sub-1 fps estimate still needs a nonzero request.
    let ceiling = requested.min(decode_fps).max(1);
    let initial = requested.min(decode_fps.saturating_mul(9) / 10).max(1);
    let current = previous.unwrap_or(initial).clamp(1, ceiling);
    if queued > (decode_fps / 2).max(1) {
        // Over half a second of work. Base the cut on capacity so repeated samples
        // of the same backlog cannot compound into a slide toward 1 fps.
        return current.min((initial * 3 / 4).max(1));
    }
    if queued > 1 {
        return current.min(initial);
    }
    if queued != 0 || empty_samples < 2 || previous.is_none() {
        return current;
    }
    // A short decoder stall can halve a healthy stream's target. Only restore
    // it in one step when the decoder has ample headroom and this won't more
    // than double the rate. Slower decoders still probe in small steps.
    if decode_fps >= requested.saturating_add(requested.div_ceil(2))
        && current >= requested.div_ceil(2)
    {
        return ceiling;
    }
    let step = ((ceiling - current) / 2).clamp(3, 12);
    (current + step).min(ceiling)
}

#[cfg(test)]
mod tests {
    use super::{hold_for_one_sample, sample_due, target};

    #[test]
    fn only_a_single_moderate_dip_on_an_established_stream_can_wait() {
        assert!(hold_for_one_sample(Some(60), 60, 32, 0, true));
        assert!(!hold_for_one_sample(Some(60), 60, 32, 0, false));
        assert!(!hold_for_one_sample(Some(60), 60, 32, 1, true));
        assert!(!hold_for_one_sample(Some(60), 60, 29, 0, true));
        assert!(!hold_for_one_sample(Some(60), 30, 23, 0, true));
        assert!(!hold_for_one_sample(None, 60, 32, 0, true));
    }

    #[test]
    fn jittered_status_ticks_keep_one_decision_per_window() {
        assert!(!sample_due(899, true));
        assert!(sample_due(900, true));
        assert!(!sample_due(999, false));
        assert!(sample_due(1000, false));

        let windows = |interactive| {
            let mut last = 0;
            let mut samples = Vec::new();
            for now in [0, 1001, 2000, 3001, 4000, 5001, 6000] {
                if sample_due(now - last, interactive) {
                    samples.push(now - last);
                    last = now;
                }
            }
            samples
        };
        assert_eq!(windows(false), [1001, 2000, 2000]);
        assert_eq!(windows(true), [1001, 999, 1001, 999, 1001, 999]);
    }

    #[test]
    fn recovers_from_32_without_stalling_at_decoder_headroom() {
        let mut fps = target(None, 60, 36, 0, 1);
        assert_eq!(fps, 32);
        assert_eq!(target(Some(fps), 60, 60, 0, 1), 32);
        for expected in [44, 52, 56, 59, 60, 60] {
            fps = target(Some(fps), 60, 60, 0, 2);
            assert_eq!(fps, expected);
        }
        assert_eq!(target(Some(54), 60, 60, 0, 2), 57);
        assert_eq!(target(Some(57), 60, 60, 0, 3), 60);
    }

    #[test]
    fn fast_recovery_needs_an_empty_queue_and_decoder_headroom() {
        assert_eq!(target(Some(32), 60, 120, 0, 1), 32);
        assert_eq!(target(Some(32), 60, 120, 1, 2), 32);
        assert_eq!(target(Some(32), 60, 89, 0, 2), 44);
        assert_eq!(target(Some(32), 60, 90, 0, 2), 60);
        assert_eq!(target(Some(29), 60, 120, 0, 2), 41);
        assert_eq!(target(Some(32), 30, 120, 0, 2), 30);
        assert_eq!(target(Some(32), 60, 28, 0, 9), 28);
    }

    #[test]
    fn pressure_stops_probes_and_does_not_compound_or_raise_the_limit() {
        assert_eq!(target(Some(32), 60, 60, 1, 8), 32);
        assert_eq!(target(Some(60), 60, 60, 2, 0), 54);
        assert_eq!(target(Some(54), 60, 60, 31, 0), 40);
        assert_eq!(target(Some(40), 60, 60, 55, 0), 40);
        assert_eq!(target(Some(32), 60, 60, 55, 0), 32);
        assert_eq!(target(Some(40), 60, 60, 0, 1), 40);
        assert_eq!(target(Some(40), 60, 60, 0, 2), 50);
    }

    #[test]
    fn respects_manual_and_decoder_limits_even_at_low_rates() {
        for cap in [5, 30, 60, 120] {
            for decode in [0, 1, 2, 23, 32, 60, 90, 240] {
                for prev in [None, Some(1), Some(32), Some(120)] {
                    for backlog in [0, 1, 5, 90] {
                        let actual = target(prev, cap, decode, backlog, 3);
                        assert!((1..=cap.min(decode.max(1))).contains(&actual));
                    }
                }
            }
        }
    }
}

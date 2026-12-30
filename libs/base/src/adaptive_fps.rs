//! Viewer-side FPS requests, sampled once per status interval. No peer settings change.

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
    let step = ((ceiling - current) / 2).clamp(3, 12);
    (current + step).min(ceiling)
}

#[cfg(test)]
mod tests {
    use super::target;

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

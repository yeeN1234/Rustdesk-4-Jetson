//! Per-decoder UI pacing. Encoded frames must still be decoded in order.
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Surface {
    pub display: usize,
    pub width: usize,
    pub height: usize,
    pub pixelbuffer: bool,
}

/// Windows can deliver two consecutive frames together after a scheduler
/// delay. Keep a single queued successor eligible for a normal upload. At
/// greater depth, continue to coalesce stale uploads to let decoding catch up.
pub fn has_backlog(pending: usize) -> bool {
    pending > usize::from(cfg!(windows))
}

#[derive(Default)]
pub struct Presentation {
    last: Option<(Instant, Surface)>,
}

impl Presentation {
    /// Only an intermediate frame with another frame waiting may be skipped.
    /// Leave the unqueued cadence alone, including refresh rates above 60 Hz.
    pub fn should_present(&mut self, now: Instant, surface: Surface, superseded: bool) -> bool {
        if superseded {
            if let Some((last, previous)) = self.last {
                if surface == previous && now.duration_since(last) < Duration::from_millis(16) {
                    return false;
                }
            }
        }
        self.last = Some((now, surface));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Surface = Surface {
        display: 0,
        width: 1920,
        height: 1080,
        pixelbuffer: true,
    };

    #[test]
    fn one_frame_of_lookahead_does_not_halve_windows_presentation() {
        let mut gate = Presentation::default();
        let start = Instant::now();
        // The next frame arrives before the current upload on alternating
        // ticks. At 15 ms after the last upload the old gate skipped it.
        let shown = (0..60)
            .filter(|&i| {
                let pending = i % 2;
                let ms = (i / 2 * 33 + pending * 15) as u64;
                gate.should_present(
                    start + Duration::from_millis(ms),
                    SCREEN,
                    has_backlog(pending),
                )
            })
            .count();
        assert_eq!(shown, if cfg!(windows) { 60 } else { 30 });
        assert!(!has_backlog(0));
        assert!(has_backlog(2));
    }

    #[test]
    fn busy_decoder_still_presents_periodically_and_at_the_end() {
        let mut gate = Presentation::default();
        let start = Instant::now();
        let shown: Vec<_> = (0..=35)
            .filter(|&ms| gate.should_present(start + Duration::from_millis(ms), SCREEN, ms < 35))
            .collect();
        assert_eq!(shown, [0, 16, 32, 35]);
    }

    #[test]
    fn unqueued_frames_and_forced_updates_do_not_wait() {
        let mut gate = Presentation::default();
        let now = Instant::now();
        assert!(gate.should_present(now, SCREEN, true));
        assert!(!gate.should_present(now, SCREEN, true));
        assert!(gate.should_present(now, SCREEN, false));
        assert!(gate.should_present(now, SCREEN, false));
    }

    #[test]
    fn display_size_and_output_transitions_are_visible_immediately() {
        for changed in [
            Surface {
                display: 1,
                ..SCREEN
            },
            Surface {
                width: 1280,
                ..SCREEN
            },
            Surface {
                height: 720,
                ..SCREEN
            },
            Surface {
                pixelbuffer: false,
                ..SCREEN
            },
        ] {
            let mut gate = Presentation::default();
            let now = Instant::now();
            assert!(gate.should_present(now, SCREEN, true));
            assert!(gate.should_present(now, changed, true));
            assert!(!gate.should_present(now, changed, true));
        }
    }
}

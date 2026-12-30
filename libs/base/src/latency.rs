//! Local scheduling policy for interactive desktop sessions. No wire changes.
use tokio::sync::mpsc::UnboundedReceiver;

pub fn enabled() -> bool {
    cfg!(any(
        target_os = "windows",
        target_os = "linux",
        target_os = "macos"
    )) && std::env::var_os("RUSTDESK_LOW_LATENCY").as_deref() != Some("0".as_ref())
}

/// Give interactive work a short head start, then return to normal selection.
/// Never bias the entire select loop: disconnects, timers and transfers must run.
#[derive(Default)]
pub struct Burst(u8);

impl Burst {
    pub fn prefer(&mut self, ready: bool) -> bool {
        if ready && self.0 < 4 {
            self.0 += 1;
            true
        } else {
            self.0 = 0;
            false
        }
    }
}

/// A single FIFO lookahead keeps clicks, modifiers, relative moves and mic
/// start/stop messages on their original side of an absolute motion burst.
pub struct InputQueue<T> {
    pending: Option<T>,
    burst: Burst,
    coalesce: bool,
}

#[derive(PartialEq, Eq)]
pub enum InputKind {
    Motion,
    Interactive,
    Other,
}

impl<T> InputQueue<T> {
    pub fn new(coalesce: bool) -> Self {
        Self {
            pending: None,
            burst: Burst::default(),
            coalesce,
        }
    }

    pub fn prefer_input(
        &mut self,
        rx: &mut UnboundedReceiver<T>,
        classify: impl Fn(&T) -> InputKind,
    ) -> bool {
        if self.pending.is_none() {
            self.pending = rx.try_recv().ok();
        }
        self.burst.prefer(
            self.pending
                .as_ref()
                .is_some_and(|d| classify(d) != InputKind::Other),
        )
    }

    pub async fn recv(
        &mut self,
        rx: &mut UnboundedReceiver<T>,
        classify: impl Fn(&T) -> InputKind,
    ) -> Option<T> {
        let mut next = match self.pending.take() {
            Some(data) => data,
            None => rx.recv().await?,
        };
        // No await after taking an item. Cancellation by select cannot lose it.
        if self.coalesce && classify(&next) == InputKind::Motion {
            for _ in 1..32 {
                let Ok(data) = rx.try_recv() else { break };
                if classify(&data) != InputKind::Motion {
                    self.pending = Some(data);
                    break;
                }
                next = data;
            }
        }
        Some(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::mpsc::unbounded_channel;

    #[test]
    fn bounded_priority_never_disables_the_fair_round() {
        let mut burst = Burst::default();
        for _ in 0..100 {
            for _ in 0..4 {
                assert!(burst.prefer(true));
            }
            assert!(!burst.prefer(true));
        }
        assert!(!burst.prefer(false));
        assert!(burst.prefer(true));
    }

    #[tokio::test]
    async fn preserves_barriers_and_last_position_even_after_prefetch() {
        use InputKind::*;
        let kind = |i: &i32| match i {
            -1 => Other,
            -2 => Interactive,
            _ => Motion,
        };
        for merge in [false, true] {
            let (tx, mut rx) = unbounded_channel();
            let mut input = InputQueue::new(merge);
            let data = [0, 1, 2, -2, 3, 4, -1, 5, 6];
            for d in data {
                tx.send(d).unwrap();
            }
            drop(tx);
            let mut got = vec![];
            loop {
                let urgent = input.prefer_input(&mut rx, kind);
                let Some(d) = input.recv(&mut rx, kind).await else {
                    break;
                };
                if d == -1 {
                    assert!(!urgent);
                }
                got.push(d);
            }
            assert_eq!(
                got,
                if merge {
                    vec![2, -2, 4, -1, 6]
                } else {
                    data.to_vec()
                }
            );
        }
    }

    #[tokio::test]
    async fn motion_scan_yields_after_32_and_keeps_the_tail() {
        let (tx, mut rx) = unbounded_channel();
        for x in 0..70 {
            tx.send(x).unwrap();
        }
        let mut q = InputQueue::new(true);
        for last in [31, 63, 69] {
            assert_eq!(q.recv(&mut rx, |_| InputKind::Motion).await, Some(last));
        }
    }
}

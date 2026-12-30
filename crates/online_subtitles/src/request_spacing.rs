//! Keeps the requests to a free service a moment apart, also when several threads ask at once.

use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Hands out moments to ask at, each at least `gap` after the one before.
#[derive(Debug)]
pub(crate) struct RequestSpacing {
    gap: Duration,
    last: Mutex<Option<Instant>>,
}

impl RequestSpacing {
    pub(crate) fn new(gap: Duration) -> Self {
        Self {
            gap,
            last: Mutex::new(None),
        }
    }

    /// Takes the next free moment and says how long it is until then. The lock is held only for
    /// that; the caller waits on its own time.
    pub(crate) fn take_turn(&self, now: Instant) -> Duration {
        let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        let turn = last.map_or(now, |last| now.max(last + self.gap));
        *last = Some(turn);
        turn.saturating_duration_since(now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GAP: Duration = Duration::from_secs(1);

    #[test]
    fn take_turn_waits_only_for_what_is_left_of_the_gap() {
        let spacing = RequestSpacing::new(GAP);
        let start = Instant::now();
        let after = |ms| start + Duration::from_millis(ms);
        assert_eq!(spacing.take_turn(start), Duration::ZERO, "the first");
        assert_eq!(spacing.take_turn(after(300)), Duration::from_millis(700));
        assert_eq!(
            spacing.take_turn(after(400)),
            Duration::from_millis(1600),
            "behind the one that still waits"
        );
        assert_eq!(spacing.take_turn(after(9000)), Duration::ZERO);
    }

    /// Stress: whatever the order the threads come in, no two turns are closer than the gap.
    #[test]
    fn take_turn_from_many_threads_never_gives_two_turns_at_once() {
        let spacing = RequestSpacing::new(GAP);
        let now = Instant::now();
        let mut waits: Vec<Duration> = std::thread::scope(|scope| {
            let ask = || (0..500).map(|_| spacing.take_turn(now)).collect::<Vec<_>>();
            let threads: Vec<_> = (0..8).map(|_| scope.spawn(ask)).collect();
            let done = threads.into_iter().map(|t| t.join().expect("no panic"));
            done.flatten().collect()
        });
        waits.sort_unstable();
        let expected: Vec<Duration> = (0..4000).map(Duration::from_secs).collect();
        assert_eq!(waits, expected);
    }
}

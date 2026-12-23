//! What the viewer should be told about the stream that plays. A notice belongs to one stream:
//! once another one is open it is dropped, however late it was raised.

use std::sync::{Mutex, MutexGuard, PoisonError};

use player_api::PlayerNotice;

/// The one notice that waits to be taken, with the stream it is about.
#[derive(Default)]
pub(crate) struct StreamNotice {
    waiting: Mutex<Option<(u64, PlayerNotice)>>,
}

impl StreamNotice {
    fn lock(&self) -> MutexGuard<'_, Option<(u64, PlayerNotice)>> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Raises `notice` about stream `generation`; the newest replaces one nobody took.
    pub(crate) fn raise(&self, generation: u64, notice: PlayerNotice) {
        *self.lock() = Some((generation, notice));
    }

    /// Takes the notice, if it is about stream `generation`; one about another stream is dropped.
    pub(crate) fn take(&self, generation: u64) -> Option<PlayerNotice> {
        self.lock()
            .take()
            .filter(|(about, _)| *about == generation)
            .map(|(_, notice)| notice)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::*;

    #[test]
    fn a_notice_is_taken_once_and_only_for_its_own_stream() {
        let notice = StreamNotice::default();
        notice.raise(1, PlayerNotice::CannotKeepUp);
        assert_eq!(notice.take(1), Some(PlayerNotice::CannotKeepUp));
        assert_eq!(notice.take(1), None);
        notice.raise(1, PlayerNotice::CannotKeepUp);
        assert_eq!(notice.take(2), None, "the viewer switched meanwhile");
        assert_eq!(notice.take(1), None, "and it does not come back");
    }

    /// Race test: streams follow each other while the event thread judges them. A stream that keeps
    /// up (the even ones) is never blamed for one that did not.
    #[test]
    fn a_stream_is_never_blamed_for_the_one_before() {
        let (notice, open) = (StreamNotice::default(), AtomicU64::new(1));
        std::thread::scope(|scope| {
            scope.spawn(|| {
                for _ in 0..20_000 {
                    let judged = open.load(Ordering::SeqCst);
                    if judged % 2 == 1 {
                        notice.raise(judged, PlayerNotice::CannotKeepUp);
                    }
                }
            });
            for generation in 2..=2_000 {
                open.store(generation, Ordering::SeqCst);
                let taken = notice.take(generation);
                assert!(taken.is_none() || generation % 2 == 1, "{generation}");
            }
        });
    }
}

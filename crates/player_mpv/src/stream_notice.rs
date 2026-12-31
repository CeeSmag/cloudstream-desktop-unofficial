//! What the viewer should be told about the stream that plays. A notice belongs to one stream:
//! once another one is open it is dropped, however late it was raised.

use std::sync::{Mutex, MutexGuard, PoisonError};

use player_api::PlayerNotice;

/// The notices that wait to be taken, and the stream they are about.
#[derive(Default)]
struct Waiting {
    about: u64,
    notices: Vec<PlayerNotice>,
}

/// What the event thread found out about the stream, for the app to take.
#[derive(Default)]
pub(crate) struct StreamNotice {
    waiting: Mutex<Waiting>,
}

impl StreamNotice {
    fn lock(&self) -> MutexGuard<'_, Waiting> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Raises `notice` about stream `generation`. Streams are counted upwards: what is said about
    /// an older one than the latest is dropped.
    pub(crate) fn raise(&self, generation: u64, notice: PlayerNotice) {
        let mut waiting = self.lock();
        if generation > waiting.about {
            *waiting = Waiting {
                about: generation,
                notices: Vec::new(),
            };
        }
        if generation == waiting.about && !waiting.notices.contains(&notice) {
            waiting.notices.push(notice);
        }
    }

    /// Takes the notices about stream `generation`; those about an older one are dropped, those
    /// about a newer one stay for whoever asks about it.
    pub(crate) fn take(&self, generation: u64) -> Vec<PlayerNotice> {
        let mut waiting = self.lock();
        if waiting.about > generation {
            return Vec::new();
        }
        let taken = std::mem::take(&mut waiting.notices);
        if waiting.about == generation {
            taken
        } else {
            Vec::new()
        }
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
        assert_eq!(notice.take(1), [PlayerNotice::CannotKeepUp]);
        assert_eq!(notice.take(1), []);
        notice.raise(1, PlayerNotice::CannotKeepUp);
        assert_eq!(notice.take(2), [], "the viewer switched meanwhile");
        assert_eq!(notice.take(1), [], "and it does not come back");
    }

    #[test]
    fn two_notices_about_one_stream_are_both_told_each_once() {
        let notice = StreamNotice::default();
        for _ in 0..3 {
            notice.raise(1, PlayerNotice::NoSound);
            notice.raise(1, PlayerNotice::CannotKeepUp);
        }
        assert_eq!(
            notice.take(1),
            [PlayerNotice::NoSound, PlayerNotice::CannotKeepUp]
        );
        assert_eq!(notice.take(1), []);
    }

    /// The app reads which stream is current, the next stream starts and is judged, and only then
    /// the app takes the notices of the old one.
    #[test]
    fn a_notice_about_the_next_stream_is_not_lost_to_a_late_question_about_the_last() {
        let notice = StreamNotice::default();
        notice.raise(2, PlayerNotice::NoSound);
        assert_eq!(notice.take(1), []);
        notice.raise(1, PlayerNotice::CannotKeepUp);
        assert_eq!(notice.take(2), [PlayerNotice::NoSound]);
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
                assert!(taken.is_empty() || generation % 2 == 1, "{generation}");
            }
        });
    }

    /// Race test: every stream is silent and is told so once, while the app asks all the time with
    /// a generation that may be one behind. Each notice is taken exactly once.
    #[test]
    fn each_silent_stream_is_told_exactly_once_however_the_app_asks() {
        const STREAMS: u64 = 2_000;
        let (notice, open) = (StreamNotice::default(), AtomicU64::new(1));
        let taken = AtomicU64::new(0);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                while taken.load(Ordering::SeqCst) < STREAMS {
                    let asked = open.load(Ordering::SeqCst);
                    let told = notice.take(asked);
                    assert!(told.len() <= 1, "{told:?}");
                    taken.fetch_add(told.len() as u64, Ordering::SeqCst);
                }
            });
            for generation in 1..=STREAMS {
                open.store(generation, Ordering::SeqCst);
                notice.raise(generation, PlayerNotice::NoSound);
                while taken.load(Ordering::SeqCst) < generation {
                    std::hint::spin_loop();
                }
            }
        });
        assert_eq!(taken.load(Ordering::SeqCst), STREAMS);
    }
}

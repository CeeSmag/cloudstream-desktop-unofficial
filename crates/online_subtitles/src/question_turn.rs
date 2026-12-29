//! Lets one question be asked at a time, so two that want the same thing do not both ask the site:
//! the second one waits and then finds the answer remembered.

use std::sync::{Condvar, Mutex, PoisonError};

/// The turn to ask. No lock is held while somebody has it, only a mark.
#[derive(Debug, Default)]
pub(crate) struct QuestionTurn {
    is_taken: Mutex<bool>,
    freed: Condvar,
}

/// Holds the turn until dropped.
#[derive(Debug)]
pub(crate) struct Turn<'a> {
    of: &'a QuestionTurn,
}

impl QuestionTurn {
    /// Waits for the turn. Whoever has it ends within the time limits of a few requests.
    pub(crate) fn take(&self) -> Turn<'_> {
        let mut is_taken = self.is_taken.lock().unwrap_or_else(PoisonError::into_inner);
        while *is_taken {
            is_taken = self
                .freed
                .wait(is_taken)
                .unwrap_or_else(PoisonError::into_inner);
        }
        *is_taken = true;
        Turn { of: self }
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        *self
            .of
            .is_taken
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = false;
        self.of.freed.notify_one();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;

    /// Without the mark (or with `notify` missing) two threads are inside at once, or one never is.
    #[test]
    fn race_only_one_has_the_turn_and_everyone_gets_it() {
        let turn = QuestionTurn::default();
        let (inside, had) = (AtomicU32::new(0), AtomicU32::new(0));
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    for _ in 0..300 {
                        let _turn = turn.take();
                        assert_eq!(inside.fetch_add(1, Ordering::SeqCst), 0, "one at a time");
                        std::thread::yield_now();
                        inside.fetch_sub(1, Ordering::SeqCst);
                        had.fetch_add(1, Ordering::SeqCst);
                    }
                });
            }
        });
        assert_eq!(had.load(Ordering::SeqCst), 8 * 300);
    }

    #[test]
    fn take_a_panic_inside_gives_the_turn_back() {
        let turn = QuestionTurn::default();
        let failed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _turn = turn.take();
            panic!("inside");
        }));
        assert!(failed.is_err());
        drop(turn.take());
    }
}

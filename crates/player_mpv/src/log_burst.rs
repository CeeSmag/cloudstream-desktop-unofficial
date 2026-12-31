//! Keeps mpv from flooding the log: when a stream's host is gone for good, mpv skips the rest of the
//! film piece by piece and says so about each, thousands of lines within seconds.

use std::time::{Duration, Instant};

/// Warnings and errors that are logged as such within [`SPAN`]; the rest goes to the detailed log.
const MAX_LINES: usize = 20;
const SPAN: Duration = Duration::from_secs(10);

/// How to log one of mpv's warnings or errors.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub(crate) enum Line {
    AsItIs,
    /// The first one too many: a word about it, then as [`Line::Detailed`].
    FirstLeftOut,
    Detailed,
}

/// Counts the warnings and errors of the current span.
#[derive(Debug, Default)]
pub(crate) struct LogBurst {
    began: Option<Instant>,
    lines: usize,
}

impl LogBurst {
    pub(crate) fn next(&mut self, now: Instant) -> Line {
        let is_over = |began: Instant| now.saturating_duration_since(began) >= SPAN;
        if self.began.is_none_or(is_over) {
            self.began = Some(now);
            self.lines = 0;
        }
        self.lines += 1;
        match self.lines {
            0..=MAX_LINES => Line::AsItIs,
            count if count == MAX_LINES + 1 => Line::FirstLeftOut,
            _ => Line::Detailed,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flood_leaves_twenty_lines_and_one_word_about_the_rest() {
        let (mut burst, start) = (LogBurst::default(), Instant::now());
        let told: Vec<_> = (0..500)
            .map(|at| burst.next(start + Duration::from_millis(at)))
            .collect();
        let count = |line| told.iter().filter(|told| **told == line).count();
        assert_eq!(count(Line::AsItIs), MAX_LINES);
        assert_eq!(count(Line::FirstLeftOut), 1);
        assert_eq!(told.get(MAX_LINES), Some(&Line::FirstLeftOut));
    }

    #[test]
    fn lines_are_logged_again_once_the_span_is_over() {
        let (mut burst, start) = (LogBurst::default(), Instant::now());
        for _ in 0..=MAX_LINES {
            burst.next(start);
        }
        assert_eq!(burst.next(start + SPAN / 2), Line::Detailed);
        assert_eq!(burst.next(start + SPAN), Line::AsItIs);
    }
}

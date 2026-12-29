//! When a site has to be left alone: after it says "too many requests", when it says none are left,
//! and after it failed several times in a row.

use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// What a request is for. The site counts searches and downloads apart, so one kind being used up
/// does not stop the others.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Purpose {
    /// Looking a title up by name.
    Search,
    /// Asking for the files of a known title.
    Files,
    /// Downloading a file.
    Download,
}

/// What an answer says about how much more may be asked.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Allowance {
    /// `ratelimit-remaining`.
    pub remaining: Option<u64>,
    /// `ratelimit-reset`, in seconds.
    pub reset_s: Option<u64>,
    /// `retry-after`, in seconds.
    pub retry_after_s: Option<u64>,
}

/// Failures in a row after which the site is left alone.
const MAX_FAILURES: u32 = 3;
const PAUSE_AFTER_FAILURES: Duration = Duration::from_secs(5 * 60);
/// When the site asks for a pause without saying how long.
const PAUSE_WITHOUT_TIME: Duration = Duration::from_secs(10 * 60);
const SHORTEST_PAUSE: Duration = Duration::from_secs(5);
/// The site's limits are per hour; a longer wait would be a mistake in the answer.
const LONGEST_PAUSE: Duration = Duration::from_secs(60 * 60);

#[derive(Debug, Default)]
struct Pauses {
    search: Option<Instant>,
    files: Option<Instant>,
    download: Option<Instant>,
    failures: u32,
}

impl Pauses {
    fn until_mut(&mut self, purpose: Purpose) -> &mut Option<Instant> {
        match purpose {
            Purpose::Search => &mut self.search,
            Purpose::Files => &mut self.files,
            Purpose::Download => &mut self.download,
        }
    }

    fn pause(&mut self, purpose: Purpose, now: Instant, length: Duration) {
        let until = now + length.clamp(SHORTEST_PAUSE, LONGEST_PAUSE);
        let slot = self.until_mut(purpose);
        *slot = Some(slot.map_or(until, |earlier| earlier.max(until)));
    }

    fn after_failure(&mut self, now: Instant) {
        self.failures += 1;
        if self.failures >= MAX_FAILURES {
            self.failures = 0;
            for purpose in [Purpose::Search, Purpose::Files, Purpose::Download] {
                self.pause(purpose, now, PAUSE_AFTER_FAILURES);
            }
        }
    }
}

/// The pauses of one site, shared by everything that asks it. The lock is held only to look or to
/// write down, never during a request.
#[derive(Debug, Default)]
pub(crate) struct SitePauses {
    pauses: Mutex<Pauses>,
}

impl SitePauses {
    /// How long requests for `purpose` still have to wait.
    pub(crate) fn wait_left(&self, purpose: Purpose, now: Instant) -> Option<Duration> {
        let mut pauses = self.lock();
        let slot = pauses.until_mut(purpose);
        let left = slot.map(|until| until.saturating_duration_since(now));
        let left = left.filter(|left| !left.is_zero());
        if left.is_none() {
            *slot = None;
        }
        left
    }

    /// Notes what an answer with `status` means for the next requests.
    pub(crate) fn after_answer(
        &self,
        purpose: Purpose,
        status: u16,
        allowance: Allowance,
        now: Instant,
    ) {
        let mut pauses = self.lock();
        let asked_for = allowance.retry_after_s.or(allowance.reset_s);
        match status {
            429 => {
                let length = asked_for.map_or(PAUSE_WITHOUT_TIME, Duration::from_secs);
                pauses.pause(purpose, now, length);
            }
            500.. => {
                if let Some(seconds) = allowance.retry_after_s {
                    pauses.pause(purpose, now, Duration::from_secs(seconds));
                }
                pauses.after_failure(now);
            }
            _ => {
                pauses.failures = 0;
                if let (Some(0), Some(reset)) = (allowance.remaining, allowance.reset_s) {
                    pauses.pause(purpose, now, Duration::from_secs(reset));
                }
            }
        }
    }

    /// Notes that the site could not be reached.
    pub(crate) fn after_failure(&self, now: Instant) {
        self.lock().after_failure(now);
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Pauses> {
        self.pauses.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
#[path = "site_pauses_tests.rs"]
mod tests;

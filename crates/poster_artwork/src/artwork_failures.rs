//! Addresses that failed in a way another try will not fix, remembered for a while.
//!
//! Without it, every refresh of a list (the Extensions page rebuilds its rows after each change)
//! downloaded the same missing icon again and logged the same warning again. A failure that may pass
//! (no network, a slow host, a server error, "too many requests") is never remembered, so it is
//! tried again on the next request, as before.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::ArtworkError;

/// How long a failure that another try will not fix is answered without downloading again.
pub(crate) const FAILURE_MEMORY: Duration = Duration::from_secs(30 * 60);

/// The most failures kept; the oldest goes first once full.
pub(crate) const MAX_REMEMBERED_FAILURES: usize = 512;

/// Whether `error` is one another try soon would hit again.
pub(crate) fn is_lasting(error: &ArtworkError) -> bool {
    match error {
        ArtworkError::Status(code) => (400..500).contains(code) && !matches!(code, 408 | 429),
        ArtworkError::Decode(_) | ArtworkError::TooLarge(_) | ArtworkError::Unsupported(_) => true,
        ArtworkError::Network(_) | ArtworkError::ShutDown | ArtworkError::Cancelled => false,
    }
}

struct Remembered {
    error: ArtworkError,
    at: Instant,
}

/// Recent lasting failures by request (address and headers). Safe to share between workers: the
/// lock is held only to look up or insert, never during a download.
#[derive(Default)]
pub(crate) struct FailedAddresses {
    entries: Mutex<HashMap<String, Remembered>>,
}

impl FailedAddresses {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, Remembered>> {
        self.entries.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The failure remembered for `key` that has not expired at `now`; an expired one is dropped.
    pub(crate) fn recent(&self, key: &str, now: Instant) -> Option<ArtworkError> {
        let mut entries = self.lock();
        let entry = entries.get(key)?;
        if is_expired(entry, now) {
            entries.remove(key);
            return None;
        }
        Some(entry.error.clone())
    }

    /// Remembers `error` for `key` when it is lasting. Returns whether it was remembered.
    pub(crate) fn remember(&self, key: &str, error: &ArtworkError, now: Instant) -> bool {
        if !is_lasting(error) {
            return false;
        }
        let mut entries = self.lock();
        if !entries.contains_key(key) && entries.len() >= MAX_REMEMBERED_FAILURES {
            make_room(&mut entries, now);
        }
        entries.insert(
            key.to_owned(),
            Remembered {
                error: error.clone(),
                at: now,
            },
        );
        true
    }

    /// How many failures are held (expired ones included until they are looked up or pushed out).
    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.lock().len()
    }
}

fn is_expired(entry: &Remembered, now: Instant) -> bool {
    now.saturating_duration_since(entry.at) >= FAILURE_MEMORY
}

/// Drops every expired failure, then the oldest if none had expired.
fn make_room(entries: &mut HashMap<String, Remembered>, now: Instant) {
    entries.retain(|_, entry| !is_expired(entry, now));
    if entries.len() < MAX_REMEMBERED_FAILURES {
        return;
    }
    let oldest = entries
        .iter()
        .min_by_key(|(_, entry)| entry.at)
        .map(|(key, _)| key.clone());
    if let Some(key) = oldest {
        entries.remove(&key);
    }
}

/// The key of one request: the address and the headers it is sent with (a host may refuse a
/// poster without the provider's `Referer` and serve it with it).
pub(crate) fn failure_key(url: &str, headers: &[(String, String)]) -> String {
    let mut text = String::from(url);
    for (name, value) in headers {
        text.push('\n');
        text.push_str(name);
        text.push(':');
        text.push_str(value);
    }
    core_model::stable_key(&text)
}

#[cfg(test)]
#[path = "artwork_failures_tests.rs"]
mod tests;

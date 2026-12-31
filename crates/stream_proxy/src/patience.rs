//! How long an open stream waits for a connection that is gone.
//!
//! A home connection drops for some seconds: every request fails at once, the player asks a few
//! times, skips the pieces it could not get and soon says that the video is over. So a request to
//! a host that has answered before is asked again, with growing pauses, before the player hears
//! of it; the player simply waits, and goes on where it was.
//!
//! - Only a lost connection counts. Any answer of the host, an error too, is passed on at once.
//! - Only a stream that has played waits: while it is opened, a dead host fails as fast as ever.
//! - The wait is counted from when the host was lost, not per request.
//! - When a recorded stream has waited long enough, it stays given up until it is opened again:
//!   a player that got the next piece after some that failed would go on with a hole in the video.
//!   A live stream is asked again with every request, as its player waits for new pieces anyway.
//! - Whoever waits stops at once when the stream is closed or replaced.

use std::collections::HashMap;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// The pauses between the tries, in milliseconds; the last one repeats.
const PAUSES_MS: [u64; 4] = [250, 500, 1_000, 2_000];

/// Hosts of one stream that are remembered; a stream has a handful.
const MAX_HOSTS: usize = 64;

/// What one stream's requests know together about its connection.
#[derive(Debug)]
pub(crate) struct Patience {
    /// How long a lost host is asked again.
    limit: Duration,
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Debug, Default)]
struct State {
    /// The player was sent a piece: the stream works.
    has_played: bool,
    /// The stream's playlist is complete: a piece that is left out is missing in the video.
    is_recorded: bool,
    /// The hosts that have answered, and since when each has been lost.
    hosts: HashMap<String, Option<Instant>>,
    /// Since when the stream has been interrupted, once that was logged.
    interrupted: Option<Instant>,
    /// Waited long enough for a recorded stream.
    has_given_up: bool,
    /// The stream was closed or replaced.
    has_ended: bool,
}

impl State {
    fn is_over(&self) -> bool {
        self.has_ended || self.has_given_up
    }
}

/// The pause before try number `tries` + 2 (the first try is not one of ours).
fn pause_before(tries: usize) -> Duration {
    let longest = PAUSES_MS.last().copied().unwrap_or_default();
    Duration::from_millis(PAUSES_MS.get(tries).copied().unwrap_or(longest))
}

impl Patience {
    pub(crate) fn new(limit: Duration) -> Self {
        Self {
            limit,
            state: Mutex::default(),
            changed: Condvar::new(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `host` answered, whatever it said.
    pub(crate) fn answered(&self, host: &str) {
        let mut state = self.lock();
        if !state.hosts.contains_key(host) && state.hosts.len() >= MAX_HOSTS {
            return;
        }
        let lost_since = state.hosts.insert(host.to_owned(), None).flatten();
        if lost_since.is_none() {
            return;
        }
        if let Some(since) = state.interrupted.take() {
            tracing::info!(
                %host,
                after_ms = since.elapsed().as_millis() as u64,
                "the stream goes on: its connection is back"
            );
        }
    }

    /// The player was sent a piece of the stream.
    pub(crate) fn note_played(&self) {
        self.lock().has_played = true;
    }

    /// The stream's playlist is complete (it is not live).
    pub(crate) fn note_recorded(&self) {
        self.lock().is_recorded = true;
    }

    /// The stream was closed or replaced: whoever waits stops now, and nobody waits any more.
    pub(crate) fn end(&self) {
        self.lock().has_ended = true;
        self.changed.notify_all();
    }

    /// Whether the stream was closed or replaced.
    pub(crate) fn has_ended(&self) -> bool {
        self.lock().has_ended
    }

    /// Whether a request that fails now is part of what was already logged.
    pub(crate) fn is_known_to_be_lost(&self) -> bool {
        let state = self.lock();
        state.is_over() || state.interrupted.is_some()
    }

    /// Whether the player is refused without asking anyone (see the module's text).
    pub(crate) fn has_given_up(&self) -> bool {
        self.lock().has_given_up
    }

    /// A request to `host` failed on the way for the `tries` + 1st time. Waits and returns whether
    /// to ask again.
    pub(crate) fn wait_to_ask_again(&self, host: &str, tries: usize) -> bool {
        let mut state = self.lock();
        if state.is_over() {
            return false;
        }
        let mut pause = pause_before(tries);
        if state.has_played && state.hosts.contains_key(host) {
            let Some(left) = self.time_left(&mut state, host, tries) else {
                return false;
            };
            // The last try comes when the time is over, not after it.
            pause = pause.min(left);
        } else if tries > 0 {
            return false;
        }
        let (state, _) = self
            .changed
            .wait_timeout_while(state, pause, |state| !state.is_over())
            .unwrap_or_else(PoisonError::into_inner);
        !state.is_over()
    }

    /// Notes that `host` is lost; how long it is still asked again, `None` when that is over.
    fn time_left(&self, state: &mut State, host: &str, tries: usize) -> Option<Duration> {
        let now = Instant::now();
        let lost = state.hosts.get_mut(host)?;
        let since = *lost.get_or_insert(now);
        // One request that fails and works a moment later is nothing to write about.
        if tries > 0 && state.interrupted.is_none() {
            state.interrupted = Some(since);
            tracing::info!(%host, "the stream was interrupted: its connection is lost");
        }
        let left = self.limit.saturating_sub(now.duration_since(since));
        if !left.is_zero() {
            return Some(left);
        }
        if state.is_recorded {
            tracing::debug!(%host, "the connection did not come back; the player is told");
            state.has_given_up = true;
            self.changed.notify_all();
        }
        None
    }
}

#[cfg(test)]
#[path = "patience_tests.rs"]
mod tests;

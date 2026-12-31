//! How long an open stream waits for a connection that is gone.
//!
//! A home connection drops for some seconds: every request fails at once, the player asks a few
//! times, skips the pieces it could not get and soon says that the video is over. So a request to
//! a host that has answered before is asked again, with growing pauses, before the player hears
//! of it; the player simply waits, and goes on where it was.
//!
//! - Only a lost connection counts. Any answer of the host, an error too, is passed on at once.
//! - Only a stream that has played waits: while it is opened, a dead host fails as fast as ever.
//! - Before each new try the host is asked for something it gave before. When it answers that all
//!   the while, the connection is there and only this piece is bad: the player skips it, as it
//!   would without the proxy ([`Failing::is_only_this_piece`]).
//! - The wait is counted from when the host was lost, not per request, and no request waits longer
//!   than that itself, whatever the host answers others meanwhile.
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

/// Addresses remembered per host: the last one it gave, and one more for when that one fails.
const MAX_GIVEN: usize = 2;

/// A piece that keeps failing while its host works gets this share of the wait: 3 s of 30. The
/// player asks a dozen times for a piece, which takes about as long without the proxy.
const PIECE_SHARE: u32 = 10;

/// How long the player's next tries for a bad piece are refused without asking again.
const BAD_FOR: Duration = Duration::from_secs(10);

/// One request that keeps failing on the way, from its first failure on.
#[derive(Debug)]
pub(crate) struct Failing {
    since: Instant,
    tries: usize,
    /// Since when its host has answered other requests, as far as this one asked.
    host_there_since: Option<Instant>,
}

impl Failing {
    pub(crate) fn new() -> Self {
        Self {
            since: Instant::now(),
            tries: 0,
            host_there_since: None,
        }
    }

    pub(crate) fn host_is_there(&mut self) {
        self.host_there_since.get_or_insert_with(Instant::now);
    }

    /// Whether the host has been there for long enough to blame the piece.
    pub(crate) fn is_only_this_piece(&self, patience: &Patience) -> bool {
        let enough = patience.limit / PIECE_SHARE;
        self.host_there_since
            .is_some_and(|since| since.elapsed() >= enough)
    }
}

/// What one stream's requests know together about its connection.
#[derive(Debug)]
pub(crate) struct Patience {
    /// How long a lost host is asked again.
    limit: Duration,
    state: Mutex<State>,
    changed: Condvar,
}

/// A host that has answered.
#[derive(Debug, Default)]
struct Host {
    /// Since when it has been out of reach.
    lost: Option<Instant>,
    /// The addresses it answered last, the newest first.
    given: Vec<String>,
}

impl Host {
    fn gave(&mut self, url: &str) {
        if self.given.first().is_some_and(|newest| newest == url) {
            return;
        }
        self.given.retain(|known| known != url);
        self.given.insert(0, url.to_owned());
        self.given.truncate(MAX_GIVEN);
    }
}

#[derive(Debug, Default)]
struct State {
    /// The player was sent a piece: the stream works.
    has_played: bool,
    /// The stream's playlist is complete: a piece that is left out is missing in the video.
    is_recorded: bool,
    hosts: HashMap<String, Host>,
    /// Since when the stream has been interrupted, once that was logged.
    interrupted: Option<Instant>,
    /// The piece that cannot be had: its address, from which byte on, and since when.
    bad_piece: Option<(String, u64, Instant)>,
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

/// The first byte a `bytes=5-` or `bytes=5-9` range asks for; none means the whole file.
fn first_byte(range: Option<&str>) -> u64 {
    range
        .and_then(|range| range.trim().strip_prefix("bytes=")?.split('-').next())
        .and_then(|first| first.parse().ok())
        .unwrap_or_default()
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

    /// `host` answered a request for `url`, whatever it said.
    pub(crate) fn answered(&self, host: &str, url: &str) {
        let mut state = self.lock();
        if !state.hosts.contains_key(host) && state.hosts.len() >= MAX_HOSTS {
            return;
        }
        let known = state.hosts.entry(host.to_owned()).or_default();
        known.gave(url);
        if known.lost.take().is_none() {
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

    /// A request for `url` failed: another address is better for asking whether `host` is there.
    pub(crate) fn failed(&self, host: &str, url: &str) {
        if let Some(known) = self.lock().hosts.get_mut(host) {
            if known.given.len() > 1 {
                known.given.retain(|given| given != url);
            }
        }
    }

    /// Something `host` gave before, for asking whether it is there; `None` while the stream is
    /// opened and for a host that never answered.
    pub(crate) fn known_address(&self, host: &str) -> Option<String> {
        let state = self.lock();
        let known = state.hosts.get(host).filter(|_| state.has_played)?;
        known.given.first().cloned()
    }

    /// The host is out of reach for the request `failing` too.
    pub(crate) fn lost(&self, host: &str, failing: &mut Failing) {
        failing.host_there_since = None;
        let mut state = self.lock();
        let Some(known) = state.hosts.get_mut(host) else {
            return;
        };
        known.lost.get_or_insert_with(Instant::now);
        if state.interrupted.is_none() && !state.is_over() {
            state.interrupted = Some(failing.since);
            tracing::info!(%host, "the stream was interrupted: its connection is lost");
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

    /// `url` cannot be had from the first byte of `range` on, although its host works.
    pub(crate) fn note_bad_piece(&self, url: &str, range: Option<&str>) {
        let piece = (url.to_owned(), first_byte(range), Instant::now());
        self.lock().bad_piece = Some(piece);
    }

    /// Whether this very piece could not be had a moment ago.
    pub(crate) fn is_bad_piece(&self, url: &str, range: Option<&str>) -> bool {
        let state = self.lock();
        state.bad_piece.as_ref().is_some_and(|(bad, first, since)| {
            bad == url && *first == first_byte(range) && since.elapsed() < BAD_FOR
        })
    }

    /// Whether the stream refuses every request from now on (see the module's text).
    pub(crate) fn has_given_up(&self) -> bool {
        self.lock().has_given_up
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

    /// A request to `host` failed on the way. Waits a while and returns whether to go on.
    pub(crate) fn wait(&self, host: &str, failing: &mut Failing) -> bool {
        let mut state = self.lock();
        if state.is_over() {
            return false;
        }
        let mut pause = pause_before(failing.tries);
        if state.has_played && state.hosts.contains_key(host) {
            let Some(left) = self.time_left(&mut state, host, failing) else {
                return false;
            };
            // The last try comes when the time is over, not after it.
            pause = pause.min(left);
        } else if failing.tries > 0 {
            return false;
        }
        failing.tries += 1;
        let (state, _) = self
            .changed
            .wait_timeout_while(state, pause, |state| !state.is_over())
            .unwrap_or_else(PoisonError::into_inner);
        !state.is_over()
    }

    /// How long a request is still asked again, `None` when that is over. A recorded stream is
    /// given up then, unless its host is there.
    fn time_left(&self, state: &mut State, host: &str, failing: &Failing) -> Option<Duration> {
        let lost = state.hosts.get(host).and_then(|known| known.lost);
        let since = lost.map_or(failing.since, |lost| lost.min(failing.since));
        let left = self.limit.saturating_sub(since.elapsed());
        if !left.is_zero() {
            return Some(left);
        }
        if state.is_recorded && lost.is_some() {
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

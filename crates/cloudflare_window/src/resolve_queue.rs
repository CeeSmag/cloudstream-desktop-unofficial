//! Pure scheduling queue and ordered event/reply state machine for `WebViewResolver` jobs.
//!
//! Kept window-free so ordering, cancellation, window-budget sharing, and concurrent races can be
//! verified deterministically in T1 tests.

use std::collections::{HashSet, VecDeque};
use std::time::{Duration, Instant};

use cloudflare_bridge::{MatchedUrl, PassCookie, ResolveEvent, ResolveOutcome, ResolveReply};

use crate::webview_memory::max_concurrent_resolves;

/// Upper bound on script callback events queued per resolve so chatty pages stay bounded.
const MAX_SCRIPT_EVENTS: usize = 200;
/// Grace window waiting for the sidecar's `resolvereply-<id>-<seq>.txt` after an `interceptUrl`
/// match before forcing completion.
const INTERCEPT_REPLY_GRACE: Duration = Duration::from_millis(1_500);

/// The longest a page that found nothing keeps its window while another page waits for one; a page with
/// less time gives way after half of it. So each page of a small group gets a fair part of its time.
const LONGEST_TURN: Duration = Duration::from_secs(8);
/// How long a page that is a site's check may take to pass by itself. Checks that need nobody were seen
/// to take up to 8 s; past that a check waits for the viewer, who does not see this page.
const CHALLENGE_PATIENCE: Duration = Duration::from_secs(8);
/// Why such a page ends before its time, for the log.
const CHALLENGED: &str = "the site asks for its check, which nobody can answer in a hidden page";

/// Result of cancelling a resolve id in [`ResolveQueue`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CancelState {
    /// Removed from the waiting queue before a window was opened.
    WasQueued,
    /// Currently running in an active window (caller must close and clean up the window).
    WasActive,
    /// Not queued or active.
    Unknown,
}

/// A page that waits for a window, with its site's clearance when the app keeps one.
#[derive(Debug)]
pub struct WaitingPage {
    /// The resolve id.
    pub id: String,
    /// What the page opens with.
    pub clearance: Option<PassCookie>,
}

/// Waiting and open `WebViewResolver` pages sharing `--max-windows` with Cloudflare verification
/// windows.
#[derive(Debug, Default)]
pub struct ResolveQueue {
    /// Pages of a site whose check was passed come first: the viewer may have done that for them.
    waiting: VecDeque<WaitingPage>,
    active: HashSet<String>,
}

impl ResolveQueue {
    /// Queues `page` unless already queued or active.
    pub fn enqueue(&mut self, page: WaitingPage) -> bool {
        if self.active.contains(&page.id) || self.place_of(&page.id).is_some() {
            return false;
        }
        let place = match page.clearance {
            Some(_) => self
                .waiting
                .partition_point(|other| other.clearance.is_some()),
            None => self.waiting.len(),
        };
        self.waiting.insert(place, page);
        true
    }

    fn place_of(&self, id: &str) -> Option<usize> {
        self.waiting.iter().position(|page| page.id == id)
    }

    /// True when a page waits and would open if one of the open ones ended.
    pub fn wants_a_place(&self, live_site_windows: usize, max_windows: usize) -> bool {
        !self.waiting.is_empty()
            && live_site_windows.saturating_add(self.active.len()) <= max_windows.max(1)
    }

    /// Promotes as many queued resolves as fit under both `max_windows.max(1)` (sharing slots with
    /// `live_site_windows`) and [`max_concurrent_resolves`].
    pub fn take_ready(&mut self, live_site_windows: usize, max_windows: usize) -> Vec<WaitingPage> {
        let budget = max_windows.max(1);
        let used = live_site_windows.saturating_add(self.active.len());
        let by_budget = budget.saturating_sub(used);
        let by_cap = max_concurrent_resolves(budget).saturating_sub(self.active.len());
        let free = by_budget.min(by_cap);
        let ready: Vec<_> = self.waiting.drain(..free.min(self.waiting.len())).collect();
        self.active.extend(ready.iter().map(|page| page.id.clone()));
        ready
    }

    /// Cancels `id` whether waiting or active.
    pub fn cancel(&mut self, id: &str) -> CancelState {
        if let Some(place) = self.place_of(id) {
            self.waiting.remove(place);
            return CancelState::WasQueued;
        }
        if self.active.remove(id) {
            return CancelState::WasActive;
        }
        CancelState::Unknown
    }

    /// Marks an active resolve finished, freeing its window slot.
    pub fn finish(&mut self, id: &str) {
        self.active.remove(id);
    }

    /// Number of currently active resolve windows.
    pub fn active_count(&self) -> usize {
        self.active.len()
    }

    /// Whether any resolve is queued or active.
    pub fn has_work(&self) -> bool {
        !self.active.is_empty() || !self.waiting.is_empty()
    }
}

/// Step produced by [`ResolveSessionState::advance`].
#[derive(Debug, PartialEq, Eq)]
pub enum ResolveStep {
    /// Nothing to write right now; keep waiting.
    Wait,
    /// Write `resolveevent-<id>-<seq>.txt` and wait for `resolvereply-<id>-<seq>.txt`.
    EmitEvent {
        /// Monotonic event sequence number starting at 0.
        seq: usize,
        /// Event payload to write for the sidecar.
        event: ResolveEvent,
    },
    /// Finish the resolve with `outcome`, destroy the window, and delete its throwaway profile.
    Finish(ResolveOutcome),
}

/// Ordered per-resolve event/reply state machine (strict `0, 1, 2...` sequence with the sidecar).
#[derive(Debug)]
pub struct ResolveSessionState {
    deadline: Instant,
    /// From here on the page gives way to one that waits.
    turn_ends: Instant,
    /// Since when the page is the site's check instead of the site.
    challenged_since: Option<Instant>,
    next_seq: usize,
    in_flight_seq: Option<usize>,
    pending: VecDeque<ResolveEvent>,
    fixed: Option<MatchedUrl>,
    intercept_matched_at: Option<Instant>,
    user_agent: Option<String>,
    script_events_seen: usize,
    stopped: bool,
}

impl ResolveSessionState {
    /// A page opened at `now`, with `timeout` to find its video.
    pub fn new(now: Instant, timeout: Duration) -> Self {
        Self {
            deadline: now + timeout,
            turn_ends: now + LONGEST_TURN.min(timeout / 2),
            challenged_since: None,
            next_seq: 0,
            in_flight_seq: None,
            pending: VecDeque::new(),
            fixed: None,
            intercept_matched_at: None,
            user_agent: None,
            script_events_seen: 0,
            stopped: false,
        }
    }

    /// The site answered the page itself: with its check, or not.
    pub fn answered(&mut self, is_challenge: bool, now: Instant) {
        self.challenged_since = is_challenge.then(|| self.challenged_since.unwrap_or(now));
    }

    /// Another page waits for this one's window; true when this one gives way.
    pub fn give_way(&mut self, now: Instant) -> bool {
        let gives_way = now >= self.turn_ends && self.fixed.is_none();
        if gives_way {
            self.deadline = now;
        }
        gives_way
    }

    /// Records the browser's effective `User-Agent` (first non-empty value wins).
    pub fn set_user_agent(&mut self, ua: String) {
        if self.user_agent.is_none() && !ua.trim().is_empty() {
            self.user_agent = Some(ua.trim().to_owned());
        }
    }

    /// Queues an `interceptUrl` match. Further matches are ignored once one is captured.
    pub fn push_intercept(&mut self, matched: MatchedUrl, now: Instant) {
        if self.stopped || self.fixed.is_some() {
            return;
        }
        self.fixed = Some(matched.clone());
        self.intercept_matched_at = Some(now);
        self.pending.push_back(ResolveEvent::Request {
            matched_intercept: true,
            request: matched,
        });
    }

    /// Queues an `additionalUrls` match unless already shutting down.
    pub fn push_additional(&mut self, matched: MatchedUrl) {
        if self.stopped || self.fixed.is_some() {
            return;
        }
        self.pending.push_back(ResolveEvent::Request {
            matched_intercept: false,
            request: matched,
        });
    }

    /// Queues a `scriptCallback` value (base64-encoded), capped per resolve to keep memory bounded.
    pub fn push_script_base64(&mut self, value_base64: String) {
        if self.stopped || self.fixed.is_some() || self.script_events_seen >= MAX_SCRIPT_EVENTS {
            return;
        }
        self.script_events_seen += 1;
        self.pending
            .push_back(ResolveEvent::Script { value_base64 });
    }

    /// The event sequence number currently awaiting a `resolvereply-<id>-<seq>.txt` file, if any.
    pub fn awaiting_reply(&self) -> Option<usize> {
        self.in_flight_seq
    }

    /// Delivers the sidecar's reply to the in-flight event `seq`.
    pub fn on_reply(&mut self, seq: usize, reply: ResolveReply) {
        if self.in_flight_seq != Some(seq) {
            return;
        }
        self.in_flight_seq = None;
        if reply == ResolveReply::Stop {
            self.stopped = true;
            self.pending.clear();
        }
    }

    /// Advances the session by one step given current time `now`.
    pub fn advance(&mut self, now: Instant) -> ResolveStep {
        if self.stopped || self.timed_out(now) {
            return ResolveStep::Finish(self.outcome());
        }
        if self.in_flight_seq.is_some() {
            return ResolveStep::Wait;
        }
        if let Some(event) = self.pending.pop_front() {
            let seq = self.next_seq;
            self.next_seq += 1;
            self.in_flight_seq = Some(seq);
            return ResolveStep::EmitEvent { seq, event };
        }
        if self.fixed.is_some() {
            return ResolveStep::Finish(self.outcome());
        }
        ResolveStep::Wait
    }

    /// What was found, or that the page never got past the site's check.
    fn outcome(&self) -> ResolveOutcome {
        let user_agent = self.user_agent.clone();
        if self.challenged_since.is_some() && self.fixed.is_none() {
            return ResolveOutcome::Failed {
                reason: CHALLENGED.to_owned(),
                user_agent,
            };
        }
        ResolveOutcome::Done {
            user_agent,
            fixed: self.fixed.clone(),
        }
    }

    fn timed_out(&self, now: Instant) -> bool {
        let has_passed = |since: Option<Instant>, limit| {
            since.is_some_and(|at| now.saturating_duration_since(at) >= limit)
        };
        now >= self.deadline
            || has_passed(self.intercept_matched_at, INTERCEPT_REPLY_GRACE)
            || (self.fixed.is_none() && has_passed(self.challenged_since, CHALLENGE_PATIENCE))
    }
}

#[cfg(test)]
#[path = "resolve_queue_tests.rs"]
mod tests;

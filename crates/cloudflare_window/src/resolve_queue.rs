//! Pure scheduling queue and ordered event/reply state machine for `WebViewResolver` jobs.
//!
//! Kept window-free so ordering, cancellation, window-budget sharing, and concurrent races can be
//! verified deterministically in T1 tests.

use std::collections::{HashSet, VecDeque};
use std::time::{Duration, Instant};

use cloudflare_bridge::{MatchedUrl, ResolveEvent, ResolveOutcome, ResolveReply};

use crate::webview_memory::max_concurrent_resolves;

/// Upper bound on script callback events queued per resolve so chatty pages stay bounded.
const MAX_SCRIPT_EVENTS: usize = 200;
/// Grace window waiting for the sidecar's `resolvereply-<id>-<seq>.txt` after an `interceptUrl`
/// match before forcing completion.
const INTERCEPT_REPLY_GRACE: Duration = Duration::from_millis(1_500);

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

/// FIFO queue and active-set for `WebViewResolver` jobs sharing `--max-windows` with Cloudflare
/// verification windows.
#[derive(Debug, Default)]
pub struct ResolveQueue {
    queued: VecDeque<String>,
    queued_set: HashSet<String>,
    active: HashSet<String>,
}

impl ResolveQueue {
    /// Queues `id` unless already queued or active.
    pub fn enqueue(&mut self, id: String) -> bool {
        if self.active.contains(&id) || !self.queued_set.insert(id.clone()) {
            return false;
        }
        self.queued.push_back(id);
        true
    }

    /// Promotes as many queued resolves as fit under both `max_windows.max(1)` (sharing slots with
    /// `live_site_windows`) and [`max_concurrent_resolves`].
    pub fn take_ready(&mut self, live_site_windows: usize, max_windows: usize) -> Vec<String> {
        let budget = max_windows.max(1);
        let used = live_site_windows.saturating_add(self.active.len());
        let by_budget = budget.saturating_sub(used);
        let by_cap = max_concurrent_resolves(budget).saturating_sub(self.active.len());
        let free = by_budget.min(by_cap);
        let mut ready = Vec::with_capacity(free.min(self.queued.len()));
        for _ in 0..free {
            let Some(id) = self.queued.pop_front() else {
                break;
            };
            self.queued_set.remove(&id);
            self.active.insert(id.clone());
            ready.push(id);
        }
        ready
    }

    /// Cancels `id` whether waiting or active.
    pub fn cancel(&mut self, id: &str) -> CancelState {
        if self.queued_set.remove(id) {
            self.queued.retain(|entry| entry != id);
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
        !self.active.is_empty() || !self.queued.is_empty()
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
    /// Creates a new session state expiring at `deadline`.
    pub fn new(deadline: Instant) -> Self {
        Self {
            deadline,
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
            return ResolveStep::Finish(self.done_outcome());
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
            return ResolveStep::Finish(self.done_outcome());
        }
        ResolveStep::Wait
    }

    /// Returns a clean `Done` outcome carrying whatever `user_agent` and `fixed` match were found.
    pub fn done_outcome(&self) -> ResolveOutcome {
        ResolveOutcome::Done {
            user_agent: self.user_agent.clone(),
            fixed: self.fixed.clone(),
        }
    }

    fn timed_out(&self, now: Instant) -> bool {
        if now >= self.deadline {
            return true;
        }
        self.intercept_matched_at
            .is_some_and(|at| now.saturating_duration_since(at) >= INTERCEPT_REPLY_GRACE)
    }
}

#[cfg(test)]
#[path = "resolve_queue_tests.rs"]
mod tests;

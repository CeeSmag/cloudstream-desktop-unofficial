//! Watcher-thread handling of Playback Quiet Mode and settled-playback helper parking.

use std::sync::atomic::Ordering;

use crate::exchange::RESULT;
use crate::playback_gate::{
    decide_in_flight_verify, should_park_helper, InFlightVerifyDecision, PLAYBACK_QUIET_REASON,
};
use crate::resolve_exchange::{write_resolve_result, ResolveOutcome, RESOLVE_RESULT};
use crate::{CloudflareEvent, Outcome};

use super::watch::{answer, Watcher};
use super::watch_requests::RequestStage;

impl Watcher<'_> {
    /// True while Layer 4 Playback Quiet Mode is active.
    pub(super) fn is_playback_quiet(&self) -> bool {
        self.playback_quiet.load(Ordering::SeqCst)
    }

    /// Toggles Playback Quiet Mode on the watcher thread. Entering Quiet Mode withdraws hidden
    /// background checks and cancels active `WebViewResolver` jobs while preserving visible
    /// viewer-initiated checks.
    pub(super) fn set_playback_quiet(&mut self, quiet: bool) {
        self.playback_quiet.store(quiet, Ordering::SeqCst);
        if quiet {
            tracing::debug!("entering Cloudflare playback quiet mode");
            self.withdraw_quiet_requests();
            self.cancel_quiet_resolves();
        } else {
            tracing::debug!("leaving Cloudflare playback quiet mode");
            self.park_requested = false;
        }
    }

    /// Requests immediate shutdown of the helper process as soon as no active work remains.
    pub(super) fn request_park_helper(&mut self) {
        self.park_requested = true;
    }

    /// Stops the helper if a playback park was requested and no active requests or resolves remain.
    pub(super) fn park_helper_if_requested(&mut self) -> bool {
        let running = self
            .helper
            .as_mut()
            .is_some_and(crate::VerifyHelper::is_running);
        if !should_park_helper(
            self.park_requested,
            self.requests.len(),
            self.resolves.len(),
            running,
        ) {
            if self.park_requested && !running {
                self.park_requested = false;
            }
            return false;
        }
        if let Some(helper) = self.helper.as_mut() {
            tracing::info!("closing the verification helper: playback parked");
            helper.stop();
        }
        self.park_requested = false;
        true
    }

    fn withdraw_quiet_requests(&mut self) {
        let mut kept = std::collections::HashMap::with_capacity(self.requests.len());
        for (id, mut entry) in std::mem::take(&mut self.requests) {
            if decide_in_flight_verify(true, entry.interactive) == InFlightVerifyDecision::Keep {
                kept.insert(id, entry);
                continue;
            }
            match entry.stage {
                RequestStage::Permission => {
                    self.write_quiet_waiting(&id);
                    self.emit(CloudflareEvent::Dismissed { id: id.clone() });
                    self.owners.finish(&id);
                }
                RequestStage::Helper(pid) => {
                    self.write_quiet_waiting(&id);
                    self.cancel(id.clone(), pid);
                    entry.stage = RequestStage::Withdrawing(pid);
                    kept.insert(id, entry);
                }
                RequestStage::Withdrawing(_) => {
                    kept.insert(id, entry);
                }
                RequestStage::Retry => {
                    self.emit(CloudflareEvent::Dismissed { id: id.clone() });
                    self.owners.finish(&id);
                }
            }
        }
        self.requests = kept;
    }

    fn cancel_quiet_resolves(&mut self) {
        for (id, active) in std::mem::take(&mut self.resolves) {
            self.write_quiet_resolve_done(&id);
            self.cancel_resolve(&id, active.pid);
        }
    }

    pub(super) fn write_quiet_waiting(&self, id: &str) {
        if !self.exchange.has(RESULT, id) {
            answer(
                &self.exchange,
                id,
                &Outcome::Waiting(PLAYBACK_QUIET_REASON.to_owned()),
            );
        }
    }

    pub(super) fn write_quiet_resolve_done(&self, id: &str) {
        if !self.exchange.has(RESOLVE_RESULT, id) {
            let outcome = ResolveOutcome::Done {
                user_agent: None,
                fixed: None,
            };
            if let Err(error) = write_resolve_result(&self.exchange, id, &outcome) {
                tracing::warn!(%error, %id, "could not write quiet webview resolve outcome");
            }
        }
    }
}

#[cfg(test)]
#[path = "watch_playback_tests.rs"]
mod tests;

//! Silent forwarding, overall timeout, withdrawal detection, and runtime-missing reporting for
//! `WebViewResolver` requests (`resolve-<id>.txt`).

use std::time::{Duration, Instant};

use crate::helper_protocol::HelperCommand;
use crate::playback_gate::{decide_incoming_resolve, IncomingResolveDecision};
use crate::resolve_exchange::{
    write_resolve_result, ResolveOutcome, ResolveRequest, MAX_RESOLVE_TIMEOUT_MS, RESOLVE,
    RESOLVE_RESULT,
};
use crate::{CloudflareEvent, ExchangeFolders};

use super::watch::Watcher;

/// Hard overall ceiling for any single resolve in the watcher (matches sidecar timeout + grace).
pub(crate) const RESOLVE_OVERALL_CAP: Duration =
    Duration::from_millis(MAX_RESOLVE_TIMEOUT_MS + 10_000);
/// How long a page may wait for a free window before its own time starts. The sidecar gives up then
/// (`PageResolve.kt`); this side only makes sure that nothing stays for ever.
const RESOLVE_WAIT: Duration = Duration::from_secs(30);
/// Extra grace added to the plugin's requested timeout so the helper finishes flushing its result.
const RESOLVE_GRACE: Duration = Duration::from_secs(10);

pub(super) struct ActiveResolve {
    pub(super) pid: u32,
    pub(super) expires: Instant,
}

impl Watcher<'_> {
    /// Forwards a `resolve-<id>.txt` request directly to the verify helper without showing any
    /// Cloudflare permission banner (resolvers run silently in hidden throwaway windows).
    pub(super) fn route_resolve(&mut self, request: ResolveRequest) {
        let id = request.id.clone();
        tracing::debug!(%id, timeout_ms = request.timeout_ms, "webview resolve request arrived");
        if decide_incoming_resolve(self.is_playback_quiet()) == IncomingResolveDecision::FinishEmpty
        {
            tracing::debug!(%id, "finishing webview resolve empty during playback quiet mode");
            self.write_quiet_resolve_done(&id);
            return;
        }
        let clearance = self.hidden_page_clearance(&request.url);
        let Some(helper) = self.helper.as_mut() else {
            let reason = "verification helper is not available".to_owned();
            tracing::warn!(%id, %reason, "cannot run webview resolve");
            self.report_resolve_gone(id, reason);
            return;
        };
        let command = HelperCommand::Resolve {
            id: id.clone(),
            clearance,
        };
        match helper.send(&command) {
            Ok(pid) => {
                let budget = (Duration::from_millis(request.timeout_ms) + RESOLVE_GRACE)
                    .min(RESOLVE_OVERALL_CAP);
                self.resolves.insert(
                    id,
                    ActiveResolve {
                        pid,
                        expires: Instant::now() + RESOLVE_WAIT + budget,
                    },
                );
            }
            Err(error) => {
                let reason = format!("verification helper failed to start: {error}");
                tracing::warn!(%id, %error, "could not forward webview resolve to helper");
                self.report_resolve_gone(id, reason);
            }
        }
    }

    fn report_resolve_gone(&self, id: String, reason: String) {
        write_resolve_outcome(
            &self.exchange,
            &id,
            &ResolveOutcome::Gone {
                reason: reason.clone(),
            },
        );
        self.emit(CloudflareEvent::ResolveRuntimeMissing { id, reason });
    }

    /// Handles `HelperStatus::ResolveDone`: forgets the active entry and surfaces missing runtime.
    pub(super) fn finish_resolve(&mut self, id: String, gone: bool, reason: Option<String>) {
        let was_wanted = self.resolves.remove(&id).is_some();
        if gone {
            let message = reason.unwrap_or_else(|| "browser runtime unavailable".to_owned());
            tracing::warn!(%id, reason = %message, "webview resolve failed: runtime unavailable");
            self.emit(CloudflareEvent::ResolveRuntimeMissing {
                id,
                reason: message,
            });
        } else if let Some(reason) = reason.filter(|_| was_wanted) {
            tracing::info!(%id, %reason, "webview resolve ended without a result");
        }
    }

    /// Cancels resolves whose request file disappeared (sidecar cancelled), timed out, or whose
    /// helper process exited before reporting `ResolveDone`.
    pub(super) fn expire_resolves(&mut self) {
        let now = Instant::now();
        let current_pid = self.helper.as_mut().and_then(|helper| helper.pid());
        let expired: Vec<(String, u32, bool)> = self
            .resolves
            .iter()
            .filter_map(|(id, active)| {
                let withdrawn = !self.exchange.has(RESOLVE, id);
                let timed_out = now >= active.expires;
                let helper_gone = current_pid != Some(active.pid);
                (withdrawn || timed_out || helper_gone)
                    .then(|| (id.clone(), active.pid, helper_gone))
            })
            .collect();
        for (id, pid, helper_gone) in expired {
            self.resolves.remove(&id);
            if !helper_gone {
                self.cancel_resolve(&id, pid);
            } else if !self.exchange.has(RESOLVE_RESULT, &id) {
                write_resolve_outcome(
                    &self.exchange,
                    &id,
                    &ResolveOutcome::Gone {
                        reason: "verification helper exited".to_owned(),
                    },
                );
            }
        }
    }

    pub(super) fn cancel_resolve(&mut self, id: &str, pid: u32) {
        if let Some(helper) = self.helper.as_mut() {
            if helper.pid() == Some(pid) {
                if let Err(error) = helper.cancel_resolve_if_running(id.to_owned()) {
                    tracing::warn!(%id, %error, "could not cancel webview resolve");
                }
            }
        }
    }
}

fn write_resolve_outcome(exchange: &ExchangeFolders, id: &str, outcome: &ResolveOutcome) {
    if let Err(error) = write_resolve_result(exchange, id, outcome) {
        tracing::warn!(%error, %id, "could not write webview resolve outcome");
    }
}

#[cfg(test)]
#[path = "watch_resolves_tests.rs"]
mod tests;

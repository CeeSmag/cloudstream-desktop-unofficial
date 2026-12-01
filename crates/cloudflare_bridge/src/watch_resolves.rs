//! Silent forwarding, overall timeout, withdrawal detection, and runtime-missing reporting for
//! `WebViewResolver` requests (`resolve-<id>.txt`).

use std::time::{Duration, Instant};

use crate::helper_protocol::HelperCommand;
use crate::resolve_exchange::{
    write_resolve_result, ResolveOutcome, ResolveRequest, MAX_RESOLVE_TIMEOUT_MS,
};
use crate::CloudflareEvent;

use super::watch::Watcher;

/// Hard overall ceiling for any single resolve in the watcher (matches sidecar timeout + grace).
pub(crate) const RESOLVE_OVERALL_CAP: Duration =
    Duration::from_millis(MAX_RESOLVE_TIMEOUT_MS + 10_000);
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
        let Some(helper) = self.helper.as_mut() else {
            let reason = "verification helper is not available".to_owned();
            tracing::warn!(%id, %reason, "cannot run webview resolve");
            write_resolve_outcome(
                &self.dir,
                &id,
                &ResolveOutcome::Gone {
                    reason: reason.clone(),
                },
            );
            self.emit(CloudflareEvent::ResolveRuntimeMissing { id, reason });
            return;
        };
        match helper.send(&HelperCommand::Resolve { id: id.clone() }) {
            Ok(pid) => {
                let budget = (Duration::from_millis(request.timeout_ms) + RESOLVE_GRACE)
                    .min(RESOLVE_OVERALL_CAP);
                self.resolves.insert(
                    id,
                    ActiveResolve {
                        pid,
                        expires: Instant::now() + budget,
                    },
                );
            }
            Err(error) => {
                let reason = format!("verification helper failed to start: {error}");
                tracing::warn!(%id, %error, "could not forward webview resolve to helper");
                write_resolve_outcome(
                    &self.dir,
                    &id,
                    &ResolveOutcome::Gone {
                        reason: reason.clone(),
                    },
                );
                self.emit(CloudflareEvent::ResolveRuntimeMissing { id, reason });
            }
        }
    }

    /// Handles `HelperStatus::ResolveDone`: forgets the active entry and surfaces missing runtime.
    pub(super) fn finish_resolve(&mut self, id: String, gone: bool, reason: Option<String>) {
        self.resolves.remove(&id);
        if gone {
            let message = reason.unwrap_or_else(|| "browser runtime unavailable".to_owned());
            tracing::warn!(%id, reason = %message, "webview resolve failed: runtime unavailable");
            self.emit(CloudflareEvent::ResolveRuntimeMissing {
                id,
                reason: message,
            });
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
                let withdrawn = !self.dir.join(format!("resolve-{id}.txt")).is_file();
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
            } else if !self.dir.join(format!("resolveresult-{id}.txt")).is_file() {
                write_resolve_outcome(
                    &self.dir,
                    &id,
                    &ResolveOutcome::Gone {
                        reason: "verification helper exited".to_owned(),
                    },
                );
            }
        }
    }

    fn cancel_resolve(&mut self, id: &str, pid: u32) {
        if let Some(helper) = self.helper.as_mut() {
            if helper.pid() == Some(pid) {
                if let Err(error) = helper.cancel_resolve_if_running(id.to_owned()) {
                    tracing::warn!(%id, %error, "could not cancel webview resolve");
                }
            }
        }
    }
}

fn write_resolve_outcome(dir: &std::path::Path, id: &str, outcome: &ResolveOutcome) {
    if let Err(error) = write_resolve_result(dir, id, outcome) {
        tracing::warn!(%error, %id, "could not write webview resolve outcome");
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use crate::{AllowedHosts, CloudflareEvent};

    use super::super::watch::Watcher;
    use super::*;

    #[test]
    fn route_resolve_without_helper_writes_gone_and_emits_runtime_missing_without_banner() {
        let dir = std::env::temp_dir().join(format!("cs-resolve-nohelper-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        let (tx, rx) = mpsc::channel();
        let mut watcher = Watcher::for_tests(dir.clone(), AllowedHosts::default(), &tx, None);

        watcher.route_resolve(ResolveRequest {
            id: "r-gone".into(),
            url: "https://embed.example/v".into(),
            method: "GET".into(),
            referer: None,
            headers: Vec::new(),
            intercept_url: r"\.m3u8".into(),
            additional_urls: Vec::new(),
            user_agent: None,
            script_base64: None,
            timeout_ms: 5_000,
        });

        let result_text =
            std::fs::read_to_string(dir.join("resolveresult-r-gone.txt")).expect("result written");
        assert!(result_text.contains("gone=true"), "{result_text}");
        let event = rx.try_recv().expect("event");
        assert!(matches!(
            event,
            CloudflareEvent::ResolveRuntimeMissing { id, .. } if id == "r-gone"
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

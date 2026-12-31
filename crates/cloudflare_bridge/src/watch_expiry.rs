//! How requests end: the helper's statuses, requests the provider withdrew, and a helper that exited.

use std::time::Instant;

use crate::exchange::{REQUEST, RESULT};
use crate::{CloudflareEvent, HelperStatus, IssuedPass, Outcome, VerifyRequest, CHECK_REFUSED};

use super::watch::{answer, published_status, Watcher};
use super::watch_requests::{PendingRequest, RequestStage};

impl Watcher<'_> {
    pub(super) fn browser_status(&mut self, status: HelperStatus) {
        if let Some(helper) = self.helper.as_mut() {
            helper.note_activity(); // the helper is doing something: not idle
        }
        match status {
            HelperStatus::WindowOpen { .. } | HelperStatus::Fetched { .. } => {}
            HelperStatus::ResolveDone { id, gone, reason } => {
                self.finish_resolve(id, gone, reason);
            }
            HelperStatus::Checking { host, id } => {
                if let Some(id) = self.note(&host, &id, |entry| entry.is_running = true) {
                    self.emit(CloudflareEvent::Checking { host, id });
                }
            }
            HelperStatus::Shown { host, id } => {
                if let Some(id) = self.note(&host, &id, PendingRequest::was_shown) {
                    self.emit(CloudflareEvent::Shown { host, id });
                }
            }
            HelperStatus::NeedsInput { host, id } => self.needs_viewer(host, &id),
            HelperStatus::StandsStill { host, id, is_still } => {
                if let Some(id) = self.note(&host, &id, |_| {}) {
                    self.emit(CloudflareEvent::StandsStill { id, is_still });
                }
            }
            status @ (HelperStatus::Passed { .. } | HelperStatus::Failed { .. }) => {
                self.finish_helper_status(status);
            }
        }
    }

    fn finish_helper_status(&mut self, status: HelperStatus) {
        let (HelperStatus::Passed { host, id, .. } | HelperStatus::Failed { host, id, .. }) =
            &status
        else {
            return;
        };
        let (host, id) = (host.clone(), id.clone());
        let Some(entry) = self.take_helper_request(&host, &id) else {
            return;
        };
        if !self.owners.is_quiet(&id) {
            self.report_check(&entry, &status);
        }
        if let HelperStatus::Failed { reason, .. } = status {
            self.finish_failed(entry, reason);
            return;
        }
        if let HelperStatus::Passed { issued, .. } = status {
            self.note_passed(&entry.request, issued);
        }
        self.emit(CloudflareEvent::Passed {
            host,
            id: id.clone(),
            too_late: entry.too_late,
        });
        self.owners.finish(&id);
    }

    /// Keeps the pass, and lets the site be checked again whenever it needs to be.
    fn note_passed(&mut self, request: &VerifyRequest, issued: Option<IssuedPass>) {
        match issued {
            Some(pass) => self.remember_pass(request, pass),
            None => {
                tracing::debug!(id = %request.id, "the site did not check the browser, so there is no pass to keep");
            }
        }
        if let Some(origin) = request.origin_key() {
            self.skipped.forget(&origin);
        }
    }

    /// A check ended without a pass. The viewer hears of it, and may try again, unless the request
    /// was withdrawn or its search is over: then nobody waits for it. That a site takes none of their
    /// answers they hear in any case, and are not offered to go on.
    fn finish_failed(&mut self, entry: PendingRequest, reason: String) {
        let id = entry.request.id.clone();
        if matches!(entry.stage, RequestStage::Withdrawing(_)) {
            self.emit(CloudflareEvent::Dismissed { id: id.clone() });
            self.withdrew(&id);
            return;
        }
        let is_refused = reason == CHECK_REFUSED;
        self.leave_alone(&entry, is_refused);
        if entry.too_late && !is_refused {
            self.emit(CloudflareEvent::Dismissed { id: id.clone() });
        } else {
            self.emit(CloudflareEvent::Failed {
                host: entry.request.host.clone(),
                id: id.clone(),
                reason,
                retry: !is_refused,
            });
            if !is_refused && !self.owners.is_quiet(&id) {
                let retry = PendingRequest::new(entry.request, RequestStage::Retry);
                self.requests.insert(id.clone(), retry);
            }
        }
        self.owners.finish(&id);
    }

    /// Logs how a check went, and removes the answer nobody reads any more.
    fn report_check(&self, entry: &PendingRequest, status: &HelperStatus) {
        let outcome = match (&entry.stage, status) {
            (RequestStage::Withdrawing(_), _) => "withdrawn",
            (_, HelperStatus::Passed { .. }) => "passed",
            (_, HelperStatus::Failed { reason, .. }) if reason == CHECK_REFUSED => "refused",
            _ => "failed",
        };
        let request = &entry.request;
        let reason = match status {
            HelperStatus::Failed { reason, .. } if outcome != "withdrawn" => Some(reason.as_str()),
            _ => None,
        };
        entry
            .times
            .log(&request.host, outcome, reason, Instant::now());
        if entry.too_late {
            let answer = self.exchange.file(RESULT, &request.id);
            if let Err(error) = std::fs::remove_file(answer) {
                tracing::debug!(%error, id = %request.id, "no unread answer to remove");
            }
        }
    }

    /// The check `id` belongs to cannot go on without the viewer. They are asked only while
    /// something still waits for the site, or when they had been asked before.
    fn needs_viewer(&mut self, host: String, id: &str) {
        if self.is_forsaken(id) {
            tracing::debug!(%host, %id, "nobody waits for this check any more; the viewer is not asked");
            self.withdraw_checks_like(id);
        } else if let Some(id) = self.note(&host, id, PendingRequest::needed_viewer) {
            self.emit(CloudflareEvent::NeedsInput { host, id });
        }
    }

    /// The requests of the helper for the site that `id` asks for.
    fn checks_like<'a>(
        &'a self,
        id: &str,
    ) -> impl Iterator<Item = (&'a String, &'a PendingRequest)> {
        let origin = self
            .requests
            .get(id)
            .and_then(|entry| entry.request.origin_key());
        self.requests.iter().filter(move |(_, entry)| {
            matches!(entry.stage, RequestStage::Helper(_)) && entry.request.origin_key() == origin
        })
    }

    /// True when every search that waited for this site gave up before the viewer was needed.
    fn is_forsaken(&self, id: &str) -> bool {
        self.requests.contains_key(id)
            && self
                .checks_like(id)
                .all(|(_, entry)| entry.too_late && !entry.interactive)
    }

    fn withdraw_checks_like(&mut self, id: &str) {
        let ids: Vec<String> = self.checks_like(id).map(|(id, _)| id.clone()).collect();
        for id in ids {
            let Some(entry) = self.requests.get_mut(&id) else {
                continue;
            };
            if let RequestStage::Helper(pid) = entry.stage {
                entry.stage = RequestStage::Withdrawing(pid);
                self.cancel(id, pid);
            }
        }
    }

    /// Notes something about the check `id` belongs to. Returns the request that speaks for the
    /// site, or None when the helper does not hold it for `host`.
    fn note(
        &mut self,
        host: &str,
        id: &str,
        note: impl FnOnce(&mut PendingRequest),
    ) -> Option<String> {
        let speaker = self.owners.speaker_for(id);
        let entry = self.requests.get_mut(&speaker)?;
        if !entry.matches(host) || !matches!(entry.stage, RequestStage::Helper(_)) {
            return None;
        }
        note(entry);
        Some(speaker)
    }

    /// The request a terminal status of the helper is about, if the helper really holds it for `host`.
    fn take_helper_request(&mut self, host: &str, id: &str) -> Option<PendingRequest> {
        let valid = self.requests.get(id).is_some_and(|entry| {
            entry.matches(host)
                && matches!(
                    entry.stage,
                    RequestStage::Helper(_) | RequestStage::Withdrawing(_)
                )
        });
        if valid {
            self.requests.remove(id)
        } else {
            None
        }
    }

    /// The provider withdrew `id` while its check goes on for others: the prompt passes to the next request.
    fn withdrew(&mut self, id: &str) {
        if let Some(next) = self.owners.withdraw(id) {
            self.promotions.push(next);
        }
    }

    pub(super) fn expire_requests(&mut self) {
        let pid = self.helper.as_mut().and_then(crate::VerifyHelper::pid);
        for (id, mut entry) in std::mem::take(&mut self.requests) {
            match entry.stage {
                RequestStage::Helper(owner) if pid == Some(owner) => {
                    let had_reader = !entry.too_late;
                    let is_over = !entry.live(&self.exchange) && !entry.outlive_provider();
                    if is_over || (had_reader && entry.too_late) {
                        tracing::debug!(%id, goes_on = !is_over, "the plugin no longer waits for this check");
                    }
                    if is_over {
                        self.cancel(id.clone(), owner);
                        entry.stage = RequestStage::Withdrawing(owner);
                    }
                    self.requests.insert(id, entry);
                }
                RequestStage::Withdrawing(owner) if pid == Some(owner) => {
                    self.requests.insert(id, entry);
                }
                RequestStage::Helper(_) | RequestStage::Withdrawing(_) => self.helper_exited(entry),
                _ if entry.live(&self.exchange) => {
                    self.requests.insert(id, entry);
                }
                _ => self.expire(entry),
            }
        }
    }

    fn helper_exited(&mut self, entry: PendingRequest) {
        let request = &entry.request;
        match published_status(&self.exchange, request) {
            Ok(Some(status)) => {
                self.requests.insert(request.id.clone(), entry);
                self.browser_status(status);
            }
            // A waiting sidecar removes the request before removing the result.
            // Check liveness after checking for the published result.
            Ok(None)
                if matches!(entry.stage, RequestStage::Helper(_))
                    && !entry.too_late
                    && entry.live(&self.exchange) =>
            {
                self.refuse(
                    entry.request,
                    "the verification browser exited before answering",
                    true,
                );
            }
            Ok(None) => self.expire(entry),
            Err(error) => {
                tracing::warn!(id = %request.id, %error, "could not read the published verification result");
                let status = read_failure(request);
                self.requests.insert(request.id.clone(), entry);
                self.browser_status(status);
            }
        }
    }

    pub(super) fn expire(&mut self, entry: PendingRequest) {
        let id = entry.request.id;
        match entry.stage {
            RequestStage::Permission => {
                if self.exchange.has(REQUEST, &id) {
                    answer(
                        &self.exchange,
                        &id,
                        &Outcome::Waiting("verification was dismissed".to_owned()),
                    );
                }
            }
            RequestStage::Helper(pid) => self.cancel(id.clone(), pid),
            RequestStage::Retry | RequestStage::Withdrawing(_) => {}
        }
        self.emit(CloudflareEvent::Dismissed { id: id.clone() });
        self.withdrew(&id);
    }
}

fn read_failure(request: &VerifyRequest) -> HelperStatus {
    HelperStatus::Failed {
        host: request.host.clone(),
        id: request.id.clone(),
        reason: "the verification result could not be read".to_owned(),
    }
}

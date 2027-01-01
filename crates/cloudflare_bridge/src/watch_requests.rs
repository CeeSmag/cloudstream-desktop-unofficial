//! Request identity, routing and viewer actions for the exchange watcher.
//!
//! Requests are answered one by one (each has its own result file), but the viewer is asked once per
//! origin: the first request of an origin owns the prompt, the others are quiet (`prompt_owners`).

use std::time::{Duration, Instant};

use crate::check_times::CheckTimes;
use crate::exchange::REQUEST;
use crate::playback_gate::{decide_incoming_verify, IncomingVerifyDecision};
use crate::{
    CardPlacement, CloudflareEvent, ExchangeFolders, HelperCommand, Outcome, PageInput,
    VerifyRequest,
};

use super::watch::{answer, ViewerAction, Watcher};

const REQUEST_TIME: Duration = Duration::from_secs(4 * 60);
/// Most sites that may wait for a check at the same time.
const MAX_SITES_WAITING: usize = 10;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum RequestStage {
    Permission,
    Helper(u32),
    Withdrawing(u32),
    Retry,
}

pub(super) struct PendingRequest {
    pub(super) request: VerifyRequest,
    pub(super) stage: RequestStage,
    pub(super) expires: Instant,
    /// The site's challenge page runs out of the viewer's sight, so the check may well pass by itself.
    pub(super) is_running: bool,
    /// True when the check was shown to the viewer or waits for them.
    pub(super) interactive: bool,
    /// The provider gave up while the check went on: nobody reads its answer file any more.
    pub(super) too_late: bool,
    pub(super) times: CheckTimes,
}

impl PendingRequest {
    pub(super) fn new(request: VerifyRequest, stage: RequestStage) -> Self {
        Self {
            request,
            stage,
            expires: Instant::now() + REQUEST_TIME,
            is_running: false,
            interactive: false,
            too_late: false,
            times: CheckTimes::starting(Instant::now()),
        }
    }

    pub(super) fn with_interactive(mut self, interactive: bool) -> Self {
        self.interactive = interactive;
        self
    }

    /// Lets a check that is under way go on after the provider gave up; false when there is
    /// nothing to go on with.
    pub(super) fn outlive_provider(&mut self) -> bool {
        let is_under_way = self.is_running || self.interactive;
        if !is_under_way || Instant::now() >= self.expires {
            return false;
        }
        self.request.standalone = true;
        self.too_late = true;
        true
    }

    /// The viewer sees the check.
    pub(super) fn was_shown(&mut self) {
        self.interactive = true;
        self.times.shown(Instant::now());
    }

    /// The check waits for the viewer.
    pub(super) fn needed_viewer(&mut self) {
        self.interactive = true;
        self.times.calls += 1;
    }

    pub(super) fn matches(&self, host: &str) -> bool {
        self.request.host == host
    }

    pub(super) fn live(&self, exchange: &ExchangeFolders) -> bool {
        Instant::now() < self.expires
            && (self.request.standalone
                || self.stage == RequestStage::Retry
                || exchange.has(REQUEST, &self.request.id))
    }
}

impl Watcher<'_> {
    pub(super) fn route(&mut self, request: VerifyRequest) {
        tracing::debug!(
            host = %request.host, id = %request.id, helps = ?request.reason.need,
            refused_pass = ?request.reason.rejected, "a plugin asks for a check"
        );
        self.retire_rejected_pass(&request);
        let Some(origin) = request
            .can_navigate()
            .then(|| request.origin_key())
            .flatten()
        else {
            self.refuse(
                request,
                "this verification request cannot be opened as a browser GET",
                false,
            );
            return;
        };
        if self.answer_from_saved_pass(&request, &origin) {
            return;
        }
        if decide_incoming_verify(self.is_playback_quiet()) == IncomingVerifyDecision::DeferQuiet {
            tracing::debug!(host = %request.host, id = %request.id, "deferring verification request during playback quiet mode");
            self.write_quiet_waiting(&request.id);
            return;
        }
        if let Some(reason) = self.reason_to_leave_alone(&request, &origin) {
            tracing::debug!(host = %request.host, id = %request.id, %reason, "the site is not checked now");
            answer(&self.exchange, &request.id, &Outcome::Waiting(reason));
            return;
        }
        if self.allowed.is_allowed(&request.host) {
            self.owners.join(&origin, &request.id);
            self.launch(request, false);
        } else if self.owners.has_owner(&origin) {
            self.defer(&request);
        } else {
            self.owners.join(&origin, &request.id);
            let event = CloudflareEvent::NeedsPermission {
                host: request.host.clone(),
                id: request.id.clone(),
            };
            self.requests.insert(
                request.id.clone(),
                PendingRequest::new(request, RequestStage::Permission),
            );
            self.emit(event);
        }
    }

    /// Why this site is not checked now, if it is not. The sidecar asks again next time.
    fn reason_to_leave_alone(&self, request: &VerifyRequest, origin: &str) -> Option<String> {
        if self.skipped.is_skipped(origin, Instant::now()) {
            return Some(format!("the check of {} was skipped", request.host));
        }
        let is_new = !self.owners.has_owner(origin);
        (is_new && self.owners.sites() >= MAX_SITES_WAITING)
            .then(|| "too many sites wait for a check".to_owned())
    }

    /// An earlier request of this origin already asks the viewer, so this one fails at once (the
    /// sidecar asks again next time) instead of holding a plugin thread until the viewer answers.
    fn defer(&self, request: &VerifyRequest) {
        tracing::debug!(host = %request.host, id = %request.id, "the viewer is already asked about this site; this request fails at once");
        let reason = format!(
            "{} needs a quick check; press Verify in CloudStream",
            request.host
        );
        answer(&self.exchange, &request.id, &Outcome::Waiting(reason));
    }

    pub(super) fn viewer_action(&mut self, action: ViewerAction) {
        match action {
            ViewerAction::Verify(id) => self.verify(&id),
            ViewerAction::Retry { failed, attempt } => self.retry(&failed, attempt),
            ViewerAction::Show(id) => self.show(&id),
            ViewerAction::LoadAgain(id) => self.load_again(id),
            ViewerAction::Dismiss(id) => self.dismiss(&id),
            ViewerAction::SetPlaybackQuiet(quiet) => self.set_playback_quiet(quiet),
            ViewerAction::ParkHelper => self.request_park_helper(),
            ViewerAction::PlaceCard(card) => self.place_card(card),
            ViewerAction::Input(input) => self.pass_on(input),
            ViewerAction::ForgetSkipped => self.skipped.clear(),
        }
    }

    /// Brings what the viewer did in the drawn page to the helper.
    pub(super) fn pass_on(&mut self, input: PageInput) {
        let passed = self.helper.as_mut().map(|helper| helper.pass_on(input));
        if let Some(Err(error)) = passed {
            tracing::warn!(%error, "what the viewer did in the check's page did not reach it");
        }
    }

    fn place_card(&mut self, card: CardPlacement) {
        let placed = self.helper.as_mut().map(|helper| helper.set_card(card));
        if let Some(Err(error)) = placed {
            tracing::warn!(%error, "could not move the check card");
        }
    }

    fn verify(&mut self, id: &str) {
        let Some(entry) = self.requests.remove(id) else {
            self.emit(CloudflareEvent::Dismissed { id: id.to_owned() });
            return;
        };
        if !entry.live(&self.exchange) {
            self.expire(entry);
            return;
        }
        match entry.stage {
            RequestStage::Permission => {
                self.allowed.allow(&entry.request.host);
                self.emit(CloudflareEvent::PermissionGranted {
                    host: entry.request.host.clone(),
                });
                self.launch(entry.request, true);
            }
            RequestStage::Helper(_) => {
                self.requests.insert(id.to_owned(), entry);
                self.show(id);
            }
            RequestStage::Withdrawing(_) | RequestStage::Retry => {
                self.requests.insert(id.to_owned(), entry);
            }
        }
    }

    fn retry(&mut self, failed: &str, attempt: String) {
        if let std::collections::hash_map::Entry::Occupied(entry) =
            self.requests.entry(failed.to_owned())
        {
            if entry.get().stage == RequestStage::Retry && entry.get().live(&self.exchange) {
                let mut request = entry.remove().request;
                if let Some(origin) = request.origin_key() {
                    self.skipped.forget(&origin);
                }
                request.id = attempt;
                request.standalone = true;
                self.launch(request, true);
                return;
            }
        }
        self.emit(CloudflareEvent::Dismissed { id: attempt });
    }

    fn show(&mut self, id: &str) {
        let Some(entry) = self.requests.get_mut(id) else {
            self.emit(CloudflareEvent::Dismissed { id: id.to_owned() });
            return;
        };
        if !entry.live(&self.exchange) {
            self.dismiss(id);
            return;
        }
        entry.interactive = true;
        entry.times.app_buttons += 1;
        if let (RequestStage::Helper(pid), Some(helper)) = (&entry.stage, self.helper.as_mut()) {
            if helper.pid() == Some(*pid) {
                if let Err(error) = helper.show_if_running(&entry.request.host, id) {
                    tracing::warn!(%id, %error, "could not present the verification window");
                }
            }
        }
    }

    /// Loads the page on the card once more, if its check is still there.
    fn load_again(&mut self, id: String) {
        let Some(entry) = self.requests.get_mut(&id) else {
            return;
        };
        entry.times.app_buttons += 1;
        if let Some(Err(error)) = self
            .helper
            .as_mut()
            .map(|helper| helper.load_again_if_running(id))
        {
            tracing::warn!(%error, "could not load the check's page again");
        }
    }

    /// The viewer dismissed the prompt: the owner and every request that waited behind it are retired.
    pub(super) fn dismiss(&mut self, id: &str) {
        for follower in self.owners.dissolve(id) {
            if let Some(entry) = self.requests.remove(&follower) {
                self.expire(entry);
            }
        }
        if let Some(entry) = self.requests.remove(id) {
            if entry.stage != RequestStage::Permission {
                self.leave_alone(&entry, false);
            }
            if matches!(entry.stage, RequestStage::Helper(_)) {
                let host = &entry.request.host;
                entry.times.log(host, "skipped", None, Instant::now());
            }
            tracing::debug!(%id, "the viewer skipped the check");
            self.expire(entry);
        }
    }

    /// The site's check failed, was skipped or `is_refused` by the site: no new one for a while.
    pub(super) fn leave_alone(&mut self, entry: &PendingRequest, is_refused: bool) {
        let (origin, now) = (entry.request.origin_key(), Instant::now());
        match origin {
            Some(origin) if is_refused => self.skipped.refuse(&origin, now),
            Some(origin) => self.skipped.skip(&origin, now),
            None => {}
        }
        tracing::debug!(id = %entry.request.id, for_secs = ?self.rest_of(entry, now), "the site is left alone for a while");
    }

    /// For how many seconds more the site of `entry` is left alone.
    fn rest_of(&self, entry: &PendingRequest, now: Instant) -> Option<u64> {
        let origin = entry.request.origin_key()?;
        self.skipped
            .time_left(&origin, now)
            .map(|left| left.as_secs())
    }

    fn launch(&mut self, request: VerifyRequest, present: bool) {
        let command = if present {
            HelperCommand::Present(request.clone())
        } else {
            HelperCommand::Verify(request.clone())
        };
        let result = self
            .helper
            .as_mut()
            .ok_or_else(|| std::io::Error::other("this build has no verification window"))
            .and_then(|helper| helper.send(&command));
        match result {
            Ok(pid) => {
                let event = CloudflareEvent::Verifying {
                    host: request.host.clone(),
                    id: request.id.clone(),
                };
                self.requests.insert(
                    request.id.clone(),
                    PendingRequest::new(request, RequestStage::Helper(pid))
                        .with_interactive(present),
                );
                self.emit(event);
            }
            Err(error) => {
                tracing::warn!(id = %request.id, %error, "cannot start verification");
                self.refuse(request, "the verification window could not open", true);
            }
        }
    }

    pub(super) fn refuse(&mut self, request: VerifyRequest, reason: &str, retry: bool) {
        if !request.standalone {
            answer(
                &self.exchange,
                &request.id,
                &Outcome::Declined(reason.to_owned()),
            );
        }
        let quiet = self.owners.is_quiet(&request.id);
        let event = CloudflareEvent::Failed {
            host: request.host.clone(),
            id: request.id.clone(),
            reason: reason.to_owned(),
            retry,
        };
        self.emit(event);
        self.owners.finish(&request.id);
        if retry && !quiet {
            self.requests.insert(
                request.id.clone(),
                PendingRequest::new(request, RequestStage::Retry),
            );
        }
    }

    /// A follower now speaks for its origin: the banner learns that the check goes on.
    pub(super) fn promote(&mut self, id: &str) {
        let Some(entry) = self.requests.get(id) else {
            return;
        };
        if matches!(entry.stage, RequestStage::Helper(_)) {
            let event = CloudflareEvent::Verifying {
                host: entry.request.host.clone(),
                id: id.to_owned(),
            };
            self.emit(event);
        }
    }
}

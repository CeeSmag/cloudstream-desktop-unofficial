//! A verification window owns one request and at most one verified browser context.

use std::time::{Duration, Instant};

use cloudflare_bridge::{
    CardPlacement, FetchOutcome, FetchRequest, HelperStatus, IdentityHeaders, Outcome,
    VerifyRequest, CHECK_REFUSED,
};
use tao::event_loop::{EventLoopProxy, EventLoopWindowTarget};
use url::{Origin, Url};

use crate::browser_view::{open_view, BrowserContext, BrowserSource, BrowserView, RecycleParts};
use crate::check_log;
use crate::check_stage::CheckStage;
use crate::context_slimming::{should_slim, slim_address, SlimDelays, SlimState};
use crate::helper_events::HelperEvent;
use crate::outbox::Outbox;
use crate::page_fetches::PageFetches;
use crate::verification::{
    BrowserEvent, BrowserIdentity, Cookies, Decision, DocumentId, MainResponse, ObservedResponse,
    Verification,
};
use crate::viewer_need::ViewerNeed;
use crate::waiters::{Retired, Waiters};

const VIEWER_TIME: Duration = Duration::from_secs(4 * 60);
const UNCONFIRMED: &str = "the browser could not confirm clearance for this request";

enum Phase {
    Loading,
    Checking(Box<Verification>),
    Passed,
    Finished,
}

/// What a check wants of the card right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Standing {
    /// There is a page to show.
    pub(crate) has_page: bool,
    /// The viewer has something to do on it.
    pub(crate) needs_viewer: bool,
}

pub(crate) struct SiteWindow {
    view: BrowserView,
    browser_events: BrowserSource,
    pub(crate) stage: CheckStage,
    waiters: Waiters,
    target: Url,
    phase: Phase,
    opened_at: Instant,
    deadline: Instant,
    agent: String,
    headers: IdentityHeaders,
    committed: Option<(DocumentId, Origin)>,
    pub(crate) fetches: PageFetches,
    /// When the window last did something for the sidecar (passed, or a browser fetch).
    last_used: Instant,
    /// Moved to the site's small page (`context_slimming.rs`) to free the heavy page's memory.
    slimmed: bool,
    /// True for `BrowserClear` origins or windows that have served at least one browser fetch.
    needs_browser: bool,
    /// Same-origin waiters whose URL differed from the owner when a URL-specific redirect finished.
    deferred: Vec<VerifyRequest>,
    /// Whether the check can go on without the viewer.
    need: ViewerNeed,
    /// The browser pauses the page until the viewer sees it.
    is_resting: bool,
}

pub(crate) struct WindowParts<'a> {
    pub(crate) target: &'a EventLoopWindowTarget<HelperEvent>,
    pub(crate) context: &'a mut BrowserContext,
    pub(crate) proxy: EventLoopProxy<HelperEvent>,
    /// The card the window belongs on; None gives it an ordinary window.
    pub(crate) card: Option<CardPlacement>,
}

impl SiteWindow {
    pub(crate) fn open(
        parts: WindowParts<'_>,
        request: VerifyRequest,
        present: bool,
    ) -> Result<Self, String> {
        let target = Url::parse(&request.url).map_err(|_| "the challenge address is invalid")?;
        let source = BrowserSource::new(target.clone(), request.id.clone(), parts.proxy.clone());
        let (view, window) = open_view(
            parts.target,
            parts.context,
            parts.card,
            &request.host,
            source.clone(),
        )?;
        let fetches = PageFetches::new(parts.proxy, request.id.clone());
        Ok(Self {
            view,
            browser_events: source,
            stage: CheckStage::new(window, parts.card, present),
            waiters: Waiters::new(request),
            target,
            phase: Phase::Loading,
            opened_at: Instant::now(),
            deadline: Instant::now() + VIEWER_TIME,
            agent: String::new(),
            headers: Vec::new(),
            committed: None,
            fetches,
            last_used: Instant::now(),
            slimmed: false,
            needs_browser: false,
            deferred: Vec::new(),
            need: ViewerNeed::default(),
            is_resting: false,
        })
    }

    pub(crate) fn status_open(&self, out: &Outbox) {
        out.status(&HelperStatus::WindowOpen {
            host: self.waiters.owner().host.clone(),
            id: self.waiters.owner().id.clone(),
        });
    }

    pub(crate) fn resize(&self, width: u32, height: u32) {
        self.view.resize(width, height);
    }

    /// The window is in another place on the screen.
    pub(crate) fn moved(&self) {
        self.view.moved();
    }

    pub(crate) fn show(&mut self, activate: bool) {
        if self.is_pending() {
            self.stage.want(activate);
            if !self.stage.is_out_of_view() && self.need.take_fresh_start() {
                self.start_afresh();
            } else {
                self.reveal();
            }
        }
    }

    /// Loads the page once more, now that the viewer sees where it starts. The window waits for it
    /// on the card.
    fn start_afresh(&mut self) {
        tracing::info!(host = %self.waiters.owner().host, "the check starts again where the viewer sees it");
        self.stage.open();
        self.view.navigate(&self.target);
    }

    /// When the check began.
    pub(crate) fn opened_at(&self) -> Instant {
        self.opened_at
    }

    /// The challenge page that is loaded, if there is one.
    fn challenge_page(&self) -> Option<DocumentId> {
        match &self.phase {
            Phase::Checking(check) => check.visible_document(),
            _ => None,
        }
    }

    /// What the check wants of the card; None once it has its answer.
    pub(crate) fn standing(&self, now: Instant) -> Option<Standing> {
        if !self.is_pending() {
            return None;
        }
        let has_page = self.challenge_page().is_some() || self.need.is_starting_afresh();
        Some(if self.stage.is_attached() {
            Standing {
                has_page,
                needs_viewer: has_page
                    && (self.need.is_starting_afresh() || self.need.is_needed(now)),
            }
        } else {
            // Its page only runs while it is shown, so it stays open until it has its answer.
            Standing {
                has_page: has_page || self.stage.is_shown(),
                needs_viewer: has_page,
            }
        })
    }

    /// Shows the check on the card; true when it was not there before.
    pub(crate) fn put_on_card(&mut self, activate: bool) -> bool {
        let was_shown = self.stage.is_shown();
        if !was_shown || activate {
            self.show(activate);
        }
        self.stage.is_shown() && !was_shown
    }

    /// The card is for another check, or closed, while this one goes on.
    pub(crate) fn take_off_card(&mut self) {
        if self.is_pending() && !self.stage.leave_card() {
            self.view.conceal();
        }
    }

    pub(crate) fn shown_status(&self) -> HelperStatus {
        HelperStatus::Shown {
            host: self.waiters.owner().host.clone(),
            id: self.waiters.owner().id.clone(),
        }
    }

    fn checking_status(&self) -> HelperStatus {
        HelperStatus::Checking {
            host: self.waiters.owner().host.clone(),
            id: self.waiters.owner().id.clone(),
        }
    }

    /// A page that shows its box does nothing more until the viewer ticks it, but goes on drawing.
    /// While they do not see it, the browser is told so and pauses it.
    fn may_rest(&self) -> bool {
        self.need.only_waits() && self.stage.is_out_of_view()
    }

    /// Pauses the page or lets it go on, after the card, the app's window or the page changed.
    pub(crate) fn rest_or_wake(&mut self) {
        if !self.is_pending() || self.may_rest() == self.is_resting {
            return;
        }
        if self.is_resting {
            self.reveal();
        } else {
            self.is_resting = true;
            self.view.conceal();
        }
    }

    /// Lets the challenge page run where the window may be open.
    fn reveal(&mut self) {
        if self.may_rest() || self.need.is_starting_afresh() {
            return;
        }
        self.is_resting = false;
        let page = self.challenge_page().filter(|_| self.stage.may_run());
        if page.is_some_and(|document| self.view.reveal(document)) {
            self.stage.open();
        }
    }

    /// A challenge page may be on show now: it starts to run.
    fn challenge_loaded(&mut self, out: &Outbox) {
        if let Some(document) = self.challenge_page() {
            if self.need.observe(document, Instant::now()) {
                self.new_challenge(out);
            }
        }
        self.reveal();
    }

    fn new_challenge(&mut self, out: &Outbox) {
        if self.need.was_asked_before() {
            self.tell_need(out);
        } else if self.stage.is_attached() {
            out.status(&self.checking_status());
        }
    }

    /// The page goes, after a tick for instance: nothing is asked of the viewer until the next one.
    fn challenge_left(&mut self, out: &Outbox) {
        let is_seen = self.stage.is_shown();
        let was_asked = self.need.leave_page(is_seen) || is_seen;
        if self.need.is_starting_afresh() {
            return; // the app keeps the card open for the page to come
        }
        if was_asked && self.stage.is_attached() && self.is_pending() {
            out.status(&self.checking_status());
        }
    }

    pub(crate) fn drain_browser(&mut self, out: &Outbox) {
        while let Some(event) = self.browser_events.take_event() {
            self.browser_event(event, out);
        }
    }

    fn browser_event(&mut self, event: BrowserEvent, out: &Outbox) {
        match event {
            BrowserEvent::Ready if matches!(self.phase, Phase::Loading) => self.view.identify(),
            BrowserEvent::Identity(result) if matches!(self.phase, Phase::Loading) => {
                self.identified(result, out)
            }
            BrowserEvent::Started(document) => {
                self.committed = None;
                self.fetches.abandon(out);
                self.challenge_left(out);
                if let Phase::Checking(check) = &mut self.phase {
                    check.start(document);
                }
            }
            BrowserEvent::Committed(document, url) => self.page_arrived(document, &url, out),
            BrowserEvent::BoxAppeared(document) => {
                let is_seen = self.stage.is_shown();
                tracing::debug!(id = %self.waiters.owner().id, is_seen, "the check shows its box");
                self.need.box_appeared(document, is_seen, Instant::now());
                self.tell_need(out);
            }
            BrowserEvent::BoxAnswered(document) => {
                tracing::debug!(id = %self.waiters.owner().id, "the box was answered");
                self.need.box_answered(document, Instant::now());
            }
            BrowserEvent::Response(response) => self.response(response, out),
            BrowserEvent::Unavailable(reason) => self.fail_pending(&reason, out),
            _ => {}
        }
    }

    fn page_arrived(&mut self, document: DocumentId, url: &Url, out: &Outbox) {
        self.committed = Some((document, url.origin()));
        if matches!(self.phase, Phase::Passed) && url.origin() != self.target.origin() {
            self.phase = Phase::Finished;
        }
        if let Phase::Checking(check) = &mut self.phase {
            check.commit(document);
        }
        self.challenge_loaded(out);
    }

    fn response(&mut self, observed: ObservedResponse, out: &Outbox) {
        if matches!(self.phase, Phase::Checking(_)) {
            check_log::response(self.waiters.owner(), &self.target, &observed);
        }
        let ObservedResponse {
            document,
            response,
            cookies,
        } = observed;
        let leaves_origin = response.leaves_origin(&self.target);
        if matches!(self.phase, Phase::Passed) && leaves_origin {
            self.phase = Phase::Finished;
        }
        if self.slimmed && matches!(self.phase, Phase::Passed) && response.challenge {
            // The small page was challenged: this document cannot serve fetches. Drop the window;
            // the sidecar verifies the site again when it needs it.
            tracing::debug!(id = %self.waiters.owner().id, "the small page was challenged; dropping the window");
            self.phase = Phase::Finished;
        }
        if response.is_interstitial() && self.refuses_answers(&response, &cookies) {
            self.fail_pending(CHECK_REFUSED, out);
            return;
        }
        let Phase::Checking(check) = &mut self.phase else {
            return;
        };
        let decision = check.response(document, &response, cookies);
        self.apply_decision(decision, leaves_origin || response.attachment, out);
    }

    /// Notes a challenge page that came for the viewer's answer to the one before. True when the site
    /// has refused enough of them.
    fn refuses_answers(&mut self, response: &MainResponse, cookies: &Cookies) -> bool {
        let Some(refusal) = self.need.challenged_again(Instant::now()) else {
            return false;
        };
        let new_pass = match &self.phase {
            // The cookies are looked at once a box was heard of.
            Phase::Checking(check) if refusal.after_box.is_some() => {
                Some(check.has_new_pass(cookies))
            }
            _ => None,
        };
        check_log::refusal(self.waiters.owner(), refusal, response, new_pass);
        refusal.is_final()
    }

    fn apply_decision(&mut self, decision: Decision, close_after: bool, out: &Outbox) {
        match decision {
            Decision::Passed(cookies) => {
                let outcome = Outcome::Passed {
                    user_agent: self.agent.clone(),
                    cookies,
                    headers: self.headers.clone(),
                };
                self.complete(outcome, out);
                if close_after {
                    self.phase = Phase::Finished;
                }
            }
            Decision::BrowserClear => {
                self.needs_browser = true;
                let user_agent = self.agent.clone();
                self.complete(Outcome::BrowserClear { user_agent }, out);
            }
            Decision::Redirect { status, location } => {
                let outcome = Outcome::Redirect {
                    status,
                    location: location.into(),
                };
                self.complete_redirect(outcome, out);
            }
            Decision::Unconfirmed => self.fail_pending(UNCONFIRMED, out),
            Decision::Wait => self.challenge_loaded(out),
        }
    }

    fn identified(&mut self, result: Result<BrowserIdentity, String>, out: &Outbox) {
        match result {
            Ok(identity) => {
                self.agent = identity.agent;
                self.headers = identity.headers;
                self.phase = Phase::Checking(Box::new(Verification::new(
                    self.target.clone(),
                    identity.cookies,
                )));
                self.view.navigate(&self.target);
            }
            Err(reason) => self.fail_pending(&reason, out),
        }
    }

    pub(crate) fn can_fetch(&self, request: &FetchRequest) -> bool {
        self.fetch_origin()
            .is_some_and(|origin| Url::parse(&request.url).is_ok_and(|url| &url.origin() == origin))
    }

    pub(crate) fn fetch_origin(&self) -> Option<&Origin> {
        self.committed.as_ref().and_then(|(document, origin)| {
            (matches!(self.phase, Phase::Passed)
                && origin == &self.target.origin()
                && self.view.is_current(*document))
            .then_some(origin)
        })
    }

    pub(crate) fn start_fetch(&mut self, request: &FetchRequest, out: &Outbox) {
        self.needs_browser = true;
        self.touch();
        if let Err(reason) = self.fetches.start(&self.view, request) {
            out.fetch_result(&request.id, &FetchOutcome::failed(reason));
        }
    }

    pub(crate) fn tick(&mut self, out: &Outbox) {
        self.fetches.poll(&self.view, out);
        self.tell_need(out);
        if self.is_pending() && Instant::now() >= self.deadline {
            self.close("the check was not passed in time", out);
        }
    }

    /// Tells the app once that the check waits for the viewer.
    fn tell_need(&mut self, out: &Outbox) {
        if self.challenge_page().is_some() && self.need.take_due(Instant::now()) {
            out.status(&HelperStatus::NeedsInput {
                host: self.waiters.owner().host.clone(),
                id: self.waiters.owner().id.clone(),
            });
        }
    }

    pub(crate) fn close(&mut self, reason: &str, out: &Outbox) {
        // The native callback may have recorded a pass before the OS close message
        // even when the event-loop wakeup for it is still queued.
        self.drain_browser(out);
        self.fail_pending(reason, out);
    }

    fn fail_pending(&mut self, reason: &str, out: &Outbox) {
        if self.is_pending() {
            // The app decides how long the site is left alone, so the sidecar must not.
            self.complete(Outcome::Waiting(reason.to_owned()), out);
        }
    }

    /// The check passed and the window is kept for the sidecar's browser fetches.
    pub(crate) fn passed(&self) -> bool {
        matches!(self.phase, Phase::Passed)
    }

    /// A browser fetch is running in this window.
    pub(crate) fn fetching(&self) -> bool {
        self.fetches.is_busy()
    }

    /// True when this window passed as `BrowserClear` or has served at least one browser fetch.
    pub(crate) fn needs_browser(&self) -> bool {
        self.needs_browser
    }

    /// Time since the window last did something for the sidecar.
    pub(crate) fn idle(&self) -> Duration {
        self.last_used.elapsed()
    }

    /// Moves a passed window that has been quiet for long enough to the site's small page, so the
    /// heavy page's memory is freed while the window can still serve browser fetches.
    pub(crate) fn slim_if_quiet(&mut self, delays: &SlimDelays, context: &mut BrowserContext) {
        let state = SlimState {
            passed: self.passed(),
            slimmed: self.slimmed,
            needs_browser: self.needs_browser,
            fetching: self.fetching(),
            idle: self.idle(),
        };
        if !should_slim(&state, delays) {
            return;
        }
        self.slimmed = true;
        if let Some(address) = slim_address(&self.target) {
            tracing::debug!(id = %self.waiters.owner().id, %address, "moving a quiet verified window to a small page");
            let parts = RecycleParts::new(context, &self.stage.window, &self.browser_events);
            self.view.recycle(parts, &address);
        }
    }

    /// Notes that the window was just used.
    pub(crate) fn touch(&mut self) {
        self.last_used = Instant::now();
    }

    pub(crate) fn finished(&self) -> bool {
        matches!(self.phase, Phase::Finished)
    }

    pub(crate) fn is_pending(&self) -> bool {
        matches!(self.phase, Phase::Loading | Phase::Checking(_))
    }

    /// True while this verification window is actively checking a challenge or serving a fetch.
    pub(crate) fn busy(&self) -> bool {
        self.is_pending() || self.fetching()
    }

    pub(crate) fn take_deferred(&mut self) -> Vec<VerifyRequest> {
        std::mem::take(&mut self.deferred)
    }

    fn hide_window(&mut self) {
        self.need.leave_page(false);
        self.stage.close();
    }

    fn complete(&mut self, outcome: Outcome, out: &Outbox) {
        self.phase = Phase::Finished;
        self.hide_window();
        for (index, request) in self.waiters.take_all().into_iter().enumerate() {
            let status = out.deliver(&request, &outcome);
            if index == 0 && matches!(status, HelperStatus::Passed { .. }) {
                self.phase = Phase::Passed;
                self.touch();
            }
            tracing::debug!(id = %request.id, host = %request.host, ?status, "verification finished");
            out.status(&status);
        }
    }

    fn complete_redirect(&mut self, outcome: Outcome, out: &Outbox) {
        self.phase = Phase::Finished;
        self.hide_window();
        let (matched, deferred) = self.waiters.split_same_url();
        self.deferred = deferred;
        for request in matched {
            let status = out.deliver(&request, &outcome);
            tracing::debug!(id = %request.id, host = %request.host, ?status, "verification finished");
            out.status(&status);
        }
    }

    pub(crate) fn joins(&self, request: &VerifyRequest) -> bool {
        self.is_pending() && self.waiters.joins(request)
    }

    /// `request` waits for this check instead of opening a window of its own.
    pub(crate) fn join(&mut self, request: VerifyRequest) {
        tracing::debug!(id = %request.id, owner = %self.waiters.owner().id, host = %request.host, "request joins the pending check");
        self.waiters.join(request);
    }

    pub(crate) fn holds(&self, id: &str) -> bool {
        self.waiters.holds(id)
    }

    /// Retires one request with `reason`; the check goes on for the others.
    pub(crate) fn retire(&mut self, id: &str, reason: &str, out: &Outbox) {
        if !self.is_pending() {
            return;
        }
        match self.waiters.retire(id) {
            Retired::Last(request) => {
                self.phase = Phase::Finished;
                self.hide_window();
                let outcome = Outcome::Waiting(reason.to_owned());
                out.status(&out.deliver_if_unanswered(&request, &outcome));
            }
            Retired::Owner(request) | Retired::Waiter(request) => {
                let outcome = Outcome::Waiting(reason.to_owned());
                out.status(&out.deliver_if_unanswered(&request, &outcome));
            }
            Retired::Unknown => {}
        }
    }
}

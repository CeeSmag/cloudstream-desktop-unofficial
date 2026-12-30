//! What the viewer sees of a check. Its challenge pages run out of their sight until the check needs
//! them; from then on they start on the card, before the viewer's eyes, and stay there. A page that is at
//! work or waits for the viewer is never loaded again by the app itself.

use std::time::{Duration, Instant};

use cloudflare_bridge::HelperStatus;

use super::{Phase, SiteWindow};
use crate::browser_view::BrowserView;
use crate::check_course::{Call, CheckCourse};
use crate::check_story::{CheckStory, Why};
use crate::outbox::Outbox;
use crate::verification::DocumentId;

/// How long a page may wait for its turn, unseen or on the card, before it starts. One that waited
/// longer is asked for once more instead: what the site sent is not good for ever.
const FRESH: Duration = Duration::from_secs(30);

/// What a check wants of the card right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Standing {
    /// There is a page for the viewer.
    pub(crate) has_page: bool,
    /// The card stays with it, once it is there.
    pub(crate) keeps_card: bool,
}

impl SiteWindow {
    pub(crate) fn show(&mut self, activate: bool) {
        if self.is_pending() {
            self.stage.want(activate);
            self.reveal();
        }
    }

    /// From now on the check is for the viewer, for the reason `call`. A page that runs already goes on
    /// and comes onto the card as it is.
    pub(crate) fn call_viewer(&mut self, call: Call) {
        if self.is_pending() && !self.course.is_for_viewer() {
            self.course = CheckCourse::ForViewer;
            self.tell(|story, now| story.calls_viewer(call, now));
            if self.challenge_page().is_none() {
                self.stage.await_page();
            }
        }
    }

    /// Calls the viewer when the check does not go on without them.
    pub(super) fn end_unseen_run(&mut self) {
        // An answer that is held has no page yet, which could stay.
        let page_since = self.need.page_since().filter(|_| self.held_since.is_none());
        if let Some(call) = self.course.call(page_since, Instant::now()) {
            self.call_viewer(call);
        }
    }

    pub(crate) fn course(&self) -> CheckCourse {
        self.course
    }

    /// True when a page is there which may run out of the viewer's sight as soon as it is its turn.
    pub(crate) fn waits_unseen(&self) -> bool {
        self.course == CheckCourse::Waiting && self.challenge_page().is_some()
    }

    /// It is this check's turn to run out of the viewer's sight, until it ends or needs them.
    pub(crate) fn start_unseen(&mut self, out: &Outbox) {
        self.course = CheckCourse::Unseen {
            since: Instant::now(),
        };
        self.run_unseen();
        out.status(&self.checking_status());
    }

    /// Opens the window outside every screen for the page that is about to start. The browser takes it
    /// for one that is seen, else it would run it at almost a standstill.
    fn run_unseen(&mut self) {
        let page = self.challenge_page().filter(|_| self.course.runs_unseen());
        if page.is_some_and(|document| self.view.reveal(document)) {
            self.is_revealed = true;
            self.stage.open_out_of_sight();
            self.tell_sight();
        }
    }

    /// Lets the page start whose answer has been judged. A challenge page waits until it is before the
    /// viewer's eyes, or until its turn comes to run without them; it has not done anything yet, so it
    /// loses nothing by it.
    pub(crate) fn let_in(&mut self) {
        let Some(since) = self.held_since else {
            return;
        };
        if self.challenge_page().is_some() {
            if !self.may_start() {
                return;
            }
            if since.elapsed() > FRESH {
                return self.load(Why::WaitedTooLong);
            }
        }
        self.held_since = None;
        self.need.page_starts(Instant::now());
        // The event that tells of the window's move is still to come, and the page takes in its place
        // at once.
        self.view.moved();
        self.view.admit();
    }

    fn may_start(&self) -> bool {
        !self.stage.is_attached()
            || self.is_revealed && (self.stage.is_shown() || self.course.runs_unseen())
    }

    /// Asks the site for a new page in the place of the one that is there.
    fn load(&mut self, why: Why) {
        tracing::info!(host = %self.waiters.owner().host, "the check's page is asked for again: {why}");
        self.held_since = None;
        self.need.forget_answer();
        self.tell(|story, _| story.asks(why));
        self.view.navigate(&self.target);
    }

    /// The viewer wants the page loaded once more.
    pub(crate) fn load_again(&mut self) {
        if self.challenge_page().is_some() {
            self.load(Why::ViewerAsked);
        }
    }

    /// Tells the app when nothing has happened for a while in the page on the card, so that it offers
    /// to load it again, and when that is over.
    pub(super) fn tell_standstill(&mut self, out: &Outbox) {
        let is_seen = self.stage.is_attached() && self.stage.is_shown() && self.is_revealed;
        let Some(is_still) = self.need.offer_change(is_seen, Instant::now()) else {
            return;
        };
        if is_still {
            self.tell(CheckStory::stands_still);
        }
        out.status(&HelperStatus::StandsStill {
            host: self.waiters.owner().host.clone(),
            id: self.waiters.owner().id.clone(),
            is_still,
        });
    }

    /// When the check began.
    pub(crate) fn opened_at(&self) -> Instant {
        self.opened_at
    }

    /// The challenge page that is loaded or about to start, if there is one.
    fn challenge_page(&self) -> Option<DocumentId> {
        let Phase::Checking(check) = &self.phase else {
            return None;
        };
        let next = check
            .next_document()
            .filter(|_| BrowserView::HOLDS_RESPONSES);
        check.visible_document().or(next)
    }

    /// What the check wants of the card; None once it has its answer.
    pub(crate) fn standing(&self, now: Instant) -> Option<Standing> {
        if !self.is_pending() {
            return None;
        }
        let has_page = self.course.is_for_viewer() && self.challenge_page().is_some();
        let is_awaited = if self.stage.is_attached() {
            self.need.awaits_answer(now)
        } else {
            // A window of its own stays open until the check has its answer.
            self.stage.is_shown()
        };
        Some(Standing {
            has_page,
            keeps_card: has_page || is_awaited,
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

    /// The card is for another check, or closed, while this one goes on. The app hears that nothing is
    /// asked of the viewer when no page is left that could be.
    pub(crate) fn take_off_card(&mut self, out: &Outbox) {
        if !self.is_pending() {
            return;
        }
        self.stage.close();
        self.rest_or_wake();
        if self.challenge_page().is_none() && self.stage.is_attached() {
            self.need.call_off();
            out.status(&self.checking_status());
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

    /// Tells the browser whether its page is seen, after the card, the app's window or the page
    /// changed. A page nobody sees (another check has the card, the app is minimised) goes on drawing
    /// otherwise.
    pub(crate) fn rest_or_wake(&mut self) {
        if !self.is_pending() || self.course.runs_unseen() {
            return;
        }
        if self.stage.is_in_view() {
            self.reveal();
        } else if std::mem::take(&mut self.is_revealed) {
            self.view.conceal();
            self.tell_sight();
        }
    }

    /// Shows the challenge page once the window may be open.
    fn reveal(&mut self) {
        if self.is_revealed && self.stage.is_shown() || !self.stage.is_in_view() {
            return;
        }
        let page = self.challenge_page();
        if page.is_some_and(|document| self.view.reveal(document)) {
            self.is_revealed = true;
            self.stage.open();
            self.tell_sight();
        }
    }

    /// A challenge page may be on show now, or about to start.
    pub(super) fn challenge_loaded(&mut self, out: &Outbox) {
        if let Some(document) = self.challenge_page() {
            self.need.observe(document, Instant::now());
            self.run_unseen();
            self.tell_need(out);
        }
        self.reveal();
    }

    /// The page goes. After the viewer's answer nothing is asked of them until the next one.
    pub(super) fn challenge_left(&mut self, out: &Outbox) {
        let had_card = self.stage.is_shown();
        if had_card {
            self.stage.await_page();
        }
        let was_answered = self.need.leave_page(had_card, Instant::now());
        if was_answered && self.stage.is_attached() && self.is_pending() {
            out.status(&self.checking_status());
        }
    }

    /// Tells the app once that the check waits for the viewer.
    pub(super) fn tell_need(&mut self, out: &Outbox) {
        let has_page = self.course.is_for_viewer() && self.challenge_page().is_some();
        if has_page && self.need.take_due() {
            out.status(&HelperStatus::NeedsInput {
                host: self.waiters.owner().host.clone(),
                id: self.waiters.owner().id.clone(),
            });
        }
    }
}

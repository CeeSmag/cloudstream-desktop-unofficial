//! What the viewer sees of a check: when its page is on the card, runs out of sight, rests or starts
//! again, and what the app is told of it.

use std::time::Instant;

use cloudflare_bridge::{HelperStatus, CHECK_STOOD_STILL};

use super::{Phase, SiteWindow};
use crate::additions::{self, Addition};
use crate::browser_view::BrowserView;
use crate::check_story::Why;
use crate::outbox::Outbox;
use crate::verification::DocumentId;
use crate::viewer_need::Standstill;

/// What a check wants of the card right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Standing {
    /// There is a page to show.
    pub(crate) has_page: bool,
    /// The viewer has something to do on it.
    pub(crate) needs_viewer: bool,
    /// The card stays with it, once it is there.
    pub(crate) keeps_card: bool,
}

impl SiteWindow {
    pub(crate) fn show(&mut self, activate: bool) {
        if self.is_pending() {
            self.stage.want(activate);
            if !self.stage.is_out_of_view() && self.need.take_fresh_start(Instant::now()) {
                self.start_afresh(Why::WhereSeen);
            } else {
                self.reveal();
            }
        }
    }

    /// Loads the page once more before the viewer's eyes. The window waits for it on the card.
    fn start_afresh(&mut self, why: Why) {
        tracing::info!(host = %self.waiters.owner().host, "the check's page is loaded once more: {why}");
        self.tell(|story, _| story.asks(why));
        self.stage.await_page();
        self.view.navigate(&self.target);
    }

    /// Loads a page again that stands still before the viewer's eyes, or ends the check.
    pub(super) fn see_to_standstill(&mut self, out: &Outbox) {
        let now = Instant::now();
        let is_seen = self.stage.is_shown() && !self.stage.is_out_of_view();
        self.need.note_view(is_seen, now);
        match self.need.take_standstill(now) {
            Some(Standstill::LoadAgain) => self.start_afresh(Why::StoodStill),
            Some(Standstill::GiveUp) => self.fail_pending(CHECK_STOOD_STILL, out),
            None => {}
        }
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
            .filter(|_| BrowserView::HOLDS_RESPONSES && additions::has(Addition::ShownFirst));
        check.visible_document().or(next)
    }

    /// Lets the page start whose response was drained, now that the window is where it belongs. The
    /// event that tells of the window's move is still to come, and the page takes in its place at once.
    pub(crate) fn admit(&self) {
        self.view.moved();
        self.view.admit();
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
                keeps_card: has_page || self.need.awaits_answer(now),
            }
        } else {
            // Its page only runs while it is shown, so it stays open until it has its answer.
            let is_open = has_page || self.stage.is_shown();
            Standing {
                has_page: is_open,
                needs_viewer: has_page,
                keeps_card: is_open,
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
            self.is_revealed = false;
        }
        self.tell_sight();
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
            self.is_revealed = false;
        }
        self.tell_sight();
    }

    /// Lets the challenge page run where the window may be open.
    fn reveal(&mut self) {
        if self.may_rest() || self.need.is_starting_afresh() {
            return;
        }
        self.is_resting = false;
        let page = self.challenge_page().filter(|_| self.stage.may_run());
        if page.is_some_and(|document| self.view.reveal(document)) {
            self.is_revealed = true;
            self.stage.open();
            self.tell_sight();
        }
    }

    /// A challenge page may be on show now: it starts to run.
    pub(super) fn challenge_loaded(&mut self, out: &Outbox) {
        if let Some(document) = self.challenge_page() {
            let starts_seen = !self.stage.is_attached()
                || self.stage.is_shown()
                || !additions::has(Addition::OutOfSight);
            if self.need.observe(document, starts_seen, Instant::now()) {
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
    pub(super) fn challenge_left(&mut self, out: &Outbox) {
        let is_seen = self.stage.is_shown();
        if is_seen {
            self.stage.await_page();
        }
        let was_asked = self.need.leave_page(is_seen, Instant::now()) || is_seen;
        if self.need.is_starting_afresh() {
            return; // the app keeps the card open for the page to come
        }
        if was_asked && self.stage.is_attached() && self.is_pending() {
            out.status(&self.checking_status());
        }
    }

    /// Tells the app once that the check waits for the viewer.
    pub(super) fn tell_need(&mut self, out: &Outbox) {
        if self.challenge_page().is_some() && self.need.take_due(Instant::now()) {
            out.status(&HelperStatus::NeedsInput {
                host: self.waiters.owner().host.clone(),
                id: self.waiters.owner().id.clone(),
            });
        }
    }
}

//! When a check cannot go on without the viewer: its box appeared, it takes suspiciously long, or the
//! site asks once more after the viewer was called. Also what became of their answers: a box that
//! appeared out of sight is not the one they get, and a site that takes no answer is not asked for ever.

use std::time::{Duration, Instant};

use cloudflare_bridge::ANSWER_TIME;

use crate::additions::{self, Addition};
use crate::verification::DocumentId;

/// Whether the page tells of its box.
fn hears_of_boxes() -> bool {
    cfg!(windows) && additions::has(Addition::Script)
}

/// How long a check may run before the viewer is asked to look, even though no box was heard of.
/// Checks that pass by themselves were seen to take up to 8 s. Where boxes are never heard of, time is
/// all there is to go by.
fn patience() -> Duration {
    Duration::from_secs(if hears_of_boxes() { 12 } else { 4 })
}

/// How many answers of the viewer a site may refuse before the check ends. One can go wrong by
/// itself (a slow line, a page that lay too long). No check in the logs passed after a refusal.
const MAX_REFUSED: u8 = 2;

/// How long a page before the viewer's eyes may show neither its box nor an answer. In the logs the box
/// came 1.7 to 3.3 s after the page, and checks that passed by themselves did after 2 to 5 s, at most
/// 8 s. One that takes longer than this has got stuck, also on a slow line.
const STANDSTILL: Duration = Duration::from_secs(12);
/// How often a check's page is loaded again because of that, before the check ends.
const MAX_RELOADS: u8 = 2;

/// What tells that the viewer is there. A page may load itself anew without them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) enum ViewerSign {
    /// The page says that its box was ticked.
    Tick,
    /// They pressed somewhere in the page. Windows tells it by the keyboard, which goes to the page
    /// then: the card never takes it by itself.
    Press,
}

#[derive(Debug, Clone, Copy)]
struct Page {
    document: DocumentId,
    since: Instant,
    box_since: Option<Instant>,
    /// The box waits to be ticked. It may come back in the same page.
    is_box_open: bool,
    ticked: Option<Instant>,
    /// The first press after the box was there.
    pressed: Option<Instant>,
    /// The last sign of the viewer, box or not.
    touched: Option<Instant>,
}

/// What becomes of a page that stands still before the viewer's eyes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Standstill {
    LoadAgain,
    GiveUp,
}

/// The site sent one more challenge page after one the viewer saw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Refusal {
    /// How many answers it has refused in this check. A page nobody answered adds none.
    pub(crate) count: u8,
    /// How long ago the box was there to be ticked; None when none was heard of.
    pub(crate) after_box: Option<Duration>,
    /// How long ago the viewer ticked it; None when that was not heard of.
    pub(crate) after_tick: Option<Duration>,
    /// How long ago the viewer first pressed in the page; None when that was not heard of.
    pub(crate) after_press: Option<Duration>,
}

impl Refusal {
    /// True when the viewer had answered the page.
    pub(crate) fn is_of_an_answer(&self) -> bool {
        self.after_tick.or(self.after_press).is_some()
    }

    /// True when asking the viewer once more leads nowhere.
    pub(crate) fn is_final(&self) -> bool {
        self.count >= MAX_REFUSED
    }
}

/// Whether the check starts once more on the card.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum FreshStart {
    #[default]
    No,
    /// The box appeared where the viewer does not see it.
    Due,
    /// The page is on its way.
    Loading {
        since: Instant,
        /// The app has heard that the check needs the viewer.
        was_told: bool,
    },
}

/// The challenge page being waited for, and whether the app has heard that it needs the viewer.
#[derive(Default)]
pub(crate) struct ViewerNeed {
    page: Option<Page>,
    told: bool,
    /// The app heard of an earlier page of this check that it needs the viewer.
    asked_before: bool,
    fresh_start: FreshStart,
    /// The page the viewer was asked to answer, once it is gone.
    left: Option<Page>,
    /// When the page on the card went; what the site makes of it is still to come.
    left_at: Option<Instant>,
    refused: u8,
    /// Since when the viewer sees the window; None while they do not.
    seen_since: Option<Instant>,
    reloads: u8,
}

impl ViewerNeed {
    /// The challenge page on show is `document`; true when it is a new one. `starts_seen` when it
    /// starts where the viewer sees it. One that does not, though they were called before, starts
    /// again when they come.
    pub(crate) fn observe(
        &mut self,
        document: DocumentId,
        starts_seen: bool,
        now: Instant,
    ) -> bool {
        if self.page.is_some_and(|page| page.document == document) {
            return false;
        }
        self.page = Some(Page {
            document,
            since: now,
            box_since: None,
            is_box_open: false,
            ticked: None,
            pressed: None,
            touched: None,
        });
        self.left_at = None;
        // The app still shows the card for the page that started afresh.
        self.told = matches!(
            std::mem::take(&mut self.fresh_start),
            FreshStart::Loading { was_told: true, .. }
        );
        // On Windows only a build for the check lab does not hear of boxes. The page may have one by the
        // time the viewer comes to it.
        let starts_again = if hears_of_boxes() {
            self.asked_before
        } else {
            cfg!(windows)
        };
        if starts_again && !starts_seen {
            self.fresh_start = FreshStart::Due;
        }
        true
    }

    /// The box of `document` is there to be ticked, before the viewer's eyes or not.
    pub(crate) fn box_appeared(&mut self, document: DocumentId, is_seen: bool, now: Instant) {
        if let Some(page) = self.page.as_mut().filter(|page| page.document == document) {
            page.box_since = Some(now);
            page.is_box_open = true;
            if !is_seen {
                self.fresh_start = FreshStart::Due;
            }
        }
    }

    /// The viewer did something in `document`. Before its box is there, it is no answer.
    pub(crate) fn viewer_seen(&mut self, document: DocumentId, sign: ViewerSign, now: Instant) {
        let Some(page) = self.page.as_mut().filter(|page| page.document == document) else {
            return;
        };
        page.touched = Some(now);
        if page.box_since.is_none() && hears_of_boxes() {
            return;
        }
        match sign {
            ViewerSign::Tick => {
                page.ticked = Some(now);
                page.is_box_open = false;
            }
            ViewerSign::Press => _ = page.pressed.get_or_insert(now),
        }
    }

    /// True once when the viewer comes to a page whose box appeared out of their sight: it is loaded
    /// anew before their eyes. A page takes in where it is as it starts, and in the logs the one site
    /// that showed a box out of sight took no answer to it, but passed by itself on the card.
    pub(crate) fn take_fresh_start(&mut self, now: Instant) -> bool {
        let is_due = self.fresh_start == FreshStart::Due;
        if is_due {
            self.start_afresh(now);
        }
        is_due
    }

    fn start_afresh(&mut self, now: Instant) {
        self.fresh_start = FreshStart::Loading {
            since: now,
            was_told: self.told,
        };
        self.page = None;
        self.told = false;
        self.asked_before = true;
    }

    /// Notes whether the viewer sees the window. A page nobody sees may be paused, so only the time
    /// before their eyes counts.
    pub(crate) fn note_view(&mut self, is_seen: bool, now: Instant) {
        self.seen_since = is_seen.then(|| self.seen_since.unwrap_or(now));
    }

    /// Since when the viewer looks at a page, or at the place of one, where nothing happens. None while
    /// a box waits for them or they do not look.
    fn still_since(&self) -> Option<Instant> {
        let last = match (self.fresh_start, self.page) {
            (FreshStart::Loading { since, .. }, _) => since,
            (_, Some(page)) if !page.is_box_open => page.touched.unwrap_or(page.since),
            _ => return None,
        };
        self.seen_since.map(|seen| seen.max(last))
    }

    /// Says once when a page has stood still for too long, and what to do about it. Never where boxes
    /// are not heard of: the viewer may be looking at one.
    pub(crate) fn take_standstill(&mut self, now: Instant) -> Option<Standstill> {
        let still = now.saturating_duration_since(self.still_since()?);
        if !hears_of_boxes() || still < STANDSTILL {
            return None;
        }
        if self.reloads >= MAX_RELOADS {
            return Some(Standstill::GiveUp);
        }
        self.reloads += 1;
        self.start_afresh(now);
        Some(Standstill::LoadAgain)
    }

    /// True while the page that starts afresh is on its way; the card stays for it.
    pub(crate) fn is_starting_afresh(&self) -> bool {
        matches!(self.fresh_start, FreshStart::Loading { .. })
    }

    /// True once the page only waits for a tick: nothing in it goes on without the viewer.
    pub(crate) fn only_waits(&self) -> bool {
        self.page.is_some_and(|page| page.is_box_open)
    }

    /// True once an earlier page of this check needed the viewer. The next one runs before their eyes
    /// from its start: some sites ask for the box only because the page is out of sight.
    pub(crate) fn was_asked_before(&self) -> bool {
        self.asked_before
    }

    /// True while the check waits for the viewer.
    pub(crate) fn is_needed(&self, now: Instant) -> bool {
        self.page.is_some_and(|page| {
            self.asked_before
                || page.box_since.is_some()
                || !additions::has(Addition::OutOfSight)
                || now.saturating_duration_since(page.since) >= patience()
        })
    }

    /// True while the site has yet to answer the page that went from the card. The card waits for
    /// it: one that goes to another site and back with every tick never seems to end.
    pub(crate) fn awaits_answer(&self, now: Instant) -> bool {
        self.left_at
            .is_some_and(|left| now.saturating_duration_since(left) < ANSWER_TIME)
    }

    /// True once for every page that needs the viewer.
    pub(crate) fn take_due(&mut self, now: Instant) -> bool {
        self.is_needed(now) && !std::mem::replace(&mut self.told, true)
    }

    /// The page is gone; true when the app had heard that it needs the viewer. One they saw
    /// (`is_seen`) may have gone because of their answer.
    pub(crate) fn leave_page(&mut self, is_seen: bool, now: Instant) -> bool {
        let page = self.page.take();
        if page.is_some() {
            self.left_at = is_seen.then_some(now);
        }
        let was_told = std::mem::take(&mut self.told);
        if was_told && is_seen {
            self.left = page;
        }
        self.asked_before |= was_told;
        was_told
    }

    /// The site sent another challenge page: what that says about the one before, if the viewer saw it.
    pub(crate) fn challenged_again(&mut self, now: Instant) -> Option<Refusal> {
        let page = self.left.take()?;
        let since = |then: Instant| now.saturating_duration_since(then);
        let mut refusal = Refusal {
            count: self.refused,
            after_box: page.box_since.map(since),
            after_tick: page.ticked.map(since),
            after_press: page.pressed.map(since),
        };
        if refusal.is_of_an_answer() {
            self.refused = self.refused.saturating_add(1);
            refusal.count = self.refused;
        }
        Some(refusal)
    }
}

#[cfg(test)]
#[path = "viewer_need_tests.rs"]
mod tests;

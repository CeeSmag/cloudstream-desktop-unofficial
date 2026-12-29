//! When a check cannot go on without the viewer: its box appeared, it takes suspiciously long, or the
//! site asks once more after the viewer was called. Also what became of their answers: a box that
//! appeared out of sight is not the one they get, and a site that takes no answer is not asked for ever.

use std::time::{Duration, Instant};

use cloudflare_bridge::ANSWER_TIME;

use crate::verification::DocumentId;

/// How long a check may run before the viewer is asked to look, even though no box was heard of.
/// Checks that pass by themselves were seen to take up to 8 s.
#[cfg(windows)]
const PATIENCE: Duration = Duration::from_secs(12);
/// Here the box is not heard of, so time is all there is to go by.
#[cfg(not(windows))]
const PATIENCE: Duration = Duration::from_secs(4);
const HEARS_OF_BOXES: bool = cfg!(windows);

/// How many answers of the viewer a site may refuse before the check ends. One can go wrong by
/// itself (a slow line, a page that lay too long). No check in the logs passed after a refusal.
const MAX_REFUSED: u8 = 2;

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
    ticked: Option<Instant>,
    pressed: Option<Instant>,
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
    Loading,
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
            ticked: None,
            pressed: None,
        });
        self.left_at = None;
        // The app still shows the card for the page that started afresh.
        self.told = std::mem::take(&mut self.fresh_start) == FreshStart::Loading;
        if self.asked_before && !starts_seen && HEARS_OF_BOXES {
            self.fresh_start = FreshStart::Due;
        }
        true
    }

    /// The box of `document` is there to be ticked, before the viewer's eyes or not.
    pub(crate) fn box_appeared(&mut self, document: DocumentId, is_seen: bool, now: Instant) {
        if let Some(page) = self.page.as_mut().filter(|page| page.document == document) {
            page.box_since = Some(now);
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
        if page.box_since.is_none() && HEARS_OF_BOXES {
            return;
        }
        match sign {
            ViewerSign::Tick => page.ticked = Some(now),
            ViewerSign::Press => _ = page.pressed.get_or_insert(now),
        }
    }

    /// True once when the viewer comes to a page whose box appeared out of their sight: it is loaded
    /// anew before their eyes. A page takes in where it is as it starts, and in the logs the one site
    /// that showed a box out of sight took no answer to it, but passed by itself on the card.
    pub(crate) fn take_fresh_start(&mut self) -> bool {
        if self.fresh_start != FreshStart::Due {
            return false;
        }
        self.fresh_start = FreshStart::Loading;
        self.page = None;
        self.told = false;
        self.asked_before = true;
        true
    }

    /// True while the page that starts afresh is on its way; the card stays for it.
    pub(crate) fn is_starting_afresh(&self) -> bool {
        self.fresh_start == FreshStart::Loading
    }

    /// True once the page only waits for a tick: nothing in it goes on without the viewer.
    pub(crate) fn only_waits(&self) -> bool {
        self.page.is_some_and(|page| page.box_since.is_some())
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
                || now.saturating_duration_since(page.since) >= PATIENCE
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

//! What a check needs of the viewer, as far as that shows from outside its page: when the page came,
//! when they pressed in it and when it went. The page itself is not asked and not touched.

use std::time::{Duration, Instant};

use cloudflare_bridge::ANSWER_TIME;

use crate::verification::DocumentId;

/// How many answers of the viewer a site may refuse before the check ends. From outside, a press is an
/// answer wherever it is, but as a rule two pages come before the one with the box: who sees those and
/// presses in both has not answered anything yet, and must not lose the site by it.
const MAX_REFUSED: u8 = 3;

/// How long nothing may happen before the viewer's eyes until they are offered to load the page once
/// more. In the logs a page that worked by itself went on after at most 8 s, and its box came within
/// 4 s. It is only an offer: from outside, a page that is stuck looks like one that waits for them.
const STILL_TIME: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, Copy)]
struct Page {
    document: DocumentId,
    since: Instant,
    /// The viewer's last press in it.
    pressed: Option<Instant>,
}

/// The site sent one more challenge page after one the viewer had pressed in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Refusal {
    /// How many answers it has refused in this check.
    pub(crate) count: u8,
    /// How long ago the viewer pressed.
    pub(crate) after_press: Duration,
}

impl Refusal {
    /// True when asking the viewer once more leads nowhere.
    pub(crate) fn is_final(&self) -> bool {
        self.count >= MAX_REFUSED
    }
}

/// The challenge page being waited for, and what the app has heard of it.
#[derive(Default)]
pub(crate) struct ViewerNeed {
    page: Option<Page>,
    /// The app has heard that the check waits for the viewer.
    told: bool,
    /// The app has heard that nothing happens in the page, and offers to load it again.
    is_offered: bool,
    /// When the viewer pressed in the page that is gone, if they did.
    answered: Option<Instant>,
    /// When the page on the card went; what the site makes of it is still to come.
    left_at: Option<Instant>,
    refused: u8,
    /// Since when the viewer sees the window; None while they do not.
    seen_since: Option<Instant>,
}

impl ViewerNeed {
    /// The challenge page on show, or about to start, is `document`.
    pub(crate) fn observe(&mut self, document: DocumentId, now: Instant) {
        if self.page.is_some_and(|page| page.document == document) {
            return;
        }
        self.page = Some(Page {
            document,
            since: now,
            pressed: None,
        });
        self.left_at = None;
    }

    /// The viewer pressed in `document`: that may be their answer.
    pub(crate) fn pressed(&mut self, document: DocumentId, now: Instant) {
        if let Some(page) = self.page.as_mut().filter(|page| page.document == document) {
            page.pressed = Some(now);
        }
    }

    /// The page is let in only now; it had waited for its turn.
    pub(crate) fn page_starts(&mut self, now: Instant) {
        if let Some(page) = self.page.as_mut() {
            page.since = now;
        }
    }

    /// When the page started that is there now.
    pub(crate) fn page_since(&self) -> Option<Instant> {
        self.page.map(|page| page.since)
    }

    /// The page is asked for anew though the site has not answered the viewer: what comes next is no
    /// refusal.
    pub(crate) fn forget_answer(&mut self) {
        if let Some(page) = self.page.as_mut() {
            page.pressed = None;
        }
    }

    /// True once when the app has to hear that the check waits for the viewer.
    pub(crate) fn take_due(&mut self) -> bool {
        self.page.is_some() && !std::mem::replace(&mut self.told, true)
    }

    /// The app is told that nothing is asked of the viewer now; the next page is news again.
    pub(crate) fn call_off(&mut self) {
        self.told = false;
    }

    /// Whether the viewer is to be offered to load the page again, when that has changed. The page is
    /// never loaded for them: it may be at work, or their box may be on show. Only the time before
    /// their eyes counts, which is why it matters whether the page is seen (`is_seen`).
    pub(crate) fn offer_change(&mut self, is_seen: bool, now: Instant) -> Option<bool> {
        self.seen_since = is_seen.then(|| self.seen_since.unwrap_or(now));
        let is_still = self.page.zip(self.seen_since).is_some_and(|(page, seen)| {
            let last = page.pressed.unwrap_or(page.since).max(seen);
            now.saturating_duration_since(last) >= STILL_TIME
        });
        (std::mem::replace(&mut self.is_offered, is_still) != is_still).then_some(is_still)
    }

    /// True while the site has yet to answer the page that went from the card. The card waits for
    /// it: one that goes to another site and back with every answer never seems to end.
    pub(crate) fn awaits_answer(&self, now: Instant) -> bool {
        self.left_at
            .is_some_and(|left| now.saturating_duration_since(left) < ANSWER_TIME)
    }

    /// The page is gone; `had_card` when it was on the card or in a window of its own. True when the
    /// viewer had pressed in it: the site has their answer, and nothing is asked of them until it
    /// sends another page.
    pub(crate) fn leave_page(&mut self, had_card: bool, now: Instant) -> bool {
        let Some(page) = self.page.take() else {
            return false;
        };
        self.left_at = had_card.then_some(now);
        self.answered = page.pressed;
        if page.pressed.is_some() {
            self.call_off();
        }
        page.pressed.is_some()
    }

    /// The site sent another challenge page: counts it as a refusal if the viewer had pressed in the
    /// one before. A page that loads itself anew without them is none.
    pub(crate) fn challenged_again(&mut self, now: Instant) -> Option<Refusal> {
        let pressed = self.answered.take()?;
        self.refused = self.refused.saturating_add(1);
        Some(Refusal {
            count: self.refused,
            after_press: now.saturating_duration_since(pressed),
        })
    }
}

#[cfg(test)]
#[path = "viewer_need_tests.rs"]
mod tests;

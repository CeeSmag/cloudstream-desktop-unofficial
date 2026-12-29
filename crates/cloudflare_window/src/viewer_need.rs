//! When a check cannot go on without the viewer: its box appeared, it takes suspiciously long, or the
//! site asks once more after the viewer was called.

use std::time::{Duration, Instant};

use crate::verification::DocumentId;

/// How long a check may run before the viewer is asked to look, even though no box was heard of.
/// Checks that pass by themselves were seen to take up to 8 s.
#[cfg(windows)]
const PATIENCE: Duration = Duration::from_secs(12);
/// Here the box is not heard of, so time is all there is to go by.
#[cfg(not(windows))]
const PATIENCE: Duration = Duration::from_secs(4);

#[derive(Debug, Clone, Copy)]
struct Page {
    document: DocumentId,
    since: Instant,
    has_box: bool,
}

/// The challenge page being waited for, and whether the app has heard that it needs the viewer.
#[derive(Default)]
pub(crate) struct ViewerNeed {
    page: Option<Page>,
    told: bool,
    /// The app heard of an earlier page of this check that it needs the viewer.
    asked_before: bool,
}

impl ViewerNeed {
    /// The challenge page on show is `document`; true when it is a new one.
    pub(crate) fn observe(&mut self, document: DocumentId, now: Instant) -> bool {
        if self.page.is_some_and(|page| page.document == document) {
            return false;
        }
        self.page = Some(Page {
            document,
            since: now,
            has_box: false,
        });
        self.told = false;
        true
    }

    /// The box of `document` is there to be ticked.
    pub(crate) fn box_appeared(&mut self, document: DocumentId) {
        if let Some(page) = self.page.as_mut().filter(|page| page.document == document) {
            page.has_box = true;
        }
    }

    /// True once the page only waits for a tick: nothing in it goes on without the viewer.
    pub(crate) fn only_waits(&self) -> bool {
        self.page.is_some_and(|page| page.has_box)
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
                || page.has_box
                || now.saturating_duration_since(page.since) >= PATIENCE
        })
    }

    /// True once for every page that needs the viewer.
    pub(crate) fn take_due(&mut self, now: Instant) -> bool {
        self.is_needed(now) && !std::mem::replace(&mut self.told, true)
    }

    /// The page is gone; true when the app had heard that it needs the viewer.
    pub(crate) fn leave_page(&mut self) -> bool {
        self.page = None;
        self.asked_before |= self.told;
        std::mem::take(&mut self.told)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIRST: DocumentId = DocumentId(1);
    const SECOND: DocumentId = DocumentId(2);

    #[test]
    fn a_box_needs_the_viewer_at_once() {
        let (mut need, now) = (ViewerNeed::default(), Instant::now());
        assert!(!need.take_due(now), "no page yet");
        assert!(need.observe(FIRST, now));
        assert!(!need.is_needed(now));
        need.box_appeared(FIRST);
        assert!(need.is_needed(now));
        assert!(need.take_due(now));
        assert!(!need.take_due(now), "told once");
        assert!(need.is_needed(now), "until the page goes");
    }

    #[test]
    fn only_a_page_with_its_box_has_nothing_left_to_do() {
        let (mut need, start) = (ViewerNeed::default(), Instant::now());
        assert!(!need.only_waits(), "no page");
        need.observe(FIRST, start);
        assert!(need.is_needed(start + PATIENCE));
        assert!(!need.only_waits(), "it may still pass by itself");
        need.box_appeared(FIRST);
        assert!(need.only_waits());
        need.leave_page();
        need.observe(SECOND, start);
        assert!(
            !need.only_waits(),
            "the next page has to show its box first"
        );
    }

    #[test]
    fn a_check_that_takes_too_long_needs_the_viewer_without_a_box() {
        let (mut need, start) = (ViewerNeed::default(), Instant::now());
        need.observe(FIRST, start);
        assert!(!need.take_due(start + PATIENCE - Duration::from_millis(1)));
        assert!(!need.observe(FIRST, start + PATIENCE), "the same page");
        assert!(need.take_due(start + PATIENCE), "the time was not reset");
    }

    #[test]
    fn a_page_after_one_that_needed_nobody_starts_afresh() {
        let (mut need, now) = (ViewerNeed::default(), Instant::now());
        need.observe(FIRST, now);
        assert!(!need.leave_page(), "nobody was told");
        assert!(!need.was_asked_before());
        need.observe(SECOND, now);
        need.box_appeared(FIRST);
        assert!(!need.is_needed(now), "a late word of the page before");
        need.box_appeared(SECOND);
        assert!(need.take_due(now));
    }

    #[test]
    fn a_page_after_a_tick_is_the_viewers_from_its_start() {
        let (mut need, now) = (ViewerNeed::default(), Instant::now());
        need.observe(FIRST, now);
        need.box_appeared(FIRST);
        need.take_due(now);
        assert!(!need.was_asked_before(), "this page is the first");
        assert!(need.leave_page());
        assert!(!need.is_needed(now + PATIENCE), "no page");
        assert!(!need.take_due(now + PATIENCE), "no page");
        need.observe(SECOND, now);
        assert!(need.was_asked_before());
        assert!(
            need.take_due(now),
            "it is told of every page, without a box"
        );
        assert!(!need.take_due(now), "told once");
    }
}

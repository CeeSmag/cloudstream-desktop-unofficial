//! When a check cannot go on without the viewer: its box appeared, it takes suspiciously long, or the
//! site asks once more after the viewer was called. Also what became of their answers: a box that
//! appeared out of sight is not the one they get, and a site that takes no answer is not asked for ever.

use std::time::{Duration, Instant};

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
    refused: u8,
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
            box_since: None,
            ticked: None,
            pressed: None,
        });
        // The app still shows the card for the page that started afresh.
        self.told = std::mem::take(&mut self.fresh_start) == FreshStart::Loading;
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

    /// True once for every page that needs the viewer.
    pub(crate) fn take_due(&mut self, now: Instant) -> bool {
        self.is_needed(now) && !std::mem::replace(&mut self.told, true)
    }

    /// The page is gone; true when the app had heard that it needs the viewer. One they saw
    /// (`is_seen`) may have gone because of their answer.
    pub(crate) fn leave_page(&mut self, is_seen: bool) -> bool {
        let page = self.page.take();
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
        need.box_appeared(FIRST, true, now);
        assert!(need.is_needed(now));
        assert!(need.take_due(now));
        assert!(!need.take_due(now), "told once");
        assert!(need.is_needed(now), "until the page goes");
    }

    #[test]
    fn only_a_page_with_its_box_has_nothing_left_to_do() {
        let (mut need, now) = (ViewerNeed::default(), Instant::now());
        assert!(!need.only_waits(), "no page");
        need.observe(FIRST, now);
        assert!(need.is_needed(now + PATIENCE));
        assert!(!need.only_waits(), "it may still pass by itself");
        need.box_appeared(FIRST, true, now);
        assert!(need.only_waits());
        need.leave_page(true);
        need.observe(SECOND, now);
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
        assert!(!need.leave_page(true), "nobody was told");
        assert!(!need.was_asked_before());
        need.observe(SECOND, now);
        need.box_appeared(FIRST, true, now);
        assert!(!need.is_needed(now), "a late word of the page before");
        need.box_appeared(SECOND, true, now);
        assert!(need.take_due(now));
    }

    #[test]
    fn a_page_after_a_tick_is_the_viewers_from_its_start() {
        let (mut need, now) = (ViewerNeed::default(), Instant::now());
        need.observe(FIRST, now);
        need.box_appeared(FIRST, true, now);
        need.take_due(now);
        assert!(!need.was_asked_before(), "this page is the first");
        assert!(need.leave_page(true));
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

    /// A page that called the viewer and led to one more 4 s later. `sign` is what was heard of them.
    fn meet(
        need: &mut ViewerNeed,
        page: DocumentId,
        sign: Option<ViewerSign>,
        now: Instant,
    ) -> Refusal {
        need.observe(page, now);
        need.box_appeared(page, true, now);
        need.take_due(now);
        if let Some(sign) = sign {
            need.viewer_seen(page, sign, now + Duration::from_secs(3));
        }
        need.leave_page(true);
        need.challenged_again(now + Duration::from_secs(4))
            .expect("the viewer saw it")
    }

    #[test]
    fn a_site_that_refuses_answers_is_not_asked_for_ever() {
        let (mut need, now) = (ViewerNeed::default(), Instant::now());
        let first = meet(&mut need, FIRST, Some(ViewerSign::Tick), now);
        assert_eq!(
            first,
            Refusal {
                count: 1,
                after_box: Some(Duration::from_secs(4)),
                after_tick: Some(Duration::from_secs(1)),
                after_press: None,
            }
        );
        assert!(!first.is_final(), "one may go wrong");
        assert_eq!(need.challenged_again(now), None, "counted once");
        assert!(meet(&mut need, SECOND, Some(ViewerSign::Tick), now).is_final());
    }

    #[test]
    fn a_press_in_the_page_is_an_answer_too() {
        let (mut need, now) = (ViewerNeed::default(), Instant::now());
        let first = meet(&mut need, FIRST, Some(ViewerSign::Press), now);
        assert_eq!((first.count, first.after_tick), (1, None));
        assert_eq!(first.after_press, Some(Duration::from_secs(1)));
        assert!(meet(&mut need, SECOND, Some(ViewerSign::Press), now).is_final());
    }

    #[test]
    fn a_page_that_loads_itself_anew_with_nobody_there_is_no_refusal() {
        let (mut need, now) = (ViewerNeed::default(), Instant::now());
        for page in 1..=5 {
            let again = meet(&mut need, DocumentId(page), None, now);
            assert!(!again.is_of_an_answer() && !again.is_final(), "{again:?}");
            assert_eq!(again.count, 0);
        }
        let answered = meet(&mut need, DocumentId(6), Some(ViewerSign::Tick), now);
        assert_eq!(answered.count, 1, "the viewer came after all");
    }

    #[test]
    fn a_sign_that_comes_too_late_or_too_early_is_no_answer() {
        let (mut need, now) = (ViewerNeed::default(), Instant::now());
        need.observe(FIRST, now);
        need.viewer_seen(FIRST, ViewerSign::Press, now);
        need.box_appeared(FIRST, true, now);
        need.viewer_seen(SECOND, ViewerSign::Press, now);
        need.take_due(now);
        need.leave_page(true);
        let again = need.challenged_again(now).expect("the viewer saw it");
        assert_eq!(again.is_of_an_answer(), !HEARS_OF_BOXES);
    }

    #[test]
    fn a_page_the_viewer_had_no_part_in_is_no_refusal() {
        let (mut need, now) = (ViewerNeed::default(), Instant::now());
        need.observe(FIRST, now);
        need.leave_page(true);
        assert_eq!(need.challenged_again(now), None, "they were not asked");
        need.observe(SECOND, now);
        need.box_appeared(SECOND, false, now);
        need.take_due(now);
        need.leave_page(false);
        assert_eq!(need.challenged_again(now), None, "they did not see it");
    }

    /// A check whose box appeared out of sight, and whose viewer has just come.
    fn started_afresh(now: Instant) -> ViewerNeed {
        let mut need = ViewerNeed::default();
        need.observe(FIRST, now);
        need.box_appeared(FIRST, false, now);
        assert!(need.take_due(now), "the viewer is called");
        assert!(!need.is_starting_afresh(), "not before they come");
        assert!(need.take_fresh_start());
        need
    }

    #[test]
    fn a_box_out_of_sight_starts_the_page_afresh_when_the_viewer_comes() {
        let now = Instant::now();
        let mut need = started_afresh(now);
        assert!(!need.take_fresh_start(), "once");
        assert!(need.is_starting_afresh());
        assert!(!need.leave_page(true), "the old page is forgotten");
        assert_eq!(need.challenged_again(now), None, "nobody answered it");
    }

    #[test]
    fn the_page_that_started_afresh_is_the_viewers() {
        let now = Instant::now();
        let mut need = started_afresh(now);
        need.observe(SECOND, now);
        assert!(!need.is_starting_afresh());
        assert!(need.is_needed(now), "it keeps the card");
        assert!(!need.take_due(now), "the app shows it already");
        need.box_appeared(SECOND, true, now);
        assert!(!need.take_fresh_start(), "this box is seen");
        need.leave_page(true);
        let again = need.challenged_again(now).expect("the viewer saw it");
        assert!(!again.is_of_an_answer());
    }
}

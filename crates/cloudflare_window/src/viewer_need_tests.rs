use super::*;

const FIRST: DocumentId = DocumentId(1);
const SECOND: DocumentId = DocumentId(2);

#[test]
fn a_box_needs_the_viewer_at_once() {
    let (mut need, now) = (ViewerNeed::default(), Instant::now());
    assert!(!need.take_due(now), "no page yet");
    assert!(need.observe(FIRST, true, now));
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
    need.observe(FIRST, true, now);
    assert!(need.is_needed(now + patience()));
    assert!(!need.only_waits(), "it may still pass by itself");
    need.box_appeared(FIRST, true, now);
    assert!(need.only_waits());
    need.leave_page(true, now);
    need.observe(SECOND, true, now);
    assert!(
        !need.only_waits(),
        "the next page has to show its box first"
    );
}

#[test]
fn a_check_that_takes_too_long_needs_the_viewer_without_a_box() {
    let (mut need, start) = (ViewerNeed::default(), Instant::now());
    need.observe(FIRST, true, start);
    assert!(!need.take_due(start + patience() - Duration::from_millis(1)));
    assert!(
        !need.observe(FIRST, true, start + patience()),
        "the same page"
    );
    assert!(need.take_due(start + patience()), "the time was not reset");
}

#[test]
fn a_page_after_one_that_needed_nobody_starts_afresh() {
    let (mut need, now) = (ViewerNeed::default(), Instant::now());
    need.observe(FIRST, true, now);
    assert!(!need.leave_page(true, now), "nobody was told");
    assert!(!need.was_asked_before());
    need.observe(SECOND, true, now);
    need.box_appeared(FIRST, true, now);
    assert!(!need.is_needed(now), "a late word of the page before");
    need.box_appeared(SECOND, true, now);
    assert!(need.take_due(now));
}

#[test]
fn a_page_after_a_tick_is_the_viewers_from_its_start() {
    let (mut need, now) = (ViewerNeed::default(), Instant::now());
    need.observe(FIRST, true, now);
    need.box_appeared(FIRST, true, now);
    need.take_due(now);
    assert!(!need.was_asked_before(), "this page is the first");
    assert!(need.leave_page(true, now));
    assert!(!need.is_needed(now + patience()), "no page");
    assert!(!need.take_due(now + patience()), "no page");
    need.observe(SECOND, true, now);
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
    need.observe(page, true, now);
    need.box_appeared(page, true, now);
    need.take_due(now);
    if let Some(sign) = sign {
        need.viewer_seen(page, sign, now + Duration::from_secs(3));
    }
    need.leave_page(true, now);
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
    need.observe(FIRST, true, now);
    need.viewer_seen(FIRST, ViewerSign::Press, now);
    need.box_appeared(FIRST, true, now);
    need.viewer_seen(SECOND, ViewerSign::Press, now);
    need.take_due(now);
    need.leave_page(true, now);
    let again = need.challenged_again(now).expect("the viewer saw it");
    assert_eq!(again.is_of_an_answer(), !hears_of_boxes());
}

#[test]
fn a_page_the_viewer_had_no_part_in_is_no_refusal() {
    let (mut need, now) = (ViewerNeed::default(), Instant::now());
    need.observe(FIRST, true, now);
    need.leave_page(true, now);
    assert_eq!(need.challenged_again(now), None, "they were not asked");
    need.observe(SECOND, true, now);
    need.box_appeared(SECOND, false, now);
    need.take_due(now);
    need.leave_page(false, now);
    assert_eq!(need.challenged_again(now), None, "they did not see it");
}

/// A check whose box appeared out of sight, and whose viewer has just come.
fn started_afresh(now: Instant) -> ViewerNeed {
    let mut need = ViewerNeed::default();
    need.observe(FIRST, false, now);
    need.box_appeared(FIRST, false, now);
    assert!(need.take_due(now), "the viewer is called");
    assert!(!need.is_starting_afresh(), "not before they come");
    assert!(need.take_fresh_start(now));
    need
}

#[test]
fn the_card_waits_for_the_answer_to_its_page_but_not_for_ever() {
    let (mut need, now) = (ViewerNeed::default(), Instant::now());
    need.observe(FIRST, true, now);
    assert!(!need.awaits_answer(now), "the page is there");
    need.leave_page(true, now);
    let last = now + ANSWER_TIME - Duration::from_millis(1);
    assert!(need.awaits_answer(last));
    need.leave_page(true, last);
    assert!(!need.awaits_answer(now + ANSWER_TIME), "one time for all");
    need.observe(SECOND, true, now);
    assert!(!need.awaits_answer(now), "the site asked once more");
    need.leave_page(false, now);
    assert!(!need.awaits_answer(now), "nobody saw this one");
}

#[test]
fn a_page_that_comes_while_the_card_is_gone_starts_again_when_the_viewer_comes() {
    let (mut need, now) = (ViewerNeed::default(), Instant::now());
    need.observe(FIRST, false, now);
    assert!(!need.take_fresh_start(now), "nobody was called yet");
    need.box_appeared(FIRST, true, now);
    need.take_due(now);
    need.leave_page(true, now);
    need.observe(SECOND, false, now);
    assert!(need.take_due(now), "the viewer is called");
    assert_eq!(need.take_fresh_start(now), hears_of_boxes());
    assert!(!need.take_fresh_start(now), "once");
}

#[test]
fn a_card_that_closes_while_its_page_comes_starts_it_once_more_and_not_twice() {
    let now = Instant::now();
    let mut need = started_afresh(now);
    // A video opens, the card closes; the page comes out of sight, and so does its box.
    need.observe(SECOND, false, now);
    need.box_appeared(SECOND, false, now);
    assert!(need.only_waits(), "it rests");
    // The card opens again.
    assert!(need.take_fresh_start(now));
    assert!(!need.take_fresh_start(now), "once");
    need.observe(DocumentId(3), true, now);
    need.box_appeared(DocumentId(3), true, now);
    assert!(
        !need.take_fresh_start(now),
        "this one was seen from its start"
    );
}

#[test]
fn a_box_out_of_sight_starts_the_page_afresh_when_the_viewer_comes() {
    let now = Instant::now();
    let mut need = started_afresh(now);
    assert!(!need.take_fresh_start(now), "once");
    assert!(need.is_starting_afresh());
    assert!(!need.leave_page(true, now), "the old page is forgotten");
    assert_eq!(need.challenged_again(now), None, "nobody answered it");
}

#[test]
fn the_page_that_started_afresh_is_the_viewers() {
    let now = Instant::now();
    let mut need = started_afresh(now);
    need.observe(SECOND, true, now);
    assert!(!need.is_starting_afresh());
    assert!(need.is_needed(now), "it keeps the card");
    assert!(!need.take_due(now), "the app shows it already");
    need.box_appeared(SECOND, true, now);
    assert!(!need.take_fresh_start(now), "this box is seen");
    need.leave_page(true, now);
    let again = need.challenged_again(now).expect("the viewer saw it");
    assert!(!again.is_of_an_answer());
}

/// Pages that show nothing are loaded again only where boxes are heard of.
#[cfg(windows)]
mod standstill {
    use super::*;

    const MOMENT: Duration = Duration::from_millis(1);

    /// A check whose first page has been on the card since `now`.
    fn on_card(now: Instant) -> ViewerNeed {
        let mut need = ViewerNeed::default();
        need.observe(FIRST, true, now);
        need.note_view(true, now);
        need
    }

    #[test]
    fn a_page_that_shows_nothing_is_loaded_again_and_then_the_check_ends() {
        let mut now = Instant::now();
        let mut need = on_card(now);
        for page in 1..=u64::from(MAX_RELOADS) {
            assert_eq!(need.take_standstill(now + STANDSTILL - MOMENT), None);
            now += STANDSTILL;
            assert_eq!(need.take_standstill(now), Some(Standstill::LoadAgain));
            assert!(need.is_starting_afresh(), "the card stays for it");
            assert_eq!(need.take_standstill(now), None, "once");
            need.observe(DocumentId(page + 1), true, now);
        }
        assert_eq!(need.take_standstill(now + STANDSTILL - MOMENT), None);
        assert_eq!(
            need.take_standstill(now + STANDSTILL),
            Some(Standstill::GiveUp)
        );
    }

    #[test]
    fn a_page_that_never_comes_is_asked_for_again() {
        let now = Instant::now();
        let mut need = on_card(now);
        assert!(need.take_standstill(now + STANDSTILL).is_some());
        need.leave_page(true, now + STANDSTILL);
        let later = now + STANDSTILL * 2;
        assert_eq!(need.take_standstill(later - MOMENT), None);
        assert_eq!(need.take_standstill(later), Some(Standstill::LoadAgain));
    }

    #[test]
    fn nothing_is_loaded_again_under_a_box() {
        let now = Instant::now();
        let mut need = on_card(now);
        need.box_appeared(FIRST, true, now);
        assert_eq!(need.take_standstill(now + STANDSTILL * 9), None);
        // The answer to it can get lost. The box may also come back in the same page.
        need.viewer_seen(FIRST, ViewerSign::Tick, now + STANDSTILL);
        let lost = now + STANDSTILL * 2;
        assert_eq!(need.take_standstill(lost - MOMENT), None);
        need.box_appeared(FIRST, true, lost - MOMENT);
        assert_eq!(need.take_standstill(lost), None);
        need.viewer_seen(FIRST, ViewerSign::Tick, lost);
        assert!(!need.only_waits(), "it works on the answer");
        assert!(need.take_standstill(lost + STANDSTILL).is_some());
    }

    #[test]
    fn nothing_is_loaded_again_under_a_press() {
        let now = Instant::now();
        let mut need = on_card(now);
        let pressed = now + STANDSTILL - MOMENT;
        need.viewer_seen(FIRST, ViewerSign::Press, pressed);
        assert_eq!(need.take_standstill(pressed + STANDSTILL - MOMENT), None);
        assert!(need.take_standstill(pressed + STANDSTILL).is_some());
    }

    #[test]
    fn time_counts_only_while_the_viewer_sees_the_page() {
        let now = Instant::now();
        let mut need = ViewerNeed::default();
        need.observe(FIRST, false, now);
        // Out of sight, on a closed card, in a minimised app, behind another site: all the same.
        need.note_view(false, now + STANDSTILL * 2);
        assert_eq!(need.take_standstill(now + STANDSTILL * 2), None);
        let seen = now + STANDSTILL * 3;
        need.note_view(true, seen);
        need.note_view(true, seen + STANDSTILL / 2);
        assert_eq!(need.take_standstill(seen + STANDSTILL - MOMENT), None);
        need.note_view(false, seen + STANDSTILL - MOMENT);
        assert_eq!(need.take_standstill(seen + STANDSTILL * 5), None);
        let back = seen + STANDSTILL * 6;
        need.note_view(true, back);
        assert_eq!(need.take_standstill(back + STANDSTILL - MOMENT), None);
        assert!(need.take_standstill(back + STANDSTILL).is_some());
    }

    #[test]
    fn a_page_that_left_or_was_never_there_is_not_loaded_again() {
        let now = Instant::now();
        let mut need = ViewerNeed::default();
        need.note_view(true, now);
        assert_eq!(need.take_standstill(now + STANDSTILL), None);
        let mut need = on_card(now);
        need.leave_page(true, now);
        assert_eq!(need.take_standstill(now + STANDSTILL * 9), None);
    }

    #[test]
    fn loading_again_is_no_refusal_and_does_not_start_the_count_anew() {
        let mut now = Instant::now();
        let mut need = on_card(now);
        need.box_appeared(FIRST, true, now);
        need.take_due(now);
        need.viewer_seen(FIRST, ViewerSign::Tick, now);
        now += STANDSTILL;
        assert!(need.take_standstill(now).is_some());
        assert_eq!(need.challenged_again(now), None);
        for page in 2..=u64::from(MAX_RELOADS) + 1 {
            need.observe(DocumentId(page), true, now);
            need.box_appeared(DocumentId(page), true, now);
            need.viewer_seen(DocumentId(page), ViewerSign::Tick, now);
            now += STANDSTILL;
            let expected = if page > u64::from(MAX_RELOADS) {
                Standstill::GiveUp
            } else {
                Standstill::LoadAgain
            };
            assert_eq!(need.take_standstill(now), Some(expected));
        }
    }

    #[test]
    fn the_app_hears_of_the_box_after_a_page_it_was_never_called_to() {
        let now = Instant::now();
        let mut need = on_card(now);
        need.take_standstill(now + STANDSTILL);
        need.observe(SECOND, true, now + STANDSTILL);
        assert!(need.take_due(now + STANDSTILL));
    }
}

/// A box may be on show here without a word of it, so no page is taken from the viewer.
#[cfg(not(windows))]
#[test]
fn a_page_that_may_show_its_box_is_never_loaded_again() {
    let (mut need, now) = (ViewerNeed::default(), Instant::now());
    need.observe(FIRST, true, now);
    need.note_view(true, now);
    assert_eq!(need.take_standstill(now + STANDSTILL * 9), None);
}

use super::*;

const FIRST: DocumentId = DocumentId(1);
const SECOND: DocumentId = DocumentId(2);
const MOMENT: Duration = Duration::from_millis(1);

/// A check whose first page has been before the viewer's eyes since `now`, and whose app knows.
fn on_card(now: Instant) -> ViewerNeed {
    let mut need = ViewerNeed::default();
    need.observe(FIRST, now);
    assert_eq!(need.offer_change(true, now), None);
    assert!(need.take_due());
    need
}

#[test]
fn the_app_hears_once_that_a_check_waits_for_the_viewer() {
    let (mut need, now) = (ViewerNeed::default(), Instant::now());
    assert!(!need.take_due(), "no page yet");
    need.observe(FIRST, now);
    assert!(need.take_due());
    need.observe(FIRST, now);
    assert!(!need.take_due(), "told once");
}

/// A check goes through pages by itself first; the card's words must not change with each of them.
#[test]
fn a_page_that_loads_itself_anew_is_no_news_and_no_refusal() {
    let now = Instant::now();
    let mut need = on_card(now);
    for page in 2..=5 {
        assert!(!need.leave_page(true, now), "nobody had pressed");
        assert_eq!(need.challenged_again(now), None);
        need.observe(DocumentId(page), now);
        assert!(!need.take_due());
    }
}

/// A page the viewer presses in after 3 s and that leads to one more a second later.
fn refuse(need: &mut ViewerNeed, page: DocumentId, now: Instant) -> Refusal {
    need.observe(page, now);
    assert!(need.take_due(), "their turn again");
    need.pressed(page, now + Duration::from_secs(3));
    let later = now + Duration::from_secs(4);
    assert!(need.leave_page(true, later), "the site has their answer");
    need.challenged_again(later).expect("a refusal")
}

#[test]
fn a_site_that_refuses_answers_is_not_asked_for_ever() {
    let (mut need, now) = (ViewerNeed::default(), Instant::now());
    let first = refuse(&mut need, FIRST, now);
    let expected = Refusal {
        count: 1,
        after_press: Duration::from_secs(1),
    };
    assert_eq!(first, expected);
    assert!(!first.is_final(), "one may go wrong");
    assert_eq!(need.challenged_again(now), None, "counted once");
    assert!(!refuse(&mut need, SECOND, now).is_final());
    assert!(refuse(&mut need, DocumentId(9), now).is_final());
}

#[test]
fn a_press_in_a_page_that_is_gone_is_no_answer() {
    let now = Instant::now();
    let mut need = on_card(now);
    need.pressed(SECOND, now);
    assert!(!need.leave_page(true, now));
    need.pressed(FIRST, now);
    assert_eq!(need.challenged_again(now), None);
}

#[test]
fn the_card_waits_for_the_answer_to_its_page_but_not_for_ever() {
    let (mut need, now) = (ViewerNeed::default(), Instant::now());
    need.observe(FIRST, now);
    assert!(!need.awaits_answer(now), "the page is there");
    need.leave_page(true, now);
    let last = now + ANSWER_TIME - MOMENT;
    assert!(need.awaits_answer(last));
    need.leave_page(true, last);
    assert!(!need.awaits_answer(now + ANSWER_TIME), "one time for all");
    need.observe(SECOND, now);
    assert!(!need.awaits_answer(now), "the site asked once more");
    need.leave_page(false, now);
    assert!(!need.awaits_answer(now), "nobody saw this one");
}

#[test]
fn a_page_where_nothing_happens_is_offered_to_be_loaded_again() {
    let now = Instant::now();
    let mut need = on_card(now);
    assert_eq!(need.offer_change(true, now + STILL_TIME - MOMENT), None);
    assert_eq!(need.offer_change(true, now + STILL_TIME), Some(true));
    let later = now + STILL_TIME * 9;
    assert_eq!(need.offer_change(true, later), None, "told once");
    // Only the viewer loads it again. The next page has a time of its own.
    need.leave_page(true, later);
    assert_eq!(need.offer_change(true, later), Some(false));
    assert_eq!(need.offer_change(true, later + STILL_TIME), None, "no page");
    let next = later + STILL_TIME;
    need.observe(SECOND, next);
    assert_eq!(need.offer_change(true, next + STILL_TIME - MOMENT), None);
    assert_eq!(need.offer_change(true, next + STILL_TIME), Some(true));
}

#[test]
fn a_press_takes_the_offer_back() {
    let now = Instant::now();
    let mut need = on_card(now);
    need.pressed(FIRST, now + STILL_TIME - MOMENT);
    let at = now + STILL_TIME;
    assert_eq!(need.offer_change(true, at), None, "it may be at work");
    let pressed = now + STILL_TIME * 2;
    assert_eq!(need.offer_change(true, pressed), Some(true));
    need.pressed(FIRST, pressed);
    assert_eq!(need.offer_change(true, pressed), Some(false));
    assert!(!need.take_due(), "it is no new page");
    assert_eq!(need.offer_change(true, pressed + STILL_TIME), Some(true));
}

#[test]
fn loading_a_page_again_after_a_press_is_no_refusal() {
    let now = Instant::now();
    let mut need = on_card(now);
    need.pressed(FIRST, now);
    need.forget_answer();
    assert!(!need.leave_page(true, now + STILL_TIME));
    assert_eq!(need.challenged_again(now + STILL_TIME), None);
}

#[test]
fn time_counts_only_while_the_viewer_sees_the_page() {
    let (mut need, now) = (ViewerNeed::default(), Instant::now());
    need.observe(FIRST, now);
    let seen = now + STILL_TIME * 3;
    assert_eq!(need.offer_change(false, seen), None, "never seen");
    assert_eq!(need.offer_change(true, seen), None);
    assert_eq!(need.offer_change(true, seen + STILL_TIME), Some(true));
    let closed = seen + STILL_TIME * 2;
    assert_eq!(need.offer_change(false, closed), Some(false), "no card");
    let back = seen + STILL_TIME * 6;
    assert_eq!(need.offer_change(true, back), None);
    assert_eq!(need.offer_change(true, back + STILL_TIME - MOMENT), None);
    assert_eq!(need.offer_change(true, back + STILL_TIME), Some(true));
}

#[test]
fn a_check_that_lost_the_card_tells_of_its_next_page() {
    let now = Instant::now();
    let mut need = on_card(now);
    need.leave_page(true, now);
    need.call_off();
    need.observe(SECOND, now);
    assert!(need.take_due());
}

/// The usual course: two pages that go on by themselves, the second with a pass, and the box on the
/// third. Impatient presses in the first two are no answers, and the site must not be left out for them.
#[test]
fn presses_before_the_box_never_end_a_check() {
    let (mut need, now) = (ViewerNeed::default(), Instant::now());
    for page in [1, 2] {
        need.observe(DocumentId(page), now);
        need.pressed(DocumentId(page), now);
        need.leave_page(true, now);
        let refusal = need.challenged_again(now);
        assert!(!refusal.is_some_and(|refusal| refusal.is_final()), "{page}");
    }
}

#[test]
fn a_page_counts_from_its_start_however_long_it_waited() {
    let (mut need, now) = (ViewerNeed::default(), Instant::now());
    assert_eq!(need.page_since(), None);
    need.page_starts(now);
    assert_eq!(need.page_since(), None, "there is none");
    need.observe(FIRST, now);
    let start = now + STILL_TIME;
    need.page_starts(start);
    need.observe(FIRST, start + MOMENT);
    assert_eq!(need.page_since(), Some(start));
    need.leave_page(false, start);
    assert_eq!(need.page_since(), None);
}

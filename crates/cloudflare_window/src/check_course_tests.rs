use super::*;

const MOMENT: Duration = Duration::from_millis(1);

#[test]
fn a_page_that_stays_is_for_the_viewer() {
    let now = Instant::now();
    let unseen = CheckCourse::Unseen { since: now };
    let last = now + PAGE_TIME - MOMENT;
    assert_eq!(unseen.call(Some(now), last), None);
    assert_eq!(
        unseen.call(Some(now), now + PAGE_TIME),
        Some(Call::PageStays)
    );
    let next_page = Some(now + PAGE_TIME - MOMENT);
    assert_eq!(unseen.call(next_page, now + PAGE_TIME), None, "it went on");
}

#[test]
fn a_check_that_never_comes_to_an_end_is_for_the_viewer() {
    let now = Instant::now();
    let unseen = CheckCourse::Unseen { since: now };
    let end = now + UNSEEN_TIME;
    for page_since in [None, Some(end - MOMENT)] {
        assert_eq!(unseen.call(page_since, end - MOMENT), None);
        assert_eq!(unseen.call(page_since, end), Some(Call::TakesLong));
    }
}

#[test]
fn only_a_check_that_runs_unseen_is_called() {
    let now = Instant::now();
    for course in [CheckCourse::Waiting, CheckCourse::ForViewer] {
        assert_eq!(course.call(Some(now), now + UNSEEN_TIME * 9), None);
    }
}

#[test]
fn the_oldest_run_first_and_only_so_many_at_once() {
    let now = Instant::now();
    let later = |secs: u64, key: &str| (now + Duration::from_secs(secs), key.to_owned());
    let waiting = vec![later(3, "new"), later(1, "old"), later(2, "middle")];
    assert_eq!(next_unseen(waiting.clone(), 0), ["old", "middle"]);
    assert_eq!(next_unseen(waiting.clone(), 1), ["old"]);
    for running in [MAX_UNSEEN, MAX_UNSEEN + 1] {
        assert!(next_unseen(waiting.clone(), running).is_empty());
    }
    assert!(next_unseen(Vec::new(), 0).is_empty());
}

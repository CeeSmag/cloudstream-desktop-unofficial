//! Pauses, with a clock the test moves.

use super::*;

const SECOND: Duration = Duration::from_secs(1);

fn allowance(remaining: u64, reset_s: u64) -> Allowance {
    Allowance {
        remaining: Some(remaining),
        reset_s: Some(reset_s),
        retry_after_s: None,
    }
}

fn retry_after(seconds: u64) -> Allowance {
    Allowance {
        retry_after_s: Some(seconds),
        ..Allowance::default()
    }
}

#[test]
fn after_answer_too_many_requests_stops_only_that_purpose_for_the_time_asked() {
    let (pauses, now) = (SitePauses::default(), Instant::now());
    pauses.after_answer(Purpose::Search, 429, retry_after(90), now);
    assert_eq!(pauses.wait_left(Purpose::Search, now), Some(90 * SECOND));
    assert_eq!(
        pauses.wait_left(Purpose::Search, now + 60 * SECOND),
        Some(30 * SECOND)
    );
    assert_eq!(pauses.wait_left(Purpose::Files, now), None);
    assert_eq!(pauses.wait_left(Purpose::Search, now + 90 * SECOND), None);
}

#[test]
fn after_answer_the_last_allowed_request_pauses_before_the_site_has_to_refuse() {
    let (pauses, now) = (SitePauses::default(), Instant::now());
    pauses.after_answer(Purpose::Download, 200, allowance(1, 300), now);
    assert_eq!(pauses.wait_left(Purpose::Download, now), None);
    pauses.after_answer(Purpose::Download, 200, allowance(0, 300), now);
    assert_eq!(pauses.wait_left(Purpose::Download, now), Some(300 * SECOND));
}

#[test]
fn after_answer_odd_times_are_kept_within_reason() {
    let (pauses, now) = (SitePauses::default(), Instant::now());
    pauses.after_answer(Purpose::Search, 429, Allowance::default(), now);
    assert_eq!(
        pauses.wait_left(Purpose::Search, now),
        Some(PAUSE_WITHOUT_TIME)
    );
    pauses.after_answer(Purpose::Files, 429, retry_after(u64::MAX), now);
    assert_eq!(pauses.wait_left(Purpose::Files, now), Some(LONGEST_PAUSE));
    pauses.after_answer(Purpose::Download, 429, retry_after(0), now);
    assert_eq!(
        pauses.wait_left(Purpose::Download, now),
        Some(SHORTEST_PAUSE)
    );
}

#[test]
fn failures_in_a_row_stop_everything_for_a_while_and_one_answer_starts_over() {
    let (pauses, now) = (SitePauses::default(), Instant::now());
    pauses.after_failure(now);
    pauses.after_answer(Purpose::Files, 503, Allowance::default(), now);
    assert_eq!(
        pauses.wait_left(Purpose::Files, now),
        None,
        "two failures are bad luck"
    );
    pauses.after_answer(Purpose::Files, 404, Allowance::default(), now);
    pauses.after_failure(now);
    pauses.after_failure(now);
    assert_eq!(
        pauses.wait_left(Purpose::Files, now),
        None,
        "the 404 was an answer"
    );
    pauses.after_failure(now);
    for purpose in [Purpose::Search, Purpose::Files, Purpose::Download] {
        assert_eq!(pauses.wait_left(purpose, now), Some(PAUSE_AFTER_FAILURES));
    }
}

#[test]
fn after_answer_an_overloaded_site_is_left_alone_as_it_asks() {
    let (pauses, now) = (SitePauses::default(), Instant::now());
    pauses.after_answer(Purpose::Files, 503, retry_after(30), now);
    assert_eq!(pauses.wait_left(Purpose::Files, now), Some(30 * SECOND));
}

/// Threads that ask and answer at once: a pause once written is never shortened by another thread's
/// smaller one. Reading the slot, deciding and writing under two locks lets the short one win.
#[test]
fn race_the_longest_pause_wins_whoever_writes_last() {
    for _ in 0..200 {
        let (pauses, now) = (SitePauses::default(), Instant::now());
        std::thread::scope(|scope| {
            for seconds in 1..=8_u64 {
                let pauses = &pauses;
                scope.spawn(move || {
                    pauses.after_answer(Purpose::Download, 429, retry_after(seconds * 100), now);
                    let left = pauses.wait_left(Purpose::Download, now).expect("paused");
                    assert!(left >= Duration::from_secs(seconds * 100));
                });
            }
        });
        assert_eq!(pauses.wait_left(Purpose::Download, now), Some(800 * SECOND));
    }
}

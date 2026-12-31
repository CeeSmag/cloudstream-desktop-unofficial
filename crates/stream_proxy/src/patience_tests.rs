use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc};

use super::*;

const HOST: &str = "cdn.test";
/// Longer than any test runs: a wait that is not ended by somebody fails the test.
const LONG: Duration = Duration::from_secs(60);
/// A wait that was ended must be over by then, however slow the PC is.
const AT_ONCE: Duration = Duration::from_secs(5);

/// A stream that has played from [`HOST`].
fn playing(limit: Duration) -> Patience {
    let patience = Patience::new(limit);
    patience.answered(HOST);
    patience.note_played();
    patience
}

#[test]
fn wait_to_ask_again_a_stream_being_opened_tries_once_more_only() {
    let patience = Patience::new(LONG);
    patience.answered(HOST);
    assert!(patience.wait_to_ask_again(HOST, 0));
    assert!(!patience.wait_to_ask_again(HOST, 1));
    assert!(!patience.has_given_up());
}

#[test]
fn wait_to_ask_again_a_host_that_never_answered_fails_fast_in_a_playing_stream_too() {
    let patience = playing(LONG);
    assert!(patience.wait_to_ask_again("dead.test", 0));
    assert!(!patience.wait_to_ask_again("dead.test", 1));
}

#[test]
fn wait_to_ask_again_a_playing_stream_goes_on_until_the_limit_with_growing_pauses() {
    let patience = playing(Duration::from_millis(600));
    let started = Instant::now();
    let tries = (0..100)
        .take_while(|tries| patience.wait_to_ask_again(HOST, *tries))
        .count();
    // 250 ms, 500 ms, then the limit is reached.
    assert_eq!(tries, 2);
    assert!(started.elapsed() >= Duration::from_millis(600));
}

#[test]
fn pause_before_grows_and_then_stays() {
    let pauses: Vec<u128> = (0..6)
        .map(|tries| pause_before(tries).as_millis())
        .collect();
    assert_eq!(pauses, [250, 500, 1_000, 2_000, 2_000, 2_000]);
}

#[test]
fn has_given_up_only_a_recorded_stream_refuses_from_then_on() {
    let live = playing(Duration::ZERO);
    assert!(!live.wait_to_ask_again(HOST, 0));
    assert!(!live.has_given_up(), "its next request asks the host");
    let recorded = playing(Duration::ZERO);
    recorded.note_recorded();
    assert!(!recorded.wait_to_ask_again(HOST, 0));
    assert!(recorded.has_given_up());
    recorded.answered(HOST);
    assert!(
        recorded.has_given_up(),
        "a late answer must not let the player skip into a hole"
    );
}

#[test]
fn answered_starts_the_wait_afresh() {
    let patience = playing(Duration::from_millis(400));
    assert!(patience.wait_to_ask_again(HOST, 0));
    patience.answered(HOST);
    assert!(
        patience.wait_to_ask_again(HOST, 0) && patience.wait_to_ask_again(HOST, 1),
        "the drop before does not count"
    );
}

#[test]
fn the_wait_is_counted_from_when_the_host_was_lost_not_per_request() {
    let patience = playing(Duration::from_millis(300));
    assert!(patience.wait_to_ask_again(HOST, 0));
    std::thread::sleep(Duration::from_millis(100));
    assert!(
        !patience.wait_to_ask_again(HOST, 0),
        "a new request does not begin a new wait"
    );
}

#[test]
fn the_log_has_one_line_when_a_stream_is_interrupted_and_one_when_it_goes_on() {
    let (_, logged) = log_capture::captured(|| {
        let patience = playing(LONG);
        for tries in 0..3 {
            assert!(patience.wait_to_ask_again(HOST, tries));
        }
        patience.answered(HOST);
        patience.answered(HOST);
    });
    assert_eq!(logged.count(tracing::Level::INFO), 2, "{}", logged.text);
    assert!(logged.nothing_above(tracing::Level::INFO));
}

#[test]
fn the_log_says_nothing_about_a_request_that_works_at_the_second_try() {
    let (_, logged) = log_capture::captured(|| {
        let patience = playing(LONG);
        assert!(patience.wait_to_ask_again(HOST, 0));
        patience.answered(HOST);
    });
    assert_eq!(logged.count(tracing::Level::INFO), 0, "{}", logged.text);
}

#[test]
fn answered_remembers_a_limited_number_of_hosts() {
    let patience = Patience::new(LONG);
    for n in 0..MAX_HOSTS * 2 {
        patience.answered(&format!("{n}.test"));
    }
    assert_eq!(patience.lock().hosts.len(), MAX_HOSTS);
}

/// Waits as a request does until it is told to stop, and says what it heard.
fn wait_in_background(patience: &Arc<Patience>, answers: &mpsc::Sender<bool>) {
    let (patience, answers) = (Arc::clone(patience), answers.clone());
    std::thread::spawn(move || {
        // The pause before the last try is the longest.
        let _ = answers.send(patience.wait_to_ask_again(HOST, PAUSES_MS.len()));
    });
}

/// The stream is closed or replaced while requests wait: they stop at once, not when their pause
/// is over. Fails when `end` does not wake them (they come back after two seconds, with "ask
/// again").
#[test]
fn end_while_requests_wait_stops_them_at_once() {
    const WAITING: usize = 16;
    for _ in 0..20 {
        let patience = Arc::new(playing(LONG));
        let (answers, heard) = mpsc::channel();
        for _ in 0..WAITING {
            wait_in_background(&patience, &answers);
        }
        // Some wait by now, some have not begun: both must stop.
        std::thread::yield_now();
        let ended = Instant::now();
        patience.end();
        for _ in 0..WAITING {
            assert!(!heard.recv_timeout(AT_ONCE).expect("still waiting"));
        }
        assert!(
            ended.elapsed() < Duration::from_millis(1_500),
            "they waited their pause out: {:?}",
            ended.elapsed()
        );
    }
}

/// One request runs out of patience while another one has just been answered. Whatever comes
/// first, all agree afterwards: once given up, nobody asks again. Fails when giving up is decided
/// from what was read before the lock was taken again.
#[test]
fn an_answer_and_the_end_of_the_patience_at_once_leave_one_truth() {
    const THREADS: usize = 8;
    for round in 0..300 {
        let patience = Arc::new(playing(Duration::from_micros(round % 40)));
        patience.note_recorded();
        let asked_after_giving_up = Arc::new(AtomicUsize::new(0));
        let workers: Vec<_> = (0..THREADS)
            .map(|n| {
                let patience = Arc::clone(&patience);
                let wrong = Arc::clone(&asked_after_giving_up);
                std::thread::spawn(move || {
                    if n % 2 == 0 {
                        patience.answered(HOST);
                        return;
                    }
                    let had_given_up = patience.has_given_up();
                    if patience.wait_to_ask_again(HOST, 0) && had_given_up {
                        wrong.fetch_add(1, Ordering::SeqCst);
                    }
                })
            })
            .collect();
        for worker in workers {
            worker.join().expect("a worker finished");
        }
        assert_eq!(asked_after_giving_up.load(Ordering::SeqCst), 0);
        if patience.has_given_up() {
            assert!(!patience.wait_to_ask_again(HOST, 0));
        }
    }
}

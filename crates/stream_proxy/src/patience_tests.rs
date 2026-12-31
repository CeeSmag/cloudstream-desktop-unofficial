use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc};

use super::*;

const HOST: &str = "cdn.test";
/// Longer than any test runs: a wait that is not ended by somebody fails the test.
const LONG: Duration = Duration::from_secs(60);
/// A wait that was ended must be over by then, however slow the PC is.
const AT_ONCE: Duration = Duration::from_secs(5);

const PLAYED: &str = "https://cdn.test/v/seg1.ts";
const OTHER: &str = "https://cdn.test/v/index.m3u8";

/// A stream that has played from [`HOST`].
fn playing(limit: Duration) -> Patience {
    let patience = Patience::new(limit);
    patience.answered(HOST, PLAYED);
    patience.note_played();
    patience
}

/// The host is out of reach for a request, which waits; whether it goes on after that.
fn waits(patience: &Patience, failing: &mut Failing) -> bool {
    patience.lost(HOST, failing);
    patience.wait(HOST, failing)
}

#[test]
fn wait_a_stream_being_opened_tries_once_more_only() {
    let patience = Patience::new(LONG);
    patience.answered(HOST, PLAYED);
    let mut failing = Failing::new();
    assert!(patience.wait(HOST, &mut failing));
    assert!(!patience.wait(HOST, &mut failing));
    assert!(!patience.has_given_up());
    assert_eq!(patience.known_address(HOST), None, "nothing more is asked");
}

#[test]
fn wait_a_host_that_never_answered_fails_fast_in_a_playing_stream_too() {
    let patience = playing(LONG);
    let mut failing = Failing::new();
    assert!(patience.wait("dead.test", &mut failing));
    assert!(!patience.wait("dead.test", &mut failing));
    assert_eq!(patience.known_address("dead.test"), None);
}

#[test]
fn wait_a_playing_stream_goes_on_until_the_limit_with_growing_pauses() {
    let patience = playing(Duration::from_millis(600));
    let started = Instant::now();
    let mut failing = Failing::new();
    let tries = (0..100)
        .take_while(|_| waits(&patience, &mut failing))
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
    assert!(!waits(&live, &mut Failing::new()));
    assert!(!live.has_given_up(), "its next request asks the host");
    let recorded = playing(Duration::ZERO);
    recorded.note_recorded();
    assert!(!waits(&recorded, &mut Failing::new()));
    assert!(recorded.has_given_up());
    recorded.answered(HOST, PLAYED);
    assert!(
        recorded.has_given_up(),
        "a late answer must not let the player skip into a hole"
    );
}

/// The host answered last, so the connection is there: only the request ends.
#[test]
fn has_given_up_is_not_said_of_a_stream_whose_host_is_there() {
    let patience = playing(Duration::ZERO);
    patience.note_recorded();
    let mut failing = Failing::new();
    patience.lost(HOST, &mut failing);
    patience.answered(HOST, PLAYED);
    assert!(!patience.wait(HOST, &mut failing));
    assert!(!patience.has_given_up());
}

#[test]
fn a_request_has_an_end_of_its_own_whatever_others_are_answered() {
    let patience = playing(Duration::from_millis(400));
    let mut failing = Failing::new();
    assert!(waits(&patience, &mut failing));
    patience.answered(HOST, OTHER);
    assert!(waits(&patience, &mut failing), "the rest of its own time");
    patience.answered(HOST, OTHER);
    assert!(!waits(&patience, &mut failing), "its time is over");
    assert!(
        waits(&patience, &mut Failing::new()),
        "a later request has its own time: the host was there meanwhile"
    );
}

#[test]
fn the_wait_is_counted_from_when_the_host_was_lost_not_per_request() {
    let patience = playing(Duration::from_millis(300));
    assert!(waits(&patience, &mut Failing::new()));
    std::thread::sleep(Duration::from_millis(100));
    assert!(
        !waits(&patience, &mut Failing::new()),
        "a new request does not begin a new wait"
    );
}

#[test]
fn is_only_this_piece_when_the_host_was_there_all_the_while() {
    let patience = playing(Duration::from_millis(500));
    let mut failing = Failing::new();
    failing.host_is_there();
    assert!(!failing.is_only_this_piece(&patience), "too soon to say");
    std::thread::sleep(Duration::from_millis(60));
    assert!(failing.is_only_this_piece(&patience));
    patience.lost(HOST, &mut failing);
    failing.host_is_there();
    assert!(
        !failing.is_only_this_piece(&patience),
        "it was away in between, so the piece gets its tries again"
    );
}

#[test]
fn known_address_is_the_last_one_that_was_not_the_one_to_fail() {
    let patience = playing(LONG);
    assert_eq!(patience.known_address(HOST).as_deref(), Some(PLAYED));
    patience.answered(HOST, OTHER);
    assert_eq!(patience.known_address(HOST).as_deref(), Some(OTHER));
    patience.failed(HOST, OTHER);
    assert_eq!(patience.known_address(HOST).as_deref(), Some(PLAYED));
    patience.failed(HOST, PLAYED);
    assert_eq!(patience.known_address(HOST).as_deref(), Some(PLAYED));
}

#[test]
fn is_bad_piece_means_this_address_from_this_byte_on() {
    let patience = playing(LONG);
    patience.note_bad_piece(PLAYED, Some("bytes=300-999"));
    assert!(patience.is_bad_piece(PLAYED, Some("bytes=300-")));
    assert!(!patience.is_bad_piece(PLAYED, None), "what comes before it");
    assert!(!patience.is_bad_piece(OTHER, Some("bytes=300-")));
    patience.note_bad_piece(PLAYED, None);
    assert!(patience.is_bad_piece(PLAYED, Some("bytes=0-")));
}

#[test]
fn the_log_has_one_line_when_a_stream_is_interrupted_and_one_when_it_goes_on() {
    let (_, logged) = log_capture::captured(|| {
        let patience = playing(LONG);
        let mut failing = Failing::new();
        for _ in 0..3 {
            assert!(waits(&patience, &mut failing));
        }
        patience.answered(HOST, PLAYED);
        patience.answered(HOST, PLAYED);
    });
    assert_eq!(logged.count(tracing::Level::INFO), 2, "{}", logged.text);
    assert!(logged.nothing_above(tracing::Level::INFO));
}

#[test]
fn the_log_says_nothing_about_a_request_that_works_at_the_second_try() {
    let (_, logged) = log_capture::captured(|| {
        let patience = playing(LONG);
        assert!(patience.wait(HOST, &mut Failing::new()));
        patience.answered(HOST, PLAYED);
    });
    assert_eq!(logged.count(tracing::Level::INFO), 0, "{}", logged.text);
}

#[test]
fn answered_remembers_a_limited_number_of_hosts_and_addresses() {
    let patience = Patience::new(LONG);
    for n in 0..MAX_HOSTS * 2 {
        patience.answered(&format!("{n}.test"), PLAYED);
        patience.answered("0.test", &format!("https://0.test/{n}.ts"));
    }
    let state = patience.lock();
    assert_eq!(state.hosts.len(), MAX_HOSTS);
    assert_eq!(state.hosts["0.test"].given.len(), MAX_GIVEN);
}

/// Waits as a request does until it is told to stop, and says what it heard.
fn wait_in_background(patience: &Arc<Patience>, answers: &mpsc::Sender<bool>) {
    let (patience, answers) = (Arc::clone(patience), answers.clone());
    std::thread::spawn(move || {
        // The pause before the last try is the longest.
        let mut failing = Failing {
            tries: PAUSES_MS.len(),
            ..Failing::new()
        };
        let _ = answers.send(waits(&patience, &mut failing));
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
                        patience.answered(HOST, PLAYED);
                        return;
                    }
                    let had_given_up = patience.has_given_up();
                    if waits(&patience, &mut Failing::new()) && had_given_up {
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
            assert!(!waits(&patience, &mut Failing::new()));
        }
    }
}

/// Requests are answered and fail at once, on the addresses that are asked to see whether the host
/// is there. There is always one of them left to ask. Fails when `failed` drops the last one.
#[test]
fn a_known_host_keeps_an_address_to_ask_while_requests_fail_and_are_answered() {
    const THREADS: usize = 8;
    const ROUNDS: usize = 3_000;
    let patience = Arc::new(playing(LONG));
    let workers: Vec<_> = (0..THREADS)
        .map(|n| {
            let patience = Arc::clone(&patience);
            std::thread::spawn(move || {
                for round in 0..ROUNDS {
                    let url = format!("https://cdn.test/v/seg{}.ts", (n + round) % 4);
                    if n % 2 == 0 {
                        patience.answered(HOST, &url);
                    }
                    patience.failed(HOST, &url);
                    let known = patience.known_address(HOST).expect("something to ask for");
                    assert!(known.starts_with("https://cdn.test/v/"));
                }
            })
        })
        .collect();
    for worker in workers {
        worker.join().expect("a worker finished");
    }
    assert!(patience.lock().hosts[HOST].given.len() <= MAX_GIVEN);
}

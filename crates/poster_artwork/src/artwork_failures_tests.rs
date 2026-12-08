//! The failure memory: which failures are kept, for how long, its bound, and race tests.

use std::sync::{Arc, Barrier};
use std::thread;
use std::time::{Duration, Instant};

use super::{failure_key, is_lasting, FailedAddresses, FAILURE_MEMORY, MAX_REMEMBERED_FAILURES};
use crate::ArtworkError;

#[test]
fn only_failures_another_try_would_repeat_are_lasting() {
    for lasting in [
        ArtworkError::Status(404),
        ArtworkError::Status(403),
        ArtworkError::Status(410),
        ArtworkError::Decode("ico".into()),
        ArtworkError::TooLarge(12),
        ArtworkError::Unsupported("data:".into()),
    ] {
        assert!(is_lasting(&lasting), "{lasting}");
    }
    for passing in [
        ArtworkError::Status(408),
        ArtworkError::Status(429),
        ArtworkError::Status(500),
        ArtworkError::Status(503),
        ArtworkError::Network("timed out".into()),
        ArtworkError::ShutDown,
        ArtworkError::Cancelled,
    ] {
        assert!(!is_lasting(&passing), "{passing}");
    }
}

#[test]
fn a_lasting_failure_is_answered_until_it_expires_then_dropped() {
    let failures = FailedAddresses::default();
    let start = Instant::now();
    assert!(failures.remember("a", &ArtworkError::Status(404), start));
    let just_before = start + FAILURE_MEMORY - Duration::from_millis(1);
    assert_eq!(
        failures.recent("a", just_before),
        Some(ArtworkError::Status(404))
    );
    assert_eq!(failures.recent("a", start + FAILURE_MEMORY), None);
    assert_eq!(
        failures.len(),
        0,
        "an expired failure is dropped when looked up"
    );
}

#[test]
fn a_failure_that_may_pass_is_not_remembered() {
    let failures = FailedAddresses::default();
    let now = Instant::now();
    assert!(!failures.remember("a", &ArtworkError::Network("offline".into()), now));
    assert!(!failures.remember("a", &ArtworkError::Status(503), now));
    assert_eq!(failures.recent("a", now), None);
}

#[test]
fn a_full_memory_drops_expired_failures_first_then_the_oldest() {
    let failures = FailedAddresses::default();
    let start = Instant::now();
    failures.remember("old", &ArtworkError::Status(404), start);
    let later = start + Duration::from_secs(1);
    for index in 1..MAX_REMEMBERED_FAILURES {
        failures.remember(&format!("k{index}"), &ArtworkError::Status(404), later);
    }
    assert_eq!(failures.len(), MAX_REMEMBERED_FAILURES);

    failures.remember("new", &ArtworkError::Status(404), later);
    assert_eq!(failures.len(), MAX_REMEMBERED_FAILURES, "the bound holds");
    assert_eq!(failures.recent("old", later), None, "the oldest went first");
    assert!(failures.recent("new", later).is_some());

    let expired = later + FAILURE_MEMORY;
    failures.remember("fresh", &ArtworkError::Status(404), expired);
    assert_eq!(failures.len(), 1, "every expired failure went at once");
}

#[test]
fn the_same_address_with_other_headers_is_another_request() {
    let url = "https://img.test/a.png";
    let referer = vec![("Referer".to_owned(), "https://site.test/".to_owned())];
    assert_eq!(failure_key(url, &[]), failure_key(url, &[]));
    assert_ne!(failure_key(url, &[]), failure_key(url, &referer));
    assert_ne!(
        failure_key(url, &[]),
        failure_key("https://img.test/b.png", &[])
    );
}

/// Workers remember and look up overlapping addresses at once: every answer is the failure that
/// was remembered for that address (never another address's), and the bound always holds.
#[test]
fn race_workers_remembering_and_reading_overlapping_addresses_keep_answers_and_bound() {
    const THREADS: usize = 8;
    const ROUNDS: usize = 400;
    let failures = Arc::new(FailedAddresses::default());
    let start = Arc::new(Barrier::new(THREADS));
    let now = Instant::now();
    let handles: Vec<_> = (0..THREADS)
        .map(|thread_index| {
            let failures = Arc::clone(&failures);
            let start = Arc::clone(&start);
            thread::spawn(move || {
                start.wait();
                for round in 0..ROUNDS {
                    let address = (thread_index * 131 + round) % (MAX_REMEMBERED_FAILURES + 64);
                    let key = format!("k{address}");
                    let code = 400 + u16::try_from(address % 50).unwrap_or(0);
                    failures.remember(&key, &ArtworkError::Status(code), now);
                    if let Some(answer) = failures.recent(&key, now) {
                        assert_eq!(answer, ArtworkError::Status(code), "{key}");
                    }
                    assert!(failures.len() <= MAX_REMEMBERED_FAILURES);
                }
            })
        })
        .collect();
    for handle in handles {
        handle.join().expect("worker finished");
    }
    assert!(failures.len() <= MAX_REMEMBERED_FAILURES);
}

use std::sync::mpsc::RecvTimeoutError;
use std::sync::{Arc, Barrier};
use std::thread;
use std::time::Duration;

use serde_json::json;

use super::*;

const WAIT: Duration = Duration::from_secs(5);

fn reply(id: u64) -> String {
    json!({"id": id, "result": id}).to_string()
}

/// A fixed shuffle of `0..count` (a small LCG), so replies arrive far from the order sent.
fn shuffled(count: u64) -> Vec<u64> {
    let mut ids: Vec<u64> = (0..count).collect();
    let mut seed: u64 = 0x2545_F491_4F6C_DD1D;
    for index in (1..ids.len()).rev() {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        let other = usize::try_from(seed % (index as u64 + 1)).unwrap_or(0);
        ids.swap(index, other);
    }
    ids
}

#[test]
fn replies_in_any_order_each_reach_their_own_call() {
    let router = Arc::new(ReplyRouter::default());
    let count = 400;
    let receivers: Vec<_> = (0..count)
        .map(|id| router.expect(id).expect("open"))
        .collect();
    let deliverer = Arc::clone(&router);
    let order = shuffled(count);
    let writer = thread::spawn(move || {
        for id in order {
            assert!(deliverer.deliver(reply(id)));
        }
    });
    let waiters: Vec<_> = receivers
        .into_iter()
        .enumerate()
        .map(|(id, receiver)| {
            thread::spawn(move || {
                let line = receiver.recv_timeout(WAIT).expect("own reply");
                let value: serde_json::Value = serde_json::from_str(&line).expect("json");
                assert_eq!(value["id"], json!(id), "a reply reached another call");
            })
        })
        .collect();
    writer.join().expect("writer");
    for waiter in waiters {
        waiter.join().expect("waiter");
    }
    assert_eq!(router.waiting(), 0);
}

#[test]
fn the_end_of_the_output_releases_every_waiting_call_and_refuses_new_ones() {
    let router = ReplyRouter::default();
    let first = router.expect(1).expect("open");
    let second = router.expect(2).expect("open");
    router.close();
    assert_eq!(
        first.recv_timeout(WAIT),
        Err(RecvTimeoutError::Disconnected)
    );
    assert_eq!(
        second.recv_timeout(WAIT),
        Err(RecvTimeoutError::Disconnected)
    );
    assert!(matches!(router.expect(3), Err(GatewayError::Transport(_))));
}

/// A call registering just as the output ends either is refused or hears the end: it never waits
/// for a reply that cannot come. Run many times so both orders of "register" and "close" are met.
#[test]
fn a_call_registering_while_the_output_ends_never_waits_for_ever() {
    for round in 0..300 {
        let router = Arc::new(ReplyRouter::default());
        let start = Arc::new(Barrier::new(2));
        let closer = {
            let (router, start) = (Arc::clone(&router), Arc::clone(&start));
            thread::spawn(move || {
                start.wait();
                router.close();
            })
        };
        start.wait();
        if let Ok(receiver) = router.expect(round) {
            assert_eq!(
                receiver.recv_timeout(WAIT),
                Err(RecvTimeoutError::Disconnected),
                "round {round}: the call was left waiting after the output ended"
            );
        }
        closer.join().expect("closer");
    }
}

#[test]
fn a_reply_to_a_call_that_gave_up_is_dropped() {
    let router = ReplyRouter::default();
    let receiver = router.expect(9).expect("open");
    router.forget(9);
    assert!(router.deliver(reply(9)));
    assert_eq!(
        receiver.recv_timeout(Duration::from_millis(50)),
        Err(RecvTimeoutError::Disconnected)
    );
    assert_eq!(router.waiting(), 0);
}

#[test]
fn lines_without_an_id_or_unreadable_lines_reach_no_call() {
    let router = ReplyRouter::default();
    let receiver = router.expect(4).expect("open");
    assert!(router.deliver(json!({"id": null, "error": {"type": "X"}}).to_string()));
    assert!(router.deliver("not json".to_owned()));
    assert_eq!(
        receiver.recv_timeout(Duration::from_millis(50)),
        Err(RecvTimeoutError::Timeout)
    );
    assert!(router.deliver(reply(4)));
    assert!(receiver.recv_timeout(WAIT).is_ok());
}

/// The reader thread panics mid-way: the waiting call still hears the end at once.
#[test]
fn a_panicking_reader_still_releases_the_waiting_calls() {
    use crate::sidecar_process_start::close_on_drop_for_tests;

    let router = Arc::new(ReplyRouter::default());
    let receiver = router.expect(1).expect("open");
    let guard = close_on_drop_for_tests(Arc::clone(&router));
    let reader = thread::spawn(move || {
        let _guard = guard;
        panic!("the reader broke");
    });
    assert!(reader.join().is_err(), "the reader panicked");
    assert_eq!(
        receiver.recv_timeout(WAIT),
        Err(RecvTimeoutError::Disconnected)
    );
}

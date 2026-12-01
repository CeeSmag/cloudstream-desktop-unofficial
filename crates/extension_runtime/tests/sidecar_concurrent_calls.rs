//! T2 race tests: several calls share one real child process (the scripted fake sidecar, which
//! answers in the order calls finish, like the JVM sidecar).
#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::panic)] // test code: failing fast is the point

use std::sync::{Arc, Barrier};
use std::thread;
use std::time::{Duration, Instant};

use extension_api::GatewayError;
use extension_runtime::{RpcTransport, SidecarLaunchConfig, SidecarProcessTransport};
use serde_json::{json, Value};

const LONG: Duration = Duration::from_secs(30);

fn transport() -> Arc<SidecarProcessTransport> {
    Arc::new(SidecarProcessTransport::new(SidecarLaunchConfig {
        program: env!("CARGO_BIN_EXE_fake_sidecar").into(),
        args: Vec::new(),
        environment: Vec::new(),
        os_fs_sandbox: false,
        spawner: None,
    }))
}

/// Runs `calls` on their own threads, all released at once; returns each outcome in order.
fn all_at_once<T: Send + 'static>(calls: Vec<Box<dyn FnOnce() -> T + Send>>) -> Vec<T> {
    let start = Arc::new(Barrier::new(calls.len()));
    let threads: Vec<_> = calls
        .into_iter()
        .map(|call| {
            let start = Arc::clone(&start);
            thread::spawn(move || {
                start.wait();
                call()
            })
        })
        .collect();
    threads
        .into_iter()
        .map(|thread| thread.join().expect("call thread"))
        .collect()
}

fn sleep_call(
    transport: &Arc<SidecarProcessTransport>,
    ms: u64,
    value: u64,
) -> Box<dyn FnOnce() -> Result<Value, GatewayError> + Send> {
    let transport = Arc::clone(transport);
    Box::new(move || transport.call("sleep", json!({"ms": ms, "value": value}), LONG))
}

/// Twelve calls whose replies come back in the reverse order of sending each get their own
/// value, and they wait side by side: together they take about as long as the slowest one.
#[test]
fn replies_coming_back_out_of_order_each_reach_their_own_call() {
    let transport = transport();
    transport.call("ping", Value::Null, LONG).expect("started");
    let calls = (0..12u64)
        .map(|n| sleep_call(&transport, 50 * (12 - n), n))
        .collect();
    let started = Instant::now();
    let outcomes = all_at_once(calls);
    let took = started.elapsed();
    for (n, outcome) in outcomes.into_iter().enumerate() {
        assert_eq!(outcome, Ok(json!(n)), "call {n} got another call's reply");
    }
    // One at a time they would need 3.9 s.
    assert!(
        took < Duration::from_millis(2_500),
        "the calls waited for each other: {took:?}"
    );
}

/// The process id a search answers with: tells a restarted sidecar from the one before.
fn sidecar_pid(transport: &SidecarProcessTransport) -> Value {
    transport
        .call("search", json!({"query": "q"}), LONG)
        .expect("search")["items"][0]["name"]
        .clone()
}

/// A call that times out must not cost the other calls of the plugin their answers, nor restart
/// the sidecar under them (they would be sent again from the start).
#[test]
fn one_call_timing_out_does_not_fail_the_calls_next_to_it() {
    let transport = transport();
    let before = sidecar_pid(&transport);
    let hang = {
        let transport = Arc::clone(&transport);
        Box::new(move || transport.call("hang", Value::Null, Duration::from_millis(200)))
            as Box<dyn FnOnce() -> Result<Value, GatewayError> + Send>
    };
    let mut calls = vec![hang];
    calls.extend((0..6u64).map(|n| sleep_call(&transport, 800, n)));
    let outcomes = all_at_once(calls);
    assert!(
        matches!(outcomes[0], Err(GatewayError::Timeout { .. })),
        "{:?}",
        outcomes[0]
    );
    for (n, outcome) in outcomes.into_iter().skip(1).enumerate() {
        assert_eq!(
            outcome,
            Ok(json!(n)),
            "a slow neighbour failed with the timed-out call"
        );
    }
    assert_eq!(
        sidecar_pid(&transport),
        before,
        "the sidecar was restarted under its calls"
    );
}

/// The sidecar dies with calls in flight: each hears it once, none hangs. Polls of a link search
/// are not repeated on a new sidecar (its search is gone), so each must report the failure.
#[test]
fn a_crash_under_calls_in_flight_releases_every_call_promptly() {
    let transport = transport();
    let search = transport
        .call("start_link_search", json!({"data": "1,10,60000"}), LONG)
        .expect("search");
    let polls: Vec<Box<dyn FnOnce() -> Result<Value, GatewayError> + Send>> = (0..6)
        .map(|_| {
            let (transport, search) = (Arc::clone(&transport), search.clone());
            Box::new(move || {
                let params =
                    json!({"id": search, "fromLink": 1, "fromSubtitle": 0, "waitMs": 20_000});
                transport.call("poll_link_search", params, LONG)
            }) as Box<dyn FnOnce() -> Result<Value, GatewayError> + Send>
        })
        .collect();
    let crasher = Arc::clone(&transport);
    let crash = thread::spawn(move || {
        thread::sleep(Duration::from_millis(400));
        crasher.call("crash", Value::Null, LONG)
    });
    let started = Instant::now();
    for outcome in all_at_once(polls) {
        assert!(
            matches!(outcome, Err(GatewayError::Transport(_))),
            "{outcome:?}"
        );
    }
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "a call hung after the crash"
    );
    assert!(crash.join().expect("crash thread").is_err());
    assert_eq!(
        transport.call("ping", Value::Null, LONG),
        Ok(json!("pong")),
        "a new sidecar starts"
    );
}

/// Many threads call, time out and fail at once, over and over: every call gets its own answer
/// or a failure, never another call's reply, and nothing hangs.
#[test]
fn a_storm_of_calls_timeouts_and_failures_never_crosses_replies() {
    let transport = transport();
    for round in 0..5u64 {
        let calls = (0..16u64)
            .map(|n| {
                let transport = Arc::clone(&transport);
                let value = round * 100 + n;
                Box::new(move || {
                    let outcome = match n % 4 {
                        0 => transport.call("hang", Value::Null, Duration::from_millis(100)),
                        1 => transport.call("fail", Value::Null, LONG),
                        _ => transport.call("sleep", json!({"ms": n * 7, "value": value}), LONG),
                    };
                    (n, value, outcome)
                })
                    as Box<dyn FnOnce() -> (u64, u64, Result<Value, GatewayError>) + Send>
            })
            .collect();
        for (n, value, outcome) in all_at_once(calls) {
            match n % 4 {
                0 => assert!(
                    matches!(outcome, Err(GatewayError::Timeout { .. })),
                    "{outcome:?}"
                ),
                1 => assert!(
                    matches!(outcome, Err(GatewayError::Remote { .. })),
                    "{outcome:?}"
                ),
                _ => assert_eq!(outcome, Ok(json!(value)), "round {round} call {n}"),
            }
        }
    }
}

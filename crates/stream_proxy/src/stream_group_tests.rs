//! A video opened with its separate audio files: registry rules (T1), race tests, and the headers
//! each file is fetched with (T2, real sockets against a fake origin).

use std::collections::HashSet;
use std::sync::{mpsc, Arc};
use std::time::Duration;

use crate::fake_origin::{get, Answer, FakeOrigin};
use crate::proxy_error::ProxyError;
use crate::proxy_test_support::proxy;
use crate::session_registry::SessionRegistry;
use crate::stream_spec::{StreamGroupSpec, StreamSpec};

/// A deadlock must fail a test, not hang the run.
const TEST_LIMIT: Duration = Duration::from_secs(20);

const THREADS: usize = 6;
const ROUNDS: usize = 1_000;

fn stream(url: String, header: &str) -> StreamSpec {
    StreamSpec {
        url,
        headers: vec![("X-Who".to_owned(), header.to_owned())],
        referer: String::new(),
        ..StreamSpec::default()
    }
}

fn group(n: usize, extras: usize) -> StreamGroupSpec {
    StreamGroupSpec {
        main: stream(format!("https://host.test/{n}/video.mp4"), "video"),
        extras: (0..extras)
            .map(|track| stream(format!("https://host.test/{n}/audio-{track}.m4a"), "audio"))
            .collect(),
    }
}

#[test]
fn open_group_serves_the_video_and_every_extra_under_its_own_token() {
    let registry = SessionRegistry::default();
    let opened = registry.open_group(&group(1, 2)).expect("opens");
    let tokens: HashSet<&str> = std::iter::once(&opened.main)
        .chain(&opened.extras)
        .map(|session| session.token())
        .collect();
    assert_eq!(tokens.len(), 3, "one token each");
    for token in tokens {
        assert!(registry.lookup(token).is_some());
    }
}

#[test]
fn open_group_with_one_address_that_is_not_http_opens_nothing() {
    let registry = SessionRegistry::default();
    let mut spec = group(1, 2);
    spec.extras[1].url = "file:///C:/audio.m4a".to_owned();
    assert!(matches!(
        registry.open_group(&spec),
        Err(ProxyError::UnsupportedAddress)
    ));
    let before = registry.open_group(&group(2, 0)).expect("opens");
    assert!(registry.lookup(before.main.token()).is_some());
}

#[test]
fn a_replaced_groups_extras_stay_served_until_the_next_switch_then_go_together() {
    let registry = SessionRegistry::default();
    let first = registry.open_group(&group(1, 2)).expect("opens");
    registry.open_group(&group(2, 1)).expect("opens");
    assert!(
        first.extras.iter().all(|extra| !extra.is_revoked()),
        "the player may still read the old audio while it switches"
    );
    registry.open_group(&group(3, 0)).expect("opens");
    assert!(first.main.is_revoked());
    assert!(first.extras.iter().all(|extra| extra.is_revoked()));
    assert!(first
        .extras
        .iter()
        .all(|extra| registry.lookup(extra.token()).is_none()));
}

#[test]
fn close_revokes_every_extra_too() {
    let registry = SessionRegistry::default();
    let opened = registry.open_group(&group(1, 3)).expect("opens");
    registry.close();
    assert!(opened.main.is_revoked());
    assert!(opened.extras.iter().all(|extra| extra.is_revoked()));
}

/// Runs `body` on its own thread and fails when it has not finished within [`TEST_LIMIT`].
fn finishes_within_limit(body: impl FnOnce() + Send + 'static) {
    let (done, finished) = mpsc::channel();
    std::thread::spawn(move || {
        body();
        let _ = done.send(());
    });
    assert!(
        finished.recv_timeout(TEST_LIMIT).is_ok(),
        "the test body did not finish: a deadlock, or a panic in a worker"
    );
}

#[test]
fn many_threads_opening_groups_keep_each_group_live_or_revoked_as_a_whole() {
    finishes_within_limit(|| {
        let registry = Arc::new(SessionRegistry::default());
        let workers: Vec<_> = (0..THREADS)
            .map(|worker| {
                let registry = Arc::clone(&registry);
                std::thread::spawn(move || {
                    (0..ROUNDS)
                        .map(|round| {
                            let n = worker * ROUNDS + round;
                            registry.open_group(&group(n, n % 3)).expect("opens")
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        let all: Vec<_> = workers
            .into_iter()
            .flat_map(|worker| worker.join().expect("worker finished"))
            .collect();
        let mut live_groups = 0;
        for opened in &all {
            let revoked: Vec<bool> = std::iter::once(&opened.main)
                .chain(&opened.extras)
                .map(|session| session.is_revoked())
                .collect();
            assert!(
                revoked.iter().all(|r| *r == revoked[0]),
                "a group was split: some files revoked, some served"
            );
            if !revoked[0] {
                live_groups += 1;
            }
        }
        assert_eq!(live_groups, 2, "the newest group and the one it replaced");
    });
}

#[test]
fn each_file_of_a_group_is_fetched_with_only_its_own_headers() {
    let origin = FakeOrigin::start(|_| Answer::ok("bytes"));
    let proxy = proxy();
    let spec = StreamGroupSpec {
        main: stream(origin.url("/video.mp4"), "video"),
        extras: vec![stream(origin.url("/audio.m4a"), "audio")],
    };
    let opened = proxy.open_group(&spec).expect("opens");
    assert_eq!(opened.extras.len(), 1);
    assert_eq!(get(&opened.main).body, b"bytes");
    assert_eq!(get(&opened.extras[0]).body, b"bytes");
    for seen in origin.requests() {
        let expected = if seen.target == "/audio.m4a" {
            "audio"
        } else {
            "video"
        };
        assert_eq!(seen.header("x-who"), Some(expected), "{}", seen.target);
    }
}

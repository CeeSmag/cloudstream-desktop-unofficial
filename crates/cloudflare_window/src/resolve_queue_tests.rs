use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use cloudflare_bridge::{
    CookieExpiry, CookieParts, CookieValue, MatchedUrl, PassCookie, ResolveEvent, ResolveOutcome,
    ResolveReply,
};

use super::*;

fn sample_match(url: &str) -> MatchedUrl {
    MatchedUrl {
        url: url.into(),
        method: "GET".into(),
        headers: Vec::new(),
    }
}

fn page(id: &str) -> WaitingPage {
    WaitingPage {
        id: id.to_owned(),
        clearance: None,
    }
}

/// A page of a site whose check was passed.
fn passed_page(id: &str) -> WaitingPage {
    let clearance = PassCookie::new(CookieParts {
        name: "cf_clearance".into(),
        value: CookieValue::new("token"),
        domain: "www.site.test".into(),
        path: "/".into(),
        secure: true,
        http_only: true,
        expires: CookieExpiry::Session,
    });
    WaitingPage {
        clearance: Some(clearance.expect("cookie")),
        ..page(id)
    }
}

/// The ids of the pages that open now.
fn open(queue: &mut ResolveQueue, site_windows: usize, max_windows: usize) -> Vec<String> {
    let ready = queue.take_ready(site_windows, max_windows);
    ready.into_iter().map(|page| page.id).collect()
}

#[test]
fn queue_shares_window_budget_fifo() {
    let mut queue = ResolveQueue::default();
    assert!(queue.enqueue(page("r1")));
    assert!(!queue.enqueue(page("r1")));
    assert!(queue.enqueue(page("r2")));

    // 1 site window live, max_windows = 2 -> only 1 resolve slot free.
    assert_eq!(open(&mut queue, 1, 2), vec!["r1".to_owned()]);
    assert_eq!(queue.active_count(), 1);
    assert!(open(&mut queue, 1, 2).is_empty());

    queue.finish("r1");
    assert_eq!(open(&mut queue, 1, 2), vec!["r2".to_owned()]);
}

#[test]
fn queue_caps_concurrent_resolves_even_on_large_window_budgets() {
    let mut queue = ResolveQueue::default();
    for id in ["r1", "r2", "r3", "r4"] {
        assert!(queue.enqueue(page(id)));
    }
    // High-end budget (8 windows), 0 active site windows -> still capped at 2 concurrent resolves.
    assert_eq!(
        open(&mut queue, 0, 8),
        vec!["r1".to_owned(), "r2".to_owned()]
    );
    assert!(open(&mut queue, 0, 8).is_empty());

    // Low-end budget (2 windows), 0 active site windows -> capped at 1 concurrent resolve.
    let mut low = ResolveQueue::default();
    low.enqueue(page("a"));
    low.enqueue(page("b"));
    assert_eq!(open(&mut low, 0, 2), vec!["a".to_owned()]);
    assert!(open(&mut low, 0, 2).is_empty());
}

#[test]
fn queue_cancel_handles_queued_active_and_unknown_ids() {
    let mut queue = ResolveQueue::default();
    assert!(queue.enqueue(page("r1")));
    assert!(queue.enqueue(page("r2")));
    assert_eq!(open(&mut queue, 0, 1), vec!["r1".to_owned()]);

    assert_eq!(queue.cancel("r2"), CancelState::WasQueued);
    assert_eq!(queue.cancel("r2"), CancelState::Unknown);
    assert_eq!(queue.cancel("r1"), CancelState::WasActive);
    assert!(!queue.has_work());
}

#[test]
fn pages_of_a_site_that_was_passed_open_before_those_that_waited_longer() {
    let mut queue = ResolveQueue::default();
    for id in ["other-1", "other-2"] {
        queue.enqueue(page(id));
    }
    for id in ["passed-1", "passed-2"] {
        queue.enqueue(passed_page(id));
    }
    assert_eq!(queue.cancel("passed-1"), CancelState::WasQueued);
    let mut opened = Vec::new();
    while queue.has_work() {
        for id in open(&mut queue, 0, 1) {
            queue.finish(&id);
            opened.push(id);
        }
    }
    assert_eq!(opened, ["passed-2", "other-1", "other-2"]);
}

#[test]
fn a_page_is_asked_to_give_way_only_when_that_lets_another_one_open() {
    let mut queue = ResolveQueue::default();
    queue.enqueue(page("open"));
    open(&mut queue, 0, 2);
    assert!(!queue.wants_a_place(0, 2), "nobody waits");
    queue.enqueue(page("waits"));
    assert!(queue.wants_a_place(0, 2));
    assert!(queue.wants_a_place(1, 2), "a check has the other window");
    assert!(!queue.wants_a_place(2, 2), "checks need every window");
}

/// Three pages of 15 s asked for at once, one window: the plugin's own time starts when a page opens,
/// so each one gets half of it for itself, and the last one all of it.
#[test]
fn every_page_of_a_small_group_gets_a_fair_part_of_its_time() {
    let (start, timeout) = (Instant::now(), Duration::from_secs(15));
    let mut queue = ResolveQueue::default();
    for id in ["one", "two", "three"] {
        queue.enqueue(passed_page(id));
    }
    let (mut shown, mut had): (Option<(String, Instant, ResolveSessionState)>, _) = (None, vec![]);
    for tick in 0..400 {
        let now = start + Duration::from_millis(100 * tick);
        if let Some((id, since, page)) = shown.as_mut() {
            if queue.wants_a_place(0, 2) {
                page.give_way(now);
            }
            if page.advance(now) != ResolveStep::Wait {
                queue.finish(id);
                had.push((id.clone(), now - *since));
                shown = None;
            }
        }
        if let Some(id) = open(&mut queue, 0, 2).pop() {
            shown = Some((id, now, ResolveSessionState::new(now, timeout)));
        }
    }
    let half = Duration::from_millis(7_500);
    let expected = [("one", half), ("two", half), ("three", timeout)];
    assert_eq!(had, expected.map(|(id, time)| (id.to_owned(), time)));
}

#[test]
fn a_page_that_found_its_video_or_has_little_time_left_gives_way_as_it_should() {
    let now = Instant::now();
    let mut found = ResolveSessionState::new(now, Duration::from_secs(15));
    found.push_intercept(sample_match("https://cdn.example/master.m3u8"), now);
    assert!(!found.give_way(now + Duration::from_secs(14)));
    let mut short = ResolveSessionState::new(now, Duration::from_secs(4));
    assert!(!short.give_way(now + Duration::from_millis(1_999)));
    assert!(short.give_way(now + Duration::from_secs(2)));
    let mut long = ResolveSessionState::new(now, Duration::from_secs(60));
    assert!(!long.give_way(now + LONGEST_TURN - Duration::from_millis(1)));
    assert!(long.give_way(now + LONGEST_TURN));
}

#[test]
fn a_page_that_stays_the_site_s_check_ends_early_and_says_why() {
    let now = Instant::now();
    let mut page = ResolveSessionState::new(now, Duration::from_secs(30));
    page.answered(true, now);
    let soon = now + Duration::from_secs(5);
    page.answered(true, soon);
    assert_eq!(page.advance(soon), ResolveStep::Wait, "it may still pass");
    let late = now + CHALLENGE_PATIENCE;
    let ResolveStep::Finish(ResolveOutcome::Failed { reason, .. }) = page.advance(late) else {
        panic!("a second challenge page does not start the time anew");
    };
    assert_eq!(reason, CHALLENGED);
}

#[test]
fn a_page_that_passes_the_check_by_itself_keeps_its_time() {
    let now = Instant::now();
    let mut page = ResolveSessionState::new(now, Duration::from_secs(30));
    page.answered(true, now);
    page.answered(false, now + Duration::from_secs(3));
    assert_eq!(
        page.advance(now + Duration::from_secs(29)),
        ResolveStep::Wait
    );
    assert!(matches!(
        page.advance(now + Duration::from_secs(30)),
        ResolveStep::Finish(ResolveOutcome::Done { fixed: None, .. })
    ));
}

#[test]
fn session_emits_events_in_strict_order_and_stops_on_reply() {
    let now = Instant::now();
    let mut session = ResolveSessionState::new(now, Duration::from_secs(10));
    session.set_user_agent("Browser/1".into());
    session.push_additional(sample_match("https://cdn.example/subs/en.vtt"));
    session.push_script_base64("NDIA".into());
    session.push_intercept(sample_match("https://cdn.example/master.m3u8"), now);

    assert!(matches!(
        session.advance(now),
        ResolveStep::EmitEvent {
            seq: 0,
            event: ResolveEvent::Request {
                matched_intercept: false,
                ..
            }
        }
    ));
    // Must wait while seq 0 is in flight.
    assert_eq!(session.advance(now), ResolveStep::Wait);

    // Sidecar replies Stop to additional match -> finishes immediately without emitting seq 1.
    session.on_reply(0, ResolveReply::Stop);
    assert!(matches!(
        session.advance(now),
        ResolveStep::Finish(ResolveOutcome::Done {
            user_agent: Some(ua),
            fixed: Some(_),
        }) if ua == "Browser/1"
    ));
}

#[test]
fn session_finishes_on_intercept_after_continue_reply_or_timeout() {
    let now = Instant::now();
    let mut session = ResolveSessionState::new(now, Duration::from_secs(10));
    session.push_intercept(sample_match("https://cdn.example/master.m3u8"), now);

    assert!(matches!(
        session.advance(now),
        ResolveStep::EmitEvent {
            seq: 0,
            event: ResolveEvent::Request {
                matched_intercept: true,
                ..
            }
        }
    ));
    session.on_reply(0, ResolveReply::Continue);
    assert!(matches!(
        session.advance(now),
        ResolveStep::Finish(ResolveOutcome::Done { fixed: Some(_), .. })
    ));

    // Timeout while awaiting reply also finishes cleanly.
    let mut timed = ResolveSessionState::new(now, Duration::from_millis(50));
    assert_eq!(timed.advance(now), ResolveStep::Wait);
    assert!(matches!(
        timed.advance(now + Duration::from_millis(60)),
        ResolveStep::Finish(ResolveOutcome::Done { fixed: None, .. })
    ));
}

#[test]
fn race_concurrent_producers_and_consumer_preserve_monotonic_seq_and_clean_stop() {
    let now = Instant::now();
    let state = Arc::new(Mutex::new(ResolveSessionState::new(
        now,
        Duration::from_secs(5),
    )));
    let mut threads = Vec::new();
    for worker in 0..4 {
        let shared = Arc::clone(&state);
        threads.push(thread::spawn(move || {
            for idx in 0..40 {
                let mut guard = shared.lock().expect("lock");
                if worker == 3 && idx == 20 {
                    guard.push_intercept(sample_match("https://cdn.example/final.m3u8"), now);
                } else {
                    guard.push_additional(sample_match(&format!(
                        "https://cdn.example/part-{worker}-{idx}.vtt"
                    )));
                }
            }
        }));
    }
    let consumer_state = Arc::clone(&state);
    let consumer = thread::spawn(move || drain_concurrent_session(&consumer_state, now));
    for handle in threads {
        handle.join().expect("producer");
    }
    let (seqs, finished) = consumer.join().expect("consumer");
    assert!(finished, "session must reach Finish");
    for (idx, seq) in seqs.iter().enumerate() {
        assert_eq!(*seq, idx, "event sequence must be strictly monotonic");
    }
}

fn drain_concurrent_session(
    state: &Arc<Mutex<ResolveSessionState>>,
    start: Instant,
) -> (Vec<usize>, bool) {
    let mut seqs = Vec::new();
    for step in 0..2_000 {
        let now = start + Duration::from_millis(step * 5);
        let action = {
            let mut guard = state.lock().expect("lock");
            guard.advance(now)
        };
        match action {
            ResolveStep::EmitEvent { seq, event } => {
                seqs.push(seq);
                let reply = match event {
                    ResolveEvent::Request {
                        matched_intercept: true,
                        ..
                    } => ResolveReply::Stop,
                    _ => ResolveReply::Continue,
                };
                state.lock().expect("lock").on_reply(seq, reply);
            }
            ResolveStep::Finish(_) => return (seqs, true),
            ResolveStep::Wait => thread::yield_now(),
        }
    }
    (seqs, false)
}

/// Pages with and without a pass come, finish and are given up on many threads at once: every one that
/// was not given up opens once, and never more at a time than the limit.
#[test]
fn race_every_waiting_page_opens_once_within_the_limit() {
    let queue = Arc::new(Mutex::new(ResolveQueue::default()));
    let workers: Vec<_> = (0..6)
        .map(|worker| {
            let queue = Arc::clone(&queue);
            thread::spawn(move || {
                let (mut opened, mut given_up) = (Vec::new(), 0);
                for idx in 0..200 {
                    let id = format!("{worker}-{idx}");
                    let mut held = queue.lock().expect("lock");
                    held.enqueue(if idx % 3 == 0 {
                        passed_page(&id)
                    } else {
                        page(&id)
                    });
                    given_up +=
                        usize::from(idx % 5 == 0 && held.cancel(&id) == CancelState::WasQueued);
                    opened.extend(open(&mut held, worker % 2, 4));
                    assert!(held.active_count() <= 2);
                    drop(held);
                    for id in opened.iter().rev().take(2) {
                        queue.lock().expect("lock").finish(id);
                    }
                }
                (opened, given_up)
            })
        })
        .collect();
    let (mut opened, mut given_up) = (Vec::new(), 0);
    for worker in workers {
        let (some, gone) = worker.join().expect("worker");
        opened.extend(some);
        given_up += gone;
    }
    let mut queue = queue.lock().expect("lock");
    while queue.has_work() {
        for id in open(&mut queue, 0, 4) {
            queue.finish(&id);
            opened.push(id);
        }
    }
    let all = opened.len();
    opened.sort();
    opened.dedup();
    assert_eq!(opened.len(), all, "a page opened twice");
    assert_eq!(all + given_up, 1_200);
}

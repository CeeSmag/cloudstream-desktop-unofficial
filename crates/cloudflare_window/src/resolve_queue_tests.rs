use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use cloudflare_bridge::{MatchedUrl, ResolveEvent, ResolveOutcome, ResolveReply};

use super::*;

fn sample_match(url: &str) -> MatchedUrl {
    MatchedUrl {
        url: url.into(),
        method: "GET".into(),
        headers: Vec::new(),
    }
}

#[test]
fn queue_shares_window_budget_fifo() {
    let mut queue = ResolveQueue::default();
    assert!(queue.enqueue("r1".into()));
    assert!(!queue.enqueue("r1".into()));
    assert!(queue.enqueue("r2".into()));

    // 1 site window live, max_windows = 2 -> only 1 resolve slot free.
    assert_eq!(queue.take_ready(1, 2), vec!["r1".to_owned()]);
    assert_eq!(queue.active_count(), 1);
    assert!(queue.take_ready(1, 2).is_empty());

    queue.finish("r1");
    assert_eq!(queue.take_ready(1, 2), vec!["r2".to_owned()]);
}

#[test]
fn queue_caps_concurrent_resolves_even_on_large_window_budgets() {
    let mut queue = ResolveQueue::default();
    for id in ["r1", "r2", "r3", "r4"] {
        assert!(queue.enqueue(id.into()));
    }
    // High-end budget (8 windows), 0 active site windows -> still capped at 2 concurrent resolves.
    assert_eq!(
        queue.take_ready(0, 8),
        vec!["r1".to_owned(), "r2".to_owned()]
    );
    assert!(queue.take_ready(0, 8).is_empty());

    // Low-end budget (2 windows), 0 active site windows -> capped at 1 concurrent resolve.
    let mut low = ResolveQueue::default();
    low.enqueue("a".into());
    low.enqueue("b".into());
    assert_eq!(low.take_ready(0, 2), vec!["a".to_owned()]);
    assert!(low.take_ready(0, 2).is_empty());
}

#[test]
fn queue_cancel_handles_queued_active_and_unknown_ids() {
    let mut queue = ResolveQueue::default();
    assert!(queue.enqueue("r1".into()));
    assert!(queue.enqueue("r2".into()));
    assert_eq!(queue.take_ready(0, 1), vec!["r1".to_owned()]);

    assert_eq!(queue.cancel("r2"), CancelState::WasQueued);
    assert_eq!(queue.cancel("r2"), CancelState::Unknown);
    assert_eq!(queue.cancel("r1"), CancelState::WasActive);
    assert!(!queue.has_work());
}

#[test]
fn session_emits_events_in_strict_order_and_stops_on_reply() {
    let now = Instant::now();
    let mut session = ResolveSessionState::new(now + Duration::from_secs(10));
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
    let mut session = ResolveSessionState::new(now + Duration::from_secs(10));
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
    let mut timed = ResolveSessionState::new(now + Duration::from_millis(50));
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
        now + Duration::from_secs(5),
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

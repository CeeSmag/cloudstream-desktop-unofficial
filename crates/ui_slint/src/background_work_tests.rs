//! Results wake the UI: once for many, again after each pick-up, and never lost.

use std::sync::atomic::AtomicUsize;
use std::time::Duration;

use super::*;

fn notice(event: &UiEvent) -> String {
    match event {
        UiEvent::Notice(text) => text.clone(),
        other => panic!("unexpected event {other:?}"),
    }
}

#[test]
fn many_results_wake_the_ui_once_until_it_picks_them_up() {
    let wakes = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&wakes);
    let pump = EventPump::new(move || {
        counted.fetch_add(1, Ordering::SeqCst);
        true
    });
    let sender = pump.sender();
    for index in 0..5 {
        sender.notice(index.to_string());
    }
    assert_eq!(wakes.load(Ordering::SeqCst), 1);
    assert_eq!(pump.drain().len(), 5);
    sender.notice("later");
    assert_eq!(wakes.load(Ordering::SeqCst), 2);
}

#[test]
fn a_wake_that_could_not_be_sent_is_tried_again_with_the_next_result() {
    let tries = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&tries);
    let pump = EventPump::new(move || {
        counted.fetch_add(1, Ordering::SeqCst);
        false
    });
    pump.sender().notice("one");
    pump.sender().notice("two");
    assert_eq!(tries.load(Ordering::SeqCst), 2);
    assert_eq!(pump.drain().len(), 2, "the regular tick finds them");
}

#[test]
fn a_result_right_after_the_reading_wakes_the_ui_again() {
    let wakes = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&wakes);
    let pump = EventPump::new(move || {
        counted.fetch_add(1, Ordering::SeqCst);
        true
    });
    let sender = pump.sender();
    sender.notice("first");
    pump.waker.pick_up(|| {
        assert_eq!(pump.rx.try_iter().count(), 1);
        // The UI thread has read everything but is not done picking up.
        sender.notice("late");
    });
    assert_eq!(wakes.load(Ordering::SeqCst), 2);
}

#[test]
fn race_no_result_waits_without_a_wake() {
    const SENDERS: usize = 4;
    const EACH: usize = 5_000;
    let (wake, woken) = mpsc::channel();
    let pump = EventPump::new(move || wake.send(()).is_ok());
    let workers: Vec<_> = (0..SENDERS)
        .map(|worker| {
            let sender = pump.sender();
            thread::spawn(move || {
                for index in 0..EACH {
                    sender.notice(format!("{worker} {index}"));
                }
            })
        })
        .collect();
    // The UI thread picks results up only when woken: a lost wake leaves some behind for good.
    let mut seen = [0; SENDERS];
    while seen.iter().sum::<usize>() < SENDERS * EACH {
        woken
            .recv_timeout(Duration::from_secs(5))
            .expect("results are waiting, but nothing woke the UI");
        for event in pump.drain() {
            let text = notice(&event);
            let (worker, index) = text.split_once(' ').expect("worker and index");
            let worker: usize = worker.parse().expect("number");
            assert_eq!(index, seen[worker].to_string(), "each sender's order");
            seen[worker] += 1;
        }
    }
    for worker in workers {
        worker.join().expect("sender");
    }
}

/// News that has its own channel (site checks) shares the wake. The UI must pick results up
/// first, which is what lets the next wake through, and read the other channel after that.
///
/// Each round ends with the last piece of news, the only one no later wake would uncover.
#[test]
fn race_news_from_another_channel_is_never_left_behind() {
    const SENDERS: usize = 3;
    const ROUNDS: usize = 20_000;
    let (wake, woken) = mpsc::channel();
    let pump = EventPump::new(move || wake.send(()).is_ok());
    let (news, waiting) = mpsc::channel();
    // Each sender starts its next round when told to, and ends when this test does.
    let (starts, workers): (Vec<_>, Vec<_>) = (0..SENDERS)
        .map(|_| {
            let (sender, news) = (pump.sender(), news.clone());
            let (start, started) = mpsc::channel::<()>();
            let worker = thread::spawn(move || {
                while started.recv().is_ok() {
                    news.send(()).expect("the UI listens");
                    sender.wake();
                }
            });
            (start, worker)
        })
        .unzip();
    for round in 0..ROUNDS {
        for start in &starts {
            start.send(()).expect("the sender waits");
        }
        let mut seen = 0;
        while seen < SENDERS {
            woken
                .recv_timeout(Duration::from_secs(5))
                .unwrap_or_else(|_| {
                    panic!("round {round}: news is waiting, but nothing woke the UI")
                });
            assert!(pump.drain().is_empty());
            seen += waiting.try_iter().count();
        }
    }
    drop(starts);
    for worker in workers {
        worker.join().expect("sender");
    }
}

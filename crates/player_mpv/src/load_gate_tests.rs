use std::sync::Arc;

use super::*;

type Opened = Arc<Mutex<Vec<String>>>;

fn gate(is_open: bool) -> (LoadGate, Opened) {
    let opened = Opened::default();
    let log = Arc::clone(&opened);
    let load = Box::new(move |url: &str| {
        log.lock().expect("lock").push(url.to_owned());
        Ok(())
    });
    (LoadGate::new(is_open, load), opened)
}

fn opened(log: &Opened) -> Vec<String> {
    log.lock().expect("lock").clone()
}

#[test]
fn an_open_gate_lets_every_stream_through() {
    let (gate, log) = gate(true);
    gate.load("a").expect("loads");
    gate.load("b").expect("loads");
    assert_eq!(opened(&log), ["a", "b"]);
    gate.open().expect("opens");
    assert_eq!(opened(&log), ["a", "b"], "nothing waited");
}

#[test]
fn a_stream_waits_for_the_output_and_only_the_last_one_is_opened() {
    let (gate, log) = gate(false);
    gate.load("a").expect("waits");
    gate.load("b").expect("waits");
    assert!(opened(&log).is_empty());
    gate.open().expect("opens");
    gate.open().expect("opens");
    assert_eq!(opened(&log), ["b"], "once");
}

#[test]
fn a_stopped_player_opens_nothing_when_the_output_arrives() {
    let (gate, log) = gate(false);
    gate.load("a").expect("waits");
    gate.forget();
    gate.open().expect("opens");
    assert!(opened(&log).is_empty());
}

#[test]
fn a_stream_is_opened_again_when_its_output_is_replaced() {
    let (gate, log) = gate(true);
    assert!(!gate.close_and_reopen_later(), "nothing plays");
    gate.open().expect("opens");
    gate.load("a").expect("loads");
    assert!(gate.close_and_reopen_later());
    gate.open().expect("opens");
    assert_eq!(opened(&log), ["a", "a"]);
}

#[test]
fn a_closed_gate_does_not_reopen_what_already_played() {
    let (gate, log) = gate(true);
    gate.load("a").expect("loads");
    gate.close();
    gate.open().expect("opens");
    assert_eq!(opened(&log), ["a"]);
}

/// Race test: streams are asked for while the output comes and goes. The last stream mpv is told
/// to open is always the last one asked for.
#[test]
fn the_last_stream_asked_for_wins_whatever_the_output_does_meanwhile() {
    for _ in 0..200 {
        let (gate, log) = gate(false);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                for number in 0..20 {
                    gate.load(&number.to_string()).expect("loads");
                }
            });
            scope.spawn(|| {
                for _ in 0..20 {
                    gate.open().expect("opens");
                    gate.close();
                }
            });
        });
        gate.open().expect("opens");
        assert_eq!(opened(&log).last().map(String::as_str), Some("19"));
    }
}

/// Race test: a second stream is asked for while the first is being handed to mpv. mpv gets them in
/// the order they were asked for, so the one it plays is the one the gate remembers.
#[test]
fn a_stream_asked_for_during_a_hand_over_comes_after_it() {
    let opened = Opened::default();
    let (handing_over, is_handing_over) = std::sync::mpsc::channel();
    let (log, handing_over) = (Arc::clone(&opened), Mutex::new(handing_over));
    let load = Box::new(move |url: &str| {
        if url == "first" {
            handing_over.lock().expect("lock").send(()).expect("told");
            // Long enough for the second stream to overtake it, if anything let it.
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        log.lock().expect("lock").push(url.to_owned());
        Ok(())
    });
    let gate = LoadGate::new(true, load);
    std::thread::scope(|scope| {
        scope.spawn(|| gate.load("first").expect("loads"));
        is_handing_over.recv().expect("the first one started");
        gate.load("second").expect("loads");
    });
    assert_eq!(*opened.lock().expect("lock"), ["first", "second"]);
}

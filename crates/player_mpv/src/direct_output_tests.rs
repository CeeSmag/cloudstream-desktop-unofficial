use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;

fn output() -> (Arc<DirectOutput>, Arc<AtomicUsize>) {
    let given_up = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&given_up);
    let output = DirectOutput::new(
        Arc::default(),
        Box::new(move || {
            count.fetch_add(1, Ordering::SeqCst);
        }),
    );
    (Arc::new(output), given_up)
}

#[test]
fn the_address_is_read_only_when_there_is_a_surface() {
    assert_eq!(
        surface_address(Some("1881162590448")),
        Some(1_881_162_590_448)
    );
    for none in [None, Some("0"), Some(""), Some("-5"), Some("no")] {
        assert_eq!(surface_address(none), None, "{none:?}");
    }
}

#[test]
fn a_surface_that_arrives_after_a_while_is_used() {
    let (output, given_up) = output();
    let asked = AtomicUsize::new(0);
    let ask = || (asked.fetch_add(1, Ordering::SeqCst) == 3).then_some(64);
    output.wait_for_surface(ask, Duration::from_secs(5));
    assert_eq!(*output.lock(), Surface::Ready(64));
    assert!(output.is_in_use());
    assert_eq!(given_up.load(Ordering::SeqCst), 0);
}

#[test]
fn no_surface_in_time_moves_to_the_other_output_once() {
    let (output, given_up) = output();
    output.wait_for_surface(|| None, Duration::ZERO);
    output.give_up("again");
    assert!(!output.is_in_use());
    assert!(output.surface().is_none());
    assert_eq!(given_up.load(Ordering::SeqCst), 1);
}

#[test]
fn a_closing_player_stops_the_waiting_without_changing_the_output() {
    let (output, given_up) = output();
    let ask = || {
        output.close();
        Some(64)
    };
    output.wait_for_surface(ask, Duration::from_secs(5));
    assert!(!output.is_in_use(), "a late surface is not handed out");
    output.wait_for_surface(|| None, Duration::from_secs(5));
    output.give_up("too late");
    assert_eq!(given_up.load(Ordering::SeqCst), 0);
}

/// Race test: the surface arrives while two threads give the output up. It is given up exactly
/// once and never handed out afterwards.
#[test]
fn giving_up_while_the_surface_arrives_happens_once_and_is_final() {
    for _ in 0..300 {
        let (output, given_up) = output();
        std::thread::scope(|scope| {
            scope.spawn(|| output.wait_for_surface(|| Some(64), Duration::from_secs(5)));
            for _ in 0..2 {
                scope.spawn(|| output.give_up("the log says so"));
            }
        });
        assert_eq!(*output.lock(), Surface::GivenUp);
        assert_eq!(given_up.load(Ordering::SeqCst), 1);
    }
}

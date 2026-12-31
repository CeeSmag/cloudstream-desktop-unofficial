//! Waiting for the reply to one call, and the "hold" that lets a call outlive its timeout while the
//! viewer is busy with something the call is waiting for (a Cloudflare verification window).

use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use extension_api::GatewayError;
use serde_json::Value;

use crate::rpc_message::parse_reply;

/// A time before which calls in flight are not given up on, on top of their own timeout.
///
/// Whoever is working for the call (the verification window) keeps pushing it a little way ahead
/// while it works; when it stops, the call's own timeout applies again within seconds.
#[derive(Debug, Default)]
pub(crate) struct DeadlineHold {
    until: Mutex<Option<Instant>>,
}

impl DeadlineHold {
    /// Lets calls in flight run until at least `extra` from now.
    pub(crate) fn extend(&self, extra: Duration) {
        let candidate = Instant::now() + extra;
        let mut until = self.until.lock().unwrap_or_else(PoisonError::into_inner);
        if until.is_none_or(|current| candidate > current) {
            *until = Some(candidate);
        }
    }

    fn latest(&self) -> Option<Instant> {
        *self.until.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// One request in flight.
pub(crate) struct PendingCall<'a> {
    pub id: u64,
    pub method: &'a str,
    pub timeout: Duration,
    pub hold: &'a DeadlineHold,
}

/// Waits for the reply with `call.id`; replies to other calls are stale and skipped.
pub(crate) fn await_reply(
    replies: &Receiver<String>,
    call: &PendingCall<'_>,
) -> Result<Value, GatewayError> {
    let own_deadline = Instant::now() + call.timeout;
    loop {
        let deadline = call
            .hold
            .latest()
            .map_or(own_deadline, |held| held.max(own_deadline));
        match replies.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(line) => match parse_reply(&line) {
                Ok(reply) if reply.id == Some(call.id) => return reply.into_value(),
                Ok(stale) => {
                    tracing::warn!(expected = call.id, got = ?stale.id, "ignoring stale reply")
                }
                Err(error) => tracing::warn!(%error, "ignoring unreadable sidecar line"),
            },
            // The hold may have been pushed ahead while this waited: look again before giving up.
            Err(RecvTimeoutError::Timeout)
                if Instant::now() < held_deadline(call, own_deadline) => {}
            Err(RecvTimeoutError::Timeout) => {
                return Err(GatewayError::Timeout {
                    method: call.method.to_owned(),
                    seconds: call.timeout.as_secs(),
                })
            }
            Err(RecvTimeoutError::Disconnected) => {
                return Err(GatewayError::Transport(
                    "sidecar exited unexpectedly".to_owned(),
                ))
            }
        }
    }
}

fn held_deadline(call: &PendingCall<'_>, own_deadline: Instant) -> Instant {
    call.hold
        .latest()
        .map_or(own_deadline, |held| held.max(own_deadline))
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::sync::Arc;

    use serde_json::json;

    use super::*;

    fn call(hold: &DeadlineHold, timeout_ms: u64) -> PendingCall<'_> {
        PendingCall {
            id: 7,
            method: "main_page",
            timeout: Duration::from_millis(timeout_ms),
            hold,
        }
    }

    fn reply_line(id: u64) -> String {
        json!({"id": id, "result": "done"}).to_string()
    }

    #[test]
    fn the_reply_to_the_call_is_returned_and_other_replies_are_skipped() {
        let (sender, replies) = mpsc::channel();
        sender.send(reply_line(3)).expect("stale");
        sender.send("not json".to_owned()).expect("garbage");
        sender.send(reply_line(7)).expect("reply");
        let hold = DeadlineHold::default();
        let value = await_reply(&replies, &call(&hold, 500)).expect("reply");
        assert_eq!(value, json!("done"));
    }

    #[test]
    fn without_a_reply_the_call_times_out() {
        let (_sender, replies) = mpsc::channel::<String>();
        let hold = DeadlineHold::default();
        let started = Instant::now();
        let error = await_reply(&replies, &call(&hold, 80)).expect_err("timeout");
        assert!(matches!(error, GatewayError::Timeout { .. }), "{error:?}");
        assert!(started.elapsed() >= Duration::from_millis(80));
    }

    #[test]
    fn a_closed_channel_means_the_sidecar_died() {
        let (sender, replies) = mpsc::channel::<String>();
        drop(sender);
        let hold = DeadlineHold::default();
        let error = await_reply(&replies, &call(&hold, 500)).expect_err("gone");
        assert!(matches!(error, GatewayError::Transport(_)), "{error:?}");
    }

    /// Pushes the hold ahead while a call waits, as the verification window does, then sends the reply.
    /// Says whether every push came before the time had run out. On a busy PC a thread can sleep much
    /// longer than it asked to, and then the call is right to give up.
    fn hold_then_reply(
        hold: &DeadlineHold,
        own_deadline: Instant,
        sender: &mpsc::Sender<String>,
    ) -> bool {
        let mut is_in_time = true;
        for held_for in [60, 60, 60, 60, 60, 60, 60, 60_000] {
            let runs_out = held_deadline(&call(hold, 0), own_deadline);
            hold.extend(Duration::from_millis(held_for));
            is_in_time &= Instant::now() < runs_out;
            std::thread::sleep(Duration::from_millis(20));
        }
        sender.send(reply_line(7)).expect("reply");
        is_in_time
    }

    /// The hold is pushed ahead while the call waits (a verification window is open); the reply comes
    /// long after the call's own timeout and must still be received. Run many times so every
    /// interleaving of "extend" and "time runs out" is met.
    #[test]
    fn a_held_call_outlives_its_timeout_and_gets_its_reply() {
        let mut held_calls = 0;
        for _ in 0..100 {
            let hold = Arc::new(DeadlineHold::default());
            let (sender, replies) = mpsc::channel();
            let helper_hold = Arc::clone(&hold);
            let own_deadline = Instant::now() + Duration::from_millis(30);
            let helper =
                std::thread::spawn(move || hold_then_reply(&helper_hold, own_deadline, &sender));
            let reply = await_reply(&replies, &call(&hold, 30));
            if helper.join().expect("helper") {
                assert_eq!(reply.expect("held call"), json!("done"));
                held_calls += 1;
            }
            if held_calls == 20 {
                return;
            }
        }
        panic!("the PC was too busy: only {held_calls} of 100 calls were held in time");
    }

    #[test]
    fn when_the_hold_stops_the_call_times_out_soon_after() {
        let hold = DeadlineHold::default();
        hold.extend(Duration::from_millis(100));
        let (_sender, replies) = mpsc::channel::<String>();
        let started = Instant::now();
        let error = await_reply(&replies, &call(&hold, 10)).expect_err("timeout");
        assert!(matches!(error, GatewayError::Timeout { .. }));
        let waited = started.elapsed();
        assert!(
            waited >= Duration::from_millis(100) && waited < Duration::from_millis(600),
            "{waited:?}"
        );
    }

    #[test]
    fn an_earlier_extension_never_shortens_a_later_one() {
        let hold = DeadlineHold::default();
        hold.extend(Duration::from_millis(500));
        let later = hold.latest().expect("set");
        hold.extend(Duration::from_millis(10));
        assert_eq!(hold.latest(), Some(later));
    }
}

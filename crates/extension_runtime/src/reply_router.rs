//! Hands each reply line of a sidecar to the call waiting for it, so several calls can share one
//! sidecar: the sidecar answers in the order calls finish, not in the order they were sent.

use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Mutex, MutexGuard, PoisonError};

use extension_api::GatewayError;
use serde::Deserialize;

/// Where the stdout reader puts each reply line; `false` means nobody listens any more.
pub(crate) trait ReplySink {
    fn deliver(&self, line: String) -> bool;
}

impl ReplySink for Sender<String> {
    fn deliver(&self, line: String) -> bool {
        self.send(line).is_ok()
    }
}

/// The calls waiting on one sidecar, by request id.
#[derive(Debug, Default)]
pub(crate) struct ReplyRouter {
    state: Mutex<RouterState>,
}

#[derive(Debug, Default)]
struct RouterState {
    waiters: HashMap<u64, Sender<String>>,
    /// The sidecar's output ended: no reply will come any more.
    closed: bool,
}

/// Only the id of a reply line, read before the line goes to its call.
#[derive(Deserialize)]
struct ReplyId {
    id: Option<u64>,
}

impl ReplyRouter {
    /// Waits for the reply to `id`; the receiver closes when the sidecar's output ends.
    ///
    /// Registered before the request is written, so a reply can never arrive before its waiter.
    pub(crate) fn expect(&self, id: u64) -> Result<Receiver<String>, GatewayError> {
        let mut state = self.lock();
        if state.closed {
            return Err(GatewayError::Transport(
                "sidecar exited unexpectedly".to_owned(),
            ));
        }
        let (sender, receiver) = mpsc::channel();
        state.waiters.insert(id, sender);
        Ok(receiver)
    }

    /// The call `id` stopped waiting (it timed out or could not be sent): a late reply is dropped.
    pub(crate) fn forget(&self, id: u64) {
        self.lock().waiters.remove(&id);
    }

    /// The sidecar's output ended: every waiting call hears it now, and later ones at once.
    pub(crate) fn close(&self) {
        let mut state = self.lock();
        state.closed = true;
        let waiting = state.waiters.len();
        state.waiters.clear();
        if waiting > 0 {
            tracing::debug!(waiting, "sidecar output ended under calls in progress");
        }
    }

    /// Calls waiting for a reply.
    #[cfg(test)]
    pub(crate) fn waiting(&self) -> usize {
        self.lock().waiters.len()
    }

    fn lock(&self) -> MutexGuard<'_, RouterState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl ReplySink for ReplyRouter {
    fn deliver(&self, line: String) -> bool {
        let id = match serde_json::from_str::<ReplyId>(&line) {
            Ok(ReplyId { id: Some(id) }) => id,
            Ok(ReplyId { id: None }) => {
                tracing::warn!("the sidecar answered a request it could not read");
                return true;
            }
            Err(error) => {
                tracing::warn!(%error, "ignoring unreadable sidecar line");
                return true;
            }
        };
        let waiter = self.lock().waiters.remove(&id);
        match waiter {
            // The receiver may be gone if the call gave up a moment ago; that reply is late.
            Some(sender) => drop(sender.send(line)),
            None => tracing::debug!(id, "late reply to a call that gave up"),
        }
        true
    }
}

#[cfg(test)]
#[path = "reply_router_tests.rs"]
mod tests;

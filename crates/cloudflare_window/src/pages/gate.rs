//! Whether the plugin and a loaded page may talk to each other, which is known only once the
//! browser said where the page came from.

use std::cell::{Cell, RefCell};

use serde::Deserialize;
use serde_json::Value;

/// More calls than this during one check are not kept: a page may call as often as it likes.
const MOST_HELD: usize = 100;

/// Whether the plugin may look into the page that is loaded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Trust {
    /// The browser has not said yet where the page came from.
    Unknown,
    /// From the internet, or the plugin's own.
    Open,
    /// From the viewer's own network.
    Barred,
}

/// A call of one of the plugin's objects, as `tab::EXPOSE` sends it.
#[derive(Debug, Deserialize)]
pub(super) struct PageCall {
    pub(super) object: String,
    pub(super) method: String,
    pub(super) arguments: Vec<Value>,
}

/// The trust in the page, and what it called while that was still open. Pages often call as their
/// very first act, for example to hand over a token.
pub(super) struct Gate {
    trust: Cell<Trust>,
    held: RefCell<Vec<PageCall>>,
}

impl Gate {
    pub(super) fn open() -> Self {
        Self {
            trust: Cell::new(Trust::Open),
            held: RefCell::default(),
        }
    }

    pub(super) fn trust(&self) -> Trust {
        self.trust.get()
    }

    /// Another page is on its way.
    pub(super) fn begin(&self, trust: Trust) {
        self.held.take();
        self.trust.set(trust);
    }

    /// The page may be trusted. Returns the calls it made before that was known.
    pub(super) fn let_in(&self) -> Vec<PageCall> {
        self.trust.set(Trust::Open);
        self.held.take()
    }

    pub(super) fn bar(&self) {
        self.begin(Trust::Barred);
    }

    /// The call if the plugin may have it now; otherwise it waits or is forgotten.
    pub(super) fn pass(&self, call: PageCall) -> Option<PageCall> {
        match self.trust.get() {
            Trust::Open => Some(call),
            Trust::Barred => None,
            Trust::Unknown => {
                let mut held = self.held.borrow_mut();
                if held.len() < MOST_HELD {
                    held.push(call);
                }
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(method: &str) -> PageCall {
        PageCall {
            object: "Android".to_owned(),
            method: method.to_owned(),
            arguments: Vec::new(),
        }
    }

    fn names(calls: Vec<PageCall>) -> Vec<String> {
        calls.into_iter().map(|call| call.method).collect()
    }

    #[test]
    fn calls_of_a_page_that_is_still_checked_are_kept_in_order() {
        let gate = Gate::open();
        gate.begin(Trust::Unknown);
        assert!(gate.pass(call("one")).is_none());
        assert!(gate.pass(call("two")).is_none());
        assert_eq!(names(gate.let_in()), ["one", "two"]);
        assert!(gate.let_in().is_empty());
        assert!(gate.pass(call("three")).is_some());
    }

    #[test]
    fn a_page_from_the_own_network_never_reaches_the_plugin() {
        let gate = Gate::open();
        gate.begin(Trust::Unknown);
        assert!(gate.pass(call("early")).is_none());
        gate.bar();
        assert!(gate.pass(call("late")).is_none());
        gate.begin(Trust::Unknown);
        assert!(
            gate.let_in().is_empty(),
            "the next page answers for its own"
        );
    }

    #[test]
    fn a_page_cannot_fill_the_memory() {
        let gate = Gate::open();
        gate.begin(Trust::Unknown);
        for _ in 0..MOST_HELD * 2 {
            assert!(gate.pass(call("again")).is_none());
        }
        assert_eq!(gate.let_in().len(), MOST_HELD);
    }
}

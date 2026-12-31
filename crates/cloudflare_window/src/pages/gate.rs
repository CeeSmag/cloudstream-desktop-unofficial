//! Whether the plugin and a page may talk to each other, which is known only once the browser said
//! where the page came from.
//!
//! The gate closes when another page is asked for or starts to come, and opens when that page is
//! known not to be from the viewer's own network. A page nothing was said about stays shut out. What
//! a page says while the gate is closed waits; scripts are not handed to the browser meanwhile,
//! because it keeps one that comes while a page is on its way and runs it in the new page.

use std::cell::{Cell, RefCell};

use core_model::PageEvent;

/// More calls than this during one check are not kept: a page may call as often as it likes.
const MOST_HELD: usize = 100;

/// Whether the plugin may look into a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Trust {
    /// The browser has not said yet where the page came from.
    Unknown,
    /// From the internet, or the plugin's own.
    Open,
    /// From the viewer's own network, or from nobody knows where.
    Barred,
}

/// A script that was handed to the browser.
#[derive(Debug, Clone, Copy)]
#[must_use = "the gate counts the scripts that are out"]
pub(super) struct ScriptOut {
    bars: u64,
}

/// The browser showed a page without ever saying where it came from.
#[derive(Debug, PartialEq)]
pub(super) struct Untold;

pub(super) struct Gate {
    /// The trust in the page that comes, else in the one in the view.
    page: Cell<Trust>,
    /// In the page in the view while another one is on its way.
    shown: Cell<Trust>,
    /// The browser's number for the page on its way into the view.
    coming: Cell<Option<u64>>,
    /// The browser's number for the page in the view.
    in_view: Cell<Option<u64>>,
    /// The app asked for a page and the browser has not started on it: the ask's number.
    asked: Cell<Option<u64>>,
    asks: Cell<u64>,
    /// What pages said while the gate was closed.
    held: RefCell<Vec<PageEvent>>,
    /// Scripts the browser has not answered.
    scripts: Cell<u32>,
    /// How many pages were shut out.
    bars: Cell<u64>,
}

impl Gate {
    pub(super) fn open() -> Self {
        Self {
            page: Cell::new(Trust::Open),
            shown: Cell::new(Trust::Open),
            coming: Cell::new(None),
            in_view: Cell::new(None),
            asked: Cell::new(None),
            asks: Cell::new(0),
            held: RefCell::default(),
            scripts: Cell::new(0),
            bars: Cell::new(0),
        }
    }

    /// Whether something may pass now. Nobody knows whom a page that is only asked for will be from.
    pub(super) fn trust(&self) -> Trust {
        if self.is_asked_for_another() {
            Trust::Unknown
        } else {
            self.page.get()
        }
    }

    /// The app is about to ask the browser for another page. Returns the ask's number.
    pub(super) fn ask(&self) -> u64 {
        let ask = self.asks.get().wrapping_add(1);
        self.asks.set(ask);
        self.asked.set(Some(ask));
        ask
    }

    /// The app asked for another page and the browser has not started on it.
    pub(super) fn is_asked_for_another(&self) -> bool {
        self.asked.get().is_some()
    }

    /// The browser did what it was asked for, and no page came of it: a place in the same page, or
    /// no page to go back to. Returns what was said meanwhile; `None` if a page did come, or the app
    /// has asked for another one since.
    pub(super) fn led_nowhere(&self, ask: u64) -> Option<Vec<PageEvent>> {
        if self.asked.get() != Some(ask) {
            return None;
        }
        self.asked.set(None);
        Some(self.release())
    }

    /// The browser starts on a page, or follows a redirect of it.
    pub(super) fn begin(&self, page: u64, trust: Trust) {
        self.asked.set(None);
        if self.coming.get().is_none() {
            if self.page.get() == Trust::Unknown {
                // Nobody will say any more where the page in the view was from.
                self.held.take();
                self.page.set(Trust::Barred);
            }
            self.shown.set(self.page.get());
        }
        self.coming.set(Some(page));
        self.page.set(trust);
    }

    /// The page may be trusted. Returns what was said before that was known.
    pub(super) fn let_in(&self) -> Vec<PageEvent> {
        if self.page.get() == Trust::Unknown {
            self.page.set(Trust::Open);
        }
        self.release()
    }

    /// What was kept, if it may be told now.
    fn release(&self) -> Vec<PageEvent> {
        if self.trust() == Trust::Open {
            self.held.take()
        } else {
            Vec::new()
        }
    }

    /// The page is from the viewer's own network. Nothing is heard any more until another page is
    /// let in, whichever is in the view until then.
    pub(super) fn bar(&self) {
        self.bars.set(self.bars.get().wrapping_add(1));
        self.held.take();
        self.shown.set(Trust::Barred);
        self.page.set(Trust::Barred);
    }

    /// The page is in the view now.
    pub(super) fn shows(&self, page: u64) {
        if self.coming.get() == Some(page) {
            self.coming.set(None);
            self.in_view.set(Some(page));
        }
    }

    /// The browser is done with a page. Without one (a download, or another page took its place) the
    /// view keeps what it had. Returns what was said meanwhile.
    pub(super) fn ended(&self, page: u64, is_browsers_own: bool) -> Result<Vec<PageEvent>, Untold> {
        if self.coming.get() == Some(page) {
            self.coming.set(None);
            self.page.set(self.shown.get());
        } else if self.is_in_view(page) && self.page.get() == Trust::Unknown {
            if !is_browsers_own {
                self.bar();
                return Err(Untold);
            }
            self.page.set(Trust::Open); // no computer answered: the browser says so itself
        }
        Ok(self.release())
    }

    fn is_in_view(&self, page: u64) -> bool {
        self.coming.get().is_none() && self.in_view.get() == Some(page)
    }

    /// Whether the plugin may look into this page, and no other is on its way.
    pub(super) fn is_open(&self, page: u64) -> bool {
        self.is_open_in_the_view() && self.is_in_view(page)
    }

    /// The same, for whichever is in the view.
    pub(super) fn is_open_in_the_view(&self) -> bool {
        self.coming.get().is_none() && self.trust() == Trust::Open
    }

    /// The trust in the page in the view, whatever is on its way.
    fn in_the_view(&self) -> Trust {
        if self.coming.get().is_none() {
            self.page.get()
        } else {
            self.shown.get()
        }
    }

    /// Whether the plugin may know nothing of the page in the view, not even its address.
    pub(super) fn is_shut_out(&self) -> bool {
        self.in_the_view() == Trust::Barred
    }

    /// Whether the plugin may know where the page in the view leads: the address may hold something
    /// of the page.
    pub(super) fn may_lead_on(&self) -> bool {
        self.in_the_view() == Trust::Open
    }

    /// What a page said, if the plugin may have it now; otherwise it waits or is forgotten.
    pub(super) fn hear(&self, said: PageEvent) -> Option<PageEvent> {
        if self.is_shut_out() {
            return None;
        }
        match self.trust() {
            Trust::Open => Some(said),
            Trust::Barred => None,
            Trust::Unknown => {
                self.keep(said);
                None
            }
        }
    }

    /// Tells the plugin only once the page that comes is let in.
    pub(super) fn keep(&self, said: PageEvent) {
        let mut held = self.held.borrow_mut();
        if matches!(said, PageEvent::Title { .. }) {
            // The last one counts, so a page cannot fill the memory with them.
            held.retain(|event| !matches!(event, PageEvent::Title { .. }));
        }
        if held.len() < MOST_HELD || !matches!(said, PageEvent::Called { .. }) {
            held.push(said);
        }
    }

    /// A script goes to the browser.
    pub(super) fn send_script(&self) -> ScriptOut {
        self.scripts.set(self.scripts.get().saturating_add(1));
        ScriptOut {
            bars: self.bars.get(),
        }
    }

    /// The browser answered a script. True when the plugin may have the answer: no page was shut out
    /// since, so none of those that could have given it was from the viewer's own network.
    pub(super) fn script_is_back(&self, script: ScriptOut) -> bool {
        self.scripts.set(self.scripts.get().saturating_sub(1));
        script.bars == self.bars.get()
    }

    /// Whether the browser has no script of the plugin that it could run in the page that comes, and
    /// gets none before that page is judged.
    pub(super) fn is_quiet(&self) -> bool {
        self.scripts.get() == 0 && self.trust() != Trust::Open
    }
}

#[cfg(test)]
#[path = "gate_tests.rs"]
mod tests;

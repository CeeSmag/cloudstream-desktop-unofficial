//! The plugin's scripts in its pages. What a plugin sends after it asked for a page is meant for
//! that page, so it waits until that page is there; it does not hold up what is asked for next.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;

use core_model::PageEvent;

use super::tab::TabCore;

/// A script, and the number the plugin knows it by; 0 when it does not want to know the result.
pub(super) type Script = (u64, String);

/// The scripts of one view, and whether a page is on its way into it.
#[derive(Default)]
pub(super) struct Scripts {
    waiting: RefCell<VecDeque<Script>>,
    /// Pages the browser was asked for and has not taken notice of yet.
    asked: Cell<u32>,
    /// The page the browser started on last, as it counts them.
    latest: Cell<Option<u64>>,
    is_coming: Cell<bool>,
}

impl Scripts {
    pub(super) fn add(&self, script: Script) {
        self.waiting.borrow_mut().push_back(script);
    }

    /// The browser is asked for a page.
    pub(super) fn is_asked(&self) {
        self.asked.set(self.asked.get() + 1);
    }

    /// The browser has heard it. If it did not start on a page by now there is none: the address
    /// was a place in the same page, for example.
    pub(super) fn is_heard(&self) {
        self.asked.set(self.asked.get().saturating_sub(1));
    }

    pub(super) fn starts(&self, page: u64) {
        self.latest.set(Some(page));
        self.is_coming.set(true);
    }

    /// The page is there, or nothing came of it. Another one may have taken its place since.
    pub(super) fn is_there(&self, page: u64) {
        if self.is_latest(page) {
            self.is_coming.set(false);
        }
    }

    pub(super) fn is_latest(&self, page: u64) -> bool {
        self.latest.get() == Some(page)
    }

    /// The next script that may run now.
    pub(super) fn next(&self) -> Option<Script> {
        if self.asked.get() > 0 || self.is_coming.get() {
            return None;
        }
        self.waiting.borrow_mut().pop_front()
    }
}

impl TabCore {
    /// Asks the browser for another page.
    pub(super) fn go(
        self: &Rc<Self>,
        ask: impl FnOnce() -> windows_webview::Result<()>,
    ) -> windows_webview::Result<()> {
        self.scripts.is_asked();
        let asked = ask();
        // The browser does one thing after the other, so with this answer it has heard the wish.
        let core = Rc::clone(self);
        self.call("Page.getNavigationHistory", "{}", move |_| {
            core.scripts.is_heard();
            core.run_scripts();
        });
        asked
    }

    pub(super) fn run_scripts(self: &Rc<Self>) {
        while let Some((call, script)) = self.scripts.next() {
            let core = Rc::clone(self);
            let Some(host) = self.host() else {
                return;
            };
            let asked = host.webview().execute_script(&script, move |result| {
                core.answer(call, result.ok());
            });
            if let Err(error) = asked {
                tracing::warn!(%error, page = self.page, "a plugin's page did not take a script");
                self.answer(call, None);
            }
        }
    }

    fn answer(&self, call: u64, value: Option<String>) {
        if call != 0 {
            self.send(&PageEvent::Evaluated {
                page: self.page,
                call,
                value: value.unwrap_or_else(|| "null".to_owned()),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn script(number: u64) -> Script {
        (number, "1".to_owned())
    }

    #[test]
    fn a_script_waits_for_the_page_that_was_asked_for_before_it() {
        let scripts = Scripts::default();
        scripts.add(script(1));
        assert_eq!(scripts.next(), Some(script(1)));
        scripts.is_asked();
        scripts.add(script(2));
        assert_eq!(scripts.next(), None, "asked for");
        scripts.starts(7);
        scripts.is_heard();
        assert_eq!(scripts.next(), None, "on its way");
        scripts.is_there(7);
        assert_eq!(scripts.next(), Some(script(2)));
        assert_eq!(scripts.next(), None);
    }

    #[test]
    fn a_page_that_another_one_replaced_lets_no_script_go() {
        let scripts = Scripts::default();
        scripts.add(script(1));
        scripts.starts(1);
        scripts.starts(2);
        scripts.is_there(1);
        assert_eq!(scripts.next(), None);
        scripts.is_there(2);
        assert_eq!(scripts.next(), Some(script(1)));
    }

    #[test]
    fn an_address_in_the_same_page_holds_nothing_up() {
        let scripts = Scripts::default();
        scripts.is_asked();
        scripts.is_asked();
        scripts.add(script(1));
        scripts.is_heard();
        assert_eq!(scripts.next(), None, "one more was asked for");
        scripts.is_heard();
        assert_eq!(scripts.next(), Some(script(1)));
    }
}

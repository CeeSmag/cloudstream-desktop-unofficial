//! Which pages come into a plugin's view: those of the viewer's own network do not.
//!
//! A computer at home is told by its address before its page is there, and refused. What the browser
//! kept from an earlier visit has no such word: its page may come only while the browser has no
//! script of the plugin, else the site is asked again. The gate opens or stays shut when the browser
//! names the computer the page once came from, and a page from home that was kept is left at once.

use std::rc::Rc;

use cloudflare_window::resolve_base64;
use windows_webview::WebView;

use super::documents::{forget_answers, when_told, Answer, Source, Waiting};
use super::gate::Trust;
use super::tab::TabCore;
use super::tab_events::report;

pub(super) const FROM_HOME: &str = "The page leads to your own network, which plugins may not see";
pub(super) const UNTOLD: &str = "The browser did not say where this page comes from";

const EMPTY: &str = "about:blank";

impl TabCore {
    /// A document waits: the answer for it is there, or the plugin may bring one itself.
    pub(super) fn document_waits(self: &Rc<Self>, waiting: Waiting) {
        let Some(host) = self.host() else {
            return;
        };
        let page = host.webview();
        let is_page = self.main_frame.borrow().as_ref() == Some(&waiting.frame_id);
        if !waiting.has_answer() {
            return self.bring_own_page(page, &waiting, is_page);
        }
        let source = self.sources.of(&waiting);
        if source == Source::Memory {
            let core = Rc::clone(self);
            when_told(page, move || {
                let source = core.sources.of(&waiting);
                core.judge(source, waiting, is_page);
            });
        } else {
            self.judge(source, waiting, is_page);
        }
    }

    fn judge(&self, source: Source, waiting: Waiting, is_page: bool) {
        let Some(host) = self.host() else {
            return;
        };
        let page = host.webview();
        match source {
            Source::Home if !self.browser.allow_home => {
                self.browser.sites.is_at_home(&waiting.site());
                waiting.refuse(page);
                forget_answers(page);
                if is_page {
                    self.shut_out(FROM_HOME);
                }
            }
            Source::Memory if is_page && waiting.is_a_page() && !self.gate.is_quiet() => {
                tracing::debug!(page = self.page, "a kept page is asked for again");
                self.is_asked_again.set(true);
                waiting.ask_again(page);
            }
            Source::Memory => {
                if is_page && waiting.is_redirect() {
                    self.is_kept_redirect.set(true);
                }
                waiting.go_on(page);
            }
            Source::Home | Source::Elsewhere => {
                self.browser.sites.is_elsewhere(&waiting.site());
                waiting.go_on(page);
            }
        }
    }

    /// The browser asks for a document: the plugin's own page, or one that goes on as usual.
    fn bring_own_page(&self, page: &WebView, waiting: &Waiting, is_page: bool) {
        let own = self.own_page.take();
        match own {
            Some(own) if is_page && waiting.url().as_ref() == Some(&own.address) => {
                self.browser.sites.is_plugins_own(&waiting.site());
                self.let_in();
                waiting.answer_with(page, &resolve_base64::encode(own.html.as_bytes()));
            }
            other => {
                self.own_page.replace(other);
                waiting.go_on(page);
            }
        }
    }

    /// Something of a page is there, and the browser says where it is from. The page itself is the
    /// document at the address the browser went to.
    pub(super) fn answered(self: &Rc<Self>, answer: &Answer) {
        let is_home = answer.is_from_home() && !self.browser.allow_home;
        if is_home {
            self.browser.sites.is_at_home(&answer.site());
        } else if answer.is_told() {
            self.browser.sites.is_elsewhere(&answer.site());
        }
        let is_page = answer.frame_id == *self.main_frame.borrow();
        if !is_page
            || !answer.is_page_at(&self.address.borrow())
            || self.gate.trust() != Trust::Unknown
        {
            return;
        }
        if is_home {
            self.leave(FROM_HOME);
        } else if answer.is_told() {
            self.let_in();
            self.browser.wake();
        }
    }

    /// The page is not from the viewer's own network, or the plugin's.
    pub(super) fn let_in(&self) {
        let said = self.gate.let_in();
        said.iter().for_each(|event| self.send(event));
    }

    /// The plugin learns that there is no page for it, and nothing else of it.
    pub(super) fn shut_out(&self, reason: &str) {
        self.gate.bar();
        self.fail(reason);
        self.browser.wake();
    }

    /// Leaves a page that must not be there. One the plugin has asked for since takes its place.
    pub(super) fn leave(self: &Rc<Self>, reason: &str) {
        self.shut_out(reason);
        if !self.gate.is_asked_for_another() {
            self.clear_view();
        }
    }

    /// An ask has led nowhere, so a page that is shut out was not replaced.
    pub(super) fn nothing_came(self: &Rc<Self>) {
        let shown = self.host().map(|host| host.webview().source());
        if self.gate.trust() == Trust::Barred && shown.is_some_and(|shown| shown != EMPTY) {
            self.clear_view();
        }
    }

    /// Neither a page the plugin may not see nor its site stays in the view.
    fn clear_view(self: &Rc<Self>) {
        let Some(host) = self.host() else {
            return;
        };
        report("the end of a page", host.webview().stop());
        self.asked.set(Some(Trust::Barred));
        let empty = self.go(|| host.webview().navigate(EMPTY));
        report("an empty page", empty);
    }
}

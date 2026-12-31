//! One web view of the plugin: a window without a frame on the app's window, and the browser in it.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;

use cloudflare_window::page_identity::identity_override;
use core_model::{PageAction, PageCommand, PageEvent, PageSettings};
use plugin_pages::PagePlace;
use serde_json::Value;
use tao::dpi::{PhysicalPosition, PhysicalSize};
use tao::event_loop::EventLoopWindowTarget;
use tao::platform::windows::{WindowBuilderExtWindows, WindowExtWindows};
use tao::window::{Window, WindowBuilder, WindowId};
use url::Url;
use windows_webview::{MoveFocusReason, NavigationRequest, WebViewHost};

use super::cookies::CookieDesk;
use super::documents::{Sources, HOLD_ANSWERS, HOLD_REQUESTS_TOO};
use super::gate::{Gate, Trust};
use super::tab_events::{self, report};
use super::{Browser, Wake};
use crate::windows_presentation::{client_origin, hide, show};

pub(super) struct Tab {
    window: Rc<Window>,
    core: Rc<TabCore>,
    /// Where the page was put last; `None` while it is hidden.
    spot: Cell<Option<Spot>>,
}

#[derive(Clone, Copy, PartialEq)]
struct Spot {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    zoom: f32,
}

/// A page the plugin brings itself, and the address it is shown under.
pub(super) struct OwnPage {
    pub(super) address: Url,
    pub(super) html: String,
}

/// What the browser's callbacks share.
pub(super) struct TabCore {
    pub(super) page: u32,
    pub(super) browser: Rc<Browser>,
    pub(super) cookies: Rc<CookieDesk>,
    host: RefCell<Option<Rc<WebViewHost>>>,
    waiting: RefCell<VecDeque<PageCommand>>,
    /// Scripts for the page that is asked for, once it may be trusted.
    pub(super) scripts: RefCell<VecDeque<(u64, String)>>,
    /// Calls the browser has not answered yet and the next page depends on.
    pub(super) steps: Cell<u32>,
    identity: RefCell<Option<String>>,
    /// The objects the plugin put into its pages.
    pub(super) objects: RefCell<Vec<String>>,
    pub(super) gate: Gate,
    /// The next navigation is the app's own wish, not the page's, and what is to be thought of a
    /// page that no site sends.
    pub(super) asked: Cell<Option<Trust>>,
    pub(super) sources: Sources,
    /// The browser's name for the page itself, not for one inside it; without it none is judged.
    pub(super) main_frame: RefCell<Option<String>>,
    /// The browser cannot be told to hold documents back.
    pub(super) is_unguarded: Cell<bool>,
    /// The next redirect is the app's own: the site is asked for a page the browser had kept.
    pub(super) is_asked_again: Cell<bool>,
    /// The browser kept a site's word that its page has moved, so nobody has judged that word.
    pub(super) is_kept_redirect: Cell<bool>,
    pub(super) own_page: RefCell<Option<OwnPage>>,
    pub(super) address: RefCell<String>,
    /// Whether there were pages before and after this one when the plugin was told last.
    history: Cell<(bool, bool)>,
    pub(super) opens_windows: Cell<bool>,
    /// What the page wanted to open in a window it may not have.
    pub(super) next: RefCell<Option<String>>,
}

impl Tab {
    pub(super) fn open(
        page: u32,
        target: &EventLoopWindowTarget<Wake>,
        browser: &Rc<Browser>,
        cookies: &Rc<CookieDesk>,
    ) -> Result<Self, String> {
        let window = WindowBuilder::new()
            .with_title("Web page of a plugin — CloudStream")
            .with_visible(false)
            .with_focused(false)
            .with_decorations(false)
            .with_undecorated_shadow(false)
            .with_resizable(false)
            .with_skip_taskbar(true)
            .with_owner_window(browser.owner)
            .build(target)
            .map_err(|error| error.to_string())?;
        let core = Rc::new(TabCore {
            page,
            browser: Rc::clone(browser),
            cookies: Rc::clone(cookies),
            host: RefCell::new(None),
            waiting: RefCell::default(),
            scripts: RefCell::default(),
            steps: Cell::new(0),
            identity: RefCell::new(None),
            objects: RefCell::default(),
            gate: Gate::open(),
            asked: Cell::new(None),
            sources: Sources::default(),
            main_frame: RefCell::new(None),
            is_unguarded: Cell::new(false),
            is_asked_again: Cell::new(false),
            is_kept_redirect: Cell::new(false),
            own_page: RefCell::new(None),
            address: RefCell::default(),
            history: Cell::new((false, false)),
            opens_windows: Cell::new(false),
            next: RefCell::new(None),
        });
        let window = Rc::new(window);
        let opened = Rc::downgrade(&core);
        WebViewHost::builder()
            .environment_options(browser.environment.clone())
            .controller_options(browser.controller())
            .create_for_hwnd(window.hwnd() as *mut _, move |result| {
                if let Some(core) = opened.upgrade() {
                    core.opened(result);
                }
            })
            .map_err(|error| error.to_string())?;
        Ok(Self {
            window,
            core,
            spot: Cell::new(None),
        })
    }

    pub(super) fn is_in(&self, window: WindowId) -> bool {
        self.window.id() == window
    }

    pub(super) fn give(&self, command: PageCommand) {
        self.core.waiting.borrow_mut().push_back(command);
        self.carry_out();
    }

    pub(super) fn carry_out(&self) {
        self.core.carry_out();
    }

    /// Keeps the page where the app wants it, also while the app's window moves.
    pub(super) fn show_at(&self, owner: isize, place: &PagePlace) {
        let Some(host) = self.core.host() else {
            return;
        };
        let Some((x, y)) = client_origin(owner) else {
            return; // minimised: the page's window is hidden with it
        };
        let spot = Spot {
            x: x.saturating_add(place.left),
            y: y.saturating_add(place.top),
            width: place.width.max(1),
            height: place.height.max(1),
            zoom: place.zoom,
        };
        let before = self.spot.replace(Some(spot));
        if before == Some(spot) {
            return;
        }
        self.window
            .set_inner_size(PhysicalSize::new(spot.width, spot.height));
        self.window
            .set_outer_position(PhysicalPosition::new(spot.x, spot.y));
        if let Err(error) = fit(&host, spot) {
            tracing::warn!(%error, "could not fit a plugin's page into its place");
        }
        if before.is_none() {
            show(&self.window);
        }
    }

    pub(super) fn hide(&self) {
        if self.spot.take().is_none() {
            return;
        }
        hide(&self.window);
        if let Some(Err(error)) = self
            .core
            .host()
            .map(|host| host.controller().set_visible(false))
        {
            tracing::debug!(%error, "could not rest a hidden page");
        }
    }

    /// The window got the keyboard, for example from the taskbar; the page is meant.
    pub(super) fn take_keyboard(&self) {
        if let Some(Err(error)) = self
            .core
            .host()
            .map(|host| host.controller().move_focus(MoveFocusReason::Programmatic))
        {
            tracing::debug!(%error, "the page did not take the keyboard");
        }
    }

    /// The browser does not notice by itself that its window moved.
    pub(super) fn moved(&self) {
        if let Some(host) = self.core.host() {
            let told = host.controller().notify_parent_window_position_changed();
            report("a page's place", told);
        }
    }

    pub(super) fn look(&self) {
        self.core.notice_move();
    }
}

impl Drop for Tab {
    fn drop(&mut self) {
        // The browser's callbacks hold the core and the core holds the browser; this parts them.
        let host = self.core.host.take();
        if let Some(Err(error)) = host.map(|host| host.close()) {
            tracing::debug!(%error, "a plugin's page was closed already");
        }
    }
}

fn fit(host: &WebViewHost, spot: Spot) -> windows_webview::Result<()> {
    let side = |length: u32| i32::try_from(length).unwrap_or(i32::MAX);
    let controller = host.controller();
    controller.set_bounds(0, 0, side(spot.width), side(spot.height))?;
    controller.set_zoom_factor(f64::from(spot.zoom))?;
    controller.set_visible(true)
}

impl TabCore {
    fn opened(self: &Rc<Self>, result: windows_webview::Result<WebViewHost>) {
        let prepared = result.map(Rc::new).and_then(|host| {
            tab_events::prepare(self, &host)?;
            Ok(host)
        });
        match prepared {
            Ok(host) => {
                self.host.replace(Some(host));
                self.guard();
                self.browser.wake();
            }
            Err(error) => {
                tracing::warn!(%error, "could not open a plugin's page");
                self.fail("This web page cannot be shown");
            }
        }
    }

    pub(super) fn host(&self) -> Option<Rc<WebViewHost>> {
        self.host.borrow().clone()
    }

    pub(super) fn send(&self, event: &PageEvent) {
        self.browser.out.send(event);
    }

    pub(super) fn fail(&self, reason: &str) {
        self.send(&PageEvent::Failed {
            page: Some(self.page),
            reason: reason.to_owned(),
        });
    }

    pub(super) fn carry_out(self: &Rc<Self>) {
        let Some(host) = self.host() else {
            return;
        };
        if let Some(address) = self.next.take() {
            report(
                "the same view",
                self.go(|| host.webview().navigate(&address)),
            );
        }
        loop {
            let next = self.waiting.borrow_mut().pop_front();
            let Some(command) = next else {
                break;
            };
            if let PageCommand::Evaluate { call, script, .. } = command {
                self.scripts.borrow_mut().push_back((call, script));
                self.run_scripts(&host);
                continue;
            }
            if self.steps.get() > 0 {
                self.do_later(command);
                break;
            }
            if let Err(error) = self.act(&host, command) {
                tracing::warn!(%error, page = self.page, "a plugin's page did not do its bidding");
            }
        }
        self.run_scripts(&host);
    }

    /// Asks the browser for another page. The gate closes first: what the plugin sends from now on
    /// is meant for that page, and the browser would run it there, whatever page it turns out to be.
    pub(super) fn go(
        self: &Rc<Self>,
        ask: impl FnOnce() -> windows_webview::Result<()>,
    ) -> windows_webview::Result<()> {
        let number = self.gate.ask();
        let asked = ask();
        // The browser does one thing after the other. If it has not started on a page when it
        // answers this, there is none: the address was a place in the same page, for example.
        let core = Rc::clone(self);
        self.call("Page.getNavigationHistory", "{}", move |_| {
            if let Some(said) = core.gate.led_nowhere(number) {
                core.asked.set(None);
                said.iter().for_each(|event| core.send(event));
                core.nothing_came();
                core.browser.wake();
            }
        });
        asked
    }

    fn act(
        self: &Rc<Self>,
        host: &WebViewHost,
        command: PageCommand,
    ) -> windows_webview::Result<()> {
        match command {
            PageCommand::Load { .. } | PageCommand::ShowHtml { .. } if self.is_unguarded.get() => {
                self.fail("This web page cannot be shown");
                Ok(())
            }
            PageCommand::Load {
                ref url,
                ref headers,
                ref settings,
                ..
            } => {
                if self.is_set_up(settings) {
                    self.load(host, url, headers)
                } else {
                    self.do_later(command);
                    Ok(())
                }
            }
            PageCommand::ShowHtml {
                ref settings,
                ref base_url,
                ref html,
                ..
            } => {
                if self.is_set_up(settings) {
                    self.show_own_page(host, base_url.as_deref(), html)
                } else {
                    self.do_later(command);
                    Ok(())
                }
            }
            PageCommand::Expose {
                object, methods, ..
            } => self.expose(host, object, &methods),
            PageCommand::Act { action, .. } => match action {
                PageAction::Stop => host.webview().stop(),
                PageAction::Reload => self.go(|| host.webview().reload()),
                PageAction::Back => self.go(|| host.webview().go_back()),
                PageAction::Forward => self.go(|| host.webview().go_forward()),
            },
            _ => Ok(()),
        }
    }

    fn do_later(&self, command: PageCommand) {
        self.waiting.borrow_mut().push_front(command);
    }

    /// True when the browser is as the plugin wants it; otherwise it is being told so.
    fn is_set_up(self: &Rc<Self>, settings: &PageSettings) -> bool {
        self.opens_windows.set(settings.opens_windows);
        let name = settings.user_agent.as_deref();
        let Some(name) = name.filter(|name| self.identity.borrow().as_deref() != Some(name)) else {
            return true;
        };
        self.identity.replace(Some(name.to_owned()));
        let identity = identity_override(name).to_string();
        self.step("Emulation.setUserAgentOverride", &identity, |_, _| {});
        false
    }

    fn load(
        self: &Rc<Self>,
        host: &WebViewHost,
        address: &str,
        headers: &[(String, String)],
    ) -> windows_webview::Result<()> {
        let Some(url) = Url::parse(address)
            .ok()
            .filter(|url| self.browser.allows(url))
        else {
            self.fail("The plugin asked for a page that is not on the internet");
            return Ok(());
        };
        self.own_page.replace(None);
        self.asked.set(Some(Trust::Open));
        if headers.is_empty() {
            return self.go(|| host.webview().navigate(url.as_str()));
        }
        let request = headers
            .iter()
            .fold(NavigationRequest::new(url.as_str()), |request, header| {
                request.header(&header.0, &header.1)
            });
        self.go(|| host.webview().navigate_with_request(&request))
    }

    fn show_own_page(
        self: &Rc<Self>,
        host: &WebViewHost,
        base: Option<&str>,
        html: &str,
    ) -> windows_webview::Result<()> {
        self.asked.set(Some(Trust::Open));
        let address = base.and_then(|base| Url::parse(base).ok());
        let Some(address) = address.filter(|url| self.browser.allows(url)) else {
            return self.go(|| host.webview().navigate_to_string(html));
        };
        let start = address.clone();
        let html = html.to_owned();
        self.own_page.replace(Some(OwnPage { address, html }));
        // The browser asks for this page and gets the plugin's, so that it belongs to that site.
        self.step(
            "Fetch.enable",
            HOLD_REQUESTS_TOO,
            Self::is_unguarded_without,
        );
        self.go(|| host.webview().navigate(start.as_str()))
    }

    /// Nothing is loaded before the browser holds documents back (`documents.rs`).
    fn guard(self: &Rc<Self>) {
        self.step("Network.enable", "{}", Self::is_unguarded_without);
        self.step("Fetch.enable", HOLD_ANSWERS, Self::is_unguarded_without);
        self.step("Page.getFrameTree", "{}", |core, answer| {
            let tree = answer.and_then(|text| serde_json::from_str::<Value>(&text).ok());
            let frame = tree
                .as_ref()
                .and_then(|tree| tree.pointer("/frameTree/frame/id"));
            let frame = frame.and_then(Value::as_str).map(str::to_owned);
            core.is_unguarded
                .set(core.is_unguarded.get() || frame.is_none());
            core.main_frame.replace(frame);
        });
    }

    fn is_unguarded_without(&self, answer: Option<String>) {
        if answer.is_none() {
            self.is_unguarded.set(true);
        }
    }

    /// Asks the browser for something the next page depends on; `done` gets no answer when the
    /// browser refused.
    fn step(
        self: &Rc<Self>,
        method: &'static str,
        details: &str,
        done: impl FnOnce(&Self, Option<String>) + 'static,
    ) {
        self.steps.set(self.steps.get() + 1);
        let core = Rc::clone(self);
        self.call(method, details, move |answer| {
            if answer.is_none() {
                tracing::warn!(method, "the page browser refused a step");
            }
            done(&core, answer);
            core.step_is_done();
        });
    }

    /// Asks the browser; `done` gets no answer when it refused.
    fn call(
        &self,
        method: &'static str,
        details: &str,
        done: impl FnOnce(Option<String>) + 'static,
    ) {
        let done = Rc::new(Cell::new(Some(done)));
        let later = Rc::clone(&done);
        let answered = move |answer: windows_webview::Result<String>| {
            if let Err(error) = &answer {
                tracing::debug!(%error, method, "the page browser did not answer");
            }
            if let Some(done) = later.take() {
                done(answer.ok());
            }
        };
        let asked = self.host().map(|host| {
            host.webview()
                .call_dev_tools_protocol_method(method, details, answered)
        });
        if matches!(asked, Some(Ok(()))) {
            return;
        }
        if let Some(done) = done.take() {
            done(None);
        }
    }

    pub(super) fn step_is_done(&self) {
        self.steps.set(self.steps.get().saturating_sub(1));
        self.browser.wake();
    }

    /// Finds out whether there are pages before and after this one.
    pub(super) fn notice_history(self: &Rc<Self>) {
        let core = Rc::clone(self);
        self.call("Page.getNavigationHistory", "{}", move |answer| {
            let Some(now) = answer.and_then(|text| neighbours(&text)) else {
                return;
            };
            if core.history.replace(now) != now {
                core.send(&PageEvent::History {
                    page: core.page,
                    back: now.0,
                    forward: now.1,
                });
            }
        });
    }

    /// Scripts change a page's address without loading one.
    fn notice_move(self: &Rc<Self>) {
        let Some(host) = self.host().filter(|_| self.gate.is_open_in_the_view()) else {
            return;
        };
        let now = host.webview().source();
        if *self.address.borrow() == now || self.address.borrow().is_empty() {
            return;
        }
        self.address.replace(now.clone());
        self.send(&PageEvent::Moved {
            page: self.page,
            url: now,
        });
        self.notice_history();
    }
}

/// Whether there are pages before and after the current one, from the browser's list of all.
fn neighbours(history: &str) -> Option<(bool, bool)> {
    let history: serde_json::Value = serde_json::from_str(history).ok()?;
    let current = usize::try_from(history.get("currentIndex")?.as_u64()?).ok()?;
    let pages = history.get("entries")?.as_array()?;
    let is_page = |entry: &serde_json::Value| {
        // Every browser window starts with an empty page, which is not one to go back to.
        entry.get("url").is_some_and(|url| url != "about:blank")
    };
    let before = pages.iter().take(current).any(is_page);
    Some((before, current + 1 < pages.len()))
}

#[cfg(test)]
mod tests {
    use super::neighbours;

    #[test]
    fn there_is_a_way_back_only_to_a_real_page() {
        let history = |current: usize, pages: &[&str]| {
            let entries: Vec<_> = pages
                .iter()
                .map(|url| serde_json::json!({ "url": url }))
                .collect();
            let all = serde_json::json!({"currentIndex": current, "entries": entries});
            neighbours(&all.to_string())
        };
        let (blank, one, two) = ("about:blank", "https://a.test/", "https://b.test/");
        assert_eq!(history(0, &[blank]), Some((false, false)));
        assert_eq!(history(1, &[blank, one]), Some((false, false)));
        assert_eq!(history(2, &[blank, one, two]), Some((true, false)));
        assert_eq!(history(1, &[blank, one, two]), Some((false, true)));
        assert_eq!(neighbours("{}"), None);
        assert_eq!(neighbours("no"), None);
    }
}

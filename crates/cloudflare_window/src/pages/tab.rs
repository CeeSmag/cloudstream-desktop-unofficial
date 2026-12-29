//! One web view of the plugin: a window without a frame on the app's window, and the browser in it.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;

use cloudflare_window::page_identity::identity_override;
use core_model::{PageAction, PageCommand, PageEvent, PageSettings};
use plugin_pages::PagePlace;
use tao::dpi::{PhysicalPosition, PhysicalSize};
use tao::event_loop::EventLoopWindowTarget;
use tao::platform::windows::{WindowBuilderExtWindows, WindowExtWindows};
use tao::window::{Window, WindowBuilder, WindowId};
use url::Url;
use windows_webview::{MoveFocusReason, NavigationRequest, WebViewHost};

use super::cookies::CookieDesk;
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
    /// Calls the browser has not answered yet and the next page depends on.
    steps: Cell<u32>,
    identity: RefCell<Option<String>>,
    /// The objects the plugin put into its pages.
    pub(super) objects: RefCell<Vec<String>>,
    pub(super) gate: Gate,
    /// The next navigation is the plugin's own wish, not the page's.
    pub(super) is_asked_for: Cell<bool>,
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
            steps: Cell::new(0),
            identity: RefCell::new(None),
            objects: RefCell::default(),
            gate: Gate::open(),
            is_asked_for: Cell::new(false),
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
                // The browser tells only then where its pages come from.
                self.step("Network.enable", "{}");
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
            report("the same view", host.webview().navigate(&address));
        }
        loop {
            let next = self.waiting.borrow_mut().pop_front();
            let Some(command) = next else {
                return;
            };
            if !self.can_do(&command) {
                return self.waiting.borrow_mut().push_front(command);
            }
            if let Err(error) = self.act(&host, command) {
                tracing::warn!(%error, page = self.page, "a plugin's page did not do its bidding");
            }
        }
    }

    fn can_do(&self, command: &PageCommand) -> bool {
        match command {
            PageCommand::Evaluate { .. } => self.gate.trust() != Trust::Unknown,
            _ => self.steps.get() == 0,
        }
    }

    fn act(
        self: &Rc<Self>,
        host: &WebViewHost,
        command: PageCommand,
    ) -> windows_webview::Result<()> {
        match command {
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
            PageCommand::Evaluate { call, script, .. } => self.evaluate(host, call, &script),
            PageCommand::Expose {
                object, methods, ..
            } => self.expose(host, object, &methods),
            PageCommand::Act { action, .. } => match action {
                PageAction::Stop => host.webview().stop(),
                PageAction::Reload => host.webview().reload(),
                PageAction::Back => host.webview().go_back(),
                PageAction::Forward => host.webview().go_forward(),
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
        self.step("Emulation.setUserAgentOverride", &identity);
        false
    }

    fn load(
        &self,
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
        self.is_asked_for.set(true);
        if headers.is_empty() {
            return host.webview().navigate(url.as_str());
        }
        let request = headers
            .iter()
            .fold(NavigationRequest::new(url.as_str()), |request, header| {
                request.header(&header.0, &header.1)
            });
        host.webview().navigate_with_request(&request)
    }

    fn show_own_page(
        self: &Rc<Self>,
        host: &WebViewHost,
        base: Option<&str>,
        html: &str,
    ) -> windows_webview::Result<()> {
        self.is_asked_for.set(true);
        let address = base.and_then(|base| Url::parse(base).ok());
        let Some(address) = address.filter(|url| self.browser.allows(url)) else {
            return host.webview().navigate_to_string(html);
        };
        let start = address.clone();
        let html = html.to_owned();
        self.own_page.replace(Some(OwnPage { address, html }));
        // The browser asks for this page and gets the plugin's, so that it belongs to that site.
        let documents = r#"{"patterns":[{"resourceType":"Document"}]}"#;
        self.step("Fetch.enable", documents);
        host.webview().navigate(start.as_str())
    }

    fn evaluate(
        self: &Rc<Self>,
        host: &WebViewHost,
        call: u64,
        script: &str,
    ) -> windows_webview::Result<()> {
        let core = Rc::clone(self);
        let answer = move |value: Option<String>| {
            if call != 0 {
                core.send(&PageEvent::Evaluated {
                    page: core.page,
                    call,
                    value: value.unwrap_or_else(|| "null".to_owned()),
                });
            }
        };
        if self.gate.trust() == Trust::Barred {
            answer(None);
            return Ok(());
        }
        host.webview()
            .execute_script(script, move |result| answer(result.ok()))
    }

    /// The object is there before the scripts of the pages loaded from now on, as on Android. Its
    /// methods return nothing: the plugin's answer cannot be waited for.
    fn expose(
        self: &Rc<Self>,
        host: &WebViewHost,
        object: String,
        methods: &[String],
    ) -> windows_webview::Result<()> {
        let quoted = |value: &dyn std::fmt::Display| serde_json::Value::from(value.to_string());
        let methods: Vec<_> = methods.iter().map(|name| quoted(name)).collect();
        let script = EXPOSE
            .replace("OBJECT", &quoted(&object).to_string())
            .replace("METHODS", &serde_json::Value::from(methods).to_string());
        self.objects.borrow_mut().push(object);
        self.steps.set(self.steps.get() + 1);
        let core = Rc::clone(self);
        host.webview()
            .add_script_to_execute_on_document_created(&script, move |result| {
                if let Err(error) = result {
                    tracing::warn!(%error, "could not give a page its object");
                }
                core.step_is_done();
            })
    }

    /// Asks the browser for something the next page depends on.
    fn step(self: &Rc<Self>, method: &'static str, details: &str) {
        let Some(host) = self.host() else {
            return;
        };
        self.steps.set(self.steps.get() + 1);
        let core = Rc::clone(self);
        let asked = host
            .webview()
            .call_dev_tools_protocol_method(method, details, move |result| {
                if let Err(error) = result {
                    tracing::warn!(%error, method, "the page browser refused a step");
                }
                core.step_is_done();
            });
        if let Err(error) = asked {
            tracing::warn!(%error, method, "the page browser refused a step");
            self.step_is_done();
        }
    }

    fn step_is_done(&self) {
        self.steps.set(self.steps.get().saturating_sub(1));
        self.browser.wake();
    }

    /// Finds out whether there are pages before and after this one.
    pub(super) fn notice_history(self: &Rc<Self>) {
        let Some(host) = self.host() else {
            return;
        };
        let core = Rc::clone(self);
        let method = "Page.getNavigationHistory";
        let asked = host
            .webview()
            .call_dev_tools_protocol_method(method, "{}", move |answer| {
                let Some(now) = answer.ok().and_then(|text| neighbours(&text)) else {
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
        report("the history", asked);
    }

    /// Scripts change a page's address without loading one.
    fn notice_move(self: &Rc<Self>) {
        let Some(host) = self.host().filter(|_| self.gate.trust() == Trust::Open) else {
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

const EXPOSE: &str = "(() => {
  const object = {};
  for (const method of METHODS) {
    object[method] = (...values) => {
      const plain = values.map((value) => value === undefined ? null : value);
      window.chrome.webview.postMessage({object: OBJECT, method, arguments: plain});
    };
  }
  window[OBJECT] = object;
})()";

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

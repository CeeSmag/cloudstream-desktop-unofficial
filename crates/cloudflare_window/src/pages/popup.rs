//! A window a plugin's page opened with a click, as signing in through another site does. It belongs
//! to the app's window and closes with the page; its title is the site's true address, because the
//! viewer may be asked for a password there.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use tao::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use tao::event_loop::EventLoopWindowTarget;
use tao::platform::windows::{WindowBuilderExtWindows, WindowExtWindows};
use tao::window::{Window, WindowBuilder, WindowId};
use url::Url;
use windows_webview::{Deferral, NewWindowRequestedArgs, WebView, WebViewHost};

use super::tab_events::{harden, report};
use super::{Browser, Wake};
use crate::windows_presentation::{client_corner, client_origin};

/// Room for the sign-in pages of large sites.
const SIZE: LogicalSize<f64> = LogicalSize::new(480.0, 640.0);

/// A page asked for a window. The page stands still until it has an answer, so letting go of this
/// refuses the window.
pub(super) struct WantedWindow {
    pub(super) page: u32,
    args: NewWindowRequestedArgs,
    answer: Option<Deferral>,
}

impl WantedWindow {
    pub(super) fn new(page: u32, args: NewWindowRequestedArgs) -> windows_webview::Result<Self> {
        let answer = Some(args.defer()?);
        Ok(Self { page, args, answer })
    }

    fn show_in(mut self, window: &WebView) -> windows_webview::Result<()> {
        self.args.set_new_window(window)?;
        self.answer
            .take()
            .map_or(Ok(()), |answer| answer.complete())
    }
}

impl Drop for WantedWindow {
    fn drop(&mut self) {
        if let Some(answer) = self.answer.take() {
            report("a window", self.args.set_handled(true));
            report("a window", answer.complete());
        }
    }
}

pub(super) struct Popup {
    /// The page that opened it.
    pub(super) page: u32,
    window: Rc<Window>,
    core: Rc<PopupCore>,
}

struct PopupCore {
    browser: Rc<Browser>,
    host: RefCell<Option<Rc<WebViewHost>>>,
    is_over: Cell<bool>,
    /// What the window is for, until it shows it.
    wanted: RefCell<Option<WantedWindow>>,
}

impl Popup {
    pub(super) fn open(
        wanted: WantedWindow,
        target: &EventLoopWindowTarget<Wake>,
        browser: &Rc<Browser>,
    ) -> Result<Self, String> {
        let window = WindowBuilder::new()
            .with_title(title_of(&wanted.args.uri()))
            .with_inner_size(SIZE)
            .with_visible(false)
            .with_owner_window(browser.owner)
            .build(target)
            .map(Rc::new)
            .map_err(|error| error.to_string())?;
        put_over_the_app(&window, browser.owner);
        window.set_visible(true);
        let page = wanted.page;
        let core = Rc::new(PopupCore {
            browser: Rc::clone(browser),
            host: RefCell::new(None),
            is_over: Cell::new(false),
            wanted: RefCell::new(Some(wanted)),
        });
        let (opened, its_window) = (Rc::clone(&core), Rc::clone(&window));
        WebViewHost::builder()
            .environment_options(browser.environment.clone())
            .controller_options(browser.controller())
            .create_for_hwnd(window.hwnd() as *mut _, move |result| {
                let Some(wanted) = opened.wanted.take() else {
                    return; // closed before its browser was there
                };
                let ready = result.and_then(|host| opened.prepare(host, &its_window));
                if let Err(error) = ready.and_then(|host| wanted.show_in(host.webview())) {
                    tracing::warn!(%error, "could not open a window for a plugin's page");
                    opened.end();
                }
            })
            .map_err(|error| error.to_string())?;
        Ok(Self { page, window, core })
    }

    pub(super) fn is_in(&self, window: WindowId) -> bool {
        self.window.id() == window
    }

    pub(super) fn is_over(&self) -> bool {
        self.core.is_over.get()
    }

    pub(super) fn resize(&self, size: PhysicalSize<u32>) {
        if let Some(host) = self.core.host.borrow().as_ref() {
            report("a window's size", fit(host, size));
        }
    }

    /// The browser does not notice by itself that its window moved.
    pub(super) fn moved(&self) {
        if let Some(host) = self.core.host.borrow().as_ref() {
            let told = host.controller().notify_parent_window_position_changed();
            report("a window's place", told);
        }
    }
}

impl Drop for Popup {
    fn drop(&mut self) {
        self.core.is_over.set(true);
        drop(self.core.wanted.take());
        self.window.set_visible(false);
        // The callbacks hold the core and the core holds the browser; this parts them.
        if let Some(host) = self.core.host.take() {
            report("the end of a window", host.close());
        }
    }
}

impl PopupCore {
    fn prepare(
        self: &Rc<Self>,
        host: WebViewHost,
        window: &Rc<Window>,
    ) -> windows_webview::Result<Rc<WebViewHost>> {
        let host = Rc::new(host);
        harden(&host)?;
        fit(&host, window.inner_size())?;
        let (core, title) = (Rc::clone(self), Rc::clone(window));
        let leaves = host.webview().on_navigation_starting(move |args| {
            let url = Url::parse(&args.uri());
            // A window starts empty; other addresses that are not for browsers stay unopened.
            if args.uri() == "about:blank" || url.is_ok_and(|url| core.browser.allows(&url)) {
                title.set_title(&title_of(&args.uri()));
            } else {
                report("an address", args.set_cancel(true));
            }
        })?;
        let (page, title) = (Rc::downgrade(&host), Rc::clone(window));
        let shows = host.webview().on_content_loading(move |_| {
            if let Some(host) = page.upgrade() {
                title.set_title(&title_of(&host.webview().source()));
            }
        })?;
        let core = Rc::clone(self);
        let closes = host
            .webview()
            .on_window_close_requested(move || core.end())?;
        let more = |args: NewWindowRequestedArgs| report("a window", args.set_handled(true));
        let opens = host.webview().on_new_window_requested(more)?;
        host.retain_all([leaves, shows, closes, opens]);
        self.host.replace(Some(Rc::clone(&host)));
        Ok(host)
    }

    fn end(&self) {
        self.is_over.set(true);
        self.browser.wake();
    }
}

/// In the middle of the app's window, and not larger than it.
fn put_over_the_app(window: &Window, owner: isize) {
    let (Some((left, top)), Some((right, bottom))) = (client_origin(owner), client_corner(owner))
    else {
        return;
    };
    let (width, height) = (right.saturating_sub(left), bottom.saturating_sub(top));
    let (inner, outer) = (window.inner_size(), window.outer_size());
    let frame = |outer: u32, inner: u32| outer.saturating_sub(inner);
    let room = |length: i32, frame: u32| u32::try_from(length).unwrap_or(0).saturating_sub(frame);
    let size = PhysicalSize::new(
        inner
            .width
            .min(room(width, frame(outer.width, inner.width))),
        inner
            .height
            .min(room(height, frame(outer.height, inner.height))),
    );
    window.set_inner_size(size);
    let outer = window.outer_size().cast::<i32>();
    window.set_outer_position(PhysicalPosition::new(
        left.saturating_add(width.saturating_sub(outer.width) / 2),
        top.saturating_add(height.saturating_sub(outer.height) / 2),
    ));
}

fn fit(host: &WebViewHost, size: PhysicalSize<u32>) -> windows_webview::Result<()> {
    let side = |length: u32| i32::try_from(length).unwrap_or(i32::MAX);
    host.controller()
        .set_bounds(0, 0, side(size.width), side(size.height))
}

/// `https://accounts.site.test`: never what the page calls itself.
fn title_of(address: &str) -> String {
    let origin = Url::parse(address).map(|url| url.origin());
    match origin {
        Ok(origin) if origin.is_tuple() => origin.ascii_serialization(),
        _ => "Opening…".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_title_is_the_sites_own_address() {
        assert_eq!(
            title_of("https://accounts.site.test/o/oauth2?client=1#x"),
            "https://accounts.site.test"
        );
        assert_eq!(
            title_of("http://site.test:8080@evil.test:81/"),
            "http://evil.test:81"
        );
        // Letters that only look like the real ones are written out.
        assert_eq!(
            title_of("https://p\u{430}y.test/"),
            "https://xn--py-7kc.test"
        );
        assert_eq!(title_of("about:blank"), "Opening…");
    }
}

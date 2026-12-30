//! Windows browser hosting and native visibility control.

#[path = "webview2_cookies.rs"]
mod cookies;
#[path = "webview2_protocol.rs"]
mod protocol;

use std::cell::{Cell, RefCell};
use std::rc::Weak;

use cloudflare_window::runtime_errors::missing_runtime_reason;
use cloudflare_window::webview_memory::WindowUse;
use tao::platform::windows::WindowExtWindows;
use windows_webview::{EnvironmentOptions, WebViewHost};

use super::*;
use crate::verification::DocumentId;
use crate::webview2_environment::{prefer_dark, set_memory_use};
use cookies::read_cookies;

pub(crate) struct BrowserContext(EnvironmentOptions);

/// WebView2's browser is not replaced (see [`BrowserView::recycle`]), so recycling needs nothing.
pub(crate) struct RecycleParts;

impl RecycleParts {
    pub(crate) fn new(
        _context: &mut BrowserContext,
        _window: &Rc<Window>,
        _source: &BrowserSource,
    ) -> Self {
        Self
    }
}

impl BrowserContext {
    pub(crate) fn new(profile: &Path) -> Self {
        Self(crate::webview2_environment::shared_options(profile))
    }
}

pub(crate) struct BrowserView {
    slot: Rc<RefCell<Option<Host>>>,
    source: BrowserSource,
}

struct Host {
    native: Rc<WebViewHost>,
    observer: Rc<protocol::Observer>,
}

impl BrowserView {
    /// A page starts once [`BrowserView::admit`] lets it in, and can be shown before.
    pub(crate) const HOLDS_RESPONSES: bool = true;

    pub(crate) fn open(
        context: &mut BrowserContext,
        window: &Rc<Window>,
        source: BrowserSource,
    ) -> Result<Self, String> {
        let slot = Rc::new(RefCell::new(None));
        let weak_slot = Rc::downgrade(&slot);
        let receiver = source.clone();
        let window = Rc::clone(window);
        WebViewHost::builder()
            .environment_options(context.0.clone())
            .create_for_hwnd(window.hwnd() as *mut _, move |result| {
                let Some(slot) = weak_slot.upgrade() else {
                    return;
                };
                match result.and_then(|host| install_host(host, &window, &receiver)) {
                    Ok(host) => {
                        let observer = Rc::clone(&host.observer);
                        slot.replace(Some(host));
                        observer.initialize();
                    }
                    Err(error) => receiver.unavailable(
                        missing_runtime_reason(error.code().0)
                            .unwrap_or("interactive verification is unavailable"),
                        error,
                    ),
                }
            })
            .map_err(|error| match missing_runtime_reason(error.code().0) {
                Some(reason) => reason.to_owned(),
                None => format!("cannot create the WebView2 browser: {error}"),
            })?;
        Ok(Self { slot, source })
    }

    /// WebView2's browser is created asynchronously and this build cannot test replacing it, so
    /// the window only navigates to the small page: the old page is left for the browser to trim.
    /// The quiet window also asks WebView2 to trim the page's memory: nobody looks at it.
    pub(crate) fn recycle(&mut self, _parts: RecycleParts, url: &Url) {
        if let Some(host) = self.slot.borrow().as_ref() {
            host.observer.is_small_page.set(true);
        }
        self.navigate(url);
        if let Some(host) = self.host() {
            set_memory_use(host.webview(), WindowUse::Quiet);
        }
    }

    pub(crate) fn identify(&self) {
        let Some(native) = self.host() else { return };
        let source = self.source.clone();
        let receiver = source.clone();
        let weak = Rc::downgrade(&native);
        if let Err(error) = native.webview().execute_script(
            cloudflare_window::IDENTITY_SCRIPT,
            move |result| match (result, weak.upgrade()) {
                (Ok(agent), Some(native)) => identify_cookies(&native, receiver, agent),
                (Err(error), _) => {
                    receiver.unavailable("could not read the browser identity", error)
                }
                (Ok(_), None) => {}
            },
        ) {
            source.unavailable("could not read the browser identity", error);
        }
    }

    /// A page being checked again gets the usual memory level back (a quiet window had it lowered).
    pub(crate) fn navigate(&self, url: &Url) {
        if let Some(host) = self.slot.borrow().as_ref() {
            host.observer.forget_next();
        }
        if let Some(host) = self.host() {
            set_memory_use(host.webview(), WindowUse::Working);
            if let Err(error) = host.webview().navigate(url.as_str()) {
                self.source
                    .unavailable("could not navigate to the challenge", error);
            }
        }
    }

    /// The page of the response that was reported last may start. Whoever is to see it from its
    /// first script on has to be shown it before.
    pub(crate) fn admit(&self) {
        let slot = self.slot.borrow();
        if let Some(host) = slot.as_ref() {
            host.observer.admit();
        }
    }

    pub(crate) fn reveal(&self, document: DocumentId) -> bool {
        let slot = self.slot.borrow();
        slot.as_ref().is_some_and(|host| {
            let shown = host.observer.can_show(document)
                && host.native.controller().set_visible(true).is_ok();
            if shown {
                set_memory_use(host.native.webview(), WindowUse::Working);
            }
            shown
        })
    }

    /// Takes the page off the screen; the browser may pause it.
    pub(crate) fn conceal(&self) {
        let hidden = self
            .host()
            .is_none_or(|host| host.controller().set_visible(false).is_ok());
        if !hidden {
            tracing::warn!("the verification browser could not be hidden");
        }
    }

    pub(crate) fn is_current(&self, document: DocumentId) -> bool {
        self.slot
            .borrow()
            .as_ref()
            .is_some_and(|host| host.observer.committed.get() == Some(document))
    }

    pub(crate) fn evaluate(
        &self,
        script: &str,
        done: impl Fn(String) + Send + 'static,
    ) -> Result<(), String> {
        let host = self
            .host()
            .ok_or("the verification browser is unavailable")?;
        host.webview()
            .execute_script(script, move |result| done(result.unwrap_or_default()))
            .map_err(|error| error.to_string())
    }

    pub(crate) fn resize(&self, width: u32, height: u32) {
        let (Ok(width), Ok(height)) = (i32::try_from(width), i32::try_from(height)) else {
            return;
        };
        if let Some(host) = self.host() {
            if let Err(error) = host.controller().set_bounds(0, 0, width, height) {
                tracing::warn!(%error, "could not resize the verification browser");
            }
        }
    }

    /// The browser does not notice by itself that its window moved, and would go by the old place.
    pub(crate) fn moved(&self) {
        let told = self
            .host()
            .map(|host| host.controller().notify_parent_window_position_changed());
        if let Some(Err(error)) = told {
            tracing::warn!(%error, "the verification browser does not know that its window moved");
        }
    }

    fn host(&self) -> Option<Rc<WebViewHost>> {
        self.slot
            .borrow()
            .as_ref()
            .map(|host| Rc::clone(&host.native))
    }
}

fn install_host(
    native: WebViewHost,
    window: &Window,
    source: &BrowserSource,
) -> windows_webview::Result<Host> {
    let size = window.inner_size().cast::<i32>();
    native.controller().set_visible(false)?;
    native
        .controller()
        .set_bounds(0, 0, size.width, size.height)?;
    #[cfg(feature = "check-lab")]
    let asks_for_dark = crate::check_lab::asks_for_dark();
    #[cfg(not(feature = "check-lab"))]
    let asks_for_dark = true;
    if asks_for_dark {
        prefer_dark(native.webview());
    }
    let native = Rc::new(native);
    let observer = Rc::new(protocol::Observer::new(
        source.clone(),
        Rc::downgrade(&native),
    ));
    subscribe_window(&native, &observer)?;
    protocol::subscribe(&native, &observer)?;
    Ok(Host { native, observer })
}

fn subscribe_window(
    native: &WebViewHost,
    observer: &Rc<protocol::Observer>,
) -> windows_webview::Result<()> {
    let state = Rc::clone(observer);
    let source = observer.source.clone();
    let downloads = source.clone();
    native.retain_all([
        native.webview().on_navigation_starting(move |args| {
            state.started(DocumentId(args.navigation_id()));
            if !matches!(
                Url::parse(&args.uri()).as_ref().map(Url::scheme),
                Ok("http" | "https")
            ) {
                if let Err(error) = args.set_cancel(true) {
                    state
                        .source
                        .unavailable("could not cancel a non-web navigation", error);
                }
            }
        })?,
        native.webview().on_new_window_requested(move |args| {
            if let Err(error) = args.set_handled(true) {
                source.unavailable("could not refuse a verification popup", error);
            }
        })?,
        native.webview().on_download_starting(move |args| {
            if let Err(error) = args.set_cancel(true).and_then(|()| args.set_handled(true)) {
                downloads.unavailable("could not refuse a verification download", error);
            }
        })?,
    ]);
    Ok(())
}

fn identify_cookies(native: &WebViewHost, source: BrowserSource, agent: String) {
    let receiver = source.clone();
    if let Err(error) = read_cookies(
        native.webview(),
        &source.target,
        move |result| match result {
            Ok(cookies) => receiver.identity(agent, cookies),
            Err(error) => receiver.unavailable("could not read the browser identity", error),
        },
    ) {
        source.unavailable("could not read the browser identity", error);
    }
}

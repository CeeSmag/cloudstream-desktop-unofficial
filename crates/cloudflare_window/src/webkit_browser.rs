//! Hosts WebKitGTK and its native navigation observer.

#[path = "webkit_cookies.rs"]
mod cookies;
#[path = "webkit_navigation.rs"]
mod navigation;

use std::cell::RefCell;

use cloudflare_window::webview_memory::WindowUse;
use gtk::prelude::WidgetExt;
use webkit2gtk::glib::prelude::ObjectExt;
use webkit2gtk::glib::WeakRef;
use webkit2gtk::{SettingsExt, WebContext, WebContextExt, WebView, WebViewExt};

use super::*;
use crate::verification::DocumentId;
use crate::webkit_environment::{
    build_persistent_context, detach_view, eval_javascript, open_gtk_view, open_slim_gtk_view,
};
use cookies::read_cookies;
use navigation::Observer;

/// A page with nothing in it.
const TINY_PAGE: &str = "<!doctype html><title>.</title>";

pub(crate) struct BrowserContext {
    web: WebContext,
    /// Weak refs to live slimmed tiny-page views so quiet fetch stubs share one `WebKitWebProcess`
    /// while active challenge checks stay isolated in processes of their own.
    slim_views: RefCell<Vec<WeakRef<WebView>>>,
}

/// What replacing a window's browser needs: a new browser is opened in the same window, from the
/// same context, reporting to the same source.
pub(crate) struct RecycleParts<'a> {
    context: &'a mut BrowserContext,
    window: &'a Rc<CheckWindow>,
    source: &'a BrowserSource,
}

impl<'a> RecycleParts<'a> {
    pub(crate) fn new(
        context: &'a mut BrowserContext,
        window: &'a Rc<CheckWindow>,
        source: &'a BrowserSource,
    ) -> Self {
        Self {
            context,
            window,
            source,
        }
    }
}

impl BrowserContext {
    pub(crate) fn new(profile: &Path) -> Self {
        Self {
            web: build_persistent_context(profile),
            slim_views: RefCell::default(),
        }
    }

    pub(crate) fn raw(&self) -> &WebContext {
        &self.web
    }

    fn slim_anchor(&self) -> Option<WebView> {
        let mut live = self.slim_views.borrow_mut();
        live.retain(|weak| weak.upgrade().is_some());
        live.iter().find_map(WeakRef::upgrade)
    }

    fn remember_slim(&self, view: &WebView) {
        let mut live = self.slim_views.borrow_mut();
        live.retain(|weak| weak.upgrade().is_some());
        live.push(view.downgrade());
    }
}

pub(crate) struct BrowserView {
    view: WebView,
    container: gtk::Box,
    observer: Rc<Observer>,
}

impl Drop for BrowserView {
    fn drop(&mut self) {
        self.observer.forget_next();
        detach_view(&self.container, &self.view);
    }
}

impl BrowserView {
    /// A page waits for [`Self::admit`] once its response is reported.
    pub(crate) const HOLDS_RESPONSES: bool = true;

    pub(crate) fn open(
        context: &mut BrowserContext,
        window: &Rc<CheckWindow>,
        source: BrowserSource,
    ) -> Result<Self, String> {
        let container = window.container()?;
        let view = open_gtk_view(&context.web, &container, WindowUse::Working);
        window.fit_page(&view);
        Self::finish_open(view, container, source)
    }

    fn open_slim(
        context: &BrowserContext,
        window: &Rc<CheckWindow>,
        source: BrowserSource,
    ) -> Result<Self, String> {
        let container = window.container()?;
        let anchor = context.slim_anchor();
        let view = open_slim_gtk_view(&context.web, anchor.as_ref(), &container);
        window.fit_page(&view);
        context.remember_slim(&view);
        Self::finish_open(view, container, source)
    }

    fn finish_open(
        view: WebView,
        container: gtk::Box,
        source: BrowserSource,
    ) -> Result<Self, String> {
        let cookies = view
            .context()
            .and_then(|ctx| ctx.cookie_manager())
            .ok_or("WebKit did not provide a cookie store")?;
        let observer = Observer::install(&view, source, cookies);
        observer.source.send(BrowserEvent::Ready);
        Ok(Self {
            view,
            container,
            observer,
        })
    }

    pub(crate) fn identify(&self) {
        let source = self.observer.source.clone();
        let agent = WebViewExt::settings(&self.view).and_then(|settings| settings.user_agent());
        let Some(agent) = agent else {
            source.unavailable(
                "could not read the browser identity",
                "WebKit returned no user agent",
            );
            return;
        };
        read_cookies(
            &self.observer.cookies,
            &self.observer.source.target,
            move |cookies| match cookies {
                Ok(cookies) => source.identity(agent.to_string(), cookies),
                Err(error) => source.unavailable("could not read the browser identity", error),
            },
        );
    }

    pub(crate) fn navigate(&self, url: &Url) {
        self.view.load_uri(url.as_str());
    }

    /// Replaces the window's browser with a new one that holds a tiny page of our own. Dropping
    /// the old one detaches its widget, which ends every process the page had (a challenge page
    /// keeps others besides the main one: ending only the main process, or navigating away, left
    /// a heavy one behind). The tiny page is given the site's origin as its base address, so it is
    /// a document of that origin and can still run the sidecar's fetches; it does not depend on
    /// what the site serves (a site's own 404 page can be a heavy app). Cookies live in the
    /// network process and are kept.
    pub(crate) fn recycle(&mut self, parts: RecycleParts<'_>, url: &Url) {
        let fresh = match Self::open_slim(parts.context, parts.window, parts.source.clone()) {
            Ok(fresh) => fresh,
            Err(error) => {
                tracing::warn!(%error, "could not replace a verified window's browser; keeping it");
                return;
            }
        };
        let base = url.join("/").map(String::from).unwrap_or_default();
        fresh.view.load_html(TINY_PAGE, Some(&base));
        *self = fresh;
    }

    /// Lets the page in whose response was reported last.
    pub(crate) fn admit(&self) {
        self.observer.admit();
    }

    pub(crate) fn reveal(&self, document: DocumentId) -> bool {
        if !self.observer.can_show(document) {
            return false;
        }
        self.view.set_visible(true);
        true
    }

    /// Takes the page off the screen; the browser may pause it.
    pub(crate) fn conceal(&self) {
        self.view.set_visible(false);
    }

    pub(crate) fn is_current(&self, document: DocumentId) -> bool {
        self.observer.committed.get() == Some(document)
    }

    pub(crate) fn evaluate(
        &self,
        script: &str,
        done: impl Fn(String) + Send + 'static,
    ) -> Result<(), String> {
        eval_javascript(&self.view, script, done);
        Ok(())
    }

    pub(crate) fn resize(&self, _width: u32, _height: u32) {}

    /// GTK tells the browser itself.
    pub(crate) fn moved(&self) {}
}

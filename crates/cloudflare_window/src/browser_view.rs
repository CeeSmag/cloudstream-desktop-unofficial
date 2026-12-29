//! Native verification browser, kept separate from the Slint window.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::Path;
use std::rc::Rc;

use cloudflare_bridge::CardPlacement;
use tao::event_loop::{EventLoopProxy, EventLoopWindowTarget};
use tao::window::{Window, WindowBuilder};
use url::Url;

use crate::helper_events::HelperEvent;
use crate::log_switch::is_detailed;
use crate::verification::{BrowserEvent, BrowserIdentity, Cookies};

#[cfg(target_os = "linux")]
#[path = "webkit_browser.rs"]
mod platform;
#[cfg(windows)]
#[path = "webview2_browser.rs"]
mod platform;

/// What a platform needs to recycle a quiet window's browser ([`BrowserView::recycle`]); each
/// platform defines it, because only some replace the browser and need its parts.
pub(crate) use platform::{BrowserContext, BrowserView, RecycleParts};

#[derive(Clone)]
pub(crate) struct BrowserSource {
    pub(super) target: Url,
    id: String,
    proxy: EventLoopProxy<HelperEvent>,
    events: Rc<RefCell<VecDeque<BrowserEvent>>>,
    /// The check is told in full: the browser's further reports are listened to.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub(super) is_detailed: bool,
}

impl BrowserSource {
    pub(crate) fn new(target: Url, id: String, proxy: EventLoopProxy<HelperEvent>) -> Self {
        Self {
            target,
            id,
            proxy,
            events: Rc::default(),
            is_detailed: is_detailed(),
        }
    }

    pub(crate) fn send(&self, event: BrowserEvent) {
        self.events.borrow_mut().push_back(event);
        if self
            .proxy
            .send_event(HelperEvent::Browser {
                id: self.id.clone(),
            })
            .is_err()
        {
            tracing::debug!(id = %self.id, "the verification event loop has closed");
        }
    }

    pub(crate) fn take_event(&self) -> Option<BrowserEvent> {
        self.events.borrow_mut().pop_front()
    }

    pub(super) fn unavailable(&self, operation: &str, error: impl std::fmt::Display) {
        tracing::warn!(id = %self.id, %operation, %error, "verification browser operation failed");
        self.send(BrowserEvent::Unavailable(operation.to_owned()));
    }

    pub(super) fn identity(&self, raw_identity: String, cookies: Cookies) {
        let (agent, headers) = cloudflare_window::parse_identity_script(&raw_identity);
        let result = if agent.is_empty() {
            Err("the browser did not report its identity".to_owned())
        } else {
            Ok(BrowserIdentity {
                agent,
                headers,
                cookies,
            })
        };
        self.send(BrowserEvent::Identity(result));
    }
}

/// Gives a window the shape of the card: no frame, and owned by the app's window, so it stays in
/// front of it, is minimised with it and has no taskbar button.
fn shaped(builder: WindowBuilder, card: Option<CardPlacement>) -> WindowBuilder {
    let Some(card) = card else {
        return builder.with_inner_size(tao::dpi::LogicalSize::new(960.0, 720.0));
    };
    let builder = builder.with_inner_size(tao::dpi::PhysicalSize::new(card.width, card.height));
    #[cfg(windows)]
    if card.is_attached() {
        use tao::platform::windows::WindowBuilderExtWindows;
        return builder
            .with_decorations(false)
            .with_undecorated_shadow(false)
            .with_resizable(false)
            .with_skip_taskbar(true)
            .with_owner_window(card.owner);
    }
    builder
}

pub(crate) fn open_view(
    target: &EventLoopWindowTarget<HelperEvent>,
    context: &mut BrowserContext,
    card: Option<CardPlacement>,
    host: &str,
    source: BrowserSource,
) -> Result<(BrowserView, Rc<Window>), String> {
    let window = Rc::new(
        shaped(WindowBuilder::new(), card)
            .with_title(format!("Verify {host} — CloudStream"))
            .with_focused(false)
            .with_visible(false)
            .build(target)
            .map_err(|error| format!("cannot open a verification window: {error}"))?,
    );
    let browser = BrowserView::open(context, &window, source)?;
    Ok((browser, window))
}

#[cfg(not(any(windows, target_os = "linux")))]
mod platform {
    use super::*;
    use crate::verification::DocumentId;

    pub(crate) struct BrowserContext;
    pub(crate) struct BrowserView;

    /// There is no browser to recycle here.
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
        pub(crate) fn new(_profile: &Path) -> Self {
            Self
        }
    }

    impl BrowserView {
        pub(crate) const HOLDS_RESPONSES: bool = false;

        pub(crate) fn open(
            _context: &mut BrowserContext,
            _window: &Rc<Window>,
            _source: BrowserSource,
        ) -> Result<Self, String> {
            Err("interactive verification is unavailable on this platform".to_owned())
        }
        pub(crate) fn identify(&self) {}
        pub(crate) fn navigate(&self, _url: &Url) {}
        pub(crate) fn recycle(&mut self, _parts: RecycleParts, _url: &Url) {}
        pub(crate) fn admit(&self) {}
        pub(crate) fn reveal(&self, _document: DocumentId) -> bool {
            false
        }
        pub(crate) fn conceal(&self) {}
        pub(crate) fn is_current(&self, _document: DocumentId) -> bool {
            false
        }
        pub(crate) fn evaluate(
            &self,
            _script: &str,
            _done: impl Fn(String) + Send + 'static,
        ) -> Result<(), String> {
            Err("interactive verification is unavailable on this platform".to_owned())
        }
        pub(crate) fn resize(&self, _width: u32, _height: u32) {}
        pub(crate) fn moved(&self) {}
    }
}

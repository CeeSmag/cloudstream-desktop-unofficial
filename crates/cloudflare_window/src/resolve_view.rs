//! Platform-neutral hidden browser view for `WebViewResolver` jobs.
//!
//! Each resolve opens a fresh hidden `tao` window whose cookies and storage are never shared with
//! the Cloudflare pass profile or other resolves: on Linux through an ephemeral in-memory `WebView`
//! in the helper's shared `WebKitWebContext`; on Windows through a private named profile in one
//! browser for all of them, apart from the checks' one. Either way every connection of a page goes
//! through the guard of the viewer's own network (`home_guard`), and those of the checks do not. The
//! site's own clearance is handed to it, as a new tab of the same browser would have it
//! (`ResolveLaunchSpec::clearance`).

use std::cell::OnceCell;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use cloudflare_bridge::{MatchedUrl, PassCookie};
use cloudflare_window::home_guard::HomeGuard;
use cloudflare_window::resolve_blacklist::ResolveMatcher;
use tao::event_loop::{EventLoopProxy, EventLoopWindowTarget};
use tao::window::{Window, WindowBuilder};
use url::Url;

use crate::browser_view::BrowserContext;
use crate::helper_events::HelperEvent;
use crate::system_routes::guard_browser;

#[cfg(target_os = "linux")]
#[path = "webkit_resolve.rs"]
mod platform;
#[cfg(windows)]
#[path = "webview2_resolve.rs"]
mod platform;

pub(crate) use platform::ResolveView;

/// Whether a resolve gets a throwaway profile folder of its own (neither Windows nor Linux uses
/// one: both isolate resolves in memory inside the helper's shared browser context).
pub(crate) const RESOLVE_PROFILE_FOLDERS: bool = !cfg!(any(windows, target_os = "linux"));

/// Where resolves keep their browser data.
pub(crate) struct ResolveProfiles {
    /// Root of the per-resolve throwaway folders (`--resolve-profiles`).
    pub(crate) root: PathBuf,
    guard: OnceCell<Rc<HomeGuard>>,
}

impl ResolveProfiles {
    pub(crate) fn new(root: PathBuf) -> Self {
        Self {
            root,
            guard: OnceCell::new(),
        }
    }

    /// The folder of the one browser for hidden pages (Windows), of this program alone.
    pub(crate) fn browser(&self) -> PathBuf {
        self.root.join(format!("browser-{}", std::process::id()))
    }

    /// Hidden pages reach the internet through it only; it starts with the first of them.
    pub(crate) fn guard(&self) -> std::io::Result<Rc<HomeGuard>> {
        if let Some(guard) = self.guard.get() {
            return Ok(Rc::clone(guard));
        }
        let guard = Rc::new(guard_browser(&self.browser())?);
        Ok(Rc::clone(self.guard.get_or_init(|| guard)))
    }
}

/// Parameters needed to open one isolated hidden resolver browser.
pub(crate) struct ResolveLaunchSpec {
    pub(crate) id: String,
    pub(crate) url: Url,
    pub(crate) referer: Option<String>,
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) user_agent: Option<String>,
    /// The site's own clearance, the only thing the page shares with the check that was passed.
    pub(crate) clearance: Option<PassCookie>,
    pub(crate) script: Option<String>,
    pub(crate) matcher: Arc<ResolveMatcher>,
    pub(crate) profile_dir: PathBuf,
    /// The folder of the browser it opens in (Windows).
    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) browser: PathBuf,
    /// The page's only way out.
    pub(crate) guard: Rc<HomeGuard>,
}

/// Events produced by a platform resolver browser and drained on the helper's event loop.
pub(crate) enum ResolveBrowserEvent {
    /// Browser reported its default `User-Agent`.
    UserAgent(String),
    /// The site answered the page itself, with its check (`true`) or not.
    Answered(bool),
    /// A request matched `interceptUrl`.
    Intercept(MatchedUrl),
    /// A request matched `additionalUrls`.
    Additional(MatchedUrl),
    /// A request was observed and `script` should be evaluated against the page.
    RunScript,
    /// JavaScript `script` evaluation returned raw text (JSON-encoded on WebView2 / plain on WebKit).
    ScriptValue(String),
    /// Browser could not start or failed fatally.
    Unavailable { gone: bool, reason: String },
}

/// Event queue bridging async platform callbacks back into `HelperEvent::ResolveBrowser`.
#[derive(Clone)]
pub(crate) struct ResolveBrowserSource {
    id: String,
    proxy: EventLoopProxy<HelperEvent>,
    events: Arc<Mutex<VecDeque<ResolveBrowserEvent>>>,
}

impl ResolveBrowserSource {
    pub(crate) fn new(id: String, proxy: EventLoopProxy<HelperEvent>) -> Self {
        Self {
            id,
            proxy,
            events: Arc::default(),
        }
    }

    pub(crate) fn send(&self, event: ResolveBrowserEvent) {
        if let Ok(mut queue) = self.events.lock() {
            queue.push_back(event);
        }
        if self
            .proxy
            .send_event(HelperEvent::ResolveBrowser {
                id: self.id.clone(),
            })
            .is_err()
        {
            tracing::debug!(id = %self.id, "resolve event loop closed");
        }
    }

    pub(crate) fn take_event(&self) -> Option<ResolveBrowserEvent> {
        self.events.lock().ok()?.pop_front()
    }

    pub(crate) fn unavailable(&self, gone: bool, reason: impl Into<String>) {
        self.send(ResolveBrowserEvent::Unavailable {
            gone,
            reason: reason.into(),
        });
    }
}

/// Creates an always-hidden `tao` window and attaches the platform resolver WebView to it.
pub(crate) fn open_resolve_view(
    target: &EventLoopWindowTarget<HelperEvent>,
    context: &BrowserContext,
    spec: ResolveLaunchSpec,
    source: ResolveBrowserSource,
) -> Result<(ResolveView, Rc<Window>), (bool, String)> {
    let window = Rc::new(
        WindowBuilder::new()
            .with_title(format!("Resolve {}", spec.id))
            .with_inner_size(tao::dpi::LogicalSize::new(960.0, 720.0))
            .with_focused(false)
            .with_visible(false)
            .build(target)
            .map_err(|error| (false, format!("cannot open hidden resolve window: {error}")))?,
    );
    let view = ResolveView::open(context, &window, spec, source)?;
    Ok((view, window))
}

/// Removes a throwaway profile folder if present; returns `true` when gone or already absent.
pub(crate) fn try_remove_profile_dir(path: &Path) -> bool {
    if !path.exists() {
        return true;
    }
    match std::fs::remove_dir_all(path) {
        Ok(()) => true,
        Err(error) => {
            tracing::debug!(path = %path.display(), %error, "deferring throwaway profile cleanup");
            false
        }
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod platform {
    use super::*;

    pub(crate) struct ResolveView;

    impl ResolveView {
        pub(crate) fn open(
            _context: &BrowserContext,
            _window: &Rc<Window>,
            _spec: ResolveLaunchSpec,
            _source: ResolveBrowserSource,
        ) -> Result<Self, (bool, String)> {
            Err((
                true,
                "WebViewResolver is unavailable on this platform".to_owned(),
            ))
        }

        pub(crate) fn evaluate(&self, _script: &str, _done: impl Fn(String) + Send + 'static) {}
    }
}

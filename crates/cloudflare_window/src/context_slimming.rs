//! Shrinking a kept verified window (plan step H4, `docs/MEMORY.md`).
//!
//! The check needs the real page, but a window kept only for the sidecar's browser fetches needs
//! nothing more than a document of the same origin to run `fetch` from. A passed window that has
//! been quiet for a while is moved to a tiny page of that origin (on Linux a new browser holding a
//! page of our own given the site's origin as its base address; elsewhere the site's `robots.txt`),
//! so the heavy page's memory is freed. A browser setting could not do that: the page is live.
//!
//! Pure: the caller says what the window is doing and how long it has been quiet.

use std::time::Duration;

use url::Url;

/// The small page: it exists on nearly every site and is plain text. A site without it answers a
/// 404 page, which is still a document of the right origin.
const SLIM_PATH: &str = "/robots.txt";

/// How long a passed window stays on the site's own page, which loads in full although nobody sees
/// it: pictures, scripts and advertisements that can cost more than the whole check did.
#[derive(Debug, Clone, Copy)]
pub(crate) struct SlimDelays {
    /// The sidecar reaches the site through this window.
    pub(crate) needs_browser: Duration,
    /// The sidecar was handed the cookies and needs the window only if the site refuses them.
    pub(crate) has_cookies: Duration,
}

/// What decides whether to slim a window.
#[derive(Debug, Clone, Copy)]
pub(crate) struct SlimState {
    /// The check passed.
    pub(crate) passed: bool,
    /// Already moved to the small page.
    pub(crate) slimmed: bool,
    /// The sidecar's requests go through it.
    pub(crate) needs_browser: bool,
    /// A browser fetch is running in it.
    pub(crate) fetching: bool,
    /// Time since the window was last used.
    pub(crate) idle: Duration,
}

/// The small page of `target`'s site; `None` for an address that is not a web page.
pub(crate) fn slim_address(target: &Url) -> Option<Url> {
    matches!(target.scheme(), "http" | "https")
        .then(|| target.join(SLIM_PATH).ok())
        .flatten()
}

/// Whether to move the window to its small page now: passed, not already slim, no fetch running,
/// and quiet for long enough (so a fetch that is about to come meets the real page).
pub(crate) fn should_slim(state: &SlimState, delays: &SlimDelays) -> bool {
    let after = if state.needs_browser {
        delays.needs_browser
    } else {
        delays.has_cookies
    };
    state.passed && !state.slimmed && !state.fetching && state.idle >= after
}

#[cfg(test)]
#[path = "context_slimming_tests.rs"]
mod tests;

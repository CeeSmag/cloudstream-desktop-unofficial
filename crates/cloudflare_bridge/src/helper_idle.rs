//! When to close the verification helper (plan step 1f, `docs/MEMORY.md`).
//!
//! The helper is a browser engine (WebKitGTK / WebView2) with a hidden window per verified site:
//! 100-300 MB. It starts when a site needs a check and used to stay until the app closed. A quiet
//! helper is now closed after a limit the viewer chooses; the next check starts it again.

use std::time::Duration;

use crate::exchange_folders::ExchangeFolders;

/// What the decision depends on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct IdleInputs {
    /// Close after this much quiet; `None` = never.
    pub(crate) ttl: Option<Duration>,
    /// Time since the app last sent the helper a command or heard a status from it.
    pub(crate) since_last_command: Duration,
    /// Checks still waiting for the viewer or running.
    pub(crate) pending_requests: usize,
    /// Age of the newest browser-fetch file in the exchange folder (a fetch still in flight; the
    /// helper answers those itself and says `fetched` for each); `None` when there is none.
    pub(crate) since_last_fetch_file: Option<Duration>,
}

/// Whether the helper has been quiet long enough to close.
pub(crate) fn should_stop(inputs: &IdleInputs) -> bool {
    let Some(ttl) = inputs.ttl else {
        return false;
    };
    inputs.pending_requests == 0
        && inputs.since_last_command >= ttl
        && inputs.since_last_fetch_file.is_none_or(|age| age >= ttl)
}

/// Age of the newest file of a browser fetch or a hidden page, if any.
pub(crate) fn newest_fetch_file_age(exchange: &ExchangeFolders) -> Option<Duration> {
    exchange.newest_age(&["fetch", "resolve"])
}

#[cfg(test)]
#[path = "helper_idle_tests.rs"]
mod tests;

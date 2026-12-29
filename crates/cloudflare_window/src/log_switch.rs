//! The helper's log: its level, which the app can change while the helper runs, and one line that
//! says which build and browser settings the lines after it come from.
//!
//! A check looks at the level when it begins, so the next check follows a change; one that is under
//! way goes on as it began.

use cloudflare_window::webview_memory::Gpu;
use tracing::level_filters::LevelFilter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::reload::{self, Handle};
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::Registry;

pub(crate) struct LogSwitch(Handle<LevelFilter, Registry>);

fn level(is_detailed: bool) -> LevelFilter {
    if is_detailed {
        LevelFilter::DEBUG
    } else {
        LevelFilter::INFO
    }
}

/// True while the detailed log is on.
pub(crate) fn is_detailed() -> bool {
    tracing::enabled!(tracing::Level::DEBUG)
}

impl LogSwitch {
    /// Starts the log on standard output; None when that is not possible.
    pub(crate) fn install(is_detailed: bool) -> Option<Self> {
        let (filter, handle) = reload::Layer::new(level(is_detailed));
        let lines = tracing_subscriber::fmt::layer()
            .with_writer(std::io::stdout)
            .with_ansi(false)
            .with_target(false);
        tracing_subscriber::registry()
            .with(filter)
            .with(lines)
            .try_init()
            .ok()?;
        Some(Self(handle))
    }

    pub(crate) fn set(&self, is_detailed: bool) {
        if let Err(error) = self.0.reload(level(is_detailed)) {
            tracing::warn!(%error, "could not change how much is logged");
        }
    }
}

/// Which build this is and what its browser may use, for the detailed log.
pub(crate) fn tell_setup(max_windows: usize) {
    if is_detailed() {
        let gpu = Gpu::from_env();
        tracing::debug!(
            version = env!("CARGO_PKG_VERSION"), build = %cloudflare_bridge::build_mark(),
            ?gpu, max_windows, "setup of the verification helper"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_check_that_begins_after_the_switch_goes_by_it() {
        let (filter, handle) = reload::Layer::new(level(false));
        let log = LogSwitch(handle);
        let subscriber = tracing_subscriber::registry().with(filter);
        tracing::subscriber::with_default(subscriber, || {
            assert!(!is_detailed());
            log.set(true);
            assert!(is_detailed());
            log.set(false);
            assert!(!is_detailed());
        });
    }
}

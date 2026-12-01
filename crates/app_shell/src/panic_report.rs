//! Writes every panic to the app log before the default handling runs.
//!
//! The product build has no console (`windows_subsystem = "windows"`), so a panic's message went
//! to a stderr nobody reads: a panic on the UI thread closed the app with nothing in the log (a
//! title page that borrowed its session twice did exactly that). The hook logs where it happened,
//! on which thread, what it said and a backtrace, then hands over to the previous hook, so a
//! console run still prints it and a worker thread's panic still ends only that thread.

use std::any::Any;
use std::backtrace::Backtrace;
use std::panic::{Location, PanicHookInfo};

/// Log target of panic reports (kept in the main log at every level filter that shows errors).
pub(crate) const PANIC_TARGET: &str = "cloudstream::panic";

/// What one panic said, ready to log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PanicReport {
    pub(crate) thread: String,
    pub(crate) location: String,
    pub(crate) message: String,
}

impl PanicReport {
    /// Reads a panic's payload (`&str` or `String`, as `panic!` makes them), place and thread.
    pub(crate) fn of(
        payload: &(dyn Any + Send),
        location: Option<&Location<'_>>,
        thread: Option<&str>,
    ) -> Self {
        let message = payload
            .downcast_ref::<&str>()
            .map(|text| (*text).to_owned())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "(a panic without a text message)".to_owned());
        Self {
            thread: thread.unwrap_or("(unnamed)").to_owned(),
            location: location.map_or_else(
                || "(unknown place)".to_owned(),
                |place| format!("{}:{}:{}", place.file(), place.line(), place.column()),
            ),
            message,
        }
    }
}

/// Installs the hook once at start-up, after logging is set up.
pub fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log_panic(info);
        previous(info);
    }));
}

fn log_panic(info: &PanicHookInfo<'_>) {
    let report = PanicReport::of(
        info.payload(),
        info.location(),
        std::thread::current().name(),
    );
    // Release builds strip symbols: the frames are addresses there, the place above is exact.
    let backtrace = Backtrace::force_capture();
    tracing::error!(
        target: PANIC_TARGET,
        thread = %report.thread,
        location = %report.location,
        message = %report.message,
        %backtrace,
        "the app hit a bug (panic); if this is the UI thread, the app closes now"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_panic_is_read_with_its_place_and_thread() {
        let place = Location::caller();
        let payload: Box<dyn Any + Send> = Box::new("RefCell already borrowed");
        let report = PanicReport::of(payload.as_ref(), Some(place), Some("main"));
        assert_eq!(report.message, "RefCell already borrowed");
        assert_eq!(report.thread, "main");
        assert!(
            report.location.contains("panic_report.rs:"),
            "{}",
            report.location
        );
    }

    #[test]
    fn a_formatted_panic_and_an_odd_payload_are_both_described() {
        let formatted: Box<dyn Any + Send> = Box::new(format!("index {} out of range", 3));
        let report = PanicReport::of(formatted.as_ref(), None, None);
        assert_eq!(report.message, "index 3 out of range");
        assert_eq!(report.location, "(unknown place)");
        assert_eq!(report.thread, "(unnamed)");
        let odd: Box<dyn Any + Send> = Box::new(42_u8);
        assert_eq!(
            PanicReport::of(odd.as_ref(), None, None).message,
            "(a panic without a text message)"
        );
    }
}

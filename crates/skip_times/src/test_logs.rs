//! Captures the levels this thread logs, so tests can prove an expected answer is not reported as a failure.
//!
//! One global subscriber (installed once for the test binary) listens to every event and records it for the
//! thread that logged it, while that thread captures. A scoped subscriber per test is not used: `tracing`
//! caches per call site whether anyone listens, and a test running in parallel could leave a call site cached
//! as "nobody listens", so a capture would miss events.

use std::cell::RefCell;
use std::sync::Once;

use tracing::{Event, Level, Subscriber};
use tracing_subscriber::layer::{Context, SubscriberExt};
use tracing_subscriber::Layer;

thread_local! {
    static CAPTURE: RefCell<Option<Vec<Level>>> = const { RefCell::new(None) };
}

/// Records the level of every event into the logging thread's capture, if it captures.
struct ThreadLevels;

impl<S: Subscriber> Layer<S> for ThreadLevels {
    fn on_event(&self, event: &Event<'_>, _context: Context<'_, S>) {
        CAPTURE.with(|capture| {
            if let Some(levels) = capture.borrow_mut().as_mut() {
                levels.push(*event.metadata().level());
            }
        });
    }
}

fn install_once() {
    static INSTALL: Once = Once::new();
    INSTALL.call_once(|| {
        let subscriber = tracing_subscriber::registry().with(ThreadLevels);
        // Nothing else in this test binary installs one; if something did, captures would stay empty and
        // the tests that expect a warning would fail loudly rather than pass silently.
        let _ = tracing::subscriber::set_global_default(subscriber);
    });
}

/// Runs `work` and returns, with its result, the level of every event this thread logged meanwhile.
pub(crate) fn levels_logged<T>(work: impl FnOnce() -> T) -> (T, Vec<Level>) {
    install_once();
    CAPTURE.with(|capture| *capture.borrow_mut() = Some(Vec::new()));
    let result = work();
    let levels = CAPTURE.with(|capture| capture.borrow_mut().take().unwrap_or_default());
    (result, levels)
}

#[test]
fn a_capture_holds_this_thread_s_events_only() {
    let ((), mine) = levels_logged(|| {
        tracing::warn!("from the capturing thread");
        std::thread::spawn(|| tracing::error!("from another thread"))
            .join()
            .expect("thread");
    });
    assert_eq!(mine, vec![Level::WARN]);
}

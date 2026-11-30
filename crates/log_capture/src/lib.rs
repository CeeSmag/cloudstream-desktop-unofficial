//! Captures what the current thread logs, for tests (see the README for why one global subscriber).
#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::io;
use std::sync::Once;

use tracing::{Event, Level, Subscriber};
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::layer::{Context, SubscriberExt};
use tracing_subscriber::Layer;

/// What one thread logged while it captured.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Captured {
    /// Every line, formatted as the app's text log formats it (no colours).
    pub text: String,
    /// The level of every event, in order.
    pub levels: Vec<Level>,
}

impl Captured {
    /// True when nothing was logged above `level` (`Level::DEBUG` means: no info, warning or error).
    pub fn nothing_above(&self, level: Level) -> bool {
        self.levels.iter().all(|logged| *logged >= level)
    }

    /// How many events were logged at exactly `level`.
    pub fn count(&self, level: Level) -> usize {
        self.levels
            .iter()
            .filter(|logged| **logged == level)
            .count()
    }
}

thread_local! {
    static CAPTURE: RefCell<Option<Captured>> = const { RefCell::new(None) };
}

/// Writes formatted lines into the logging thread's capture, if it captures.
struct ThreadText;

impl io::Write for ThreadText {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        CAPTURE.with(|capture| {
            if let Some(captured) = capture.borrow_mut().as_mut() {
                captured.text.push_str(&String::from_utf8_lossy(bytes));
            }
        });
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

struct ThreadWriters;

impl<'a> MakeWriter<'a> for ThreadWriters {
    type Writer = ThreadText;

    fn make_writer(&'a self) -> Self::Writer {
        ThreadText
    }
}

/// Records the level of every event into the logging thread's capture, if it captures.
struct ThreadLevels;

impl<S: Subscriber> Layer<S> for ThreadLevels {
    fn on_event(&self, event: &Event<'_>, _context: Context<'_, S>) {
        CAPTURE.with(|capture| {
            if let Some(captured) = capture.borrow_mut().as_mut() {
                captured.levels.push(*event.metadata().level());
            }
        });
    }
}

fn install_once() {
    static INSTALL: Once = Once::new();
    INSTALL.call_once(|| {
        let subscriber = tracing_subscriber::registry()
            .with(
                tracing_subscriber::fmt::layer()
                    .with_writer(ThreadWriters)
                    .with_ansi(false),
            )
            .with(ThreadLevels);
        // Only this helper installs one in a test binary. If something else did first, captures stay
        // empty, and every test that expects a line fails loudly instead of passing silently.
        let _ = tracing::subscriber::set_global_default(subscriber);
    });
}

/// Runs `work` and returns, with its result, what this thread logged meanwhile (every level).
pub fn captured<T>(work: impl FnOnce() -> T) -> (T, Captured) {
    install_once();
    CAPTURE.with(|capture| *capture.borrow_mut() = Some(Captured::default()));
    let result = work();
    let logged = CAPTURE.with(|capture| capture.borrow_mut().take().unwrap_or_default());
    (result, logged)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_capture_holds_this_thread_s_lines_and_levels_only() {
        let ((), mine) = captured(|| {
            tracing::warn!("from the capturing thread");
            std::thread::spawn(|| tracing::error!("from another thread"))
                .join()
                .expect("thread");
        });
        assert!(mine.text.contains("from the capturing thread"), "{mine:?}");
        assert!(!mine.text.contains("from another thread"), "{mine:?}");
        assert_eq!(mine.levels, vec![Level::WARN]);
        let ((), next) = captured(|| ());
        assert_eq!(next, Captured::default(), "each capture starts empty");
    }

    #[test]
    fn nothing_above_and_count_read_the_levels() {
        let ((), logged) = captured(|| {
            tracing::debug!("detail");
            tracing::info!("step");
            tracing::info!("another step");
        });
        assert!(logged.nothing_above(Level::INFO));
        assert!(!logged.nothing_above(Level::DEBUG));
        assert_eq!(logged.count(Level::INFO), 2);
        assert_eq!(logged.count(Level::WARN), 0);
    }
}

//! Captures what the current thread logs, for tests (see the README for why one global subscriber).
#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::io;
use std::sync::{Once, OnceLock};

use tracing::dispatcher::{set_global_default, Dispatch};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::filter::LevelFilter;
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

fn listener() -> Dispatch {
    let text = tracing_subscriber::fmt::layer()
        .with_writer(ThreadWriters)
        .with_ansi(false);
    Dispatch::new(tracing_subscriber::registry().with(text).with(ThreadLevels))
}

/// Known to `tracing` next to the listener, and wants nothing.
///
/// `tracing` settles once per call site whether anyone listens. While it knows a single listener, it
/// asks not that one but whichever the logging thread has, and until ours is in charge that is none: a
/// line some thread reached at that moment stayed silent for every thread, for the rest of the run.
/// With two known it asks both, in charge or not.
fn silent() -> Dispatch {
    Dispatch::new(tracing_subscriber::registry().with(LevelFilter::OFF))
}

static INSTALL: Once = Once::new();
static SILENT: OnceLock<Dispatch> = OnceLock::new();

/// Sets the listener up, once per program; `before_in_charge` runs when `tracing` knows it but does
/// not send it every thread's lines yet (the race test holds that moment open).
fn install(before_in_charge: impl FnOnce()) {
    INSTALL.call_once(|| {
        SILENT.get_or_init(silent);
        let listener = listener();
        before_in_charge();
        // Only this helper installs one in a test binary. If something else did first, captures stay
        // empty, and every test that expects a line fails loudly instead of passing silently.
        let _ = set_global_default(listener);
    });
}

/// Runs `work` and returns, with its result, what this thread logged meanwhile (every level).
pub fn captured<T>(work: impl FnOnce() -> T) -> (T, Captured) {
    install(|| ());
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

    /// Set for the program the race test starts.
    const IS_ROUND: &str = "CS_LOG_CAPTURE_ROUND";

    /// A list of functions that log one line each, every one a call site of its own.
    macro_rules! call_sites {
        ($($number:literal)*) => { [$(|| tracing::warn!("line {}", $number)),*] };
    }

    const LINES: [fn(); 16] = call_sites!(0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15);

    fn log_every_line() {
        LINES.iter().for_each(|line| line());
    }

    /// Race: other threads log while the program's first capture sets the listener up, and it misses
    /// none of the lines they reached at that moment. Without `silent` it misses all of them. The
    /// listener is set up once per program, so this happens in a program of its own.
    #[test]
    fn the_first_capture_misses_no_line_that_other_threads_reached_while_it_began() {
        if std::env::var_os(IS_ROUND).is_some() {
            install(|| {
                std::thread::scope(|scope| {
                    (0..8).for_each(|_| drop(scope.spawn(log_every_line)));
                });
            });
            let ((), logged) = captured(log_every_line);
            assert_eq!(logged.count(Level::WARN), LINES.len());
            return;
        }
        let this_test =
            "tests::the_first_capture_misses_no_line_that_other_threads_reached_while_it_began";
        let round = std::process::Command::new(std::env::current_exe().expect("this program"))
            .args(["--exact", this_test])
            .env(IS_ROUND, "1")
            .output()
            .expect("the round ran");
        let told = String::from_utf8_lossy(&round.stdout);
        assert!(round.status.success(), "{told}");
        assert!(told.contains("1 passed"), "the round did not run: {told}");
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

//! Runs work off the UI thread and channels its results back.
//!
//! A result wakes the UI thread at once. However many results come in, one wake at a time is on
//! its way, and the UI's regular tick picks up what a wake could not (no event loop yet).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread;

use crate::ui_events::UiEvent;

/// Asks the UI thread to pick up the results; false when it could not be asked.
type WakeUi = Box<dyn Fn() -> bool + Send + Sync>;

struct Waker {
    wake: WakeUi,
    /// A wake is on its way to the UI thread.
    is_on_its_way: AtomicBool,
}

impl Waker {
    fn wake_once(&self) {
        if !self.is_on_its_way.swap(true, Ordering::SeqCst) && !(self.wake)() {
            self.is_on_its_way.store(false, Ordering::SeqCst);
        }
    }

    /// Reads what is waiting. A result that comes in meanwhile sends a wake of its own, so none
    /// can slip in after the reading and wait there unseen.
    fn pick_up<T>(&self, read: impl FnOnce() -> T) -> T {
        self.is_on_its_way.store(false, Ordering::SeqCst);
        read()
    }
}

/// The UI thread's end of the result channel.
pub(crate) struct EventPump {
    tx: Sender<UiEvent>,
    rx: Receiver<UiEvent>,
    waker: Arc<Waker>,
}

impl EventPump {
    /// `wake` runs on the worker threads and must make the UI thread call [`Self::drain`] soon.
    pub(crate) fn new(wake: impl Fn() -> bool + Send + Sync + 'static) -> Self {
        let (tx, rx) = mpsc::channel();
        let waker = Arc::new(Waker {
            wake: Box::new(wake),
            is_on_its_way: AtomicBool::new(false),
        });
        Self { tx, rx, waker }
    }

    /// A sender that worker threads can own.
    pub(crate) fn sender(&self) -> UiSender {
        UiSender {
            tx: self.tx.clone(),
            waker: Arc::clone(&self.waker),
        }
    }

    /// Everything that arrived since the last call, oldest first.
    pub(crate) fn drain(&self) -> Vec<UiEvent> {
        self.waker.pick_up(|| self.rx.try_iter().collect())
    }
}

/// Worker threads hand their results to the UI through this.
#[derive(Clone)]
pub(crate) struct UiSender {
    tx: Sender<UiEvent>,
    waker: Arc<Waker>,
}

impl UiSender {
    /// Hands `event` to the UI. When the window is already gone nobody is left to show it, so the
    /// event is dropped on purpose (logged at debug level).
    pub(crate) fn send(&self, event: UiEvent) {
        if let Err(error) = self.tx.send(event) {
            tracing::debug!(event = ?error.0, "UI is gone; dropping a background result");
            return;
        }
        self.waker.wake_once();
    }

    /// Makes the UI look at everything that is waiting for it, soon.
    pub(crate) fn wake(&self) {
        self.waker.wake_once();
    }

    /// Shows a one-line notice.
    pub(crate) fn notice(&self, text: impl Into<String>) {
        self.send(UiEvent::Notice(text.into()));
    }
}

/// Runs `work` on its own named thread.
pub(crate) fn spawn_work(name: &'static str, work: impl FnOnce() + Send + 'static) {
    if let Err(error) = thread::Builder::new().name(name.into()).spawn(work) {
        tracing::error!(%error, thread = name, "could not start a background thread");
    }
}

#[cfg(test)]
#[path = "background_work_tests.rs"]
mod tests;

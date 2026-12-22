//! Holds a video back until its pictures have somewhere to go.
//!
//! mpv drops a stream's pictures for good (or gives the stream up) when it opens before the app's
//! OpenGL context is attached, and a host that answers at once is quicker than the window's next
//! redraw. The gate keeps the address until then. It also remembers the video that is playing, so
//! it can be opened again when the output changes under it.

use std::sync::{Mutex, MutexGuard, PoisonError};

use player_api::PlayerError;

/// Tells mpv to open an address.
type Load = Box<dyn Fn(&str) -> Result<(), PlayerError> + Send + Sync>;

/// The one way a stream is opened.
pub(crate) struct LoadGate {
    load: Load,
    state: Mutex<GateState>,
}

#[derive(Default)]
struct GateState {
    is_open: bool,
    /// The stream asked for last, until the player stops.
    stream: Option<String>,
    /// `stream` has not been handed to mpv yet.
    is_waiting: bool,
}

impl LoadGate {
    pub(crate) fn new(is_open: bool, load: Load) -> Self {
        Self {
            load,
            state: Mutex::new(GateState {
                is_open,
                ..GateState::default()
            }),
        }
    }

    fn lock(&self) -> MutexGuard<'_, GateState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Opens `url` now, or as soon as the gate opens. Replaces a stream that still waits.
    pub(crate) fn load(&self, url: &str) -> Result<(), PlayerError> {
        let mut state = self.lock();
        state.stream = Some(url.to_owned());
        state.is_waiting = !state.is_open;
        if state.is_waiting {
            tracing::debug!("the video waits for its output");
            return Ok(());
        }
        // Handed to mpv under the lock, so two streams never reach it in the wrong order. mpv only
        // queues it: the stream itself is opened by mpv's own thread.
        (self.load)(url)
    }

    /// The output is ready: opens the stream that waited, if any.
    pub(crate) fn open(&self) -> Result<(), PlayerError> {
        let mut state = self.lock();
        state.is_open = true;
        if !std::mem::take(&mut state.is_waiting) {
            return Ok(());
        }
        state.stream.as_deref().map_or(Ok(()), &self.load)
    }

    /// The output is gone; streams wait from here on.
    pub(crate) fn close(&self) {
        self.lock().is_open = false;
    }

    /// The output changes under the stream that plays: it is opened again with the next output.
    /// True when there is such a stream.
    pub(crate) fn close_and_reopen_later(&self) -> bool {
        let mut state = self.lock();
        state.is_open = false;
        state.is_waiting = state.stream.is_some();
        state.is_waiting
    }

    /// The player stopped: nothing waits any more.
    pub(crate) fn forget(&self) {
        let mut state = self.lock();
        state.stream = None;
        state.is_waiting = false;
    }
}

#[cfg(test)]
#[path = "load_gate_tests.rs"]
mod tests;

//! mpv presents on a surface of its own ([`DirectVideoTarget`]).
//!
//! mpv makes the surface on its own thread, 50 ms and more after it starts. A short-lived thread
//! waits for it, so that the thread that draws the window never asks mpv while it is busy. When
//! no surface comes, or it cannot be shown, the output is given up, once, and the player goes on
//! with another one.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use player_api::{DirectVideoTarget, PlayerSurface};

use crate::mpv_api::MpvHandle;
use crate::picture_size::PictureSize;

/// How long the surface may take. A slow PC compiles shaders first; a PC that cannot do it says
/// so in mpv's log long before.
const SURFACE_LIMIT: Duration = Duration::from_secs(5);
/// How often mpv is asked for it.
const ASK_EVERY: Duration = Duration::from_millis(10);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Surface {
    /// mpv is still making it.
    Starting,
    /// mpv presents on the surface at this address.
    Ready(usize),
    /// Not used any more: another output took over, or the player closes.
    GivenUp,
}

/// The state of mpv's own surface.
pub(crate) struct DirectOutput {
    surface: Mutex<Surface>,
    size: Arc<PictureSize>,
    /// Moves the player to its other output.
    on_given_up: Box<dyn Fn() + Send + Sync>,
}

impl DirectOutput {
    pub(crate) fn new(size: Arc<PictureSize>, on_given_up: Box<dyn Fn() + Send + Sync>) -> Self {
        Self {
            surface: Mutex::new(Surface::Starting),
            size,
            on_given_up,
        }
    }

    /// Waits for mpv's surface on a thread of its own.
    pub(crate) fn wait_in_background(output: &Arc<Self>, handle: &Arc<MpvHandle>) {
        let (output, handle) = (Arc::clone(output), Arc::clone(handle));
        let waiting = Arc::clone(&output);
        let spawned = std::thread::Builder::new()
            .name("mpv-surface".to_owned())
            .spawn(move || {
                let ask = || surface_address(handle.get_string("display-swapchain").as_deref());
                waiting.wait_for_surface(ask, SURFACE_LIMIT);
            });
        if let Err(error) = spawned {
            output.give_up(&format!("no thread to wait for the surface: {error}"));
        }
    }

    fn wait_for_surface(&self, ask: impl Fn() -> Option<usize>, limit: Duration) {
        let begun = Instant::now();
        while *self.lock() == Surface::Starting {
            // Asked without the lock: mpv answers only between the steps of its own work.
            if let Some(address) = ask() {
                self.note_ready(address, begun.elapsed());
                return;
            }
            if begun.elapsed() >= limit {
                self.give_up("mpv made no picture surface");
                return;
            }
            std::thread::sleep(ASK_EVERY);
        }
    }

    fn note_ready(&self, address: usize, took: Duration) {
        let mut surface = self.lock();
        if *surface == Surface::Starting {
            *surface = Surface::Ready(address);
            tracing::info!(
                elapsed_ms = took.as_millis() as u64,
                "mpv presents on a surface of its own (direct video)"
            );
        }
    }

    fn lock(&self) -> MutexGuard<'_, Surface> {
        self.surface.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether pictures come this way (or will, as soon as the surface exists).
    pub(crate) fn is_in_use(&self) -> bool {
        *self.lock() != Surface::GivenUp
    }

    /// The player closes: the surface is not handed out any more. Call before mpv is let go.
    pub(crate) fn close(&self) {
        *self.lock() = Surface::GivenUp;
    }
}

impl DirectVideoTarget for DirectOutput {
    fn surface(&self) -> Option<PlayerSurface> {
        // Held while a reference is added: mpv closes this output only after `GivenUp` is set.
        match *self.lock() {
            Surface::Ready(address) => com_surface(address),
            Surface::Starting | Surface::GivenUp => None,
        }
    }

    fn enlargement(&self) -> f32 {
        self.size.enlargement()
    }

    fn give_up(&self, reason: &str) {
        let before = std::mem::replace(&mut *self.lock(), Surface::GivenUp);
        if before == Surface::GivenUp {
            return;
        }
        tracing::warn!(reason, "direct video does not work here; using another way");
        (self.on_given_up)();
    }
}

#[cfg(windows)]
use crate::com_surface::com_surface;

#[cfg(not(windows))]
fn com_surface(_address: usize) -> Option<PlayerSurface> {
    None
}

/// The address in mpv's `display-swapchain` answer; `None` while there is no surface.
fn surface_address(answer: Option<&str>) -> Option<usize> {
    answer?
        .trim()
        .parse::<usize>()
        .ok()
        .filter(|address| *address != 0)
}

#[cfg(test)]
#[path = "direct_output_tests.rs"]
mod tests;

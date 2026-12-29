//! Where one player's pictures go, best first: a surface of its own that Windows shows behind the
//! app (`direct_output.rs`), a texture of the app's OpenGL context (`mpv_gl_output.rs`), pictures
//! in memory (`frame_renderer.rs`). A way that does not work on this PC hands over to the next one
//! without the viewer doing anything.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use player_api::{DirectVideoTarget, GlVideoTarget, VideoFrame};

use crate::direct_output::DirectOutput;
use crate::frame_renderer::{
    start_embedding, start_embedding_into, FrameRenderer, FrameShared, INITIAL_SURFACE,
};
use crate::load_gate::LoadGate;
use crate::mpv_api::MpvHandle;
use crate::mpv_gl_output::GlOutput;
use crate::picture_size::PictureSize;
use crate::player_configuration::{apply_optional_options, EMBEDDED_SW_OPTIONS};
use crate::status_tracker::StatusTracker;

/// Which ways an embedded player may use, decided when it is configured.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct OutputWays {
    /// mpv accepted a surface of its own.
    pub(crate) direct: bool,
    /// The app offers its OpenGL context.
    pub(crate) texture: bool,
}

impl OutputWays {
    /// Whether a video may open before the app has attached anything.
    pub(crate) fn is_ready_at_once(self) -> bool {
        self.direct || !self.texture
    }
}

/// The parts of the player its outputs work with.
#[derive(Clone)]
pub(crate) struct OutputParts {
    pub(crate) handle: Arc<MpvHandle>,
    pub(crate) tracker: Arc<StatusTracker>,
    pub(crate) gate: Arc<LoadGate>,
    /// The size mpv draws at.
    pub(crate) size: Arc<PictureSize>,
    /// See `PlayerOptions::direct_output`.
    pub(crate) direct_switch: Arc<AtomicBool>,
}

type SharedRenderer = Arc<Mutex<Option<FrameRenderer>>>;

/// The outputs of one player; empty for a player with a window of its own.
#[derive(Default)]
pub(crate) struct VideoOutputs {
    // Emptied before mpv is let go (`close`), so the render context never outlives it.
    renderer: SharedRenderer,
    frames: Option<Arc<FrameShared>>,
    gl: Option<Arc<GlOutput>>,
    direct: Option<Arc<DirectOutput>>,
}

impl VideoOutputs {
    /// Starts the best way in `ways`, with the next one ready to take over.
    pub(crate) fn start(parts: &OutputParts, ways: OutputWays) -> Self {
        if !ways.direct && !ways.texture {
            let (renderer, frames) = start_embedding(&parts.handle);
            return Self {
                renderer: Arc::new(Mutex::new(renderer)),
                frames,
                ..Self::default()
            };
        }
        parts.size.set_can_enlarge(true);
        let frames = Arc::new(FrameShared::new(INITIAL_SURFACE.0, INITIAL_SURFACE.1));
        let renderer = SharedRenderer::default();
        let into_memory = into_memory(parts, &frames, &renderer);
        let direct = ways.direct.then(|| {
            // Without the app's context the pictures go into memory next.
            let next = (!ways.texture).then(|| into_memory.clone());
            start_direct(parts, next)
        });
        let gl = ways.texture.then(|| {
            let fall_back = into_memory.clone();
            Arc::new(GlOutput::new(parts.clone(), Box::new(move || fall_back())))
        });
        Self {
            renderer,
            frames: Some(frames),
            gl,
            direct,
        }
    }

    pub(crate) fn is_embedded(&self) -> bool {
        self.frames.is_some()
    }

    pub(crate) fn direct(&self) -> Option<&Arc<DirectOutput>> {
        self.direct.as_ref().filter(|direct| direct.is_in_use())
    }

    pub(crate) fn direct_target(&self) -> Option<Arc<dyn DirectVideoTarget>> {
        let direct = Arc::clone(self.direct()?);
        Some(direct)
    }

    pub(crate) fn gl_target(&self) -> Option<Arc<dyn GlVideoTarget>> {
        if self.direct().is_some() {
            return None;
        }
        let gl = self.gl.as_ref().filter(|gl| !gl.has_failed())?;
        let target: Arc<dyn GlVideoTarget> = Arc::clone(gl) as Arc<dyn GlVideoTarget>;
        Some(target)
    }

    pub(crate) fn latest_frame(&self, last_seen_serial: u64) -> Option<Arc<VideoFrame>> {
        if self.direct().is_some() || self.gl.as_ref().is_some_and(|gl| !gl.has_failed()) {
            return None;
        }
        self.frames.as_ref()?.latest(last_seen_serial)
    }

    /// The picture area changed; `parts` are the player's own.
    pub(crate) fn set_size(&self, parts: (&MpvHandle, &PictureSize), width: u32, height: u32) {
        let (handle, size) = parts;
        size.set_window(width, height);
        if let Some(frames) = &self.frames {
            frames.set_size(width, height);
        }
        if self.direct().is_some() {
            hand_size_to_mpv(size, handle);
        }
    }

    /// Forgets the last picture.
    pub(crate) fn clear(&self) {
        if let Some(frames) = &self.frames {
            frames.clear();
        }
    }

    /// Lets go of everything that uses mpv, before mpv itself goes.
    pub(crate) fn close(&self) {
        if let Some(direct) = &self.direct {
            direct.close();
        }
        // Also while an `Arc<GlOutput>` still lives briefly on another thread.
        drop(
            self.renderer
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take(),
        );
    }
}

/// Tells mpv how large the pictures on its own surface are to be.
pub(crate) fn hand_size_to_mpv(size: &PictureSize, handle: &MpvHandle) {
    size.hand_over(|(width, height)| {
        let size = composition_size(width, height);
        if let Err(error) = handle.set_property("d3d11-composition-size", &size) {
            tracing::warn!(%error, size, "mpv did not take the size of its pictures");
        }
    });
}

/// mpv's way of writing a size.
pub(crate) fn composition_size(width: u32, height: u32) -> String {
    format!("{}x{}", width.max(2), height.max(2))
}

/// Starts pictures in memory and lets the video that waited for an output go on.
fn into_memory(
    parts: &OutputParts,
    frames: &Arc<FrameShared>,
    renderer: &SharedRenderer,
) -> Arc<dyn Fn() + Send + Sync> {
    let (parts, frames, renderer) = (parts.clone(), Arc::clone(frames), Arc::clone(renderer));
    Arc::new(move || {
        parts.size.set_can_enlarge(false);
        apply_optional_options(&parts.handle, EMBEDDED_SW_OPTIONS);
        let started = start_embedding_into(&parts.handle, Arc::clone(&frames));
        *renderer.lock().unwrap_or_else(PoisonError::into_inner) = started;
        parts.open_waiting_video();
    })
}

/// mpv's own surface. When it is given up, `next` starts the following way; without one the app
/// attaches its OpenGL context at its next redraw.
fn start_direct(
    parts: &OutputParts,
    next: Option<Arc<dyn Fn() + Send + Sync>>,
) -> Arc<DirectOutput> {
    let for_fallback = parts.clone();
    let direct = Arc::new(DirectOutput::new(
        Arc::clone(&parts.size),
        Box::new(move || {
            for_fallback.leave_own_surface();
            if let Some(next) = &next {
                next();
            }
        }),
    ));
    DirectOutput::wait_in_background(&direct, &parts.handle);
    direct
}

impl OutputParts {
    /// The output is there: opens the video that waited for it.
    pub(crate) fn open_waiting_video(&self) {
        if let Err(error) = self.gate.open() {
            tracing::warn!(%error, "the video that waited for its output could not be opened");
            self.tracker.fail(error.to_string());
        }
    }

    /// Takes mpv off its own surface. The video that plays is closed and opened again, at the same
    /// place, by the output that takes over: mpv would give it up without one.
    fn leave_own_surface(&self) {
        self.direct_switch.store(false, Ordering::SeqCst);
        let position_ms = self.tracker.snapshot().position_ms;
        if self.gate.close_and_reopen_later() {
            self.apply("stop", self.handle.command(&["stop"]));
            self.tracker.begin_loading();
            if position_ms > 0 {
                let start = format!("{:.1}", position_ms as f64 / 1000.0);
                self.apply("start", self.handle.set_property("start", &start));
            }
        }
        for (name, value) in [("force-window", "no"), ("vo", "libmpv")] {
            self.apply(name, self.handle.set_property(name, value));
        }
    }

    fn apply(&self, what: &str, result: Result<(), player_api::PlayerError>) {
        if let Err(error) = result {
            tracing::warn!(%error, what, "mpv did not follow the change of output");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_video_waits_only_for_the_apps_own_context() {
        let ways = |direct, texture| OutputWays { direct, texture };
        assert!(ways(true, true).is_ready_at_once());
        assert!(ways(true, false).is_ready_at_once());
        assert!(ways(false, false).is_ready_at_once(), "into memory");
        assert!(!ways(false, true).is_ready_at_once());
    }

    #[test]
    fn a_window_without_a_size_still_gives_mpv_a_valid_one() {
        assert_eq!(composition_size(2560, 1440), "2560x1440");
        assert_eq!(composition_size(0, 0), "2x2");
    }
}

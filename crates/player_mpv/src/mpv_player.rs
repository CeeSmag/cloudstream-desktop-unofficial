use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;

use player_api::{
    describe_languages, CacheLimits, GlVideoTarget, Language, MediaTrack, PlaybackRequest,
    PlaybackStatus, PlayerError, SubtitleSource, TrackKind, VideoFrame, VideoPlayer,
};

use crate::audio_attacher::{attach_external_audio_in_background, ExternalAudioRequest};
use crate::event_worker::EventWorker;
use crate::external_tracks::{remove_external_tracks, virtual_index, ExternalTracks};
use crate::frame_renderer::{
    start_embedding, start_embedding_into, wants_embedding, FrameRenderer, FrameShared,
    INITIAL_SURFACE,
};
use crate::loadfile_log::log_loadfile;
use crate::mpv_api::{MpvApi, MpvHandle};
use crate::mpv_gl_output::GlOutput;
use crate::mpv_log::log_level;
use crate::mpv_option_format::{apply_request_options, subtitle_label};
pub use crate::player_configuration::PlayerOptions;
use crate::player_configuration::{apply_optional_options, configure, EMBEDDED_SW_OPTIONS};
use crate::preferred_audio::{alang_value, AudioPreference};
use crate::preferred_subtitles::SubtitlePreference;
use crate::status_tracker::StatusTracker;
use crate::track_reader::read_tracks;

/// Highest volume accepted; mpv itself allows amplifying up to 130.
const MAX_VOLUME_PERCENT: u8 = 130;

/// `VideoPlayer` backed by libmpv: embedded (pictures handed to the app) or in mpv's own window.
pub struct MpvPlayer {
    tracker: Arc<StatusTracker>,
    external_tracks: Arc<ExternalTracks>,
    stop_flag: Arc<AtomicBool>,
    stream_generation: Arc<AtomicU64>,
    audio_preference: Arc<AudioPreference>,
    subtitle_preference: Arc<SubtitlePreference>,
    event_thread: Option<JoinHandle<()>>,
    frames: Option<Arc<FrameShared>>,
    /// Zero-copy output into the app's GL context, when the options asked for it.
    gl: Option<Arc<GlOutput>>,
    // Dropped before `handle` (declaration order) so the render context never outlives mpv.
    _renderer: Arc<Mutex<Option<FrameRenderer>>>,
    handle: Arc<MpvHandle>,
}

impl MpvPlayer {
    #[tracing::instrument(level = "debug", skip_all)]
    fn unpause_before_new_stream(&self) {
        if let Err(error) = self.handle.set_property("pause", "no") {
            tracing::warn!(%error, "could not clear the pause flag");
        }
    }

    /// Discovers candidate libmpv library paths and starts the player with the first working one.
    pub fn auto_detect(options: &PlayerOptions) -> Result<Self, PlayerError> {
        crate::libmpv_locator::auto_detect_player(options)
    }

    /// Loads libmpv from `library_path` and starts an idle player.
    #[tracing::instrument(level = "debug", skip_all, fields(library_path = ?library_path), err)]
    pub fn new(library_path: &Path, options: &PlayerOptions) -> Result<Self, PlayerError> {
        let api = Arc::new(MpvApi::load(library_path)?);
        let embedded = wants_embedding(&api, options);
        let handle = Arc::new(MpvHandle::create(api)?);
        configure(&handle, options, embedded)?;
        handle.initialize()?;
        // Verbose from the start only with CS_MPV_LOG; the app's debug switch raises it later
        // through `set_verbose_log` (ui_slint::bridge::debug_logging).
        handle.set_log_level(log_level(std::env::var_os("CS_MPV_LOG").is_some()));
        let use_gl = embedded && options.gl_output;
        let outputs = if use_gl {
            start_gl_with_fallback(&handle)
        } else if embedded {
            let (renderer, frames) = start_embedding(&handle);
            EmbeddedOutputs {
                renderer: Arc::new(Mutex::new(renderer)),
                frames,
                gl: None,
            }
        } else {
            EmbeddedOutputs {
                renderer: Arc::new(Mutex::new(None)),
                frames: None,
                gl: None,
            }
        };
        Self::assemble(handle, outputs)
    }

    fn assemble(handle: Arc<MpvHandle>, outputs: EmbeddedOutputs) -> Result<Self, PlayerError> {
        let tracker = Arc::new(StatusTracker::default());
        let external_tracks = Arc::new(ExternalTracks::default());
        let stop_flag = Arc::new(AtomicBool::new(false));
        let stream_generation = Arc::new(AtomicU64::new(0));
        let audio_preference = Arc::new(AudioPreference::default());
        let subtitle_preference = Arc::new(SubtitlePreference::default());
        let event_thread = start_event_thread(EventWorker {
            handle: Arc::clone(&handle),
            tracker: Arc::clone(&tracker),
            external_tracks: Arc::clone(&external_tracks),
            stop_flag: Arc::clone(&stop_flag),
            stream_generation: Arc::clone(&stream_generation),
            audio_preference: Arc::clone(&audio_preference),
            subtitle_preference: Arc::clone(&subtitle_preference),
            reported_subtitle_tracks: std::sync::atomic::AtomicUsize::new(0),
        })?;
        Ok(Self {
            tracker,
            external_tracks,
            stop_flag,
            stream_generation,
            audio_preference,
            subtitle_preference,
            event_thread: Some(event_thread),
            frames: outputs.frames,
            gl: outputs.gl,
            _renderer: outputs.renderer,
            handle,
        })
    }

    fn refresh_tracks_now(&self, generation: u64) {
        let mpv_tracks = read_tracks(|name| self.handle.get_string(name));
        let merged = self.external_tracks.merged_tracks(generation, &mpv_tracks);
        self.tracker.set_tracks(merged);
    }

    fn select_subtitle_track(&self, generation: u64, id: Option<i64>) -> Result<(), PlayerError> {
        self.subtitle_preference.mark_changed_by_viewer(generation);
        let _guard = self.external_tracks.lock_subtitle_switch();
        remove_external_tracks(&self.handle, TrackKind::Subtitle);
        match id {
            None => {
                let _ = self.external_tracks.set_active_subtitle(generation, None);
                self.handle.set_property("sid", "no")?;
            }
            Some(vid) if virtual_index(vid).is_some() => {
                let index = virtual_index(vid).unwrap_or(0);
                if let Some(sub) = self.external_tracks.subtitle_at(generation, index) {
                    let label = subtitle_label(&sub);
                    self.handle
                        .command(&["sub-add", &sub.url, "select", label])?;
                    let _ = self
                        .external_tracks
                        .set_active_subtitle(generation, Some(index));
                } else {
                    tracing::warn!(
                        generation,
                        index,
                        "requested external subtitle track is no longer available"
                    );
                }
            }
            Some(real_id) => {
                let _ = self.external_tracks.set_active_subtitle(generation, None);
                self.handle.set_property("sid", &real_id.to_string())?;
            }
        }
        self.refresh_tracks_now(generation);
        Ok(())
    }

    fn select_audio_track(&self, generation: u64, id: Option<i64>) -> Result<(), PlayerError> {
        if let Some(index) = id.and_then(virtual_index) {
            let Some(file) = self.external_tracks.audio_at(generation, index) else {
                tracing::warn!(
                    generation,
                    index,
                    "requested external audio track is no longer available"
                );
                return Ok(());
            };
            if self
                .external_tracks
                .set_active_audio(generation, Some(index))
            {
                attach_external_audio_in_background(ExternalAudioRequest {
                    handle: Arc::clone(&self.handle),
                    current: Arc::clone(&self.stream_generation),
                    external_tracks: Arc::clone(&self.external_tracks),
                    generation,
                    index,
                    file,
                });
            }
            return Ok(());
        }
        let _guard = self.external_tracks.lock_audio_switch();
        remove_external_tracks(&self.handle, TrackKind::Audio);
        let _ = self.external_tracks.set_active_audio(generation, None);
        let value = id.map_or_else(|| "no".to_owned(), |id| id.to_string());
        self.handle.set_property("aid", &value)?;
        self.refresh_tracks_now(generation);
        Ok(())
    }
}

/// Embedded video output handles assembled when `MpvPlayer` starts.
struct EmbeddedOutputs {
    renderer: Arc<Mutex<Option<FrameRenderer>>>,
    frames: Option<Arc<FrameShared>>,
    gl: Option<Arc<GlOutput>>,
}

/// Prepares OpenGL zero-copy output paired with a dormant software fallback that starts
/// automatically if attaching to the window's GL context fails on an older GPU/driver.
fn start_gl_with_fallback(handle: &Arc<MpvHandle>) -> EmbeddedOutputs {
    let shared = Arc::new(FrameShared::new(INITIAL_SURFACE.0, INITIAL_SURFACE.1));
    let renderer = Arc::new(Mutex::new(None));
    let fallback_handle = Arc::clone(handle);
    let fallback_shared = Arc::clone(&shared);
    let fallback_renderer = Arc::clone(&renderer);
    let gl = Arc::new(GlOutput::new(
        Arc::clone(handle),
        Box::new(move || {
            apply_optional_options(&fallback_handle, EMBEDDED_SW_OPTIONS);
            let started = start_embedding_into(&fallback_handle, Arc::clone(&fallback_shared));
            *fallback_renderer
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = started;
        }),
    ));
    EmbeddedOutputs {
        renderer,
        frames: Some(shared),
        gl: Some(gl),
    }
}

/// Runs the worker that turns mpv events into status updates on its own thread.
#[tracing::instrument(level = "debug", skip_all, err)]
fn start_event_thread(worker: EventWorker) -> Result<JoinHandle<()>, PlayerError> {
    std::thread::Builder::new()
        .name("mpv-events".to_owned())
        .spawn(move || worker.run())
        .map_err(|error| PlayerError::Unavailable(format!("cannot start event thread: {error}")))
}

impl VideoPlayer for MpvPlayer {
    fn set_verbose_log(&self, enabled: bool) {
        self.handle.set_log_level(log_level(enabled));
    }

    fn set_cache_limits(&self, limits: CacheLimits) -> Result<(), PlayerError> {
        crate::cache_limits::apply_cache_limits(&self.handle, limits)
    }

    #[tracing::instrument(level = "debug", skip_all, err)]
    fn play(&self, request: &PlaybackRequest) -> Result<(), PlayerError> {
        apply_request_options(&self.handle, request)?;
        // Register external subtitles and separate audio metadata under one lock with the new
        // stream generation: only the active track of each kind is ever attached to libmpv.
        let _generation = self.external_tracks.reset_for_stream(
            &self.stream_generation,
            request.subtitles.clone(),
            request.audio_files.clone(),
        );
        self.unpause_before_new_stream();
        self.tracker.begin_loading();
        log_loadfile(request);
        let outcome = self.handle.command(&["loadfile", &request.url, "replace"]);
        if let Err(error) = &outcome {
            self.tracker.fail(error.to_string());
        }
        outcome
    }

    fn add_subtitles(&self, subtitles: &[SubtitleSource]) {
        tracing::info!(
            files = subtitles.len(),
            languages = %describe_languages(subtitles),
            "subtitle files registered in lazy catalog"
        );
        self.external_tracks.add_subtitles(subtitles);
    }

    fn pending_subtitles(&self) -> usize {
        0
    }

    #[tracing::instrument(level = "debug", skip_all, fields(paused = ?paused), err)]
    fn set_paused(&self, paused: bool) -> Result<(), PlayerError> {
        self.handle
            .set_property("pause", if paused { "yes" } else { "no" })?;
        // The status says so at once; the event thread's next reading is up to 100 ms away.
        self.tracker.set_paused(paused);
        Ok(())
    }

    #[tracing::instrument(level = "debug", skip_all, fields(position_ms = ?position_ms), err)]
    fn seek_to(&self, position_ms: i64) -> Result<(), PlayerError> {
        let seconds = format!("{:.3}", position_ms.max(0) as f64 / 1000.0);
        self.handle.command(&["seek", &seconds, "absolute"])
    }

    #[tracing::instrument(level = "debug", skip_all, err)]
    fn stop(&self) -> Result<(), PlayerError> {
        let _generation = self.external_tracks.clear_for_stop(&self.stream_generation);
        let outcome = self.handle.command(&["stop"]);
        // mpv keeps `pause` across files, so a stream stopped while paused would make the next one
        // start paused; the status and picture are reset here instead of waiting for mpv's event.
        self.unpause_before_new_stream();
        self.tracker.reset_to_idle();
        if let Some(frames) = &self.frames {
            frames.clear();
        }
        outcome
    }

    #[tracing::instrument(level = "debug", skip_all, fields(percent = ?percent), err)]
    fn set_volume(&self, percent: u8) -> Result<(), PlayerError> {
        self.handle
            .set_property("volume", &percent.min(MAX_VOLUME_PERCENT).to_string())
    }

    fn status(&self) -> PlaybackStatus {
        self.tracker.snapshot()
    }

    fn tracks(&self) -> Vec<MediaTrack> {
        self.tracker.tracks()
    }

    fn chapters(&self) -> Vec<player_api::Chapter> {
        self.tracker.chapters()
    }

    #[tracing::instrument(level = "debug", skip_all, fields(kind = ?kind, id = ?id), err)]
    fn select_track(&self, kind: TrackKind, id: Option<i64>) -> Result<(), PlayerError> {
        let generation = self.stream_generation.load(Ordering::SeqCst);
        match kind {
            TrackKind::Subtitle => self.select_subtitle_track(generation, id),
            TrackKind::Audio => self.select_audio_track(generation, id),
        }
    }

    #[tracing::instrument(level = "debug", skip_all, fields(language = ?language.map(|l| l.name)))]
    fn set_preferred_audio(&self, language: Option<Language>) {
        self.audio_preference.set(language);
        // mpv's own preference covers streams whose tracks carry language tags; the event thread
        // covers the rest (for example tracks that only have a title).
        if let Err(error) = self
            .handle
            .set_property("alang", &alang_value(language.as_ref()))
        {
            tracing::warn!(%error, "could not tell mpv the preferred audio language");
        }
    }

    fn set_preferred_subtitles(&self, languages: &[Language]) {
        self.subtitle_preference.set_languages(languages.to_vec());
    }

    fn is_embedded(&self) -> bool {
        self.frames.is_some() || self.gl.is_some()
    }

    fn set_surface_size(&self, width: u32, height: u32) {
        if let Some(frames) = &self.frames {
            frames.set_size(width, height);
        }
    }

    fn latest_frame(&self, last_seen_serial: u64) -> Option<Arc<VideoFrame>> {
        if self.gl.as_ref().is_some_and(|gl| !gl.has_failed()) {
            return None;
        }
        self.frames.as_ref()?.latest(last_seen_serial)
    }

    fn gl_target(&self) -> Option<Arc<dyn GlVideoTarget>> {
        let gl = self.gl.as_ref().filter(|gl| !gl.has_failed())?;
        let target: Arc<dyn GlVideoTarget> = Arc::clone(gl) as Arc<dyn GlVideoTarget>;
        Some(target)
    }
}

impl Drop for MpvPlayer {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
        if let Some(thread) = self.event_thread.take() {
            if thread.join().is_err() {
                tracing::warn!("mpv event thread panicked");
            }
        }
        // Stop any software render thread before `handle` drops, even if an `Arc<GlOutput>` clone
        // still exists briefly on another thread.
        drop(
            self._renderer
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take(),
        );
    }
}

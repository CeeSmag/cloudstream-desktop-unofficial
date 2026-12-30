use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;

use player_api::{
    describe_languages, CacheLimits, DirectVideoTarget, GlVideoTarget, Language, MediaTrack,
    PlaybackRequest, PlaybackState, PlaybackStatus, PlayerError, PlayerNotice, SoundCopy,
    SubtitleDelay, SubtitleSource, TrackKind, VideoFrame, VideoPlayer,
};

use crate::audio_attacher::{attach_external_audio_in_background, ExternalAudioRequest};
use crate::cache_limits::ReadAhead;
use crate::event_worker::EventWorker;
use crate::external_tracks::{remove_external_tracks, virtual_index, ExternalTracks};
use crate::frame_renderer::wants_embedding;
use crate::load_gate::LoadGate;
use crate::loadfile_log::log_loadfile;
use crate::mpv_api::{MpvApi, MpvHandle};
use crate::mpv_log::log_level;
use crate::mpv_option_format::{apply_request_options, subtitle_label};
use crate::picture_size::PictureSize;
pub use crate::player_configuration::PlayerOptions;
use crate::player_configuration::{configure, configure_direct};
use crate::preferred_audio::{alang_value, AudioPreference};
use crate::preferred_subtitles::SubtitlePreference;
use crate::sound_copy::copy_sound;
use crate::status_tracker::StatusTracker;
use crate::stream_notice::StreamNotice;
use crate::track_reader::read_tracks;
use crate::video_outputs::{OutputParts, OutputWays, VideoOutputs};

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
    outputs: VideoOutputs,
    notice: Arc<StreamNotice>,
    size: Arc<PictureSize>,
    read_ahead: ReadAhead,
    /// Where a copy of the sound is put for the moment it takes.
    sound_folder: PathBuf,
    /// The one way a video is opened.
    gate: Arc<LoadGate>,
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
        let ways = OutputWays {
            direct: embedded
                && options.direct_output.load(Ordering::SeqCst)
                && configure_direct(&handle),
            texture: embedded && options.gl_output,
        };
        handle.initialize()?;
        // Verbose from the start only with CS_MPV_LOG; the app's debug switch raises it later
        // through `set_verbose_log` (ui_slint::bridge::debug_logging).
        handle.set_log_level(log_level(std::env::var_os("CS_MPV_LOG").is_some()));
        let for_loads = Arc::clone(&handle);
        let load = Box::new(move |url: &str| for_loads.command(&["loadfile", url, "replace"]));
        let parts = OutputParts {
            handle,
            tracker: Arc::new(StatusTracker::default()),
            gate: Arc::new(LoadGate::new(ways.is_ready_at_once(), load)),
            size: Arc::default(),
            direct_switch: Arc::clone(&options.direct_output),
        };
        let outputs = if embedded {
            VideoOutputs::start(&parts, ways)
        } else {
            VideoOutputs::default()
        };
        let sound_folder = options
            .sound_folder
            .clone()
            .unwrap_or_else(|| std::env::temp_dir().join("cloudstream-sound"));
        Self::assemble(parts, outputs, sound_folder)
    }

    /// For tests that need an option the app does not set.
    #[cfg(test)]
    pub(crate) fn handle(&self) -> &MpvHandle {
        &self.handle
    }

    fn assemble(
        parts: OutputParts,
        outputs: VideoOutputs,
        sound_folder: PathBuf,
    ) -> Result<Self, PlayerError> {
        let OutputParts {
            handle,
            tracker,
            gate,
            size,
            direct_switch: _,
        } = parts;
        let notice = Arc::new(StreamNotice::default());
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
            direct: outputs.direct().map(Arc::clone),
            notice: Arc::clone(&notice),
            picture_size: Arc::clone(&size),
        })?;
        Ok(Self {
            tracker,
            external_tracks,
            stop_flag,
            stream_generation,
            audio_preference,
            subtitle_preference,
            event_thread: Some(event_thread),
            outputs,
            notice,
            size,
            read_ahead: ReadAhead::default(),
            sound_folder,
            gate,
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

    fn set_subtitle_delay(&self, delay: SubtitleDelay) -> Result<(), PlayerError> {
        crate::subtitle_delay::apply_subtitle_delay(&self.handle, delay)
    }

    #[tracing::instrument(level = "debug", skip_all, err)]
    fn play(&self, request: &PlaybackRequest) -> Result<(), PlayerError> {
        apply_request_options(&self.handle, request)?;
        self.read_ahead.begin_stream(&self.handle, request)?;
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
        let outcome = self.gate.load(&request.url);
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

    fn show_subtitle_file(&self, file: &SubtitleSource) -> Result<(), PlayerError> {
        let generation = self.stream_generation.load(Ordering::SeqCst);
        self.external_tracks
            .add_subtitles(std::slice::from_ref(file));
        let id = self.external_tracks.subtitle_id(generation, &file.url);
        // Another stream began in between: what was chosen for the one before is over.
        let id = id.ok_or_else(|| PlayerError::Unavailable("the stream has changed".to_owned()))?;
        self.select_subtitle_track(generation, Some(id))
    }

    fn shown_subtitle_file(&self) -> Option<SubtitleSource> {
        let tracks = self.tracker.tracks();
        let shown = tracks
            .iter()
            .find(|track| track.kind == TrackKind::Subtitle && track.selected)?;
        let generation = self.stream_generation.load(Ordering::SeqCst);
        self.external_tracks
            .subtitle_at(generation, virtual_index(shown.id)?)
    }

    fn copy_sound(
        &self,
        from_ms: i64,
        longest_ms: i64,
        keep_going: &dyn Fn() -> bool,
    ) -> Result<SoundCopy, PlayerError> {
        let generation = self.stream_generation.load(Ordering::SeqCst);
        // Another stream's sound would be compared with this one's subtitles.
        let is_same = || {
            self.stream_generation.load(Ordering::SeqCst) == generation
                && self.tracker.snapshot().state != PlaybackState::Loading
        };
        let wanted = || keep_going() && is_same();
        let opened = self.handle.get_string("path");
        let copy = copy_sound(
            &self.handle,
            &self.sound_folder,
            (from_ms, longest_ms),
            &wanted,
        )?;
        if is_same() && self.handle.get_string("path") == opened {
            Ok(copy)
        } else {
            Err(PlayerError::Unavailable(
                "another stream started".to_owned(),
            ))
        }
    }

    fn read_ahead(&self, ahead_ms: Option<i64>) -> Result<(), PlayerError> {
        self.read_ahead.change(&self.handle, ahead_ms)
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
        self.gate.forget();
        let outcome = self.handle.command(&["stop"]);
        // mpv keeps `pause` across files, so a stream stopped while paused would make the next one
        // start paused; the status and picture are reset here instead of waiting for mpv's event.
        self.unpause_before_new_stream();
        self.tracker.reset_to_idle();
        self.outputs.clear();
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
        self.outputs.is_embedded()
    }

    fn set_surface_size(&self, width: u32, height: u32) {
        self.outputs
            .set_size((&self.handle, &self.size), width, height);
    }

    fn latest_frame(&self, last_seen_serial: u64) -> Option<Arc<VideoFrame>> {
        self.outputs.latest_frame(last_seen_serial)
    }

    fn take_notices(&self) -> Vec<PlayerNotice> {
        let playing = self.stream_generation.load(Ordering::SeqCst);
        self.notice.take(playing).into_iter().collect()
    }

    fn direct_target(&self) -> Option<Arc<dyn DirectVideoTarget>> {
        self.outputs.direct_target()
    }

    fn gl_target(&self) -> Option<Arc<dyn GlVideoTarget>> {
        self.outputs.gl_target()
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
        self.outputs.close();
    }
}

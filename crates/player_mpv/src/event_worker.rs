use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use player_api::{AudioSource, DirectVideoTarget, MediaTrack, PlayerNotice, TrackKind};

use crate::audio_attacher::{
    attach_external_audio_in_background, has_audio_track, ExternalAudioRequest,
};
use crate::cached_ranges::{read_cache_state, CacheState};
use crate::chapter_reader::read_chapters;
use crate::diagnostics_timer::{DiagnosticsTimer, DIAGNOSTICS_DELAY};
use crate::direct_output::DirectOutput;
use crate::external_tracks::{
    remove_external_tracks, virtual_index, ExternalTracks, StreamGeneration,
};
use crate::health_watch::HealthWatch;
use crate::hwdec_problem::HwdecProblem;
use crate::kept_tracks::KeptTracks;
use crate::length_watch::LengthWatch;
use crate::load_tracker::LoadTracker;
use crate::mpv_api::MpvHandle;
use crate::mpv_event::MpvEvent;
use crate::mpv_option_format::subtitle_label;
use crate::picture_size::PictureSize;
use crate::playback_diagnostics::read_diagnostics;
use crate::preferred_audio::{preferred_audio_choice, AudioChoice, AudioPreference};
use crate::preferred_subtitles::{preferred_subtitle_choice, SubtitleChoice, SubtitlePreference};
use crate::sound_watch::{has_no_sound, SoundWatch};
use crate::status_tracker::{Reading, StatusTracker};
use crate::stream_notice::StreamNotice;
use crate::track_reader::{
    has_video_track, read_tracks, report_audio_status, report_subtitle_tracks,
};

/// How long the event thread waits per iteration; also its stop-latency and how old the position
/// the app shows can get.
const EVENT_WAIT: Duration = Duration::from_millis(100);

/// Background loop that turns mpv events and property polls into status updates.
pub(crate) struct EventWorker {
    pub(crate) handle: Arc<MpvHandle>,
    pub(crate) tracker: Arc<StatusTracker>,
    /// Lazy catalog of external subtitles and separate audio files (at most one of each attached).
    pub(crate) external_tracks: Arc<ExternalTracks>,
    pub(crate) stop_flag: Arc<AtomicBool>,
    pub(crate) stream_generation: StreamGeneration,
    pub(crate) audio_preference: Arc<AudioPreference>,
    pub(crate) subtitle_preference: Arc<SubtitlePreference>,
    /// The tracks of a stream that ended, for when it is opened once more.
    pub(crate) kept_tracks: Arc<KeptTracks>,
    /// How many subtitle tracks the track list showed the last time it was logged.
    pub(crate) reported_subtitle_tracks: AtomicUsize,
    /// mpv's own surface, when the player started with one.
    pub(crate) direct: Option<Arc<DirectOutput>>,
    /// What the viewer should be told about the stream.
    pub(crate) notice: Arc<StreamNotice>,
    pub(crate) picture_size: Arc<PictureSize>,
}

impl EventWorker {
    pub(crate) fn run(self) {
        let mut ticks: u32 = 0;
        let mut loads = LoadTracker::default();
        let mut diagnostics = DiagnosticsTimer::new(DIAGNOSTICS_DELAY);
        let mut health = HealthWatch::default();
        let mut length = LengthWatch::default();
        let mut sound = SoundWatch::default();
        while !self.stop_flag.load(Ordering::Relaxed) {
            let event = self.handle.wait_event(EVENT_WAIT);
            if matches!(event, MpvEvent::EndFile(_)) {
                // Before anyone can see that it ended and open it again.
                self.keep_tracks(loads.loaded());
            }
            self.tracker.apply(event);
            let generation = self.stream_generation.load(Ordering::SeqCst);
            loads.apply(event, generation);
            self.report_hardware_problem(event, generation);
            self.log_diagnostics_when_due(&mut diagnostics, loads.loaded(), generation);
            if event == MpvEvent::FileLoaded {
                self.on_file_loaded(loads.loaded(), generation);
            }
            if event == MpvEvent::Shutdown {
                break;
            }
            self.poll_progress(&mut length, loads.open());
            self.watch_health(&mut health, loads.open());
            ticks += 1;
            if self.refresh_periodic(ticks, loads.loaded()) {
                self.watch_sound(&mut sound, loads.loaded());
            }
        }
        Self::end_health_watch(health);
    }

    fn on_file_loaded(&self, loaded: Option<u64>, generation: u64) {
        let external_audio = self.external_tracks.audio_count(generation);
        tracing::info!(
            generation,
            external_audio,
            external_subtitles = self.external_tracks.subtitle_count(generation),
            "stream loaded"
        );
        self.refresh_tracks(loaded);
        if !self.put_tracks_back(generation) {
            self.attach_initial_audio_if_silent(loaded);
            self.apply_audio_preference();
        }
        self.refresh_chapters();
        report_audio_status(
            generation,
            &self.tracker.tracks(),
            self.tracker.snapshot().has_video,
            external_audio,
        );
    }

    /// Re-reads the tracks and chapters when it is time to; returns whether it was.
    fn refresh_periodic(&self, ticks: u32, loaded: Option<u64>) -> bool {
        let periodic = crate::track_refresh::due(ticks, &self.tracker.snapshot().state);
        if periodic || self.external_tracks.take_dirty() {
            self.refresh_tracks(loaded);
        }
        if periodic {
            self.refresh_chapters();
        }
        periodic
    }

    /// Raises [`PlayerNotice::NoSound`] once about a stream that has none.
    fn watch_sound(&self, watch: &mut SoundWatch, loaded: Option<u64>) {
        let silent = loaded.filter(|generation| {
            has_no_sound(
                &self.tracker.tracks(),
                self.tracker.snapshot().has_video,
                self.external_tracks.may_bring_sound(*generation),
            )
        });
        if !watch.should_tell(Instant::now(), silent) {
            return;
        }
        if let Some(generation) = silent {
            tracing::info!(generation, "the stream has no sound");
            self.notice.raise(generation, PlayerNotice::NoSound);
        }
    }

    /// Says what mpv's own log line means for the stream. The stream keeps playing: mpv decides
    /// by itself whether to fall back to software decoding, so this only makes the cause visible.
    fn report_hardware_problem(&self, event: MpvEvent, generation: u64) {
        if let MpvEvent::HardwareProblem(problem) = event {
            tracing::warn!(
                generation,
                problem = problem.describe(),
                "hardware video decoding problem reported by mpv"
            );
            if let (HwdecProblem::OutputFailed, Some(direct)) = (problem, &self.direct) {
                direct.give_up(problem.describe());
            }
        }
    }

    /// Writes the playback diagnostics once per stream, [`DIAGNOSTICS_DELAY`] after it loaded.
    fn log_diagnostics_when_due(
        &self,
        timer: &mut DiagnosticsTimer,
        loaded: Option<u64>,
        generation: u64,
    ) {
        // A file of a stream that has been replaced is not the one mpv reports on any more.
        let loaded = loaded.filter(|loaded| *loaded == generation);
        if timer.is_due(Instant::now(), loaded) {
            read_diagnostics(|name| self.handle.get_string(name)).log(generation);
        }
    }

    /// Attaches ONLY the first external audio file when a video-only stream has no audio of its
    /// own; all remaining external audio files stay unloaded until selected by the viewer.
    fn attach_initial_audio_if_silent(&self, loaded: Option<u64>) {
        let generation = self.stream_generation.load(Ordering::SeqCst);
        if loaded != Some(generation) || has_audio_track(&self.tracker.tracks()) {
            return;
        }
        let Some(file) = self.external_tracks.audio_at(generation, 0) else {
            return;
        };
        self.attach_audio(generation, 0, file);
    }

    /// Loads the separate audio file `index` and plays it.
    pub(crate) fn attach_audio(&self, generation: u64, index: usize, file: AudioSource) {
        if !self
            .external_tracks
            .set_active_audio(generation, Some(index))
        {
            return;
        }
        attach_external_audio_in_background(ExternalAudioRequest {
            handle: Arc::clone(&self.handle),
            current: Arc::clone(&self.stream_generation),
            external_tracks: Arc::clone(&self.external_tracks),
            generation,
            index,
            file,
        });
    }

    /// Plays the audio track in the viewer's preferred language when the stream has one.
    /// Whatever goes wrong here, the stream keeps playing on the track it started with.
    fn apply_audio_preference(&self) {
        let Some(language) = self.audio_preference.get() else {
            return;
        };
        let tracks = self.tracker.tracks();
        match preferred_audio_choice(&tracks, &language) {
            AudioChoice::Keep => {}
            AudioChoice::Switch { id } => match self.handle.set_property("aid", &id.to_string()) {
                Ok(()) => {
                    tracing::info!(
                        id,
                        language = language.name,
                        "playing the preferred audio track"
                    );
                    let generation = self.stream_generation.load(Ordering::SeqCst);
                    self.refresh_tracks(Some(generation));
                }
                Err(error) => {
                    tracing::warn!(%error, id, language = language.name, "could not switch to the preferred audio track; keeping the stream's default");
                }
            },
            AudioChoice::NotOffered => {
                let playing = tracks
                    .iter()
                    .find(|track| track.selected && track.kind == TrackKind::Audio)
                    .map(MediaTrack::label);
                tracing::info!(
                    ?playing,
                    language = language.name,
                    "the stream has no audio track in the preferred language; playing its default"
                );
            }
        }
    }

    /// Reads the chapters the stream carries (most web streams have none).
    pub(crate) fn refresh_chapters(&self) {
        let chapters = read_chapters(|name| self.handle.get_string(name));
        if chapters != self.tracker.chapters() {
            tracing::info!(chapters = chapters.len(), "the stream's chapters changed");
            self.tracker.set_chapters(chapters);
        }
    }

    /// Re-reads mpv's track list and merges it with the lazy external catalog.
    pub(crate) fn refresh_tracks(&self, loaded: Option<u64>) {
        let generation = self.stream_generation.load(Ordering::SeqCst);
        let get = |name: &str| self.handle.get_string(name);
        let mpv_tracks = read_tracks(get);
        if mpv_tracks.is_empty() && loaded == Some(generation) {
            // mpv is closing the file and has not said so yet: its tracks are still wanted, for
            // when the stream is opened once more.
            return;
        }
        let mut merged = self.external_tracks.merged_tracks(generation, &mpv_tracks);
        if loaded == Some(generation) && self.apply_subtitle_preference(&merged, generation) {
            let refreshed = read_tracks(get);
            merged = self.external_tracks.merged_tracks(generation, &refreshed);
        }
        report_subtitle_tracks(&merged, &self.reported_subtitle_tracks);
        self.tracker.set_tracks(merged);
        self.tracker.set_has_video(has_video_track(get));
    }

    /// Shows the subtitle in the viewer's preferred language (attaching at most one external file
    /// at a time), upgrading if a higher-priority language arrives late, never overriding manual picks.
    fn apply_subtitle_preference(&self, tracks: &[MediaTrack], generation: u64) -> bool {
        let languages = self.subtitle_preference.languages();
        if languages.is_empty() {
            return false;
        }
        match preferred_subtitle_choice(tracks, &languages) {
            SubtitleChoice::NotYet => false,
            SubtitleChoice::Keep { rank } => {
                if self.subtitle_preference.may_choose(generation, rank) {
                    self.subtitle_preference.mark_chosen(generation, rank);
                }
                false
            }
            SubtitleChoice::Switch { id, rank } => {
                if !self.subtitle_preference.may_choose(generation, rank) {
                    return false;
                }
                self.subtitle_preference.mark_chosen(generation, rank);
                self.switch_preferred_subtitle(generation, id, rank)
            }
        }
    }

    fn switch_preferred_subtitle(&self, generation: u64, id: i64, rank: usize) -> bool {
        let _guard = self.external_tracks.lock_subtitle_switch();
        if self.stream_generation.load(Ordering::SeqCst) != generation {
            return false;
        }
        remove_external_tracks(&self.handle, TrackKind::Subtitle);
        if let Some(index) = virtual_index(id) {
            return self.attach_preferred_external_sub(generation, index, rank);
        }
        let _ = self.external_tracks.set_active_subtitle(generation, None);
        match self.handle.set_property("sid", &id.to_string()) {
            Ok(()) => {
                tracing::info!(
                    id,
                    rank,
                    "showing the embedded subtitle in the preferred language"
                );
                true
            }
            Err(error) => {
                tracing::warn!(%error, id, "could not show the subtitle in the preferred language");
                false
            }
        }
    }

    fn attach_preferred_external_sub(&self, generation: u64, index: usize, rank: usize) -> bool {
        let Some(sub) = self.external_tracks.subtitle_at(generation, index) else {
            return false;
        };
        let label = subtitle_label(&sub);
        match self.handle.command(&["sub-add", &sub.url, "select", label]) {
            Ok(()) => {
                let _ = self
                    .external_tracks
                    .set_active_subtitle(generation, Some(index));
                tracing::info!(index, rank, label, "attached preferred external subtitle");
                true
            }
            Err(error) => {
                let _ = self.external_tracks.set_active_subtitle(generation, None);
                tracing::warn!(%error, index, label, "could not attach preferred external subtitle");
                false
            }
        }
    }

    fn core_idle(&self) -> bool {
        self.handle.get_flag("core-idle").unwrap_or(false)
    }

    fn waiting_for_data(&self) -> bool {
        !self.handle.get_flag("pause").unwrap_or(false) && self.core_idle()
    }

    fn poll_progress(&self, length: &mut LengthWatch, open: Option<u64>) {
        // Taken before mpv is read: a pause given while reading makes this reading out of date.
        let pause_commands = self.tracker.pause_commands();
        let position = self.handle.get_double("time-pos");
        if position.is_none() && open.is_none() {
            return;
        }
        let duration_ms = self.duration_ms();
        let cache = self.cache_state();
        let is_length_known = length.is_known(open, duration_ms, &cache);
        let Some(position) = position else {
            // No position yet: the opening seek or the first data is still on its way.
            self.tracker.set_length(duration_ms, is_length_known);
            self.tracker.set_waiting(self.waiting_for_data());
            return;
        };
        let paused = self.handle.get_flag("pause").unwrap_or(false);
        let paused_for_cache = self.handle.get_flag("paused-for-cache").unwrap_or(false);
        // `core-idle` is true while mpv waits for data or a seek (the first picture after a resume
        // jump included), which `paused-for-cache` does not cover. `cache-buffering-state` is not
        // used for the decision: it is below 100 also while idle.
        let is_buffering = paused_for_cache || (!paused && self.core_idle());
        let buffer_percent = paused_for_cache
            .then(|| self.handle.get_double("cache-buffering-state"))
            .flatten()
            .map(|pct| pct.clamp(0.0, 100.0) as u32);
        let cache_sec = self
            .handle
            .get_double("demuxer-cache-duration")
            .or_else(|| self.handle.get_double("demuxer-cache-time"))
            .filter(|d| d.is_finite() && *d > 0.0)
            .unwrap_or(0.0);
        let position_ms = (position.max(0.0) * 1000.0) as i64;
        let mut buffered_ms = position_ms + (cache_sec * 1000.0) as i64;
        if duration_ms > 0 && buffered_ms > duration_ms {
            buffered_ms = duration_ms;
        }
        self.tracker.update_progress(Reading {
            position_ms,
            duration_ms,
            is_length_known,
            paused,
            buffered_ms,
            is_buffering,
            buffer_percent,
            downloaded: cache.downloaded,
            pause_commands,
        });
    }

    /// The length mpv gives. Live streams (infinite HLS or dynamic DASH) often have no finite one;
    /// 0 for them keeps the position and the pause state updating normally.
    fn duration_ms(&self) -> i64 {
        self.handle
            .get_double("duration")
            .filter(|seconds| seconds.is_finite() && *seconds > 0.0)
            .map_or(0, |seconds| (seconds * 1000.0) as i64)
    }

    /// What mpv already holds of the stream (where a jump lands at once), and how far it has read.
    fn cache_state(&self) -> CacheState {
        self.handle
            .get_string("demuxer-cache-state")
            .map(|state| read_cache_state(&state))
            .unwrap_or_default()
    }
}

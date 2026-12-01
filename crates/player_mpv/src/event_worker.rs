use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use player_api::{MediaTrack, TrackKind};

use crate::audio_attacher::{add_audio_in_background, has_audio_track, AudioBatch};
use crate::cached_ranges::downloaded_ranges;
use crate::chapter_reader::read_chapters;
use crate::diagnostics_timer::{DiagnosticsTimer, DIAGNOSTICS_DELAY};
use crate::load_tracker::LoadTracker;
use crate::mpv_api::MpvHandle;
use crate::mpv_event::MpvEvent;
use crate::pending_audio::{take_audio_when_loaded, PendingAudio};
use crate::pending_subtitles::{take_when_loaded, PendingSubtitles};
use crate::playback_diagnostics::read_diagnostics;
use crate::preferred_audio::{preferred_audio_choice, AudioChoice, AudioPreference};
use crate::preferred_subtitles::{preferred_subtitle_choice, SubtitleChoice, SubtitlePreference};
use crate::status_tracker::{Reading, StatusTracker};
use crate::subtitle_activity::SubtitleActivity;
use crate::subtitle_attacher::{attach_in_background, AttachContext, StreamGeneration};
use crate::track_reader::{has_video_track, read_tracks, report_subtitle_tracks};

/// How long the event thread waits per iteration; also its stop-latency and how old the position
/// the app shows can get.
const EVENT_WAIT: Duration = Duration::from_millis(100);

/// Background loop that turns mpv events and property polls into status updates.
pub(crate) struct EventWorker {
    pub(crate) handle: Arc<MpvHandle>,
    pub(crate) tracker: Arc<StatusTracker>,
    pub(crate) pending_subtitles: Arc<Mutex<PendingSubtitles>>,
    /// Separate audio files of a video-only stream, added once it has loaded.
    pub(crate) pending_audio: Arc<Mutex<PendingAudio>>,
    pub(crate) subtitle_activity: Arc<SubtitleActivity>,
    pub(crate) stop_flag: Arc<AtomicBool>,
    pub(crate) stream_generation: StreamGeneration,
    pub(crate) audio_preference: Arc<AudioPreference>,
    pub(crate) subtitle_preference: Arc<SubtitlePreference>,
    /// How many subtitle tracks the track list showed the last time it was logged.
    pub(crate) reported_subtitle_tracks: AtomicUsize,
}

impl EventWorker {
    pub(crate) fn run(self) {
        let mut ticks: u32 = 0;
        let mut loads = LoadTracker::default();
        let mut diagnostics = DiagnosticsTimer::new(DIAGNOSTICS_DELAY);
        while !self.stop_flag.load(Ordering::Relaxed) {
            let event = self.handle.wait_event(EVENT_WAIT);
            self.tracker.apply(event);
            let generation = self.stream_generation.load(Ordering::SeqCst);
            loads.apply(event, generation);
            Self::report_hardware_problem(event, generation);
            self.log_diagnostics_when_due(&mut diagnostics, loads.loaded(), generation);
            if event == MpvEvent::FileLoaded {
                tracing::info!(
                    generation,
                    waiting_subtitle_files = self.waiting_subtitles(),
                    "stream loaded"
                );
                self.attach_subtitles(loads.loaded());
                // The track list first: whether the stream has audio of its own decides
                // whether a separate audio file is selected.
                self.refresh_tracks();
                self.add_audio(loads.loaded());
                self.refresh_chapters();
                self.apply_audio_preference();
            } else if loads.loaded().is_some() {
                // Subtitles the provider found after the stream started.
                self.attach_subtitles(loads.loaded());
            }
            if event == MpvEvent::Shutdown {
                break;
            }
            self.poll_progress();
            ticks += 1;
            let periodic = crate::track_refresh::due(ticks, &self.tracker.snapshot().state);
            if periodic || self.subtitle_activity.take_tracks_dirty() {
                self.refresh_tracks();
            }
            if periodic {
                self.refresh_chapters();
            }
        }
    }

    /// Says what mpv's own log line means for the stream. The stream keeps playing: mpv decides
    /// by itself whether to fall back to software decoding, so this only makes the cause visible.
    fn report_hardware_problem(event: MpvEvent, generation: u64) {
        if let MpvEvent::HardwareProblem(problem) = event {
            tracing::warn!(
                generation,
                problem = problem.describe(),
                "hardware video decoding problem reported by mpv"
            );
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

    fn waiting_subtitles(&self) -> usize {
        self.pending_subtitles
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }

    /// Hands the stream's external subtitles to background workers; nothing here waits on a download.
    fn attach_subtitles(&self, loaded: Option<u64>) {
        let Some((generation, subtitles)) = take_when_loaded(
            &self.pending_subtitles,
            &self.stream_generation,
            &self.subtitle_activity,
            loaded,
        ) else {
            return;
        };
        tracing::debug!(
            generation,
            files = subtitles.len(),
            "attaching subtitle files"
        );
        let ctx = AttachContext {
            handle: Arc::clone(&self.handle),
            current: Arc::clone(&self.stream_generation),
            activity: Arc::clone(&self.subtitle_activity),
        };
        attach_in_background(ctx, generation, subtitles);
    }

    /// Hands the stream's separate audio files to a background thread.
    fn add_audio(&self, loaded: Option<u64>) {
        if let Some((generation, files)) =
            take_audio_when_loaded(&self.pending_audio, &self.stream_generation, loaded)
        {
            let stream_has_audio = has_audio_track(&self.tracker.tracks());
            let batch = AudioBatch {
                generation,
                files,
                stream_has_audio,
            };
            add_audio_in_background(
                Arc::clone(&self.handle),
                Arc::clone(&self.stream_generation),
                batch,
            );
        }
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
                    self.refresh_tracks();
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

    /// Re-reads the track list (subtitles added after loading show up here too).
    pub(crate) fn refresh_tracks(&self) {
        let get = |name: &str| self.handle.get_string(name);
        let mut tracks = read_tracks(get);
        if self.apply_subtitle_preference(&tracks) {
            tracks = read_tracks(get);
        }
        report_subtitle_tracks(&tracks, &self.reported_subtitle_tracks);
        self.tracker.set_tracks(tracks);
        self.tracker.set_has_video(has_video_track(get));
    }

    /// Shows the subtitle in the viewer's preferred language as soon as one is there, upgrading
    /// if a higher-priority language arrives late, and never against the viewer's own choice.
    fn apply_subtitle_preference(&self, tracks: &[MediaTrack]) -> bool {
        let generation = self.stream_generation.load(Ordering::SeqCst);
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
                match self.handle.set_property("sid", &id.to_string()) {
                    Ok(()) => {
                        tracing::info!(id, rank, "showing the subtitle in the preferred language");
                        true
                    }
                    Err(error) => {
                        tracing::warn!(%error, id, "could not show the subtitle in the preferred language");
                        false
                    }
                }
            }
        }
    }

    fn core_idle(&self) -> bool {
        self.handle.get_flag("core-idle").unwrap_or(false)
    }

    fn waiting_for_data(&self) -> bool {
        !self.handle.get_flag("pause").unwrap_or(false) && self.core_idle()
    }

    fn poll_progress(&self) {
        // Taken before mpv is read: a pause given while reading makes this reading out of date.
        let pause_commands = self.tracker.pause_commands();
        let Some(position) = self.handle.get_double("time-pos") else {
            // No position yet: the opening seek or the first data is still on its way.
            self.tracker.set_waiting(self.waiting_for_data());
            return;
        };
        // Live streams (infinite HLS or dynamic DASH) often have no finite `duration` property in
        // mpv; defaulting to 0.0 keeps `position_ms` and the `pause` state updating normally.
        let duration = self
            .handle
            .get_double("duration")
            .filter(|d| d.is_finite() && *d > 0.0)
            .unwrap_or(0.0);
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
        let duration_ms = (duration * 1000.0) as i64;
        let mut buffered_ms = position_ms + (cache_sec * 1000.0) as i64;
        if duration_ms > 0 && buffered_ms > duration_ms {
            buffered_ms = duration_ms;
        }
        self.tracker.update_progress(Reading {
            position_ms,
            duration_ms,
            paused,
            buffered_ms,
            is_buffering,
            buffer_percent,
            downloaded: self.downloaded(),
            pause_commands,
        });
    }

    /// The stretches mpv already holds (where a jump lands at once).
    fn downloaded(&self) -> Vec<player_api::TimeRange> {
        self.handle
            .get_string("demuxer-cache-state")
            .map(|state| downloaded_ranges(&state))
            .unwrap_or_default()
    }
}

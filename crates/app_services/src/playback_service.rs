use std::sync::{Arc, Mutex, PoisonError};

use core_model::{PlayableLink, SubtitleTrack, WatchProgress};
use player_api::{PlaybackState, PlaybackStatus, PlayerNotice, Seeking, VideoPlayer};
use storage::{ResumeStore, WatchProgressStore};

use crate::playback_hooks_state::{ActiveHooksState, PreparedHooks};
use crate::playback_resume::{is_over_watch_threshold, resume_change};
use crate::playback_types::{build_request, subtitle_sources, PlaybackItem, StreamSelection};
use crate::progress_writer::{ProgressUpdate, ProgressWriter, StoreSink};
use crate::subtitle_timing::SubtitleTiming;
use crate::title_length::{ExpectedLength, WrongLength};
use crate::video_interception::{NoOpPlaybackLinkHooks, PlaybackLinkHooks};
use crate::{Clock, ServiceError};

/// Progress is saved when the position moved at least this far since the last save.
const SAVE_EVERY_MS: i64 = 5_000;

pub(crate) struct ActivePlayback {
    item: PlaybackItem,
    expected_length: ExpectedLength,
    last_saved_ms: i64,
}

impl ActivePlayback {
    /// Whether what plays may count as watching the title. A live channel has no place to come
    /// back to, and a trailer is never remembered. A video far too short for the title is another
    /// one, such as a notice of the site, and one that ended without a length showed nothing (it
    /// was opened past its end): the place the viewer left the title at stays as it was.
    fn counts_as_watching(&self, status: &PlaybackStatus) -> bool {
        let is_another_video = status.whole_length_ms().is_some_and(|length| {
            self.expected_length.judge(length) == Some(WrongLength::TooShort)
        });
        let showed_nothing = status.state == PlaybackState::Ended && status.duration_ms <= 0;
        self.item.kind.keeps_progress() && !is_another_video && !showed_nothing
    }
}

/// Starts playback, resumes where the user left off and keeps their progress.
pub struct PlaybackService {
    pub(crate) player: Arc<dyn VideoPlayer>,
    progress: WatchProgressStore,
    writer: ProgressWriter,
    clock: Arc<dyn Clock>,
    hooks: Arc<dyn PlaybackLinkHooks>,
    hook_state: ActiveHooksState,
    pub(crate) subtitle_timing: SubtitleTiming,
    pub(crate) active: Mutex<Option<ActivePlayback>>,
}

impl PlaybackService {
    /// Creates the service with no-op provider link hooks.
    pub fn new(
        player: Arc<dyn VideoPlayer>,
        progress: WatchProgressStore,
        resume: ResumeStore,
        clock: Arc<dyn Clock>,
    ) -> Self {
        let sink = StoreSink {
            progress: progress.clone(),
            resume,
        };
        Self {
            player,
            progress,
            writer: ProgressWriter::start(Box::new(sink)),
            clock,
            hooks: Arc::new(NoOpPlaybackLinkHooks),
            hook_state: ActiveHooksState::default(),
            subtitle_timing: SubtitleTiming::default(),
            active: Mutex::new(None),
        }
    }

    /// Installs provider link hooks (`getVideoInterceptor` / `extractorVerifierJob`).
    pub fn with_hooks(mut self, hooks: Arc<dyn PlaybackLinkHooks>) -> Self {
        self.hooks = hooks;
        self
    }

    /// Where playback of `item` should resume, in milliseconds (0 when there is nothing to resume).
    #[tracing::instrument(level = "debug", skip_all, err)]
    pub fn resume_position_ms(&self, item: &PlaybackItem) -> Result<i64, ServiceError> {
        if !item.kind.keeps_progress() {
            return Ok(0);
        }
        // The last position of this very episode may still be on its way to the disk.
        self.writer.flush();
        let saved = self.progress.get(&item.provider, &item.media_key)?;
        Ok(saved
            .filter(|e| !is_over_watch_threshold(e.position_ms, e.duration_ms))
            .map_or(0, |entry| entry.position_ms))
    }

    /// Plays `link`, resuming from saved progress.
    #[tracing::instrument(level = "debug", skip_all, err)]
    pub fn start(
        &self,
        item: PlaybackItem,
        link: &PlayableLink,
        subtitles: &[SubtitleTrack],
    ) -> Result<(), ServiceError> {
        let start_position_ms = self.resume_position_ms(&item)?;
        tracing::info!(
            start_position_ms,
            media_key = %item.media_key,
            "playing from the saved position (0 means from the start)"
        );
        self.start_at(
            item,
            &StreamSelection {
                link,
                subtitles,
                start_position_ms,
                seeking: Seeking::Anywhere,
                expected_length: ExpectedLength::Any,
            },
        )
    }

    /// Plays `link` from an explicit position, for example after switching to another source.
    #[tracing::instrument(level = "debug", skip_all, err)]
    pub fn start_at(
        &self,
        item: PlaybackItem,
        stream: &StreamSelection<'_>,
    ) -> Result<(), ServiceError> {
        let PreparedHooks::Active {
            generation,
            interceptor_id,
        } = self.hook_state.prepare(&*self.hooks, stream.link)
        else {
            return Ok(());
        };
        let start_position_ms = stream.start_position_ms;
        let mut request = build_request(
            &item.title,
            stream.link,
            stream.subtitles,
            start_position_ms,
        );
        request.interceptor_id = interceptor_id;
        request.seeking = stream.seeking;
        self.subtitle_timing.begin_video(&*self.player, &item);
        if let Err(error) = self.player.play(&request) {
            self.hook_state
                .release_if_generation(&*self.hooks, generation);
            return Err(error.into());
        }
        *self.active.lock().unwrap_or_else(PoisonError::into_inner) = Some(ActivePlayback {
            item,
            expected_length: stream.expected_length,
            last_saved_ms: start_position_ms,
        });
        Ok(())
    }

    /// Offers subtitles the provider found after the stream started.
    #[tracing::instrument(level = "debug", skip_all, fields(count = subtitles.len()))]
    pub fn add_subtitles(&self, subtitles: &[SubtitleTrack]) {
        self.player.add_subtitles(&subtitle_sources(subtitles));
    }

    /// Number of external subtitle files queued or currently attaching in the player.
    pub fn pending_subtitles(&self) -> usize {
        self.player.pending_subtitles()
    }

    /// What the viewer should be told about the stream since the last call (each once).
    pub fn take_notices(&self) -> Vec<PlayerNotice> {
        self.player.take_notices()
    }

    /// Pauses or resumes the current stream.
    #[tracing::instrument(level = "debug", skip_all, fields(paused = ?paused), err)]
    pub fn set_paused(&self, paused: bool) -> Result<(), ServiceError> {
        Ok(self.player.set_paused(paused)?)
    }

    /// Seeks to an absolute position in milliseconds.
    #[tracing::instrument(level = "debug", skip_all, fields(position_ms = ?position_ms), err)]
    pub fn seek_to(&self, position_ms: i64) -> Result<(), ServiceError> {
        Ok(self.player.seek_to(position_ms)?)
    }

    /// Sets the output volume as a percentage.
    #[tracing::instrument(level = "debug", skip_all, fields(percent = ?percent), err)]
    pub fn set_volume(&self, percent: u8) -> Result<(), ServiceError> {
        Ok(self.player.set_volume(percent)?)
    }

    /// Sets the language whose audio track plays when a stream offers it; `None` leaves the
    /// choice to the stream. Applies from the next stream that loads.
    #[tracing::instrument(level = "debug", skip_all, fields(language = ?language.map(|l| l.name)))]
    pub fn set_preferred_audio(&self, language: Option<player_api::Language>) {
        self.player.set_preferred_audio(language);
    }

    /// Makes the player log its own detailed messages (while debug logging is on).
    pub fn set_verbose_player_log(&self, enabled: bool) {
        self.player.set_verbose_log(enabled);
    }

    /// Sets the subtitle languages whose subtitles turn on by themselves; empty turns that off.
    #[tracing::instrument(level = "debug", skip_all, fields(count = languages.len()))]
    pub fn set_preferred_subtitles(&self, languages: &[player_api::Language]) {
        self.player.set_preferred_subtitles(languages);
    }

    /// Stops the current stream. The place it stopped at is on the disk when this returns.
    #[tracing::instrument(level = "debug", skip_all, err)]
    pub fn stop(&self) -> Result<(), ServiceError> {
        let status = self.player.status();
        {
            let mut active = self.active.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(current) = active.as_mut() {
                self.save_progress(current, &status);
            }
            *active = None;
        }
        self.writer.flush();
        let stopped = self.player.stop();
        self.subtitle_timing.end_video(&*self.player);
        self.hook_state.release_all(&*self.hooks);
        Ok(stopped?)
    }

    /// Waits until the watch position handed over so far is on the disk (before the app closes).
    pub fn flush_progress(&self) {
        self.writer.flush();
    }

    /// Releases the idle underlying player engine to reclaim memory; the next playback rebuilds it.
    pub fn release(&self) {
        self.player.release();
    }

    /// The audio and subtitle tracks of the current stream.
    pub fn tracks(&self) -> Vec<player_api::MediaTrack> {
        self.player.tracks()
    }

    /// The chapters of the current stream; empty when it has none.
    pub fn chapters(&self) -> Vec<player_api::Chapter> {
        self.player.chapters()
    }

    /// Selects a track by id, or turns subtitles/audio off with `None`.
    #[tracing::instrument(level = "debug", skip_all, fields(id = ?id), err)]
    pub fn select_track(
        &self,
        kind: player_api::TrackKind,
        id: Option<i64>,
    ) -> Result<(), ServiceError> {
        Ok(self.player.select_track(kind, id)?)
    }

    /// Shows a subtitle file the viewer chose, taking it into the track list if it is not there yet.
    #[tracing::instrument(level = "debug", skip_all, fields(language = %subtitle.lang), err)]
    pub fn show_subtitle_file(&self, subtitle: &SubtitleTrack) -> Result<(), ServiceError> {
        match subtitle_sources(std::slice::from_ref(subtitle)).first() {
            Some(file) => Ok(self.player.show_subtitle_file(file)?),
            None => Ok(()),
        }
    }

    /// Whether pictures arrive through [`PlaybackService::latest_frame`].
    pub fn is_embedded(&self) -> bool {
        self.player.is_embedded()
    }

    /// Tells an embedded player the size of the picture area in physical pixels.
    pub fn set_surface_size(&self, width: u32, height: u32) {
        self.player.set_surface_size(width, height);
    }

    /// Sets how much of the stream the player keeps in memory.
    pub fn set_cache_limits(&self, limits: player_api::CacheLimits) -> Result<(), ServiceError> {
        Ok(self.player.set_cache_limits(limits)?)
    }

    /// The surface the player presents on by itself, while it does (see `UiServices::direct_video`).
    pub fn direct_target(&self) -> Option<std::sync::Arc<dyn player_api::DirectVideoTarget>> {
        self.player.direct_target()
    }

    /// Says that a video is about to play; [`Self::prepare`] may then start the player early.
    pub fn expect_play(&self) {
        self.player.expect_play();
    }

    /// Starts the player ahead of the expected video. For a background thread.
    pub fn prepare(&self) {
        self.player.prepare();
    }

    /// Where the player draws pictures straight into the window's OpenGL context, once it exists
    /// and was asked to (see `UiServices::gl_video`).
    pub fn gl_target(&self) -> Option<std::sync::Arc<dyn player_api::GlVideoTarget>> {
        self.player.gl_target()
    }

    /// The newest picture, unless its serial is `last_seen_serial`.
    pub fn latest_frame(
        &self,
        last_seen_serial: u64,
    ) -> Option<std::sync::Arc<player_api::VideoFrame>> {
        self.player.latest_frame(last_seen_serial)
    }

    /// Current player snapshot without saving watch progress (safe to call from background tasks).
    pub fn status(&self) -> PlaybackStatus {
        self.player.status()
    }

    /// Polls the player; call about once a second. Hands the position to the writing thread when
    /// due and returns the snapshot: the disk is never waited for.
    pub fn tick(&self) -> PlaybackStatus {
        let status = self.player.status();
        let mut active = self.active.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(current) = active.as_mut() {
            self.save_if_due(current, &status);
        }
        status
    }

    fn save_if_due(&self, current: &mut ActivePlayback, status: &PlaybackStatus) {
        let watching = matches!(status.state, PlaybackState::Playing | PlaybackState::Paused);
        let finished = status.state == PlaybackState::Ended;
        let moved = (status.position_ms - current.last_saved_ms).abs() >= SAVE_EVERY_MS;
        if finished || (watching && moved) {
            self.save_progress(current, status);
        }
    }

    pub(crate) fn save_progress(&self, current: &mut ActivePlayback, status: &PlaybackStatus) {
        if !current.counts_as_watching(status) {
            return;
        }
        let position_ms = if status.state == PlaybackState::Ended {
            status.duration_ms
        } else {
            status.position_ms
        };
        let now_ms = self.clock.now_ms();
        let progress = WatchProgress {
            provider: current.item.provider.clone(),
            media_key: current.item.media_key.clone(),
            title: current.item.title.clone(),
            detail_url: current.item.detail_url.clone(),
            poster_url: current.item.poster_url.clone(),
            position_ms,
            duration_ms: status.duration_ms,
            updated_at_ms: now_ms,
            season: current.item.season,
            episode: current.item.episode,
        };
        self.writer.submit(ProgressUpdate {
            progress,
            resume: resume_change(&current.item, status, now_ms),
        });
        current.last_saved_ms = position_ms;
    }
}

#[cfg(test)]
#[path = "playback_service_tests.rs"]
mod tests;

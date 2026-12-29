use std::sync::Arc;

use player_api::{
    CacheLimits, Chapter, DirectVideoTarget, GlVideoTarget, Language, MediaTrack, PlaybackRequest,
    PlaybackStatus, PlayerError, PlayerNotice, SoundCopy, SubtitleDelay, SubtitleSource, TrackKind,
    VideoFrame, VideoPlayer,
};

use crate::request_router::RequestRouter;

/// A player that lets a [`RequestRouter`] change what it opens, and does everything else exactly
/// like the player it wraps.
///
/// Every method of [`VideoPlayer`] is forwarded below, the ones that have a default body too:
/// when a method is added to the trait, add it here as well (the test in `routed_player_tests.rs`
/// lists them all).
pub struct RoutedPlayer {
    inner: Arc<dyn VideoPlayer>,
    router: Arc<dyn RequestRouter>,
}

impl RoutedPlayer {
    /// Wraps `inner`; `router` sees every request before it is played.
    pub fn new(inner: Arc<dyn VideoPlayer>, router: Arc<dyn RequestRouter>) -> Self {
        Self { inner, router }
    }
}

impl VideoPlayer for RoutedPlayer {
    fn play(&self, request: &PlaybackRequest) -> Result<(), PlayerError> {
        let routed = self.router.route(request);
        let result = self.inner.play(&routed);
        if result.is_err() {
            self.router.release();
        }
        result
    }

    /// The player stops first: letting go of the stream while the player still reads it would
    /// make that read fail, and a failed read looks like a broken source.
    fn stop(&self) -> Result<(), PlayerError> {
        let result = self.inner.stop();
        self.router.release();
        result
    }

    fn set_paused(&self, paused: bool) -> Result<(), PlayerError> {
        self.inner.set_paused(paused)
    }

    fn seek_to(&self, position_ms: i64) -> Result<(), PlayerError> {
        self.inner.seek_to(position_ms)
    }

    fn set_volume(&self, percent: u8) -> Result<(), PlayerError> {
        self.inner.set_volume(percent)
    }

    fn status(&self) -> PlaybackStatus {
        self.inner.status()
    }

    fn tracks(&self) -> Vec<MediaTrack> {
        self.inner.tracks()
    }

    fn select_track(&self, kind: TrackKind, id: Option<i64>) -> Result<(), PlayerError> {
        self.inner.select_track(kind, id)
    }

    fn set_subtitle_delay(&self, delay: SubtitleDelay) -> Result<(), PlayerError> {
        self.inner.set_subtitle_delay(delay)
    }

    fn add_subtitles(&self, subtitles: &[SubtitleSource]) {
        self.inner.add_subtitles(subtitles);
    }

    fn show_subtitle_file(&self, file: &SubtitleSource) -> Result<(), PlayerError> {
        self.inner.show_subtitle_file(file)
    }

    fn shown_subtitle_file(&self) -> Option<SubtitleSource> {
        self.inner.shown_subtitle_file()
    }

    fn copy_sound(
        &self,
        from_ms: i64,
        longest_ms: i64,
        keep_going: &dyn Fn() -> bool,
    ) -> Result<SoundCopy, PlayerError> {
        self.inner.copy_sound(from_ms, longest_ms, keep_going)
    }

    fn read_ahead(&self, ahead_ms: Option<i64>) -> Result<(), PlayerError> {
        self.inner.read_ahead(ahead_ms)
    }

    fn pending_subtitles(&self) -> usize {
        self.inner.pending_subtitles()
    }

    fn set_preferred_audio(&self, language: Option<Language>) {
        self.inner.set_preferred_audio(language);
    }

    fn set_verbose_log(&self, enabled: bool) {
        self.inner.set_verbose_log(enabled);
    }

    fn set_preferred_subtitles(&self, languages: &[Language]) {
        self.inner.set_preferred_subtitles(languages);
    }

    fn chapters(&self) -> Vec<Chapter> {
        self.inner.chapters()
    }

    fn set_cache_limits(&self, limits: CacheLimits) -> Result<(), PlayerError> {
        self.inner.set_cache_limits(limits)
    }

    fn is_embedded(&self) -> bool {
        self.inner.is_embedded()
    }

    fn set_surface_size(&self, width: u32, height: u32) {
        self.inner.set_surface_size(width, height);
    }

    fn latest_frame(&self, last_seen_serial: u64) -> Option<Arc<VideoFrame>> {
        self.inner.latest_frame(last_seen_serial)
    }

    fn gl_target(&self) -> Option<Arc<dyn GlVideoTarget>> {
        self.inner.gl_target()
    }

    fn direct_target(&self) -> Option<Arc<dyn DirectVideoTarget>> {
        self.inner.direct_target()
    }

    fn expect_play(&self) {
        self.inner.expect_play();
    }

    fn prepare(&self) {
        self.inner.prepare();
    }

    /// The router's notices about the stream it routed, then the player's own.
    fn take_notices(&self) -> Vec<PlayerNotice> {
        let mut notices = self.router.take_notices();
        notices.extend(self.inner.take_notices());
        notices
    }

    fn release(&self) {
        self.inner.release();
        self.router.release();
    }
}

#[cfg(test)]
#[path = "routed_player_tests.rs"]
mod tests;

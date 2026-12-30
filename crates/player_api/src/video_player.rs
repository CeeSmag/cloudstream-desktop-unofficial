use std::sync::Arc;

use crate::{
    CacheLimits, Chapter, DirectVideoTarget, GlVideoTarget, Language, MediaTrack, PlaybackRequest,
    PlaybackStatus, PlayerError, PlayerNotice, SoundCopy, SubtitleDelay, SubtitleSource, TrackKind,
    VideoFrame,
};

/// A video player the app can drive.
///
/// A player that wraps another one (`RoutedPlayer` in `app_services`) must forward every method
/// below, the ones with a default body too: a forgotten one silently answers with its default.
pub trait VideoPlayer: Send + Sync {
    /// Starts playing a stream, replacing whatever was playing.
    fn play(&self, request: &PlaybackRequest) -> Result<(), PlayerError>;

    /// Pauses or resumes playback.
    fn set_paused(&self, paused: bool) -> Result<(), PlayerError>;

    /// Seeks to an absolute position in milliseconds.
    fn seek_to(&self, position_ms: i64) -> Result<(), PlayerError>;

    /// Stops playback and closes the stream.
    fn stop(&self) -> Result<(), PlayerError>;

    /// Sets the output volume as a percentage (0 is silent, 100 is the stream's own level).
    fn set_volume(&self, percent: u8) -> Result<(), PlayerError> {
        let _ = percent;
        Ok(())
    }

    /// Sets how much of the stream is kept in memory ahead of and behind the playing position.
    /// What lies behind is trimmed to a lowered limit at once; a raised ahead limit is read up to
    /// once playback goes on. What was already read ahead is kept when that limit is lowered
    /// (libmpv does not drop it); the player only reads no further.
    fn set_cache_limits(&self, limits: CacheLimits) -> Result<(), PlayerError> {
        let _ = limits;
        Ok(())
    }

    /// Returns the latest playback snapshot.
    fn status(&self) -> PlaybackStatus;

    /// The audio and subtitle tracks of the current stream (empty until it has loaded).
    fn tracks(&self) -> Vec<MediaTrack> {
        Vec::new()
    }

    /// Selects a track of `kind` by id, or turns that kind off with `None` (subtitles only make
    /// sense off; turning audio off mutes the stream).
    fn select_track(&self, kind: TrackKind, id: Option<i64>) -> Result<(), PlayerError> {
        let _ = (kind, id);
        Ok(())
    }

    /// Shows the subtitles later or earlier than their own times, at once and without loading
    /// anything again. It counts for every kind of subtitle and stays for the streams played
    /// afterwards, until it is set again.
    fn set_subtitle_delay(&self, delay: SubtitleDelay) -> Result<(), PlayerError> {
        let _ = delay;
        Ok(())
    }

    /// Offers subtitles that were found after the stream started; they are attached to the
    /// stream that is playing (or loading) and shown in its track list.
    fn add_subtitles(&self, subtitles: &[SubtitleSource]) {
        let _ = subtitles;
    }

    /// Shows the separate subtitle file `file` of the stream that plays, taking it into the track
    /// list first when it is not there yet. It is the viewer's own choice, as with
    /// [`VideoPlayer::select_track`]: no other subtitle turns on by itself afterwards.
    fn show_subtitle_file(&self, file: &SubtitleSource) -> Result<(), PlayerError> {
        let _ = file;
        Err(PlayerError::Unavailable(
            "this player cannot show a subtitle file".to_owned(),
        ))
    }

    /// The separate subtitle file that shows now; `None` for one inside the stream, or for none.
    fn shown_subtitle_file(&self) -> Option<SubtitleSource> {
        None
    }

    /// Copies the sound the player already holds of the open stream around the playing position:
    /// none of what comes before `from_ms`, and at most `longest_ms`. Nothing is downloaded and
    /// what plays is not disturbed. Takes up to a few seconds, so it is for a background thread;
    /// it ends early with an error once `keep_going` says no.
    fn copy_sound(
        &self,
        from_ms: i64,
        longest_ms: i64,
        keep_going: &dyn Fn() -> bool,
    ) -> Result<SoundCopy, PlayerError> {
        let _ = (from_ms, longest_ms, keep_going);
        Err(PlayerError::Unavailable(
            "this player cannot hand out its sound".to_owned(),
        ))
    }

    /// Reads the open stream this many milliseconds ahead instead of the usual, also while paused
    /// and never past the cache limits; `None` goes back to the usual, and so does the next stream.
    fn read_ahead(&self, ahead_ms: Option<i64>) -> Result<(), PlayerError> {
        let _ = ahead_ms;
        Ok(())
    }

    /// Number of external subtitle files queued or currently attaching to the active stream.
    fn pending_subtitles(&self) -> usize {
        0
    }

    /// Sets the language whose audio track is played when a stream offers it; `None` leaves the
    /// choice to the stream. Takes effect from the next stream that loads.
    fn set_preferred_audio(&self, language: Option<Language>) {
        let _ = language;
    }

    /// Makes the player log everything it does (its own detailed messages) while `enabled`, and only
    /// its warnings and errors otherwise. For tracing odd behavior; takes effect at once.
    fn set_verbose_log(&self, enabled: bool) {
        let _ = enabled;
    }

    /// Sets the subtitle languages, in order of preference, whose subtitles are turned on by
    /// themselves once a stream has one; an empty list turns that off. A subtitle the viewer picks
    /// by hand is never overridden.
    fn set_preferred_subtitles(&self, languages: &[Language]) {
        let _ = languages;
    }

    /// The chapters of the current stream, in time order; empty when it has none.
    fn chapters(&self) -> Vec<Chapter> {
        Vec::new()
    }

    /// Whether pictures are delivered through [`VideoPlayer::latest_frame`] (embedded in the
    /// app window) instead of a separate player window.
    fn is_embedded(&self) -> bool {
        false
    }

    /// Tells an embedded player how large the picture area is, in physical pixels.
    fn set_surface_size(&self, width: u32, height: u32) {
        let _ = (width, height);
    }

    /// The newest picture, unless its serial equals `last_seen_serial`.
    fn latest_frame(&self, last_seen_serial: u64) -> Option<Arc<VideoFrame>> {
        let _ = last_seen_serial;
        None
    }

    /// The surface the player presents on by itself, while it does; `None` means pictures come
    /// through [`VideoPlayer::gl_target`] or [`VideoPlayer::latest_frame`].
    fn direct_target(&self) -> Option<Arc<dyn DirectVideoTarget>> {
        None
    }

    /// Where the player draws pictures straight into the app's OpenGL context, if it can and the
    /// viewer chose that; `None` means pictures come through [`VideoPlayer::latest_frame`].
    fn gl_target(&self) -> Option<Arc<dyn GlVideoTarget>> {
        None
    }

    /// What the viewer should be told about the stream since the last call; each notice is
    /// handed out once.
    fn take_notices(&self) -> Vec<PlayerNotice> {
        Vec::new()
    }

    /// Says that a video is about to be played, from the thread that will play it. Returns at once.
    fn expect_play(&self) {}

    /// Starts the player engine ahead of an expected [`VideoPlayer::play`], so that call need not
    /// wait for it. Meant for a background thread; does nothing when the play is no longer
    /// expected ([`VideoPlayer::release`]) or the engine runs already.
    fn prepare(&self) {}

    /// Releases the underlying player engine and its threads/buffers while idle; the next
    /// [`VideoPlayer::play`] transparently rebuilds it with all remembered settings.
    fn release(&self) {}
}

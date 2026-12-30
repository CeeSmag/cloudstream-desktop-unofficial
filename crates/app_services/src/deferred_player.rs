//! A player that is only built when the first video plays (plan step 2f, `docs/MEMORY.md`).
//!
//! libmpv and the codec libraries it pulls in cost about 40 MiB as soon as they are loaded and
//! initialized, and most sessions spend a while on Home before anything plays. The app builds the
//! real player on the first `play` instead of at start-up. Until then questions get idle answers,
//! and what the app tells the player (volume, cache limits, preferred languages, subtitle delay, picture
//! size, the verbose log) is remembered and applied, once, just before the first video starts.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use player_api::{
    CacheLimits, Chapter, DirectVideoTarget, GlVideoTarget, Language, MediaTrack, PlaybackRequest,
    PlaybackStatus, PlayerError, PlayerNotice, SoundCopy, SubtitleDelay, SubtitleSource, TrackKind,
    VideoFrame, VideoPlayer,
};

/// Builds the real player. Called on the first play, again after a failure.
pub type PlayerFactory = Box<dyn Fn() -> Result<Arc<dyn VideoPlayer>, PlayerError> + Send + Sync>;

/// What was told to the player before it existed; the latest value of each setting.
#[derive(Default, Clone)]
struct Remembered {
    surface: Option<(u32, u32)>,
    volume: Option<u8>,
    cache_limits: Option<CacheLimits>,
    preferred_audio: Option<Option<Language>>,
    preferred_subtitles: Option<Vec<Language>>,
    subtitle_delay: Option<SubtitleDelay>,
    verbose_log: Option<bool>,
}

#[derive(Default)]
struct State {
    remembered: Remembered,
    /// Counts the changes to `remembered`.
    changes: u64,
    player: Option<Arc<dyn VideoPlayer>>,
    /// A video is about to play: [`VideoPlayer::prepare`] may build the player ahead of it.
    is_play_expected: bool,
}

/// A [`VideoPlayer`] that builds the player behind it on the first [`VideoPlayer::play`], and
/// releases it again when [`VideoPlayer::release`] is called while idle.
pub struct DeferredPlayer {
    embedded: bool,
    factory: PlayerFactory,
    /// Held while a player is being built.
    starting: Mutex<()>,
    state: Mutex<State>,
}

impl DeferredPlayer {
    /// `embedded` is what [`VideoPlayer::is_embedded`] answers before there is a player.
    pub fn new(embedded: bool, factory: PlayerFactory) -> Self {
        Self {
            embedded,
            factory,
            starting: Mutex::new(()),
            state: Mutex::new(State::default()),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The real player, once there is one.
    fn ready(&self) -> Option<Arc<dyn VideoPlayer>> {
        self.lock().player.as_ref().map(Arc::clone)
    }

    /// Always records a setting in `remembered` (so a rebuild after [`Self::release`] replays it)
    /// and returns the live player if one exists.
    fn remember_and_player(
        &self,
        remember: impl FnOnce(&mut Remembered),
    ) -> Option<Arc<dyn VideoPlayer>> {
        let mut state = self.lock();
        remember(&mut state.remembered);
        state.changes = state.changes.wrapping_add(1);
        state.player.as_ref().map(Arc::clone)
    }

    /// The real player, built now if none is running; `None` when nobody wants it any more.
    /// Everyone who starts one waits for the first, so the factory runs once however many plays
    /// arrive together. The state is not locked meanwhile: whoever only asks gets idle answers
    /// instead of waiting for the engine.
    fn ready_or_start(&self, reason: Reason) -> Result<Option<Arc<dyn VideoPlayer>>, PlayerError> {
        let _one_at_a_time = self.starting.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(player) = self.ready() {
            return Ok(Some(player));
        }
        if !reason.still_holds(&self.lock()) {
            return Ok(None);
        }
        tracing::info!("starting the video player");
        let player = (self.factory)()?;
        Ok(self.install(player, reason))
    }

    /// Tells the new player every setting and makes it the one in use. A setting that changes
    /// while it is told goes to the player as well: the telling starts again.
    fn install(
        &self,
        player: Arc<dyn VideoPlayer>,
        reason: Reason,
    ) -> Option<Arc<dyn VideoPlayer>> {
        loop {
            let (remembered, changes) = {
                let state = self.lock();
                (state.remembered.clone(), state.changes)
            };
            apply(&*player, &remembered);
            let mut state = self.lock();
            if !reason.still_holds(&state) {
                return None;
            }
            if state.changes == changes {
                state.player = Some(Arc::clone(&player));
                return Some(player);
            }
        }
    }
}

/// Why a player is started.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reason {
    /// A video plays now.
    Play,
    /// A video is expected; the viewer may leave again before it plays.
    Expected,
}

impl Reason {
    fn still_holds(self, state: &State) -> bool {
        self == Self::Play || state.is_play_expected
    }
}

/// Tells a new player everything it was told before it existed.
fn apply(player: &dyn VideoPlayer, remembered: &Remembered) {
    if let Some((width, height)) = remembered.surface {
        player.set_surface_size(width, height);
    }
    if let Some(percent) = remembered.volume {
        warn_if_failed(player.set_volume(percent), "the volume");
    }
    if let Some(limits) = remembered.cache_limits {
        warn_if_failed(player.set_cache_limits(limits), "the cache limits");
    }
    if let Some(language) = &remembered.preferred_audio {
        player.set_preferred_audio(*language);
    }
    if let Some(languages) = &remembered.preferred_subtitles {
        player.set_preferred_subtitles(languages);
    }
    if let Some(delay) = remembered.subtitle_delay {
        warn_if_failed(player.set_subtitle_delay(delay), "the subtitle delay");
    }
    if let Some(enabled) = remembered.verbose_log {
        player.set_verbose_log(enabled);
    }
}

/// A setting that did not reach the new player is logged, never fatal: the video still plays.
fn warn_if_failed(result: Result<(), PlayerError>, what: &str) {
    if let Err(error) = result {
        tracing::warn!(%error, "{what} was not applied to the new player");
    }
}

impl VideoPlayer for DeferredPlayer {
    fn play(&self, request: &PlaybackRequest) -> Result<(), PlayerError> {
        self.ready_or_start(Reason::Play)?
            .ok_or_else(|| PlayerError::Unavailable("the player was released".into()))?
            .play(request)
    }

    fn set_paused(&self, paused: bool) -> Result<(), PlayerError> {
        self.ready()
            .map_or(Ok(()), |player| player.set_paused(paused))
    }

    fn seek_to(&self, position_ms: i64) -> Result<(), PlayerError> {
        self.ready()
            .map_or(Ok(()), |player| player.seek_to(position_ms))
    }

    fn stop(&self) -> Result<(), PlayerError> {
        self.ready().map_or(Ok(()), |player| player.stop())
    }

    fn set_volume(&self, percent: u8) -> Result<(), PlayerError> {
        match self.remember_and_player(|remembered| remembered.volume = Some(percent)) {
            Some(player) => player.set_volume(percent),
            None => Ok(()),
        }
    }

    fn set_cache_limits(&self, limits: CacheLimits) -> Result<(), PlayerError> {
        match self.remember_and_player(|remembered| remembered.cache_limits = Some(limits)) {
            Some(player) => player.set_cache_limits(limits),
            None => Ok(()),
        }
    }

    fn status(&self) -> PlaybackStatus {
        self.ready()
            .map_or_else(PlaybackStatus::default, |player| player.status())
    }

    fn tracks(&self) -> Vec<MediaTrack> {
        self.ready().map_or_else(Vec::new, |player| player.tracks())
    }

    fn select_track(&self, kind: TrackKind, id: Option<i64>) -> Result<(), PlayerError> {
        self.ready()
            .map_or(Ok(()), |player| player.select_track(kind, id))
    }

    fn set_subtitle_delay(&self, delay: SubtitleDelay) -> Result<(), PlayerError> {
        match self.remember_and_player(|remembered| remembered.subtitle_delay = Some(delay)) {
            Some(player) => player.set_subtitle_delay(delay),
            None => Ok(()),
        }
    }

    fn add_subtitles(&self, subtitles: &[SubtitleSource]) {
        if let Some(player) = self.ready() {
            player.add_subtitles(subtitles);
        }
    }

    fn show_subtitle_file(&self, file: &SubtitleSource) -> Result<(), PlayerError> {
        let player = self
            .ready()
            .ok_or_else(|| PlayerError::Unavailable("nothing plays".to_owned()))?;
        player.show_subtitle_file(file)
    }

    fn shown_subtitle_file(&self) -> Option<SubtitleSource> {
        self.ready().and_then(|player| player.shown_subtitle_file())
    }

    fn copy_sound(
        &self,
        from_ms: i64,
        longest_ms: i64,
        keep_going: &dyn Fn() -> bool,
    ) -> Result<SoundCopy, PlayerError> {
        let player = self
            .ready()
            .ok_or_else(|| PlayerError::Unavailable("nothing plays".to_owned()))?;
        player.copy_sound(from_ms, longest_ms, keep_going)
    }

    fn read_ahead(&self, ahead_ms: Option<i64>) -> Result<(), PlayerError> {
        self.ready()
            .map_or(Ok(()), |player| player.read_ahead(ahead_ms))
    }

    fn pending_subtitles(&self) -> usize {
        self.ready().map_or(0, |player| player.pending_subtitles())
    }

    fn set_preferred_audio(&self, language: Option<Language>) {
        let remembered = language;
        if let Some(player) =
            self.remember_and_player(|state| state.preferred_audio = Some(remembered))
        {
            player.set_preferred_audio(language);
        }
    }

    fn set_verbose_log(&self, enabled: bool) {
        if let Some(player) =
            self.remember_and_player(|remembered| remembered.verbose_log = Some(enabled))
        {
            player.set_verbose_log(enabled);
        }
    }

    fn set_preferred_subtitles(&self, languages: &[Language]) {
        let remembered = languages.to_vec();
        if let Some(player) =
            self.remember_and_player(|state| state.preferred_subtitles = Some(remembered))
        {
            player.set_preferred_subtitles(languages);
        }
    }

    fn chapters(&self) -> Vec<Chapter> {
        self.ready()
            .map_or_else(Vec::new, |player| player.chapters())
    }

    fn is_embedded(&self) -> bool {
        self.embedded
    }

    fn set_surface_size(&self, width: u32, height: u32) {
        if let Some(player) =
            self.remember_and_player(|remembered| remembered.surface = Some((width, height)))
        {
            player.set_surface_size(width, height);
        }
    }

    fn latest_frame(&self, last_seen_serial: u64) -> Option<Arc<VideoFrame>> {
        self.ready()
            .and_then(|player| player.latest_frame(last_seen_serial))
    }

    fn gl_target(&self) -> Option<Arc<dyn GlVideoTarget>> {
        self.ready().and_then(|player| player.gl_target())
    }

    fn direct_target(&self) -> Option<Arc<dyn DirectVideoTarget>> {
        self.ready().and_then(|player| player.direct_target())
    }

    fn expect_play(&self) {
        self.lock().is_play_expected = true;
    }

    fn prepare(&self) {
        if let Err(error) = self.ready_or_start(Reason::Expected) {
            tracing::warn!(%error, "the video player could not be started ahead of the video");
        }
    }

    fn take_notices(&self) -> Vec<PlayerNotice> {
        self.ready()
            .map_or_else(Vec::new, |player| player.take_notices())
    }

    fn release(&self) {
        let dropped = {
            let mut state = self.lock();
            state.is_play_expected = false;
            state.player.take()
        };
        if let Some(player) = dropped {
            tracing::info!("releasing idle video player to reclaim memory");
            let _ = player.stop();
            drop(player);
        }
    }
}

#[cfg(test)]
#[path = "deferred_player_tests.rs"]
mod tests;

//! How far the open video's subtitles are moved, and for how long that counts.
//!
//! As in the official app: a delay belongs to the video it was set for. It stays while the viewer
//! picks another source or another subtitle of that video, and is gone with the next video or
//! when playback stops. The player itself keeps its delay from one stream to the next, so this is
//! the one place that decides.
//!
//! A delay that also stretches the times is worth something for one file only, the one a sync found
//! it for: as soon as another subtitle shows it goes, the shift with it. The player changes the
//! subtitle by itself too (another source, a language the viewer likes better that comes late), so
//! every tick looks at what shows.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use player_api::{PlayerError, SubtitleDelay, SubtitleSource, TrackKind, VideoPlayer};

use crate::playback_service::PlaybackService;
use crate::playback_types::PlaybackItem;
use crate::subtitle_auto_sync::{FoundDelay, SyncOutcome, SyncTicket};
use crate::ServiceError;

/// Which video the delay belongs to: provider and media key.
type VideoKey = (String, String);

#[derive(Default)]
struct Timing {
    video: Option<VideoKey>,
    delay: SubtitleDelay,
    /// The file a sync found `delay` for. Only a stretched delay is tied to it.
    found_for: PathBuf,
    /// Counts syncs, and everything that makes the answer of a running one worthless.
    sync: u64,
}

/// The delay of the open video; what it says is what the player was told.
///
/// The lock is held while the player is told, so two changes at once (a key press and a new video)
/// reach the player in the order they are kept here. Telling it is setting one property inside
/// this process, and the player never calls back.
#[derive(Default)]
pub(crate) struct SubtitleTiming {
    timing: Mutex<Timing>,
}

impl SubtitleTiming {
    fn lock(&self) -> MutexGuard<'_, Timing> {
        self.timing.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `item` is about to play: the delay of another video goes, that of the same one stays.
    pub(crate) fn begin_video(&self, player: &dyn VideoPlayer, item: &PlaybackItem) {
        let mut timing = self.lock();
        timing.sync += 1;
        let is_same = timing.video.as_ref().is_some_and(|(provider, media_key)| {
            *provider == item.provider && *media_key == item.media_key
        });
        if !is_same {
            timing.video = Some((item.provider.clone(), item.media_key.clone()));
            timing.clear(player);
        }
    }

    /// Playback stopped: the next one starts without a delay, the same video too.
    pub(crate) fn end_video(&self, player: &dyn VideoPlayer) {
        let mut timing = self.lock();
        timing.sync += 1;
        timing.video = None;
        timing.clear(player);
    }

    fn delay(&self) -> SubtitleDelay {
        self.lock().delay
    }

    /// Sets the delay to what `next` makes of the present one and returns it. A delay the player
    /// refuses is not kept. Only a sync brings a speed: one that is not the present one was read
    /// before another file showed, and is left out.
    fn change(
        &self,
        player: &dyn VideoPlayer,
        next: impl FnOnce(SubtitleDelay) -> SubtitleDelay,
    ) -> Result<SubtitleDelay, PlayerError> {
        let mut timing = self.lock();
        // The viewer's own move counts, not what a sync finds after it.
        timing.sync += 1;
        timing.keep_to_its_file(player);
        let mut delay = next(timing.delay);
        if delay.speed() != timing.delay.speed() {
            delay = delay.at_speed(1.0);
        }
        player.set_subtitle_delay(delay)?;
        timing.delay = delay;
        Ok(delay)
    }

    /// Begins a sync; every earlier one is over.
    pub(crate) fn begin_sync(&self) -> SyncTicket {
        let mut timing = self.lock();
        timing.sync += 1;
        SyncTicket(timing.sync)
    }

    /// Ends the sync that runs.
    pub(crate) fn end_sync(&self) {
        self.lock().sync += 1;
    }

    /// Takes a stretched delay back once another subtitle shows than the file it was found for.
    /// A sync that runs goes on: it may be for the one that shows now.
    pub(crate) fn keep_to_its_file(&self, player: &dyn VideoPlayer) {
        self.lock().keep_to_its_file(player);
    }

    pub(crate) fn is_newest_sync(&self, ticket: SyncTicket) -> bool {
        self.lock().sync == ticket.0
    }

    /// Takes the delay a sync found, unless that sync is over, another subtitle shows by now, or the
    /// present delay is as good.
    pub(crate) fn finish_sync(
        &self,
        player: &dyn VideoPlayer,
        found: FoundDelay,
    ) -> Result<SyncOutcome, PlayerError> {
        let mut timing = self.lock();
        if timing.sync != found.ticket.0 || shows_another(player, &found.file) {
            return Ok(SyncOutcome::Stopped);
        }
        timing.sync += 1;
        timing.found_for = found.file;
        let is_same_speed = timing.delay.speed() == found.delay.speed();
        if is_same_speed && (timing.delay.ms() - found.delay.ms()).abs() <= found.unseen_ms {
            return Ok(SyncOutcome::InTime);
        }
        player.set_subtitle_delay(found.delay)?;
        timing.delay = found.delay;
        Ok(SyncOutcome::Moved(found.delay))
    }
}

impl Timing {
    /// Under the lock from the look at the player to the change: a move by the viewer or the end of
    /// a sync in between would be taken back with the old delay.
    fn keep_to_its_file(&mut self, player: &dyn VideoPlayer) {
        if self.delay.is_stretched() && shows_another(player, &self.found_for) {
            tracing::info!("another subtitle shows: the speed found for the one before goes");
            self.clear(player);
        }
    }

    fn clear(&mut self, player: &dyn VideoPlayer) {
        if self.delay == SubtitleDelay::NONE {
            return;
        }
        match player.set_subtitle_delay(SubtitleDelay::NONE) {
            Ok(()) => self.delay = SubtitleDelay::NONE,
            // Still shown as it is, so the viewer can see and undo it.
            Err(error) => tracing::warn!(%error, "the subtitle delay could not be taken back"),
        }
    }
}

/// Whether a subtitle shows that is not `file`: another file, or one inside the video. While nothing
/// shows (the stream loads, or subtitles are off) none does.
fn shows_another(player: &dyn VideoPlayer, file: &Path) -> bool {
    if let Some(shown) = player.shown_subtitle_file() {
        return Path::new(&shown.url) != file;
    }
    let tracks = player.tracks();
    let mut subtitles = tracks.iter().filter(|t| t.kind == TrackKind::Subtitle);
    subtitles.any(|track| track.selected && !track.external)
}

impl PlaybackService {
    /// How much later (or, below zero, earlier) the open video's subtitles are shown.
    pub fn subtitle_delay(&self) -> SubtitleDelay {
        self.subtitle_timing.delay()
    }

    /// The separate subtitle file that shows now, if it is one.
    pub fn shown_subtitle_file(&self) -> Option<SubtitleSource> {
        self.player.shown_subtitle_file()
    }

    /// Moves the subtitles by `step_ms` (above zero later) and returns the delay they have now.
    #[tracing::instrument(level = "debug", skip_all, fields(step_ms), err)]
    pub fn move_subtitles(&self, step_ms: i64) -> Result<SubtitleDelay, ServiceError> {
        Ok(self
            .subtitle_timing
            .change(&*self.player, |delay| delay.moved_by(step_ms))?)
    }

    /// Shows the open video's subtitles with exactly `delay`. Its speed must be that of
    /// [`Self::subtitle_delay`]; any other is left out, since only a sync can tell a file's speed.
    #[tracing::instrument(level = "debug", skip_all, fields(delay_ms = delay.ms()), err)]
    pub fn set_subtitle_delay(&self, delay: SubtitleDelay) -> Result<(), ServiceError> {
        self.subtitle_timing.change(&*self.player, |_| delay)?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "subtitle_timing_tests.rs"]
mod tests;

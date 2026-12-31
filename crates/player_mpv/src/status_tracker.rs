use std::sync::{Mutex, MutexGuard, PoisonError};

use player_api::{Chapter, MediaTrack, PlaybackState, PlaybackStatus, TimeRange};

use crate::mpv_event::{EndReason, MpvEvent};

/// What the event thread read from mpv in one go.
#[derive(Debug, Clone, Default)]
pub(crate) struct Reading {
    pub(crate) position_ms: i64,
    pub(crate) duration_ms: i64,
    /// `duration_ms` is the whole length, not only how far mpv has read.
    pub(crate) is_length_known: bool,
    pub(crate) paused: bool,
    pub(crate) buffered_ms: i64,
    pub(crate) is_buffering: bool,
    pub(crate) buffer_percent: Option<u32>,
    /// The stretches already downloaded.
    pub(crate) downloaded: Vec<TimeRange>,
    /// [`StatusTracker::pause_commands`] taken before mpv was read. A pause or play given since
    /// then makes the reading out of date.
    pub(crate) pause_commands: u64,
}

/// The snapshot with the number of pause/play commands it has seen; they change together.
#[derive(Default)]
struct Tracked {
    status: PlaybackStatus,
    pause_commands: u64,
}

/// Shared playback snapshot updated by the event thread and read by the UI.
#[derive(Default)]
pub(crate) struct StatusTracker {
    status: Mutex<Tracked>,
    tracks: Mutex<Vec<MediaTrack>>,
    chapters: Mutex<Vec<Chapter>>,
}

impl StatusTracker {
    fn lock(&self) -> MutexGuard<'_, Tracked> {
        self.status.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Returns a copy of the current snapshot.
    pub(crate) fn snapshot(&self) -> PlaybackStatus {
        self.lock().status.clone()
    }

    /// How many pause/play commands the viewer has given; see [`Reading::pause_commands`].
    pub(crate) fn pause_commands(&self) -> u64 {
        self.lock().pause_commands
    }

    /// Shows a pause or play the moment mpv has accepted it, instead of at the event thread's
    /// next reading. Call it after mpv has the new value.
    pub(crate) fn set_paused(&self, paused: bool) {
        let mut tracked = self.lock();
        tracked.pause_commands += 1;
        if matches!(
            tracked.status.state,
            PlaybackState::Playing | PlaybackState::Paused
        ) {
            tracked.status.state = paused_state(paused);
        }
    }

    /// The latest track list.
    pub(crate) fn tracks(&self) -> Vec<MediaTrack> {
        self.tracks
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// The chapters of the loaded stream.
    pub(crate) fn chapters(&self) -> Vec<Chapter> {
        self.chapters
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Replaces the chapter list.
    pub(crate) fn set_chapters(&self, chapters: Vec<Chapter>) {
        *self.chapters.lock().unwrap_or_else(PoisonError::into_inner) = chapters;
    }

    /// Records whether the loaded stream has a picture.
    pub(crate) fn set_has_video(&self, has_video: bool) {
        self.lock().status.has_video = has_video;
    }

    /// Replaces the track list.
    pub(crate) fn set_tracks(&self, tracks: Vec<MediaTrack>) {
        *self.tracks.lock().unwrap_or_else(PoisonError::into_inner) = tracks;
    }

    /// Marks a new stream as opening and clears the old position.
    pub(crate) fn begin_loading(&self) {
        self.set_tracks(Vec::new());
        self.set_chapters(Vec::new());
        self.lock().status = PlaybackStatus {
            state: PlaybackState::Loading,
            // Assume a picture until the track list says otherwise, so nothing flickers.
            has_video: true,
            ..PlaybackStatus::default()
        };
    }

    /// Returns to the idle state at once, forgetting position, tracks and picture.
    pub(crate) fn reset_to_idle(&self) {
        self.set_tracks(Vec::new());
        self.set_chapters(Vec::new());
        self.lock().status = PlaybackStatus::default();
    }

    /// Applies an mpv event to the snapshot.
    pub(crate) fn apply(&self, event: MpvEvent) {
        let mut tracked = self.lock();
        let status = &mut tracked.status;
        match event {
            MpvEvent::StartFile => status.state = PlaybackState::Loading,
            MpvEvent::FileLoaded => status.state = PlaybackState::Playing,
            MpvEvent::EndFile(EndReason::Finished) => status.state = PlaybackState::Ended,
            MpvEvent::EndFile(EndReason::Stopped) => status.state = PlaybackState::Idle,
            MpvEvent::EndFile(EndReason::Failed(code)) => {
                tracing::warn!(code, "mpv could not play the stream");
                status.state = PlaybackState::Failed(failure_text(code));
            }
            MpvEvent::Shutdown => status.state = PlaybackState::Idle,
            // The event thread logs a hardware problem itself; the stream keeps playing.
            MpvEvent::Nothing | MpvEvent::Other | MpvEvent::HardwareProblem(_) => return,
        }
        if !matches!(status.state, PlaybackState::Playing | PlaybackState::Paused) {
            // Nothing is being fetched any more; do not leave "buffering" on screen.
            status.is_buffering = false;
            status.buffer_percent = None;
        }
        tracing::debug!(?event, state = ?status.state, "player event applied");
    }

    /// Records the latest position/length and pause flag while a stream is active. A reading taken
    /// before the viewer's last pause or play is dropped: its pause flag may be the old one, and
    /// the next reading is at most a moment away.
    pub(crate) fn update_progress(&self, reading: Reading) {
        let mut tracked = self.lock();
        if reading.pause_commands != tracked.pause_commands {
            return;
        }
        let status = &mut tracked.status;
        if !matches!(status.state, PlaybackState::Playing | PlaybackState::Paused) {
            return;
        }
        status.position_ms = reading.position_ms;
        note_length(status, reading.duration_ms, reading.is_length_known);
        status.buffered_ms = reading.buffered_ms;
        status.is_buffering = reading.is_buffering;
        status.buffer_percent = reading.buffer_percent;
        status.downloaded = reading.downloaded;
        status.state = paused_state(reading.paused);
    }

    /// Records the length of a loaded stream before it has a position, while its first jump is on
    /// its way: a stream far too short for the title is known then, before the jump fails.
    pub(crate) fn set_length(&self, duration_ms: i64, is_known: bool) {
        let mut tracked = self.lock();
        let status = &mut tracked.status;
        if matches!(status.state, PlaybackState::Playing | PlaybackState::Paused) {
            note_length(status, duration_ms, is_known);
        }
    }

    /// Records that the stream is (not) waiting for its first data, while no position is known
    /// yet. Only a playing stream can wait; the percentage is unknown then.
    pub(crate) fn set_waiting(&self, waiting: bool) {
        let mut tracked = self.lock();
        let status = &mut tracked.status;
        if matches!(status.state, PlaybackState::Playing) {
            status.is_buffering = waiting;
            status.buffer_percent = None;
        }
    }

    /// Replaces a generic failure with a more specific message.
    pub(crate) fn fail(&self, reason: String) {
        self.lock().status.state = PlaybackState::Failed(reason);
    }
}

/// Takes the length mpv tells. It closes a file a moment before it says that the file ended, and
/// has no length then: a known one stays, for it tells whether the stream was over or broke off.
fn note_length(status: &mut PlaybackStatus, duration_ms: i64, is_known: bool) {
    if duration_ms > 0 || !status.is_length_known {
        status.duration_ms = duration_ms;
        status.is_length_known = is_known;
    }
}

/// mpv's `MPV_ERROR_NOTHING_TO_PLAY`: the stream was read, and it holds no picture and no sound
/// from the place it was opened at. A clip opened at the place an episode was left at ends so.
const NOTHING_TO_PLAY: i32 = -16;

/// Why a stream failed, for the viewer.
fn failure_text(code: i32) -> String {
    if code == NOTHING_TO_PLAY {
        "there is nothing to play from this point on, so the video may be too short".to_owned()
    } else {
        format!("mpv error {code}")
    }
}

fn paused_state(paused: bool) -> PlaybackState {
    if paused {
        PlaybackState::Paused
    } else {
        PlaybackState::Playing
    }
}

#[cfg(test)]
#[path = "status_tracker_tests.rs"]
mod tests;

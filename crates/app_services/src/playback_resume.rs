//! Which place in a title is stored, and where its show resumes after that: the episode that
//! played, the next one once this one is (nearly) watched, or nowhere when the last episode or the
//! film is done. Pure, so the rules are tested without a player or a database.

use core_model::ResumePointer;
use player_api::{PlaybackState, PlaybackStatus};

use crate::playback_types::PlaybackItem;
use crate::title_length::{ExpectedLength, WrongLength};

/// Percentage of video watched to advance to the next episode (or mark finished).
pub const NEXT_WATCH_EPISODE_PERCENTAGE: f64 = 0.90;

/// Returns whether playback reached the completion threshold to advance to the next episode.
pub fn is_over_watch_threshold(position_ms: i64, duration_ms: i64) -> bool {
    if duration_ms <= 0 {
        return false;
    }
    (position_ms as f64) / (duration_ms as f64) >= NEXT_WATCH_EPISODE_PERCENTAGE
}

/// Whether the stream stopped well before the end of the video: its connection was lost, or the
/// file is cut short. mpv reports both as if the video had finished. Only a stream whose whole
/// length is known tells; one that stopped in the end credits is over.
pub fn has_ended_early(status: &PlaybackStatus) -> bool {
    status.state == PlaybackState::Ended
        && status.is_length_known
        && status.duration_ms > 0
        && !is_over_watch_threshold(status.position_ms, status.duration_ms)
}

/// Whether the video was watched to its end, not only as far as its stream came.
fn has_finished(status: &PlaybackStatus) -> bool {
    status.state == PlaybackState::Ended && !has_ended_early(status)
}

/// The place in the title the viewer has reached, or `None` when the stream says nothing about it
/// and what is stored must stay as it is.
///
/// Only a stream that really played tells: one that still loads, failed before its first picture,
/// waits for its jump to the saved place or was opened past its end has no position (or no length)
/// yet, and storing that would lose the place the viewer left the title at. Nor does a video far
/// too short for the title: that is another one, such as a notice of the site.
pub(crate) fn place_reached(expected: ExpectedLength, status: &PlaybackStatus) -> Option<i64> {
    let has_played =
        status.state != PlaybackState::Loading && status.position_ms > 0 && status.duration_ms > 0;
    let is_another_video = status
        .whole_length_ms()
        .is_some_and(|length| expected.judge(length) == Some(WrongLength::TooShort));
    if !has_played || is_another_video {
        return None;
    }
    Some(if has_finished(status) {
        status.duration_ms
    } else {
        status.position_ms
    })
}

/// What to do with a show's resume pointer after its progress was saved.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ResumeChange {
    /// The item has no title page to resume from (`detail_url` is empty): leave the pointer alone.
    Nothing,
    /// Point the show at this episode.
    Save(ResumePointer),
    /// The last episode or the film is done: the show leaves Continue Watching.
    Remove,
}

/// The pointer for the episode that just played (`item`), or for the next one once it ended or
/// passed `NEXT_WATCH_EPISODE_PERCENTAGE`.
pub(crate) fn resume_change(
    item: &PlaybackItem,
    status: &PlaybackStatus,
    now_ms: i64,
) -> ResumeChange {
    if item.detail_url.is_empty() {
        return ResumeChange::Nothing;
    }
    let finished =
        has_finished(status) || is_over_watch_threshold(status.position_ms, status.duration_ms);
    let (media_key, season, episode) = match (&item.next_episode, finished) {
        (_, false) => (item.media_key.clone(), item.season, item.episode),
        (Some(next), true) => (next.media_key.clone(), next.season, next.episode),
        (None, true) => return ResumeChange::Remove,
    };
    ResumeChange::Save(ResumePointer {
        provider: item.provider.clone(),
        detail_url: item.detail_url.clone(),
        media_key,
        title: item.title.clone(),
        poster_url: item.poster_url.clone(),
        season,
        episode,
        updated_at_ms: now_ms,
    })
}

#[cfg(test)]
#[path = "playback_resume_tests.rs"]
mod tests;

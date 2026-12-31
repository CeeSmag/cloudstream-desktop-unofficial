use player_api::{PlaybackState, PlaybackStatus};

use super::*;
use crate::playback_types::{NextEpisode, PlaybackKind};

fn episode_one() -> PlaybackItem {
    PlaybackItem {
        provider: "P".into(),
        media_key: "ep1".into(),
        title: "Show".into(),
        detail_url: "https://show/1".into(),
        poster_url: Some("p.png".into()),
        season: Some(1),
        episode: Some(1),
        next_episode: Some(NextEpisode {
            media_key: "ep2".into(),
            season: Some(1),
            episode: Some(2),
        }),
        kind: PlaybackKind::Title,
    }
}

fn status(state: PlaybackState, position_ms: i64) -> PlaybackStatus {
    PlaybackStatus {
        state,
        position_ms,
        duration_ms: 100_000,
        ..PlaybackStatus::default()
    }
}

fn saved_episode(change: ResumeChange) -> Option<(String, Option<i32>, i64)> {
    match change {
        ResumeChange::Save(pointer) => {
            Some((pointer.media_key, pointer.episode, pointer.updated_at_ms))
        }
        _ => None,
    }
}

#[test]
fn is_over_watch_threshold_89_90_91_percent_and_unknown_length() {
    assert!(!is_over_watch_threshold(89_000, 100_000));
    assert!(is_over_watch_threshold(90_000, 100_000));
    assert!(is_over_watch_threshold(91_000, 100_000));
    assert!(!is_over_watch_threshold(5_000, 0));
}

#[test]
fn resume_change_under_90_percent_points_at_this_episode() {
    let change = resume_change(&episode_one(), &status(PlaybackState::Playing, 50_000), 7);
    assert_eq!(saved_episode(change), Some(("ep1".into(), Some(1), 7)));
}

#[test]
fn resume_change_at_90_percent_points_at_the_next_episode() {
    let change = resume_change(&episode_one(), &status(PlaybackState::Playing, 90_000), 7);
    assert_eq!(saved_episode(change), Some(("ep2".into(), Some(2), 7)));
}

#[test]
fn resume_change_an_end_without_a_known_length_points_at_the_next_episode() {
    let change = resume_change(&episode_one(), &status(PlaybackState::Ended, 10_000), 7);
    assert_eq!(saved_episode(change), Some(("ep2".into(), Some(2), 7)));
}

/// The end mpv reports for a stream of a known length.
fn ended_at(position_ms: i64) -> PlaybackStatus {
    PlaybackStatus {
        is_length_known: true,
        ..status(PlaybackState::Ended, position_ms)
    }
}

#[test]
fn a_stream_that_stops_well_before_its_known_length_was_not_watched_to_the_end() {
    let place = |status: &PlaybackStatus| place_reached(ExpectedLength::Any, status);
    let early = ended_at(40_000);
    assert!(has_ended_early(&early));
    assert_eq!(place(&early), Some(40_000), "the place is kept");
    let change = resume_change(&episode_one(), &early, 7);
    assert_eq!(saved_episode(change), Some(("ep1".into(), Some(1), 7)));
    // In the end credits it is over, as always.
    for over in [ended_at(90_000), ended_at(99_900)] {
        assert!(!has_ended_early(&over));
        assert_eq!(place(&over), Some(100_000));
    }
}

#[test]
fn has_ended_early_needs_an_end_and_a_known_length() {
    let playing = PlaybackStatus {
        state: PlaybackState::Playing,
        ..ended_at(40_000)
    };
    let no_length = PlaybackStatus {
        duration_ms: 0,
        ..ended_at(40_000)
    };
    let told_nothing = status(PlaybackState::Ended, 40_000);
    for status in [playing, no_length, told_nothing] {
        assert!(!has_ended_early(&status), "{status:?}");
    }
}

#[test]
fn resume_change_last_episode_done_removes_the_pointer() {
    let last = PlaybackItem {
        next_episode: None,
        ..episode_one()
    };
    let change = resume_change(&last, &status(PlaybackState::Playing, 95_000), 7);
    assert_eq!(change, ResumeChange::Remove);
}

#[test]
fn resume_change_without_title_page_leaves_the_pointer_alone() {
    let loose = PlaybackItem {
        detail_url: String::new(),
        ..episode_one()
    };
    let change = resume_change(&loose, &status(PlaybackState::Ended, 100_000), 7);
    assert_eq!(change, ResumeChange::Nothing);
}

#[test]
fn place_reached_is_known_only_from_a_stream_that_really_played() {
    let episode = ExpectedLength::of_title("TvSeries", true, None);
    let told = |state: PlaybackState, position_ms, duration_ms| {
        let status = PlaybackStatus {
            state,
            position_ms,
            duration_ms,
            is_length_known: true,
            ..PlaybackStatus::default()
        };
        place_reached(episode, &status)
    };
    let failed = || PlaybackState::Failed("mpv error -13".into());
    const HOUR: i64 = 3_600_000;
    let cases = [
        // It played.
        (told(PlaybackState::Playing, 5_000, HOUR), Some(5_000)),
        (told(PlaybackState::Paused, 1, HOUR), Some(1)),
        (told(failed(), 5_000, HOUR), Some(5_000)),
        (told(PlaybackState::Ended, HOUR - 80, HOUR), Some(HOUR)),
        // Nothing was seen of it yet.
        (told(PlaybackState::Loading, 0, 0), None),
        (told(PlaybackState::Loading, 5_000, HOUR), None),
        (told(PlaybackState::Playing, 0, HOUR), None),
        (told(PlaybackState::Playing, 5_000, 0), None),
        (told(PlaybackState::Idle, 0, 0), None),
        (told(failed(), 0, 0), None),
        (told(PlaybackState::Ended, 0, 0), None),
        (told(PlaybackState::Ended, 0, HOUR), None),
        // Another video than the title.
        (told(PlaybackState::Playing, 5_000, 22_000), None),
        (told(PlaybackState::Ended, 21_900, 22_000), None),
    ];
    for (row, (place, expected)) in cases.into_iter().enumerate() {
        assert_eq!(place, expected, "row {row}");
    }
}

#[test]
fn place_reached_believes_a_short_length_only_when_it_is_certain() {
    let growing = PlaybackStatus {
        state: PlaybackState::Playing,
        position_ms: 8_000,
        duration_ms: 30_000,
        ..PlaybackStatus::default()
    };
    let film = ExpectedLength::of_title("Movie", false, None);
    assert_eq!(place_reached(film, &growing), Some(8_000));
}

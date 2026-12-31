use super::*;
use WrongLength::{TooLong, TooShort};

fn film(runtime_minutes: Option<i32>) -> ExpectedLength {
    ExpectedLength::of_title("Movie", false, runtime_minutes)
}

fn episode(runtime_minutes: Option<i32>) -> ExpectedLength {
    ExpectedLength::of_title("TvSeries", true, runtime_minutes)
}

#[test]
fn a_video_under_half_of_the_runtime_is_too_short() {
    let film = film(Some(100));
    assert_eq!(film.judge(22 * SECOND_MS), Some(TooShort));
    assert_eq!(film.judge(50 * MINUTE_MS - 1), Some(TooShort));
    assert_eq!(film.judge(50 * MINUTE_MS), None, "the first half of two");
    assert_eq!(film.judge(97 * MINUTE_MS), None);
}

#[test]
fn a_short_title_is_not_too_short_unless_minutes_are_missing() {
    let short = episode(Some(8));
    assert_eq!(short.judge(3 * MINUTE_MS), Some(TooShort));
    assert_eq!(short.judge(3 * MINUTE_MS + 1), None, "under 5 missing");
    assert_eq!(episode(Some(3)).judge(40 * SECOND_MS), None);
}

#[test]
fn a_video_over_three_times_the_runtime_is_too_long() {
    let episode = episode(Some(45));
    assert_eq!(episode.judge(380 * MINUTE_MS), Some(TooLong));
    assert_eq!(episode.judge(135 * MINUTE_MS + 1), Some(TooLong));
    assert_eq!(episode.judge(135 * MINUTE_MS), None, "three in one file");
    let anime = ExpectedLength::of_title("Anime", true, Some(12));
    assert_eq!(anime.judge(72 * MINUTE_MS - 1), None, "not an hour more");
    assert_eq!(anime.judge(72 * MINUTE_MS), Some(TooLong));
    assert_eq!(film(Some(100)).judge(301 * MINUTE_MS), Some(TooLong));
}

#[test]
fn without_a_runtime_only_the_extremes_are_wrong() {
    for unknown in [film(None), episode(None)] {
        assert_eq!(unknown.judge(22 * SECOND_MS), Some(TooShort));
        assert_eq!(unknown.judge(90 * SECOND_MS - 1), Some(TooShort));
        assert_eq!(unknown.judge(90 * SECOND_MS), None);
        assert_eq!(unknown.judge(4 * HOUR_MS), None);
    }
    assert_eq!(episode(None).judge(4 * HOUR_MS + 1), Some(TooLong));
    assert_eq!(film(None).judge(7 * HOUR_MS), None, "long films exist");
}

#[test]
fn a_runtime_that_cannot_be_true_counts_as_unknown() {
    // A runtime in seconds, one that was never filled in, and nonsense.
    for odd in [2_700, 0, -5, i32::MAX] {
        assert_eq!(episode(Some(odd)), episode(None), "{odd}");
    }
    // "1 h 30 min" read as 1: too small to call the real film too long.
    assert_eq!(film(Some(1)).judge(90 * MINUTE_MS), None);
    assert_eq!(episode(Some(1)).judge(5 * HOUR_MS), Some(TooLong));
}

#[test]
fn a_length_nobody_knows_is_never_wrong() {
    for expected in [film(Some(100)), episode(None)] {
        assert_eq!(expected.judge(0), None);
        assert_eq!(expected.judge(-1), None);
    }
}

#[test]
fn only_films_and_episodes_are_judged() {
    for kind in [
        "Movie",
        "AnimeMovie",
        "TvSeries",
        "Cartoon",
        "Anime",
        "OVA",
        "Documentary",
        "AsianDrama",
    ] {
        let expected = ExpectedLength::of_title(kind, false, None);
        assert_eq!(expected.judge(SECOND_MS), Some(TooShort), "{kind}");
    }
    for kind in [
        "Live", "Others", "NSFW", "Torrent", "Video", "Music", "Podcast", "", "unknown",
    ] {
        for is_episode in [false, true] {
            let expected = ExpectedLength::of_title(kind, is_episode, Some(45));
            assert_eq!(expected, ExpectedLength::Any, "{kind}");
        }
    }
    assert_eq!(ExpectedLength::default().judge(SECOND_MS), None);
    assert_eq!(ExpectedLength::Any.judge(9 * HOUR_MS), None);
}

proptest::proptest! {
    /// No length is ever wrong in both ways, and the runtime itself is always right.
    #[test]
    fn the_titles_own_runtime_is_always_right(minutes in 1..=300_i32, is_episode: bool) {
        let expected = ExpectedLength::of_title("Movie", is_episode, Some(minutes));
        proptest::prop_assert_eq!(expected.judge(i64::from(minutes) * MINUTE_MS), None);
    }
}

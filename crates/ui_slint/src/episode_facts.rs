//! Texts of an episode card's facts, as the official app's `EpisodeAdapter` writes them: its
//! rating, when it aired (or how long until it airs) and how long it runs.

use chrono::{DateTime, FixedOffset};
use core_model::Score;

/// The lowest score the official app shows; lower ones mean "not rated".
const LOWEST_SHOWN_SCORE: f32 = 0.1;

/// When an episode airs, relative to now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AirDate {
    /// Not aired yet: "Upcoming in 2d 3h 4m". The card hides its play button and progress.
    Upcoming(String),
    /// Aired: the date in long form ("June 19, 2023").
    Aired(String),
}

/// Port of `AccountManager.secondsToReadable`: "1d 2h 3m", "2h 3m", "3m" (days and hours only
/// when not zero, minutes always).
pub(crate) fn readable_seconds(seconds: i64) -> String {
    let days = seconds / 86_400;
    let hours = seconds % 86_400 / 3_600;
    let minutes = seconds % 3_600 / 60;
    let mut text = String::new();
    if days != 0 {
        text.push_str(&format!("{days}d "));
    }
    if hours != 0 {
        text.push_str(&format!("{hours}h "));
    }
    text.push_str(&format!("{minutes}m"));
    text
}

/// "Rated: 7.5" when the episode has a score above 0.1 (out of 10).
pub(crate) fn episode_rating_text(score: Option<Score>) -> Option<String> {
    let out_of_ten = score?.out_of_ten();
    (out_of_ten > LOWEST_SHOWN_SCORE).then(|| format!("Rated: {out_of_ten:.1}"))
}

/// When the episode aired or airs, seen from `now_ms` in the viewer's time zone `zone`.
pub(crate) fn episode_air_date(date_ms: i64, now_ms: i64, zone: FixedOffset) -> Option<AirDate> {
    if now_ms < date_ms {
        let seconds = (date_ms - now_ms) / 1_000;
        return Some(AirDate::Upcoming(format!(
            "Upcoming in {}",
            readable_seconds(seconds)
        )));
    }
    let aired = DateTime::from_timestamp_millis(date_ms)?.with_timezone(&zone);
    Some(AirDate::Aired(aired.format("%B %-d, %Y").to_string()))
}

/// The facts line of an episode card ("June 19, 2023 · 24m · Rated: 8.0") and whether the
/// episode is still upcoming (its card then offers no play button and no progress).
pub(crate) fn episode_facts_line(
    facts: EpisodeFacts,
    now_ms: i64,
    zone: FixedOffset,
) -> (String, bool) {
    let air_date = facts
        .date_ms
        .and_then(|date_ms| episode_air_date(date_ms, now_ms, zone));
    let upcoming = matches!(air_date, Some(AirDate::Upcoming(_)));
    let date_text = air_date.map(|date| match date {
        AirDate::Upcoming(text) | AirDate::Aired(text) => text,
    });
    let parts: Vec<String> = [
        date_text,
        episode_runtime_text(facts.run_time_minutes),
        episode_rating_text(facts.score),
    ]
    .into_iter()
    .flatten()
    .collect();
    (parts.join(" · "), upcoming)
}

/// What an episode card's facts line is made of.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct EpisodeFacts {
    pub(crate) date_ms: Option<i64>,
    pub(crate) run_time_minutes: Option<i32>,
    pub(crate) score: Option<Score>,
}

/// How long the episode runs ("45m", "1h 2m"); the provider gives minutes.
pub(crate) fn episode_runtime_text(minutes: Option<i32>) -> Option<String> {
    // As the official `EpisodeAdapter`: any runtime shows, 0 as "0m"; `secondsToReadable` gives
    // nothing for a negative one.
    minutes
        .filter(|minutes| *minutes >= 0)
        .map(|minutes| readable_seconds(i64::from(minutes) * 60))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utc() -> FixedOffset {
        FixedOffset::east_opt(0).expect("UTC is a valid offset")
    }

    #[test]
    fn readable_seconds_matches_the_official_format() {
        assert_eq!(readable_seconds(90_061), "1d 1h 1m");
        assert_eq!(readable_seconds(7_200), "2h 0m");
        assert_eq!(readable_seconds(59), "0m");
        assert_eq!(readable_seconds(86_400 + 60), "1d 1m");
    }

    #[test]
    fn episode_rating_text_hides_unrated_episodes() {
        let score = |data| Score::from_library_data(data);
        assert_eq!(
            episode_rating_text(score(750_000_000)).as_deref(),
            Some("Rated: 7.5")
        );
        assert_eq!(
            episode_rating_text(score(5_000_000)),
            None,
            "0.05 is unrated"
        );
        assert_eq!(episode_rating_text(None), None);
    }

    #[test]
    fn episode_air_date_future_is_upcoming_past_is_a_long_date() {
        let aired = 1_687_150_800_000; // 2023-06-19 05:00 UTC
        assert_eq!(
            episode_air_date(aired, aired + 1_000, utc()),
            Some(AirDate::Aired("June 19, 2023".to_owned()))
        );
        assert_eq!(
            episode_air_date(aired, aired - (2 * 3_600 + 5 * 60) * 1_000, utc()),
            Some(AirDate::Upcoming("Upcoming in 2h 5m".to_owned()))
        );
    }

    #[test]
    fn episode_air_date_uses_the_viewers_time_zone() {
        let aired = 1_687_150_800_000; // 2023-06-19 05:00 UTC
        let west = FixedOffset::west_opt(6 * 3_600).expect("valid zone");
        assert_eq!(
            episode_air_date(aired, aired + 1, west),
            Some(AirDate::Aired("June 18, 2023".to_owned())),
            "still the evening before in UTC-6"
        );
    }

    #[test]
    fn episode_facts_line_joins_what_is_known_and_flags_upcoming() {
        let aired = 1_687_150_800_000;
        let facts = EpisodeFacts {
            date_ms: Some(aired),
            run_time_minutes: Some(24),
            score: Score::from_library_data(800_000_000),
        };
        assert_eq!(
            episode_facts_line(facts, aired + 1, utc()),
            ("June 19, 2023 · 24m · Rated: 8.0".to_owned(), false)
        );
        let (text, upcoming) = episode_facts_line(facts, aired - 60_000, utc());
        assert!(upcoming && text.starts_with("Upcoming in 1m"), "{text}");
        assert_eq!(
            episode_facts_line(EpisodeFacts::default(), aired, utc()),
            (String::new(), false)
        );
    }

    #[test]
    fn episode_runtime_text_reads_minutes() {
        assert_eq!(episode_runtime_text(Some(24)).as_deref(), Some("24m"));
        assert_eq!(episode_runtime_text(Some(62)).as_deref(), Some("1h 2m"));
        assert_eq!(episode_runtime_text(Some(0)).as_deref(), Some("0m"));
        assert_eq!(episode_runtime_text(Some(-5)), None);
        assert_eq!(episode_runtime_text(None), None);
    }
}

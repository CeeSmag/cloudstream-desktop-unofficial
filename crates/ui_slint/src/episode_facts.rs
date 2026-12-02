//! Texts of an episode card's facts, as the official app's `EpisodeAdapter` writes them: its
//! rating, when it aired (or how long until it airs) and how long it runs.

use chrono::{DateTime, FixedOffset};
use core_model::Score;

use crate::ui_events::EpisodeRow;

/// The lowest score the official app shows; lower ones mean "not rated".
const LOWEST_SHOWN_SCORE: f32 = 0.1;

/// Explicit bracketed marker some providers prepend or append to un-aired episode titles.
const UPCOMING_TAG: &str = "[upcoming]";

/// True when `name` starts or ends with an explicit bracketed `[UPCOMING]` tag (case-insensitive),
/// without matching ordinary episode titles that merely contain the word "upcoming".
pub(crate) fn has_upcoming_tag(name: &str) -> bool {
    let trimmed = name.trim();
    let len = UPCOMING_TAG.len();
    let starts = trimmed
        .get(..len)
        .is_some_and(|head| head.eq_ignore_ascii_case(UPCOMING_TAG));
    let ends = trimmed
        .len()
        .checked_sub(len)
        .and_then(|start| trimmed.get(start..))
        .is_some_and(|tail| tail.eq_ignore_ascii_case(UPCOMING_TAG));
    starts || ends
}

/// Removes a leading or trailing bracketed `[UPCOMING]` tag (and any adjacent separator like
/// `·` or `-`) so episode titles do not duplicate the card's `UPCOMING` badge.
pub(crate) fn strip_upcoming_tag(name: &str) -> String {
    let trimmed = name.trim();
    let len = UPCOMING_TAG.len();
    let without_head = trimmed
        .get(..len)
        .filter(|head| head.eq_ignore_ascii_case(UPCOMING_TAG))
        .and_then(|_| trimmed.get(len..))
        .unwrap_or(trimmed);
    let without_tail = without_head
        .len()
        .checked_sub(len)
        .and_then(|start| {
            without_head
                .get(start..)
                .filter(|tail| tail.eq_ignore_ascii_case(UPCOMING_TAG))
                .and_then(|_| without_head.get(..start))
        })
        .unwrap_or(without_head);
    let cleaned = without_tail.trim_matches(|ch: char| {
        ch.is_whitespace() || matches!(ch, '·' | '•' | '-' | '–' | '—' | '|' | ':')
    });
    if cleaned.is_empty() {
        trimmed.to_owned()
    } else {
        cleaned.to_owned()
    }
}

/// Canonical rule for whether an episode has not aired yet at `now_ms`: either its air date is
/// still in the future or the provider explicitly tagged its title with `[UPCOMING]`.
pub(crate) fn is_episode_upcoming(date_ms: Option<i64>, name: &str, now_ms: i64) -> bool {
    date_ms.is_some_and(|air| now_ms < air) || has_upcoming_tag(name)
}

/// Human-readable notice shown when a viewer tries to play an episode that has not aired yet.
pub(crate) fn upcoming_notice(episode: &EpisodeRow, now_ms: i64, zone: FixedOffset) -> String {
    let label = if !episode.episode_label.is_empty() {
        episode.episode_label.clone()
    } else if let Some(number) = episode.episode {
        format!("Episode {number}")
    } else {
        "This episode".to_owned()
    };
    match episode
        .date_ms
        .and_then(|date_ms| episode_air_date(date_ms, now_ms, zone))
    {
        Some(AirDate::Upcoming(countdown)) => format!("{label} hasn't aired yet — {countdown}"),
        _ => format!("{label} hasn't aired yet."),
    }
}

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

/// Formats a millisecond timestamp as a full calendar date (`"June 19, 2023"`) in `zone`.
pub(crate) fn format_calendar_date(date_ms: i64, zone: FixedOffset) -> Option<String> {
    let date = DateTime::from_timestamp_millis(date_ms)?.with_timezone(&zone);
    Some(date.format("%B %-d, %Y").to_string())
}

/// Compact calendar date (`"Dec 6, 2026"`) for upcoming episode cards so the full date fits
/// beside the `UPCOMING` badge without eliding the year.
pub(crate) fn format_short_calendar_date(date_ms: i64, zone: FixedOffset) -> Option<String> {
    let date = DateTime::from_timestamp_millis(date_ms)?.with_timezone(&zone);
    Some(date.format("%b %-d, %Y").to_string())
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
    Some(AirDate::Aired(format_calendar_date(date_ms, zone)?))
}

/// The facts line of an episode card ("June 19, 2023 · 24m · Rated: 8.0") and whether the
/// episode is still upcoming (its card renders a single `UPCOMING` badge next to this line, so
/// the line itself shows the visible calendar date instead of repeating `"Upcoming"`).
pub(crate) fn episode_facts_line(
    facts: EpisodeFacts,
    now_ms: i64,
    zone: FixedOffset,
) -> (String, bool) {
    let upcoming = facts.date_ms.is_some_and(|air| now_ms < air) || facts.upcoming_tagged;
    let date_text = facts.date_ms.and_then(|date_ms| {
        if upcoming {
            format_short_calendar_date(date_ms, zone)
        } else {
            format_calendar_date(date_ms, zone)
        }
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
    pub(crate) upcoming_tagged: bool,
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
            upcoming_tagged: false,
        };
        assert_eq!(
            episode_facts_line(facts, aired + 1, utc()),
            ("June 19, 2023 · 24m · Rated: 8.0".to_owned(), false)
        );
        let (text, upcoming) = episode_facts_line(facts, aired - 60_000, utc());
        assert!(upcoming, "future air date marks episode upcoming");
        assert_eq!(
            text, "Jun 19, 2023 · 24m · Rated: 8.0",
            "upcoming facts show the compact calendar date without duplicating Upcoming"
        );
        assert_eq!(
            episode_facts_line(EpisodeFacts::default(), aired, utc()),
            (String::new(), false)
        );
    }

    #[test]
    fn strip_upcoming_tag_removes_redundant_marker_and_separator() {
        assert_eq!(
            strip_upcoming_tag("Panic Attack · [UPCOMING]"),
            "Panic Attack"
        );
        assert_eq!(strip_upcoming_tag("[UPCOMING] - Game On"), "Game On");
        assert_eq!(strip_upcoming_tag("Game On [upcoming]"), "Game On");
        assert_eq!(strip_upcoming_tag("  [UPCOMING]  "), "[UPCOMING]");
        assert_eq!(
            strip_upcoming_tag("The Upcoming Storm"),
            "The Upcoming Storm"
        );
    }

    #[test]
    fn has_upcoming_tag_matches_bracketed_markers_without_false_positives() {
        assert!(has_upcoming_tag("Game On [UPCOMING]"));
        assert!(has_upcoming_tag("[UPCOMING] Game On"));
        assert!(has_upcoming_tag("  [upcoming]  "));
        assert!(has_upcoming_tag("日本語 [Upcoming]"));
        assert!(!has_upcoming_tag("The Upcoming Storm"));
        assert!(!has_upcoming_tag("Upcoming"));
        assert!(!has_upcoming_tag("日本語"));
    }

    #[test]
    fn is_episode_upcoming_checks_future_dates_and_explicit_tags() {
        let now = 10_000;
        assert!(is_episode_upcoming(Some(20_000), "Pilot", now));
        assert!(!is_episode_upcoming(Some(5_000), "Pilot", now));
        assert!(is_episode_upcoming(None, "Mystery [UPCOMING]", now));
        assert!(!is_episode_upcoming(None, "The Upcoming Storm", now));
    }

    #[test]
    fn episode_facts_line_marks_tagged_tba_episode_upcoming_without_duplicate_label() {
        let facts = EpisodeFacts {
            date_ms: None,
            run_time_minutes: Some(45),
            score: None,
            upcoming_tagged: true,
        };
        assert_eq!(
            episode_facts_line(facts, 10_000, utc()),
            ("45m".to_owned(), true)
        );
    }

    #[test]
    fn upcoming_notice_includes_countdown_when_air_date_is_known() {
        let now = 1_687_150_800_000;
        let dated = EpisodeRow {
            episode_label: "Episode 7".to_owned(),
            date_ms: Some(now + 2 * 3_600_000),
            ..EpisodeRow::default()
        };
        assert_eq!(
            upcoming_notice(&dated, now, utc()),
            "Episode 7 hasn't aired yet — Upcoming in 2h 0m"
        );
        let tba = EpisodeRow {
            episode_label: "Episode 8".to_owned(),
            ..EpisodeRow::default()
        };
        assert_eq!(
            upcoming_notice(&tba, now, utc()),
            "Episode 8 hasn't aired yet."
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

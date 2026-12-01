//! Texts of a title page's facts, as the official app writes them: season titles, when the next
//! episode airs, and whether the show still runs.

use core_model::{NextAiring, SeasonName, ShowStatus};

/// Seconds in a day, an hour and a minute.
const DAY_SECS: i64 = 86_400;
const HOUR_SECS: i64 = 3_600;
const MINUTE_SECS: i64 = 60;

/// The title of season `season` (port of `ResultViewModel2.seasonToTxt`): "No Season" for 0, the
/// provider's name alone when it gives a name and no display number, else "Season N" (the display
/// number when there is one) followed by the name.
pub(crate) fn season_title(season: i32, names: &[SeasonName]) -> String {
    if season == 0 {
        return "No Season".to_owned();
    }
    let data = names.iter().find(|name| name.season == season);
    match data {
        Some(SeasonName {
            name: Some(name),
            display_season: None,
            ..
        }) => name.clone(),
        _ => {
            let number = data.and_then(|d| d.display_season).unwrap_or(season);
            let suffix = data
                .and_then(|d| d.name.as_deref())
                .map(|name| format!(" {name}"))
                .unwrap_or_default();
            format!("Season {number}{suffix}")
        }
    }
}

/// "Season 2 Episode 5 will be released in" and "3d 4h 5m", when the next episode airs in the
/// future (at least a minute away), as the official title page shows them.
pub(crate) fn next_airing_text(airing: &NextAiring, now_secs: i64) -> Option<(String, String)> {
    let seconds = airing.unix_time_secs - now_secs;
    if seconds < MINUTE_SECS {
        return None;
    }
    let (days, hours, minutes) = (
        seconds / DAY_SECS,
        seconds % DAY_SECS / HOUR_SECS,
        seconds % HOUR_SECS / MINUTE_SECS,
    );
    let when = if days > 0 {
        format!("{days}d {hours}h {minutes}m")
    } else if hours > 0 {
        format!("{hours}h {minutes}m")
    } else {
        format!("{minutes}m")
    };
    let what = match airing.season {
        Some(season) => format!(
            "Season {season} Episode {} will be released in",
            airing.episode
        ),
        None => format!("Episode {} will be released in", airing.episode),
    };
    Some((what, when))
}

/// "Ongoing" or "Completed".
pub(crate) fn show_status_text(status: ShowStatus) -> &'static str {
    match status {
        ShowStatus::Ongoing => "Ongoing",
        ShowStatus::Completed => "Completed",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(season: i32, name: Option<&str>, display: Option<i32>) -> SeasonName {
        SeasonName {
            season,
            name: name.map(str::to_owned),
            display_season: display,
        }
    }

    #[test]
    fn season_title_follows_the_official_rules() {
        assert_eq!(season_title(0, &[]), "No Season");
        assert_eq!(season_title(2, &[]), "Season 2");
        let names = [
            named(1, Some("Arc One"), None),
            named(2, Some("Finale"), Some(5)),
            named(3, None, Some(7)),
        ];
        assert_eq!(season_title(1, &names), "Arc One");
        assert_eq!(season_title(2, &names), "Season 5 Finale");
        assert_eq!(season_title(3, &names), "Season 7");
        assert_eq!(season_title(4, &names), "Season 4");
    }

    fn airing(season: Option<i32>) -> NextAiring {
        NextAiring {
            episode: 5,
            unix_time_secs: 1_000_000,
            season,
        }
    }

    #[test]
    fn next_airing_text_counts_down_in_days_hours_minutes() {
        let now = 1_000_000 - (DAY_SECS * 3 + HOUR_SECS * 4 + MINUTE_SECS * 5);
        assert_eq!(
            next_airing_text(&airing(Some(2)), now),
            Some((
                "Season 2 Episode 5 will be released in".to_owned(),
                "3d 4h 5m".to_owned()
            ))
        );
        let hours_away = 1_000_000 - (HOUR_SECS * 2 + MINUTE_SECS);
        assert_eq!(
            next_airing_text(&airing(None), hours_away),
            Some((
                "Episode 5 will be released in".to_owned(),
                "2h 1m".to_owned()
            ))
        );
        let minutes_away = 1_000_000 - MINUTE_SECS * 9;
        assert_eq!(
            next_airing_text(&airing(None), minutes_away).map(|(_, when)| when),
            Some("9m".to_owned())
        );
    }

    #[test]
    fn next_airing_text_past_or_imminent_shows_nothing() {
        assert_eq!(next_airing_text(&airing(None), 1_000_000), None);
        assert_eq!(next_airing_text(&airing(None), 1_000_000 - 30), None);
        assert_eq!(next_airing_text(&airing(None), 2_000_000), None);
    }
}

//! Formatting Dub / Sub badges and episode counts on anime poster tiles, matching official
//! CloudStream's `SearchResultBuilder` (`"Dub"`, `"Dub Ep 8"`, `"Sub"`, `"Sub Ep 12"`).

use core_model::{DubStatus, SearchResult};

/// Which poster badges are enabled in Settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PosterBadgePrefs {
    pub(crate) show_dub: bool,
    pub(crate) show_sub: bool,
}

impl Default for PosterBadgePrefs {
    fn default() -> Self {
        Self {
            show_dub: true,
            show_sub: true,
        }
    }
}

/// Formats `(dub_badge, sub_badge)` for `item` under `prefs`; empty strings mean no badge.
pub(crate) fn format_dub_sub_badges(
    item: &SearchResult,
    prefs: PosterBadgePrefs,
) -> (String, String) {
    let dub = if prefs.show_dub {
        format_badge(item, DubStatus::Dubbed, "Dub")
    } else {
        String::new()
    };
    let sub = if prefs.show_sub {
        format_badge(item, DubStatus::Subbed, "Sub")
    } else {
        String::new()
    };
    (dub, sub)
}

/// Formats both badges for a `PosterItem` (visibility toggles are applied live in Slint).
pub(crate) fn poster_dub_sub_badges(item: &SearchResult) -> (String, String) {
    format_dub_sub_badges(item, PosterBadgePrefs::default())
}

fn format_badge(item: &SearchResult, status: DubStatus, label: &str) -> String {
    if !item.dub_status.contains(&status) {
        return String::new();
    }
    match item.episodes.get(&status).copied() {
        Some(count) if count > 0 => format!("{label} Ep {count}"),
        _ => label.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn anime(statuses: &[DubStatus], counts: &[(DubStatus, i32)]) -> SearchResult {
        SearchResult {
            name: "Example Saga".to_owned(),
            url: "https://anime.test/saga".to_owned(),
            api_name: "SampleCine".to_owned(),
            dub_status: statuses.to_vec(),
            episodes: counts.iter().copied().collect::<HashMap<_, _>>(),
            ..SearchResult::default()
        }
    }

    #[test]
    fn format_dub_sub_badges_shows_episode_counts_when_positive() {
        let item = anime(
            &[DubStatus::Subbed, DubStatus::Dubbed],
            &[(DubStatus::Subbed, 12), (DubStatus::Dubbed, 8)],
        );
        assert_eq!(
            format_dub_sub_badges(&item, PosterBadgePrefs::default()),
            ("Dub Ep 8".to_owned(), "Sub Ep 12".to_owned())
        );
    }

    #[test]
    fn format_dub_sub_badges_omits_count_when_missing_or_zero() {
        let item = anime(
            &[DubStatus::Dubbed, DubStatus::Subbed],
            &[(DubStatus::Subbed, 0)],
        );
        assert_eq!(
            format_dub_sub_badges(&item, PosterBadgePrefs::default()),
            ("Dub".to_owned(), "Sub".to_owned())
        );
    }

    #[test]
    fn format_dub_sub_badges_respects_visibility_preferences() {
        let item = anime(
            &[DubStatus::Subbed, DubStatus::Dubbed],
            &[(DubStatus::Subbed, 12), (DubStatus::Dubbed, 8)],
        );
        assert_eq!(
            format_dub_sub_badges(
                &item,
                PosterBadgePrefs {
                    show_dub: false,
                    show_sub: true,
                }
            ),
            (String::new(), "Sub Ep 12".to_owned())
        );
        assert_eq!(
            format_dub_sub_badges(
                &item,
                PosterBadgePrefs {
                    show_dub: true,
                    show_sub: false,
                }
            ),
            ("Dub Ep 8".to_owned(), String::new())
        );
    }

    #[test]
    fn format_dub_sub_badges_is_empty_for_non_anime_results() {
        let movie = SearchResult::default();
        assert_eq!(
            poster_dub_sub_badges(&movie),
            (String::new(), String::new())
        );
    }
}

//! The language groups (dub / sub) of a title page, as the official app offers them.
//!
//! An anime lists its episodes once per language group; the groups point to different streams,
//! so the page shows one group at a time and the viewer switches with Dub / Sub pills. Next and
//! previous episode stay inside the shown group, season by season (the official
//! `RepoLinkGenerator` only walks the selected group).

use core_model::DubStatus;

use crate::episode_groups::normalized_season;
use crate::episode_identity::{find_episode_index, ResumeTarget};
use crate::ui_events::EpisodeRow;

/// The groups a title has, in the order the provider listed them.
pub(crate) fn dub_options(episodes: &[EpisodeRow]) -> Vec<DubStatus> {
    let mut options = Vec::new();
    for row in episodes {
        if !options.contains(&row.dub) {
            options.push(row.dub);
        }
    }
    options
}

/// Cost added to a group other than the wanted one, so any season of the wanted group wins
/// (the official `100000`).
const OTHER_GROUP_PENALTY: i64 = 100_000;

/// What decides the group a title page opens on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DubHints {
    /// The group stored for this title: the one it last opened on or the viewer picked.
    pub(crate) remembered: Option<DubStatus>,
    /// The viewer's default (Settings).
    pub(crate) preferred: DubStatus,
    /// The season the viewer was last at (the resumed episode's), else 1.
    pub(crate) near_season: i32,
}

/// The group the page opens on, as `ResultViewModel2` picks it: the wanted group is the one
/// stored for the title, else the default (`getDub(id) ?: default`). The (group, season) with the
/// smallest `|season - near_season|`, plus [`OTHER_GROUP_PENALTY`] for another group, wins; the
/// first such in the provider's order on a tie. So the wanted group opens whenever the title has
/// it, else the group with the season nearest the viewer's. `None` without episodes.
pub(crate) fn initial_dub(episodes: &[EpisodeRow], hints: DubHints) -> Option<DubStatus> {
    let wanted = hints.remembered.unwrap_or(hints.preferred);
    let mut best: Option<(i64, DubStatus)> = None;
    for row in episodes {
        let distance =
            (i64::from(normalized_season(row.season)) - i64::from(hints.near_season)).abs();
        let cost = distance
            + if row.dub == wanted {
                0
            } else {
                OTHER_GROUP_PENALTY
            };
        if best.is_none_or(|(lowest, _)| cost < lowest) {
            best = Some((cost, row.dub));
        }
    }
    best.map(|(_, dub)| dub)
}

/// The episodes of one group in canonical playback order (season ascending, then episode number
/// ascending, keeping provider order on ties): the order next and previous walk (official
/// `ResultViewModel2` / `RepoLinkGenerator` linear walk).
pub(crate) fn rows_of_group(episodes: &[EpisodeRow], dub: DubStatus) -> Vec<EpisodeRow> {
    let mut rows: Vec<EpisodeRow> = episodes
        .iter()
        .filter(|row| row.dub == dub)
        .cloned()
        .collect();
    // Stable sort: ascending by season and episode number; unnumbered ties keep provider order.
    rows.sort_by_key(|row| {
        (
            normalized_season(row.season),
            row.episode.unwrap_or(i32::MAX),
        )
    });
    rows
}

/// Pill text of a group, as the official app labels them.
pub(crate) fn dub_label(dub: DubStatus) -> &'static str {
    match dub {
        DubStatus::Subbed => "Sub",
        DubStatus::Dubbed => "Dub",
        DubStatus::None => "Other",
    }
}

/// The groups a viewer can choose as their default, in the order Settings lists them.
pub(crate) const PREFERRED_DUB_CHOICES: [DubStatus; 2] = [DubStatus::Subbed, DubStatus::Dubbed];

/// The group a Settings pill text names (see [`dub_label`]).
pub(crate) fn dub_from_label(label: &str) -> Option<DubStatus> {
    PREFERRED_DUB_CHOICES
        .into_iter()
        .find(|dub| dub_label(*dub) == label)
}

/// The season of the episode `target` (the one the viewer left off at), normalized; else 1, the
/// official `getResultSeason(id) ?: 1`.
pub(crate) fn season_of_resume(episodes: &[EpisodeRow], target: Option<&ResumeTarget>) -> i32 {
    let Some(target) = target else {
        return 1;
    };
    if let Some(row) = find_episode_index(episodes, target).and_then(|idx| episodes.get(idx)) {
        return normalized_season(row.season);
    }
    target.season.map_or(1, normalized_season)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(data: &str, dub: DubStatus) -> EpisodeRow {
        EpisodeRow {
            data: data.to_owned(),
            dub,
            ..EpisodeRow::default()
        }
    }

    fn anime() -> Vec<EpisodeRow> {
        vec![
            row("d1", DubStatus::Dubbed),
            row("s1", DubStatus::Subbed),
            row("d2", DubStatus::Dubbed),
            row("s2", DubStatus::Subbed),
        ]
    }

    fn seasoned(data: &str, dub: DubStatus, season: i32) -> EpisodeRow {
        EpisodeRow {
            season,
            ..row(data, dub)
        }
    }

    const NO_HINTS: DubHints = DubHints {
        remembered: None,
        preferred: DubStatus::Subbed,
        near_season: 1,
    };

    #[test]
    fn dub_options_lists_each_group_once_in_provider_order() {
        assert_eq!(
            dub_options(&anime()),
            [DubStatus::Dubbed, DubStatus::Subbed]
        );
        assert!(dub_options(&[]).is_empty());
    }

    #[test]
    fn initial_dub_remembered_group_beats_the_default() {
        let hints = DubHints {
            remembered: Some(DubStatus::Dubbed),
            ..NO_HINTS
        };
        assert_eq!(initial_dub(&anime(), hints), Some(DubStatus::Dubbed));
    }

    #[test]
    fn initial_dub_default_applies_without_a_remembered_group() {
        assert_eq!(initial_dub(&anime(), NO_HINTS), Some(DubStatus::Subbed));
    }

    /// The resumed episode no longer picks the group: the viewer watched the dub, then switched
    /// the page to the sub, and the official app reopens on the sub.
    #[test]
    fn initial_dub_ignores_the_resumed_episodes_group() {
        let hints = DubHints {
            remembered: Some(DubStatus::Subbed),
            ..NO_HINTS
        };
        assert_eq!(initial_dub(&anime(), hints), Some(DubStatus::Subbed));
    }

    #[test]
    fn initial_dub_without_the_wanted_group_takes_the_season_nearest_the_viewers() {
        let episodes = [
            seasoned("n1", DubStatus::None, 1),
            seasoned("d3", DubStatus::Dubbed, 3),
        ];
        let near_three = DubHints {
            near_season: 3,
            ..NO_HINTS
        };
        assert_eq!(initial_dub(&episodes, near_three), Some(DubStatus::Dubbed));
        assert_eq!(initial_dub(&episodes, NO_HINTS), Some(DubStatus::None));
        let remembered_missing = DubHints {
            remembered: Some(DubStatus::Subbed),
            ..NO_HINTS
        };
        assert_eq!(
            initial_dub(&episodes, remembered_missing),
            Some(DubStatus::None),
            "a stored group the title no longer has is not replaced by the default"
        );
        assert_eq!(initial_dub(&[], NO_HINTS), None);
    }

    #[test]
    fn rows_of_group_orders_by_season_and_keeps_provider_order_inside_one() {
        let episodes = [
            seasoned("s2a", DubStatus::Subbed, 2),
            seasoned("d1", DubStatus::Dubbed, 1),
            seasoned("s1b", DubStatus::Subbed, 1),
            seasoned("s2b", DubStatus::Subbed, 2),
            seasoned("s1a", DubStatus::Subbed, 1),
        ];
        let subbed: Vec<String> = rows_of_group(&episodes, DubStatus::Subbed)
            .into_iter()
            .map(|row| row.data)
            .collect();
        assert_eq!(subbed, ["s1b", "s1a", "s2a", "s2b"]);
    }

    #[test]
    fn rows_of_group_orders_descending_anime_episodes_ascending_for_next_episode() {
        let numbered = |data: &str, season: i32, ep: i32| EpisodeRow {
            episode: Some(ep),
            ..seasoned(data, DubStatus::Subbed, season)
        };
        let episodes = [
            numbered("s1e3", 1, 3),
            numbered("s1e2", 1, 2),
            numbered("s1e1", 1, 1),
            numbered("s2e2", 2, 2),
            numbered("s2e1", 2, 1),
        ];
        let subbed: Vec<String> = rows_of_group(&episodes, DubStatus::Subbed)
            .into_iter()
            .map(|row| row.data)
            .collect();
        assert_eq!(subbed, ["s1e1", "s1e2", "s1e3", "s2e1", "s2e2"]);
    }

    #[test]
    fn season_of_resume_is_the_resumed_episodes_season_else_one() {
        let episodes = [EpisodeRow {
            episode: Some(4),
            ..seasoned("s3-v2", DubStatus::Subbed, 3)
        }];
        let exact = ResumeTarget {
            media_key: "s3-v2".to_owned(),
            season: Some(3),
            episode: Some(4),
        };
        let rotated = ResumeTarget {
            media_key: "s3-v1".to_owned(),
            season: Some(3),
            episode: Some(4),
        };
        let missing = ResumeTarget {
            media_key: "missing".to_owned(),
            season: None,
            episode: None,
        };
        assert_eq!(season_of_resume(&episodes, Some(&exact)), 3);
        assert_eq!(season_of_resume(&episodes, Some(&rotated)), 3);
        assert_eq!(season_of_resume(&episodes, Some(&missing)), 1);
        assert_eq!(season_of_resume(&episodes, None), 1);
    }

    #[test]
    fn dub_from_label_reads_back_every_settings_choice() {
        for dub in PREFERRED_DUB_CHOICES {
            assert_eq!(dub_from_label(dub_label(dub)), Some(dub));
        }
        assert_eq!(dub_from_label("Other"), None);
    }

    #[test]
    fn dub_label_matches_the_official_texts() {
        assert_eq!(dub_label(DubStatus::Subbed), "Sub");
        assert_eq!(dub_label(DubStatus::Dubbed), "Dub");
    }
}

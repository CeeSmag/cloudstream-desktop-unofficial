//! Season grouping, sorting, range chunking, and responsive grid math for the Details episode list.

use std::collections::BTreeSet;

use core_model::SeasonName;

use crate::episode_facts::is_episode_upcoming;
use crate::episode_identity::{find_episode_index, ResumeTarget};
use crate::title_facts::season_title;
use crate::ui_events::EpisodeRow;

/// Episodes shown per page; longer seasons split into 20-episode range pills.
pub(crate) const CHUNK_SIZE: usize = 20;

/// 20-episode sub-ranges grouped under one 100-episode macro pill.
pub(crate) const MACRO_CHUNK_COUNT: usize = 5;

/// Above this many seasons the picker switches from pills to a dropdown.
pub(crate) const MAX_SEASON_TABS: usize = 6;

/// Episodes without a known season belong to Season 1; season 0 is "No Season".
pub(crate) fn normalized_season(raw: i32) -> i32 {
    if raw < 0 {
        1
    } else {
        raw
    }
}

/// Unique season numbers: regular seasons ascending, then specials (`<= 0`) ascending.
pub(crate) fn season_numbers(episodes: &[EpisodeRow]) -> Vec<i32> {
    let unique: BTreeSet<i32> = episodes
        .iter()
        .map(|row| normalized_season(row.season))
        .collect();
    let regular = unique.iter().copied().filter(|season| *season > 0);
    let specials = unique.iter().copied().filter(|season| *season <= 0);
    regular.chain(specials).collect()
}

/// Display label of a season tab, with the provider's season names (see [`season_title`]).
pub(crate) fn season_label(season: i32, names: &[SeasonName]) -> String {
    season_title(season, names)
}

/// Display labels of every season present in `episodes`, in [`season_numbers`] order.
pub(crate) fn season_labels(episodes: &[EpisodeRow], names: &[SeasonName]) -> Vec<String> {
    season_numbers(episodes)
        .into_iter()
        .map(|season| season_label(season, names))
        .collect()
}

/// The season a tab label names: labels come from [`season_labels`] in the same order as
/// [`season_numbers`], so the label's place gives the number (names need not contain one).
pub(crate) fn season_for_label(
    episodes: &[EpisodeRow],
    names: &[SeasonName],
    label: &str,
) -> Option<i32> {
    let labels = season_labels(episodes, names);
    let index = labels.iter().position(|shown| shown == label)?;
    season_numbers(episodes).get(index).copied()
}

/// The season Details opens on: the resumed episode's season, else the first season.
pub(crate) fn initial_season(episodes: &[EpisodeRow], resume: Option<&ResumeTarget>) -> i32 {
    if let Some(target) = resume {
        if let Some(found) = find_episode_index(episodes, target).and_then(|idx| episodes.get(idx))
        {
            return normalized_season(found.season);
        }
    }
    season_numbers(episodes).first().copied().unwrap_or(1)
}

/// Episodes of `season` paired with their index in the provider's full list, sorted by number.
pub(crate) fn season_episodes(
    episodes: &[EpisodeRow],
    season: i32,
    ascending: bool,
) -> Vec<(usize, &EpisodeRow)> {
    let mut rows: Vec<(usize, &EpisodeRow)> = episodes
        .iter()
        .enumerate()
        .filter(|(_, row)| normalized_season(row.season) == season)
        .collect();
    rows.sort_by_key(|(index, row)| (row.episode.unwrap_or(i32::MAX), *index));
    if !ascending {
        rows.reverse();
    }
    rows
}

/// The lowest-numbered aired episode of `season` (what the Play button starts regardless of sort
/// order). Skips episodes that have not aired yet at `now_ms`.
pub(crate) fn first_playable_episode_in_season(
    episodes: &[EpisodeRow],
    season: i32,
    now_ms: i64,
) -> Option<usize> {
    season_episodes(episodes, season, true)
        .into_iter()
        .find(|(_, row)| !is_episode_upcoming(row.date_ms, &row.name, now_ms))
        .map(|(index, _)| index)
}

/// Number of [`CHUNK_SIZE`]-episode ranges needed for `total` episodes.
pub(crate) fn chunk_count(total: usize) -> usize {
    total.div_ceil(CHUNK_SIZE)
}

/// Slice of `sorted` belonging to range `chunk` (clamped to the last valid range).
pub(crate) fn chunk_slice<'a>(
    sorted: &'a [(usize, &'a EpisodeRow)],
    chunk: usize,
) -> &'a [(usize, &'a EpisodeRow)] {
    let total_chunks = chunk_count(sorted.len());
    if total_chunks == 0 {
        return &[];
    }
    let clamped = chunk.min(total_chunks - 1);
    let start = clamped * CHUNK_SIZE;
    let end = (start + CHUNK_SIZE).min(sorted.len());
    sorted.get(start..end).unwrap_or(&[])
}

/// The episode number range `chunk` starts at, as its pill shows it (the official range's
/// `startEpisode`: the episode's number, else its place).
pub(crate) fn chunk_start(sorted: &[(usize, &EpisodeRow)], chunk: usize) -> i64 {
    chunk_slice(sorted, chunk)
        .first()
        .and_then(|(_, row)| row.episode)
        .map_or_else(
            || i64::try_from(chunk.saturating_mul(CHUNK_SIZE) + 1).unwrap_or(i64::MAX),
            i64::from,
        )
}

/// The range of `sorted` that starts nearest episode `start`, the first on a tie. The official
/// app keeps the viewer's range when the group changes, moving to the closest start when the new
/// group has fewer episodes (`postEpisodeRange`).
pub(crate) fn nearest_chunk(sorted: &[(usize, &EpisodeRow)], start: i64) -> usize {
    let mut best: Option<(i64, usize)> = None;
    for chunk in 0..chunk_count(sorted.len()) {
        let distance = (chunk_start(sorted, chunk) - start).abs();
        if best.is_none_or(|(lowest, _)| distance < lowest) {
            best = Some((distance, chunk));
        }
    }
    best.map_or(0, |(_, chunk)| chunk)
}

/// Range pill label such as `"1–20"`, using episode numbers when available.
pub(crate) fn chunk_label(slice: &[(usize, &EpisodeRow)], chunk_index: usize) -> String {
    let first = slice
        .first()
        .and_then(|(_, row)| row.episode)
        .unwrap_or_else(|| i32::try_from(chunk_index * CHUNK_SIZE + 1).unwrap_or(1));
    let last = slice
        .last()
        .and_then(|(_, row)| row.episode)
        .unwrap_or_else(|| i32::try_from(chunk_index * CHUNK_SIZE + slice.len()).unwrap_or(first));
    format!("{first}–{last}")
}

/// 100-episode macro-group labels (`"1–100"`, `"101–200"`); empty when `<= 1` macro group.
pub(crate) fn macro_labels(sorted: &[(usize, &EpisodeRow)]) -> Vec<String> {
    let chunks = chunk_count(sorted.len());
    let macros = chunks.div_ceil(MACRO_CHUNK_COUNT);
    if macros <= 1 {
        return Vec::new();
    }
    (0..macros)
        .map(|macro_idx| {
            let first_chunk = macro_idx * MACRO_CHUNK_COUNT;
            let last_chunk = ((macro_idx + 1) * MACRO_CHUNK_COUNT).min(chunks) - 1;
            let first_slice = chunk_slice(sorted, first_chunk);
            let last_slice = chunk_slice(sorted, last_chunk);
            let first = first_slice
                .first()
                .and_then(|(_, row)| row.episode)
                .unwrap_or_else(|| i32::try_from(first_chunk * CHUNK_SIZE + 1).unwrap_or(1));
            let last = last_slice
                .last()
                .and_then(|(_, row)| row.episode)
                .unwrap_or_else(|| {
                    i32::try_from(last_chunk * CHUNK_SIZE + last_slice.len()).unwrap_or(first)
                });
            format!("{first}–{last}")
        })
        .collect()
}

/// 20-episode sub-range labels inside `macro_index`; empty when `<= 1` sub-range.
pub(crate) fn range_labels_for_macro(
    sorted: &[(usize, &EpisodeRow)],
    macro_index: usize,
) -> Vec<String> {
    let chunks = chunk_count(sorted.len());
    let start_chunk = macro_index * MACRO_CHUNK_COUNT;
    let end_chunk = (start_chunk + MACRO_CHUNK_COUNT).min(chunks);
    if end_chunk.saturating_sub(start_chunk) <= 1 {
        return Vec::new();
    }
    (start_chunk..end_chunk)
        .map(|chunk| chunk_label(chunk_slice(sorted, chunk), chunk))
        .collect()
}

/// Range index containing `target`, so Details opens directly on the resumed episode's page
/// (matching exact `data` first, then structural `(season, episode)`).
pub(crate) fn chunk_for_resume(
    sorted: &[(usize, &EpisodeRow)],
    target: &ResumeTarget,
) -> Option<usize> {
    if let Some(pos) = sorted
        .iter()
        .position(|(_, row)| row.data == target.media_key)
    {
        return Some(pos / CHUNK_SIZE);
    }
    let wanted_episode = target.episode?;
    let wanted_season = normalized_season(target.season.unwrap_or(-1));
    sorted
        .iter()
        .position(|(_, row)| {
            row.episode == Some(wanted_episode) && normalized_season(row.season) == wanted_season
        })
        .map(|pos| pos / CHUNK_SIZE)
}

/// Responsive episode card column count (`1..=3`), capped at 3 per row so cards keep room for
/// full titles and visible air dates.
pub(crate) fn episode_columns_for_width(logical_width: f32) -> i32 {
    let avail = (logical_width - 116.0).clamp(320.0, 1404.0);
    (((avail + 14.0) / 350.0).floor() as i32).clamp(1, 3)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn numbered(count: i32) -> Vec<EpisodeRow> {
        (1..=count)
            .map(|episode| EpisodeRow {
                data: format!("e{episode}"),
                season: 1,
                episode: Some(episode),
                ..EpisodeRow::default()
            })
            .collect()
    }

    #[test]
    fn nearest_chunk_keeps_the_range_or_moves_to_the_closest_start() {
        let long = numbered(60);
        let long_sorted = season_episodes(&long, 1, true);
        assert_eq!(chunk_start(&long_sorted, 2), 41);
        assert_eq!(
            nearest_chunk(&long_sorted, 41),
            2,
            "same range in the other group"
        );
        let short = numbered(30);
        let short_sorted = season_episodes(&short, 1, true);
        assert_eq!(
            nearest_chunk(&short_sorted, 41),
            1,
            "fewer episodes: the closest start"
        );
        assert_eq!(nearest_chunk(&[], 41), 0);
    }

    #[test]
    fn chunk_start_uses_the_place_when_episodes_have_no_number() {
        let unnumbered: Vec<EpisodeRow> = (0..25)
            .map(|n| EpisodeRow {
                data: format!("u{n}"),
                season: 1,
                ..EpisodeRow::default()
            })
            .collect();
        let sorted = season_episodes(&unnumbered, 1, true);
        assert_eq!(chunk_start(&sorted, 1), 21);
    }

    fn ep(season: i32, number: Option<i32>, key: &str) -> EpisodeRow {
        EpisodeRow {
            season,
            episode: number,
            data: key.to_owned(),
            ..EpisodeRow::default()
        }
    }

    #[test]
    fn seasons_order_regular_first_and_specials_last() {
        let episodes = [
            ep(0, Some(1), "sp1"),
            ep(2, Some(1), "s2e1"),
            ep(-1, Some(1), "s1e1"),
            ep(1, Some(2), "s1e2"),
        ];
        assert_eq!(season_numbers(&episodes), [1, 2, 0]);
        assert_eq!(
            season_labels(&episodes, &[]),
            ["Season 1", "Season 2", "No Season"]
        );
        assert_eq!(season_for_label(&episodes, &[], "Season 2"), Some(2));
        assert_eq!(season_for_label(&episodes, &[], "No Season"), Some(0));
        assert_eq!(season_for_label(&episodes, &[], "Season 9"), None);
    }

    #[test]
    fn season_labels_use_the_providers_names_and_map_back_by_place() {
        let episodes = [ep(1, Some(1), "a"), ep(2, Some(1), "b")];
        let names = [SeasonName {
            season: 2,
            name: Some("The Final Arc".to_owned()),
            display_season: None,
        }];
        assert_eq!(
            season_labels(&episodes, &names),
            ["Season 1", "The Final Arc"]
        );
        assert_eq!(
            season_for_label(&episodes, &names, "The Final Arc"),
            Some(2)
        );
    }

    #[test]
    fn initial_season_picks_resumed_else_first() {
        let episodes = [ep(1, Some(1), "s1e1"), ep(3, Some(1), "s3e1-v2")];
        let exact = ResumeTarget {
            media_key: "s3e1-v2".to_owned(),
            season: Some(3),
            episode: Some(1),
        };
        let rotated = ResumeTarget {
            media_key: "s3e1-v1".to_owned(),
            season: Some(3),
            episode: Some(1),
        };
        let missing = ResumeTarget {
            media_key: "missing".to_owned(),
            season: Some(9),
            episode: Some(9),
        };
        assert_eq!(initial_season(&episodes, Some(&exact)), 3);
        assert_eq!(initial_season(&episodes, Some(&rotated)), 3);
        assert_eq!(initial_season(&episodes, Some(&missing)), 1);
        assert_eq!(initial_season(&episodes, None), 1);
    }

    #[test]
    fn sort_and_first_episode_handle_ascending_and_descending() {
        let episodes = [
            ep(1, Some(3), "e3"),
            ep(1, Some(1), "e1"),
            ep(1, Some(2), "e2"),
        ];
        let asc: Vec<usize> = season_episodes(&episodes, 1, true)
            .into_iter()
            .map(|(i, _)| i)
            .collect();
        let desc: Vec<usize> = season_episodes(&episodes, 1, false)
            .into_iter()
            .map(|(i, _)| i)
            .collect();
        assert_eq!(asc, [1, 2, 0]);
        assert_eq!(desc, [0, 2, 1]);
        assert_eq!(first_playable_episode_in_season(&episodes, 1, 0), Some(1));
    }

    #[test]
    fn first_playable_episode_skips_upcoming_and_returns_none_when_all_upcoming() {
        let mut e1 = ep(2, Some(1), "s2e1");
        e1.date_ms = Some(5_000);
        let mut e2 = ep(2, Some(2), "s2e2");
        e2.name = "TBA [UPCOMING]".to_owned();
        let e3 = ep(2, Some(3), "s2e3");

        assert_eq!(
            first_playable_episode_in_season(&[e1.clone(), e2.clone(), e3], 2, 1_000),
            Some(2)
        );
        assert_eq!(first_playable_episode_in_season(&[e1, e2], 2, 1_000), None);
    }

    #[test]
    fn chunking_and_macro_groups_paginate_long_seasons() {
        let episodes: Vec<EpisodeRow> = (1..=125)
            .map(|n| ep(1, Some(n), &format!("ep{n}")))
            .collect();
        let sorted = season_episodes(&episodes, 1, true);
        assert_eq!(chunk_count(sorted.len()), 7);
        assert_eq!(macro_labels(&sorted), ["1–100", "101–125"]);
        assert_eq!(
            range_labels_for_macro(&sorted, 0),
            ["1–20", "21–40", "41–60", "61–80", "81–100"]
        );
        assert_eq!(range_labels_for_macro(&sorted, 1), ["101–120", "121–125"]);
        let target = ResumeTarget {
            media_key: "ep45".to_owned(),
            season: Some(1),
            episode: Some(45),
        };
        let rotated = ResumeTarget {
            media_key: "ep45-old".to_owned(),
            season: Some(1),
            episode: Some(45),
        };
        assert_eq!(chunk_for_resume(&sorted, &target), Some(2));
        assert_eq!(chunk_for_resume(&sorted, &rotated), Some(2));
        assert_eq!(chunk_slice(&sorted, 6).len(), 5);
    }

    #[test]
    fn episode_columns_scale_across_window_widths() {
        assert_eq!(episode_columns_for_width(600.0), 1);
        assert_eq!(episode_columns_for_width(960.0), 2);
        assert_eq!(episode_columns_for_width(1180.0), 3);
        assert_eq!(episode_columns_for_width(1280.0), 3);
        assert_eq!(episode_columns_for_width(1600.0), 3);
        assert_eq!(episode_columns_for_width(2400.0), 3);
    }
}

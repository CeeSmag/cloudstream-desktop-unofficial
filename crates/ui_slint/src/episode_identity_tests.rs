use core_model::{DubStatus, EpisodeInfo, WatchProgress};

use super::*;

fn info(data: &str, dub: DubStatus, season: Option<i32>, episode: Option<i32>) -> EpisodeInfo {
    EpisodeInfo {
        data: data.to_owned(),
        dub,
        season,
        episode,
        ..EpisodeInfo::default()
    }
}

fn row(data: &str, dub: DubStatus, season: i32, episode: Option<i32>) -> EpisodeRow {
    EpisodeRow {
        data: data.to_owned(),
        dub,
        season,
        episode,
        ..EpisodeRow::default()
    }
}

#[test]
fn unnumbered_anime_episodes_receive_one_based_numbers_per_dub_group() {
    let raw = [
        info("sub-a", DubStatus::Subbed, Some(1), None),
        info("dub-a", DubStatus::Dubbed, Some(1), None),
        info("sub-b", DubStatus::Subbed, Some(1), None),
        info("dub-b", DubStatus::Dubbed, Some(1), None),
    ];
    let normalized = normalize_episodes(&raw);
    let summary: Vec<(&str, DubStatus, i32)> = normalized
        .iter()
        .map(|item| {
            (
                item.source.data.as_str(),
                item.source.dub,
                item.episode_number,
            )
        })
        .collect();
    assert_eq!(
        summary,
        [
            ("sub-a", DubStatus::Subbed, 1),
            ("dub-a", DubStatus::Dubbed, 1),
            ("sub-b", DubStatus::Subbed, 2),
            ("dub-b", DubStatus::Dubbed, 2),
        ]
    );
}

#[test]
fn duplicate_episodes_in_same_group_and_season_keep_first_occurrence() {
    let raw = [
        info("ep1-first", DubStatus::Subbed, Some(1), Some(1)),
        info("ep1-dup", DubStatus::Subbed, Some(1), Some(1)),
        info("ep1-dub", DubStatus::Dubbed, Some(1), Some(1)),
        info("s2-ep1", DubStatus::Subbed, Some(2), Some(1)),
    ];
    let normalized = normalize_episodes(&raw);
    let keys: Vec<&str> = normalized
        .iter()
        .map(|item| item.source.data.as_str())
        .collect();
    assert_eq!(keys, ["ep1-first", "ep1-dub", "s2-ep1"]);
}

#[test]
fn resume_matches_by_season_and_episode_when_provider_data_rotates() {
    let episodes = [
        row(r#"{"ep":1,"v":2}"#, DubStatus::Subbed, 1, Some(1)),
        row(r#"{"ep":59,"v":2}"#, DubStatus::Subbed, 1, Some(59)),
        row(r#"{"ep":59,"s":2,"v":2}"#, DubStatus::Subbed, 2, Some(59)),
    ];
    let rotated = ResumeTarget {
        media_key: r#"{"ep":59,"v":1}"#.to_owned(),
        season: Some(1),
        episode: Some(59),
    };
    assert_eq!(find_episode_index(&episodes, &rotated), Some(1));
    assert_eq!(
        resolve_resume_media_key(&episodes, &rotated),
        r#"{"ep":59,"v":2}"#
    );
}

#[test]
fn resume_prefers_exact_data_match_before_structural_fallback() {
    let episodes = [
        row("first-mirror", DubStatus::Subbed, 1, Some(5)),
        row("exact-saved", DubStatus::Subbed, 1, Some(5)),
    ];
    let target = ResumeTarget {
        media_key: "exact-saved".to_owned(),
        season: Some(1),
        episode: Some(5),
    };
    assert_eq!(find_episode_index(&episodes, &target), Some(1));
}

#[test]
fn resume_finds_episode_in_other_dub_group_even_after_data_refresh() {
    let all = [
        row("sub-1-v2", DubStatus::Subbed, 1, Some(1)),
        row("dub-12-v2", DubStatus::Dubbed, 1, Some(12)),
    ];
    let target = ResumeTarget {
        media_key: "dub-12-v1".to_owned(),
        season: Some(1),
        episode: Some(12),
    };
    assert_eq!(find_resume_group(&all, &target), Some(DubStatus::Dubbed));
}

#[test]
fn resume_returns_none_when_saved_episode_is_missing_from_provider_list() {
    let episodes = [
        row("ep-1", DubStatus::Subbed, 1, Some(1)),
        row("ep-2", DubStatus::Subbed, 1, Some(2)),
    ];
    let missing = ResumeTarget {
        media_key: "ep-59".to_owned(),
        season: Some(1),
        episode: Some(59),
    };
    assert_eq!(find_episode_index(&episodes, &missing), None);
}

#[test]
fn progress_lookup_survives_rotated_episode_data_and_picks_newest() {
    let progress = [
        WatchProgress {
            media_key: "ep-59-old-1".to_owned(),
            season: Some(1),
            episode: Some(59),
            position_ms: 10_000,
            duration_ms: 100_000,
            updated_at_ms: 100,
            ..WatchProgress::default()
        },
        WatchProgress {
            media_key: "ep-59-old-2".to_owned(),
            season: Some(1),
            episode: Some(59),
            position_ms: 50_000,
            duration_ms: 100_000,
            updated_at_ms: 200,
            ..WatchProgress::default()
        },
    ];
    let current = ResumeTarget {
        media_key: "ep-59-new".to_owned(),
        season: Some(1),
        episode: Some(59),
    };
    let matched = find_progress_for_episode(&current, &progress).expect("structural match");
    assert_eq!(matched.position_ms, 50_000);
}

//! Structural episode identity, normalization, and canonical ordering matching official
//! CloudStream (`ResultViewModel2.kt`).
//!
//! Official CloudStream assigns fallback 1-based episode numbers per language group when a
//! provider omits `Episode.episode`, deduplicates by `(dub, season, episode)`, walks episodes in
//! ascending `(season, episode)` order inside a group, and resolves saved resume targets by
//! structural `(season, episode)` identity rather than fragile raw `Episode.data` equality alone.

use std::collections::{HashMap, HashSet};

use core_model::{DubStatus, EpisodeInfo, WatchProgress};

use crate::episode_groups::normalized_season;
use crate::ui_events::EpisodeRow;

/// Saved episode (or movie) to resume, carrying both the raw provider payload and its structural
/// `(season, episode)` identity so resume survives provider payload refreshes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ResumeTarget {
    /// Raw `Episode.data` (or title media key) saved when the viewer last watched.
    pub(crate) media_key: String,
    /// Season number saved in `resume_pointers`, if known.
    pub(crate) season: Option<i32>,
    /// Episode number saved in `resume_pointers`, if known.
    pub(crate) episode: Option<i32>,
}

impl ResumeTarget {
    /// Builds a resume target from a loaded `WatchProgress` / resume pointer.
    pub(crate) fn from_progress(progress: &WatchProgress) -> Self {
        Self {
            media_key: progress.media_key.clone(),
            season: progress.season,
            episode: progress.episode,
        }
    }
}

/// One provider episode after official `ResultViewModel2` numbering and deduplication.
#[derive(Debug, Clone, Copy)]
pub(crate) struct NormalizedEpisode<'a> {
    /// Original episode record from `LoadDetails`.
    pub(crate) source: &'a EpisodeInfo,
    /// Explicit provider episode number, or 1-based fallback position within its language group.
    pub(crate) episode_number: i32,
}

/// Normalizes provider episodes to match official `ResultViewModel2.postEpisodes`:
/// - Assigns a 1-based fallback number per [`DubStatus`] group when `episode` is `None`.
/// - Deduplicates by `(dub, normalized_season, episode_number)`, keeping the first occurrence.
pub(crate) fn normalize_episodes(episodes: &[EpisodeInfo]) -> Vec<NormalizedEpisode<'_>> {
    let mut group_counts: HashMap<DubStatus, usize> = HashMap::new();
    let mut seen: HashSet<(DubStatus, i32, i32)> = HashSet::with_capacity(episodes.len());
    let mut normalized = Vec::with_capacity(episodes.len());

    for source in episodes {
        let count = group_counts.entry(source.dub).or_insert(0);
        let fallback = i32::try_from(*count + 1).unwrap_or(i32::MAX);
        *count += 1;
        let episode_number = source.episode.unwrap_or(fallback);
        let season = normalized_season(source.season.unwrap_or(-1));
        if seen.insert((source.dub, season, episode_number)) {
            normalized.push(NormalizedEpisode {
                source,
                episode_number,
            });
        }
    }
    normalized
}

/// Whether a row's season matches a saved resume/progress season (unknown seasons normalize to 1).
fn seasons_match(row_season: i32, saved_season: Option<i32>) -> bool {
    normalized_season(row_season) == normalized_season(saved_season.unwrap_or(-1))
}

/// Finds `media_key` by exact `EpisodeRow.data` equality.
pub(crate) fn find_exact_episode_index(episodes: &[EpisodeRow], media_key: &str) -> Option<usize> {
    episodes.iter().position(|row| row.data == media_key)
}

/// Finds the language group containing an exact `media_key` match across all groups.
pub(crate) fn find_exact_group(all_episodes: &[EpisodeRow], media_key: &str) -> Option<DubStatus> {
    find_exact_episode_index(all_episodes, media_key)
        .and_then(|index| all_episodes.get(index))
        .map(|row| row.dub)
}

/// Finds `target` in `episodes`: exact `data` match first, then structural `(season, episode)`
/// match so rotated provider payloads (mirrors, tokens, refreshed JSON fields) still resume the
/// right episode instead of falling back to Episode 1.
pub(crate) fn find_episode_index(episodes: &[EpisodeRow], target: &ResumeTarget) -> Option<usize> {
    if let Some(exact) = find_exact_episode_index(episodes, &target.media_key) {
        return Some(exact);
    }
    let wanted_episode = target.episode?;
    episodes.iter().position(|row| {
        row.episode == Some(wanted_episode) && seasons_match(row.season, target.season)
    })
}

/// Finds the language group containing `target` across all groups (exact `data` match first, then
/// structural `(season, episode)` match).
pub(crate) fn find_resume_group(
    all_episodes: &[EpisodeRow],
    target: &ResumeTarget,
) -> Option<DubStatus> {
    find_episode_index(all_episodes, target)
        .and_then(|index| all_episodes.get(index))
        .map(|row| row.dub)
}

/// Resolves the active `EpisodeRow.data` for `target` so the card highlight and Play-vs-Resume
/// button check reflect the matched episode even when its payload changed since last watched.
pub(crate) fn resolve_resume_media_key(episodes: &[EpisodeRow], target: &ResumeTarget) -> String {
    find_episode_index(episodes, target)
        .and_then(|index| episodes.get(index))
        .map_or_else(|| target.media_key.clone(), |row| row.data.clone())
}

/// Finds saved watch progress for one episode: exact `media_key` first, then structural
/// `(season, episode)` match when the saved entry carries episode numbers (such as the resume
/// pointer). Prefers the most recently updated structural match.
pub(crate) fn find_progress_for_episode<'a>(
    target: &ResumeTarget,
    progress: &'a [WatchProgress],
) -> Option<&'a WatchProgress> {
    if let Some(exact) = progress
        .iter()
        .find(|entry| entry.media_key == target.media_key)
    {
        return Some(exact);
    }
    let wanted_episode = target.episode?;
    progress
        .iter()
        .filter(|entry| {
            entry.episode == Some(wanted_episode)
                && normalized_season(entry.season.unwrap_or(-1))
                    == normalized_season(target.season.unwrap_or(-1))
        })
        .max_by_key(|entry| entry.updated_at_ms)
}

#[cfg(test)]
#[path = "episode_identity_tests.rs"]
mod tests;

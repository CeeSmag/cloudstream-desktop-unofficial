//! Builds a title page from the provider's answer and the viewer's history.

use app_services::UiServices;
use core_model::{CastMember, DubStatus, LoadDetails, SearchResult, WatchProgress};
use slint::{ModelRc, VecModel};

use crate::dub_groups::{dub_options, initial_dub, season_of_resume, DubHints};
use crate::episode_facts::is_episode_upcoming;
use crate::episode_identity::{
    find_episode_index, find_progress_for_episode, normalize_episodes, resolve_resume_media_key,
    NormalizedEpisode, ResumeTarget,
};
use crate::text_sanitize::clean_display_text;
use crate::title_facts::show_status_text;
use crate::ui_events::{DetailsPage, EpisodeRow, TitleExtras};
use crate::{CastItem, DetailsMeta};

use super::session::DetailsTarget;

/// Maximum cast portraits displayed in the horizontal Cast strip.
const MAX_CAST: usize = 20;

/// The page for `details`, with where the viewer left off and which episodes they watched.
pub(crate) fn details_page(
    services: &UiServices,
    target: DetailsTarget,
    details: LoadDetails,
    fallback_title: String,
) -> DetailsPage {
    let progress = services
        .library
        .show_progress(&target.provider, &target.url)
        .unwrap_or_default();
    let data = match &details.data_url {
        Some(data_url) if details.episodes.is_empty() => data_url.clone(),
        _ => target.url.clone(),
    };
    let (title, plot, tags) = clean_details_text(&details, &fallback_title);
    let raw_pointer = load_resume_pointer(services, &target);
    let episodes = episode_rows(&details, &progress, raw_pointer.as_ref());
    let resume = resume_place(services, raw_pointer, &episodes);
    let dub = opening_dub(services, &target, &episodes, resume.target.as_ref());
    let extras = title_extras(&details);
    DetailsPage {
        title,
        plot,
        resume: resume.label,
        resume_media_key: resume.media_key,
        resume_target: resume.target,
        episodes,
        dub,
        poster_url: details.poster_url,
        background_url: details.background_poster_url,
        provider: target.provider,
        url: target.url,
        data,
        media_key: target.media_key,
        skip_ids: skip_times::ExternalIds::from_sync(
            &details.sync_data,
            details.unique_url.as_deref(),
        ),
        media_type: details.media_type.unwrap_or_default(),
        year: details.year,
        rating: details.rating,
        duration_minutes: details.duration,
        tags,
        cast_members: details.actors,
        extras,
    }
}

/// The provider's extras of the page. Recommendations keep only the same provider's titles, as
/// the official app (they open on this provider).
/// The recommended titles the page shows: those of the provider the first one names (official
/// `ResultFragmentPhone.setRecommendations`: `matchAgainst = rec.firstOrNull()?.apiName`). A
/// plugin may name another of its providers there; each item opens with its own provider.
pub(crate) fn same_source_recommendations(all: &[SearchResult]) -> Vec<SearchResult> {
    let Some(first) = all.first() else {
        return Vec::new();
    };
    all.iter()
        .filter(|item| item.api_name == first.api_name)
        .cloned()
        .collect()
}

fn title_extras(details: &LoadDetails) -> TitleExtras {
    let mut poster_headers: Vec<(String, String)> = details
        .poster_headers
        .iter()
        .flatten()
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect();
    poster_headers.sort();
    TitleExtras {
        show_status: details.show_status,
        content_rating: details
            .content_rating
            .clone()
            .filter(|text| !text.is_empty()),
        next_airing: details.next_airing,
        coming_soon: details.coming_soon,
        season_names: details.season_names.clone(),
        logo_url: details.logo_url.clone().filter(|url| !url.is_empty()),
        poster_headers,
        recommendations: same_source_recommendations(&details.recommendations),
        trailers: details.trailers.clone(),
        run_time_minutes: details.duration,
    }
}

fn clean_details_text(
    details: &LoadDetails,
    fallback_title: &str,
) -> (String, String, Vec<String>) {
    let raw_title = if details.name.is_empty() {
        fallback_title
    } else {
        details.name.as_str()
    };
    let title = clean_display_text(raw_title);
    let plot = details
        .plot
        .as_deref()
        .map(clean_display_text)
        .unwrap_or_default();
    let tags = details
        .tags
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .map(|tag| clean_display_text(tag))
        .collect();
    (title, plot, tags)
}

/// The language group the page opens on (see [`initial_dub`]).
fn opening_dub(
    services: &UiServices,
    target: &DetailsTarget,
    episodes: &[EpisodeRow],
    resume: Option<&ResumeTarget>,
) -> Option<DubStatus> {
    let options = dub_options(episodes);
    if options.len() <= 1 {
        return options.first().copied();
    }
    let remembered = services
        .library
        .dub_choice(&target.provider, &target.url)
        .unwrap_or_else(|error| {
            tracing::warn!(%error, "could not read the language group chosen for the title");
            None
        });
    let preferred = services.settings.preferred_dub().unwrap_or_else(|error| {
        tracing::warn!(%error, "could not read the preferred language group; using Sub");
        DubStatus::Subbed
    });
    let hints = DubHints {
        remembered,
        preferred,
        near_season: season_of_resume(episodes, resume),
    };
    initial_dub(episodes, hints)
}

/// Where the viewer goes on with a title: what the Resume button says and the episode (or film)
/// behind it. Empty when there is nothing to go on with.
#[derive(Debug, Clone, Default)]
pub(crate) struct ResumePlace {
    pub(crate) label: String,
    /// Resolved to the current episode's `data`.
    pub(crate) media_key: Option<String>,
    pub(crate) target: Option<ResumeTarget>,
}

/// What the stored `pointer` means for a page that lists `episodes`.
pub(crate) fn resume_place(
    services: &UiServices,
    pointer: Option<WatchProgress>,
    episodes: &[EpisodeRow],
) -> ResumePlace {
    let Some(pointer) = playable_resume(services, pointer, episodes) else {
        return ResumePlace::default();
    };
    let target = ResumeTarget::from_progress(&pointer);
    ResumePlace {
        label: resume_label(&pointer),
        media_key: Some(resolve_resume_media_key(episodes, &target)),
        target: Some(target),
    }
}

/// Drops the saved resume pointer if it points to an episode that has not aired yet.
fn playable_resume(
    services: &UiServices,
    pointer: Option<WatchProgress>,
    episodes: &[EpisodeRow],
) -> Option<WatchProgress> {
    let pointer = pointer?;
    let now_ms = services.clock.now_ms();
    let wanted = ResumeTarget::from_progress(&pointer);
    let points_to_upcoming = find_episode_index(episodes, &wanted)
        .and_then(|index| episodes.get(index))
        .is_some_and(|row| is_episode_upcoming(row.date_ms, &row.name, now_ms));
    if points_to_upcoming {
        tracing::debug!(
            provider = %pointer.provider,
            season = ?pointer.season,
            episode = ?pointer.episode,
            "ignored resume pointer pointing to an upcoming episode"
        );
        return None;
    }
    Some(pointer)
}

fn load_resume_pointer(services: &UiServices, target: &DetailsTarget) -> Option<WatchProgress> {
    match services
        .library
        .resume_pointer(&target.provider, &target.url)
    {
        Ok(pointer) => pointer,
        Err(error) => {
            tracing::warn!(%error, "could not read where the title was left off");
            None
        }
    }
}

/// Structured header badges and facts shown above the title.
pub(crate) fn format_details_meta(page: &DetailsPage) -> DetailsMeta {
    DetailsMeta {
        media_type: page.media_type.trim().to_uppercase().into(),
        provider: page.provider.clone().into(),
        year: page
            .year
            .filter(|year| *year > 0)
            .map(|year| year.to_string())
            .unwrap_or_default()
            .into(),
        rating: page
            .rating
            .filter(|rating| *rating > 0)
            .map(|rating| format!("{:.1}", f64::from(rating) / 1000.0))
            .unwrap_or_default()
            .into(),
        duration: page
            .duration_minutes
            .filter(|minutes| *minutes > 0)
            .map(|minutes| format!("{minutes} min"))
            .unwrap_or_default()
            .into(),
        status: page
            .extras
            .show_status
            .map(show_status_text)
            .unwrap_or_default()
            .into(),
        content_rating: page
            .extras
            .content_rating
            .clone()
            .unwrap_or_default()
            .into(),
    }
}

/// Converts provider cast members into Slint `CastItem` rows (capped at [`MAX_CAST`]).
pub(crate) fn cast_items_model(members: &[CastMember]) -> ModelRc<CastItem> {
    let rows: Vec<CastItem> = members
        .iter()
        .filter(|member| !member.name.trim().is_empty())
        .take(MAX_CAST)
        .map(|member| {
            let name = clean_display_text(member.name.trim());
            let role = member
                .role
                .as_deref()
                .map(|text| clean_display_text(text.trim()))
                .unwrap_or_default();
            let initial = name
                .chars()
                .next()
                .map(|ch| ch.to_uppercase().to_string())
                .unwrap_or_default();
            CastItem {
                name: name.into(),
                role: role.into(),
                initial: initial.into(),
                photo_url: member.image.clone().unwrap_or_default().into(),
                image: slint::Image::default(),
            }
        })
        .collect();
    ModelRc::new(VecModel::from(rows))
}

/// From this share of an episode on it counts as watched.
pub(crate) const WATCHED_FRACTION: f32 = 0.8;

/// How far a saved position went (0 to 1) and whether that counts as watched; never started (or
/// an unknown length) is 0 and not watched.
pub(crate) fn episode_mark(position_ms: i64, duration_ms: i64) -> (f32, bool) {
    if duration_ms <= 0 || position_ms <= 0 {
        return (0.0, false);
    }
    let fraction = (position_ms as f64 / duration_ms as f64).min(1.0) as f32;
    (fraction, fraction >= WATCHED_FRACTION)
}

/// Remaining playback time such as `"1h 2m left"` or `"23m left"`, or `None` when finished/unknown.
pub(crate) fn format_remaining_time(position_ms: i64, duration_ms: i64) -> Option<String> {
    if duration_ms <= 0 || position_ms >= duration_ms {
        return None;
    }
    let remaining_ms = (duration_ms - position_ms).max(0);
    let total_minutes = ((remaining_ms as f64 / 60_000.0).round() as i64).max(1);
    let hours = total_minutes / 60;
    let minutes = total_minutes % 60;
    Some(match (hours, minutes) {
        (h, m) if h > 0 && m > 0 => format!("{h}h {m}m left"),
        (h, _) if h > 0 => format!("{h}h left"),
        (_, m) => format!("{m}m left"),
    })
}

/// `"Resume S3 E1 (1h 2m left)"`, `"Resume (45m left)"`, or `"Resume"`.
pub(crate) fn resume_label(pointer: &WatchProgress) -> String {
    let place = match (pointer.season, pointer.episode) {
        (Some(season), Some(episode)) => format!("Resume S{season} E{episode}"),
        (None, Some(episode)) => format!("Resume E{episode}"),
        _ => "Resume".to_owned(),
    };
    match format_remaining_time(pointer.position_ms, pointer.duration_ms) {
        Some(time_left) => format!("{place} ({time_left})"),
        None => place,
    }
}

fn episode_rows(
    details: &LoadDetails,
    progress: &[WatchProgress],
    resume_pointer: Option<&WatchProgress>,
) -> Vec<EpisodeRow> {
    let mut rows: Vec<EpisodeRow> = normalize_episodes(&details.episodes)
        .into_iter()
        .map(episode_row)
        .collect();
    mark_watched(&mut rows, progress, resume_pointer);
    rows
}

/// Writes onto `rows` how far each episode was watched, from the saved positions of the title.
pub(crate) fn mark_watched(
    rows: &mut [EpisodeRow],
    progress: &[WatchProgress],
    resume_pointer: Option<&WatchProgress>,
) {
    // Only fall back to the resume pointer's structural (season, episode) progress when the
    // provider rotated `Episode.data` so the saved `media_key` no longer appears verbatim.
    let rotated_pointer =
        resume_pointer.filter(|ptr| !rows.iter().any(|row| row.data == ptr.media_key));
    for row in rows {
        let identity = ResumeTarget {
            media_key: row.data.clone(),
            season: (row.season >= 0).then_some(row.season),
            episode: row.episode,
        };
        let seen = find_progress_for_episode(&identity, progress).or_else(|| {
            rotated_pointer
                .and_then(|ptr| find_progress_for_episode(&identity, std::slice::from_ref(ptr)))
        });
        (row.progress, row.watched) = seen.map_or((0.0, false), |entry| {
            episode_mark(entry.position_ms, entry.duration_ms)
        });
    }
}

/// `S1E2` (or `E2`) and `Episode 2`.
fn episode_codes(season: Option<i32>, number: i32) -> (String, String) {
    let code = match season {
        Some(season) => format!("S{season}E{number}"),
        None => format!("E{number}"),
    };
    (code, format!("Episode {number}"))
}

/// The row of one episode, not marked as watched yet ([`mark_watched`]).
fn episode_row(normalized: NormalizedEpisode<'_>) -> EpisodeRow {
    let episode = normalized.source;
    let number = normalized.episode_number;
    let (code, episode_label) = episode_codes(episode.season, number);
    let name = episode
        .name
        .as_deref()
        .map(clean_display_text)
        .unwrap_or_else(|| code.clone());
    let description = episode
        .description
        .as_deref()
        .map(clean_display_text)
        .unwrap_or_default();
    EpisodeRow {
        name,
        code,
        episode_label,
        watched: false,
        progress: 0.0,
        description,
        data: episode.data.clone(),
        season: episode.season.unwrap_or(-1),
        episode: Some(number),
        poster_url: episode.poster_url.clone(),
        dub: episode.dub,
        date_ms: episode.date_ms,
        score: episode.score,
        run_time_minutes: episode.run_time_minutes,
    }
}

#[cfg(test)]
#[path = "details_page_tests.rs"]
mod tests;

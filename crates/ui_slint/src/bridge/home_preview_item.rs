//! One featured title of the Home banner: only what the banner shows. The title page it was read
//! from can hold hundreds of episodes, which would stay in memory and in the saved Home.

use core_model::{LoadDetails, SearchResult};
use serde::{Deserialize, Serialize};

use crate::text_sanitize::clean_display_text;

/// Maximum cast names shown in the Hero metadata line (matches `HomeParentItemAdapterPreview.kt:379`).
const MAX_PREVIEW_CAST: usize = 3;
/// Maximum genre chips shown in the Hero metadata row (matches `HomeParentItemAdapterPreview.kt:391`).
const MAX_PREVIEW_TAGS: usize = 6;
/// Genres named in the banner's one-line summary.
const MAX_LINE_GENRES: usize = 2;

/// One loaded featured slide for the Home Hero carousel, its texts ready to show.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct HomePreviewItem {
    pub(crate) provider: String,
    pub(crate) url: String,
    pub(crate) title: String,
    pub(crate) plot: String,
    /// The poster of its title page.
    pub(crate) poster: String,
    pub(crate) backdrop: Option<String>,
    pub(crate) logo: Option<String>,
    /// The provider's own headers for those pictures.
    pub(crate) picture_headers: Vec<(String, String)>,
    pub(crate) rating_text: String,
    pub(crate) rating_score: String,
    pub(crate) rating_tone: String,
    pub(crate) year_text: String,
    pub(crate) content_rating: String,
    pub(crate) duration_text: String,
    pub(crate) cast_text: String,
    pub(crate) genres_text: String,
    pub(crate) tags: Vec<String>,
}

impl HomePreviewItem {
    /// The slide of `candidate`, whose title page is `details`.
    pub(crate) fn new(provider: &str, candidate: &SearchResult, details: LoadDetails) -> Self {
        let (rating_text, rating_tone) = format_rating(&details);
        let tags = format_tags(&details);
        let title = if details.name.is_empty() {
            &candidate.name
        } else {
            &details.name
        };
        let poster = filled(details.poster_url.clone())
            .or_else(|| candidate.poster_url.clone())
            .unwrap_or_default();
        Self {
            provider: provider.to_owned(),
            url: candidate.url.clone(),
            title: clean_display_text(title),
            plot: clean_optional(details.plot.as_deref()),
            backdrop: filled(details.background_poster_url.clone())
                .or_else(|| filled(Some(poster.clone()))),
            poster,
            rating_text,
            rating_score: format_rating_score(&details),
            rating_tone: rating_tone.to_owned(),
            year_text: details.year.map(|y| y.to_string()).unwrap_or_default(),
            content_rating: clean_optional(details.content_rating.as_deref()),
            duration_text: details
                .duration
                .filter(|minutes| *minutes > 0)
                .map(|minutes| format!("{minutes}m"))
                .unwrap_or_default(),
            cast_text: format_cast(&details),
            genres_text: format_genres_line(&tags),
            tags,
            logo: filled(details.logo_url),
            picture_headers: details.poster_headers.into_iter().flatten().collect(),
        }
    }
}

fn filled(address: Option<String>) -> Option<String> {
    address.filter(|address| !address.is_empty())
}

fn clean_optional(text: Option<&str>) -> String {
    text.map(clean_display_text).unwrap_or_default()
}

fn format_genres_line(tags: &[String]) -> String {
    let mut distinct: Vec<&str> = Vec::with_capacity(MAX_LINE_GENRES);
    for tag in tags {
        let s = tag.as_str();
        if !distinct.contains(&s) {
            distinct.push(s);
            if distinct.len() == MAX_LINE_GENRES {
                break;
            }
        }
    }
    distinct.join(" • ")
}

fn format_tags(details: &LoadDetails) -> Vec<String> {
    details
        .tags
        .iter()
        .flatten()
        .filter(|tag| !tag.trim().is_empty())
        .take(MAX_PREVIEW_TAGS)
        .map(|tag| clean_display_text(tag))
        .collect()
}

/// Formats the numeric score (`"8.5"`) for the cinema hero star rating.
pub(crate) fn format_rating_score(details: &LoadDetails) -> String {
    details
        .rating
        .filter(|r| *r > 0)
        .map(|r| f64::from(r) / 1000.0)
        .filter(|score| *score >= 0.1)
        .map(|score| format!("{score:.1}"))
        .unwrap_or_default()
}

/// Formats rating and tone matching official `HomeParentItemAdapterPreview.kt:348-365`:
/// red `< 5.0`, amber `< 8.0`, green `>= 8.0`.
pub(crate) fn format_rating(details: &LoadDetails) -> (String, &'static str) {
    let value = details
        .rating
        .filter(|r| *r > 0)
        .map(|r| f64::from(r) / 1000.0)
        .filter(|score| *score >= 0.1);
    let Some(score) = value else {
        return (String::new(), "mid");
    };
    let tone = if score < 5.0 {
        "low"
    } else if score < 8.0 {
        "mid"
    } else {
        "high"
    };
    (format!("Rating: {score:.1}"), tone)
}

fn format_cast(details: &LoadDetails) -> String {
    let names: Vec<String> = details
        .actors
        .iter()
        .map(|actor| clean_display_text(&actor.name))
        .filter(|name| !name.is_empty())
        .take(MAX_PREVIEW_CAST)
        .collect();
    if names.is_empty() {
        String::new()
    } else {
        format!("Cast: {}", names.join(", "))
    }
}

#[cfg(test)]
#[path = "home_preview_item_tests.rs"]
mod tests;

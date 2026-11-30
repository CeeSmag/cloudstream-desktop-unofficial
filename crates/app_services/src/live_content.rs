//! Whether a provider or a single title is live TV, from the types the plugin reports.
//!
//! A live-channel provider gets the TV-style Home and its channels play in live mode
//! (`docs/LIVE_TV.md`). The labels are read by `content_policy`, so "Live" and the older
//! "TvChannel" spelling count alike.

use content_policy::{parse_labels, MediaType};

/// True when the provider reports only live types: at least one recognised type, and every
/// recognised type is [`MediaType::Live`]. A provider that also offers films or series keeps the
/// normal Home.
#[must_use]
pub fn is_live_provider(types: &[String]) -> bool {
    let parsed = parse_labels(types);
    !parsed.types.is_empty() && parsed.types.iter().all(|media| *media == MediaType::Live)
}

/// True when one title (a search result, a details answer, a bookmark) is a live channel.
#[must_use]
pub fn is_live_media(media_type: Option<&str>) -> bool {
    media_type.and_then(MediaType::from_label) == Some(MediaType::Live)
}

#[cfg(test)]
#[path = "live_content_tests.rs"]
mod tests;

//! Finds the streams of a title's trailer (port of the official `ResultViewModel2.getTrailers`).
//!
//! A trailer is a hoster page for the extractors (a YouTube address, usually). When the
//! extractors find nothing and the provider marked the trailer `raw`, its address is played as
//! it is. The official app looks at no more than three trailers; so does this.

use std::sync::Arc;

use core_model::{redact_url, PlayableLink, PlayableLinks, Trailer};
use extension_api::ProviderGateway;

use crate::stream_resolver::playable_links_best_first;
use crate::ServiceError;

/// The most trailers looked at (the official app does not fetch more).
const MAX_TRAILERS: usize = 3;

/// Turns a title's trailers into streams the player can open.
#[derive(Clone)]
pub struct TrailerService {
    gateway: Arc<dyn ProviderGateway>,
}

impl TrailerService {
    /// Creates the service over the extension runtime.
    pub fn new(gateway: Arc<dyn ProviderGateway>) -> Self {
        Self { gateway }
    }

    /// The streams of the first trailer that has any, best first, with its subtitles.
    #[tracing::instrument(level = "debug", skip_all, fields(trailers = trailers.len()), err)]
    pub fn first_playable(&self, trailers: &[Trailer]) -> Result<PlayableLinks, ServiceError> {
        for trailer in trailers.iter().take(MAX_TRAILERS) {
            let found = self.streams_of(trailer);
            if !found.links.is_empty() {
                return Ok(PlayableLinks {
                    success: true,
                    links: playable_links_best_first(found.links),
                    subtitles: found.subtitles,
                });
            }
        }
        Err(ServiceError::NotFound(
            "none of the title's trailers could be opened".to_owned(),
        ))
    }

    /// What the extractors find for one trailer, or the trailer itself when it is `raw`.
    fn streams_of(&self, trailer: &Trailer) -> PlayableLinks {
        let address = redact_url(&trailer.extractor_url);
        let extracted = self
            .gateway
            .extract(&trailer.extractor_url, trailer.referer.as_deref())
            .unwrap_or_else(|error| {
                // As the official app: an extractor failure only skips this trailer's links.
                tracing::warn!(%address, %error, "the trailer's extractor failed");
                PlayableLinks::default()
            });
        if extracted.links.is_empty() && trailer.is_raw {
            tracing::debug!(%address, "playing the raw trailer address");
            return PlayableLinks {
                success: true,
                links: vec![raw_trailer_link(trailer)],
                subtitles: Vec::new(),
            };
        }
        extracted
    }
}

/// The trailer's own address as a stream (official `newExtractorLink(..., INFER_TYPE)`).
fn raw_trailer_link(trailer: &Trailer) -> PlayableLink {
    PlayableLink {
        source: String::new(),
        name: "Trailer".to_owned(),
        url: trailer.extractor_url.clone(),
        referer: trailer.referer.clone().unwrap_or_default(),
        headers: trailer.headers.clone(),
        link_type: inferred_link_type(&trailer.extractor_url).to_owned(),
        ..PlayableLink::default()
    }
}

/// The library's `INFER_TYPE`: an `.m3u8` address is HLS, an `.mpd` one DASH, the rest a file.
fn inferred_link_type(url: &str) -> &'static str {
    let path = url
        .split(['?', '#'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if path.ends_with(".m3u8") {
        "M3U8"
    } else if path.ends_with(".mpd") {
        "DASH"
    } else {
        "VIDEO"
    }
}

#[cfg(test)]
#[path = "trailer_service_tests.rs"]
mod tests;

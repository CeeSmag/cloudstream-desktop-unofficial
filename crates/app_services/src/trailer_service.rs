//! Finds the streams of a title's trailers (port of the official `ResultViewModel2.getTrailers`).
//!
//! A trailer is a hoster page for the extractors (a YouTube address, usually). The official app
//! extracts the first three trailers at once and keeps them all; the player gets the streams of
//! every one, so a broken stream falls through to the next trailer. When no extractor knows a
//! trailer's address and the provider marked it `raw`, the address is played as it is. Trailers
//! play without subtitles, as in the official app.

use std::sync::Arc;

use core_model::{redact_url, PlayableLink, Trailer};
use extension_api::ProviderGateway;

use crate::stream_resolver::playable_links_best_first;

/// The trailers extracted at once, and the most kept (official `getTrailers(loadResponse, 3)`).
const TRAILER_BATCH: usize = 3;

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

    /// The streams of the title's trailers, in trailer order, each trailer's best first.
    ///
    /// Trailers are extracted three at a time, in parallel. A trailer whose extraction failed
    /// does not count, so the next three are tried until three trailers answered or none is left
    /// (the official `windowed(3, 3).takeWhile { size < 3 }`). Empty when nothing plays.
    #[tracing::instrument(level = "debug", skip_all, fields(trailers = trailers.len()))]
    pub fn streams(&self, trailers: &[Trailer]) -> Vec<PlayableLink> {
        let mut answered: Vec<Vec<PlayableLink>> = Vec::new();
        for batch in trailers.chunks(TRAILER_BATCH) {
            answered.extend(self.extract_batch(batch).into_iter().flatten());
            if answered.len() >= TRAILER_BATCH {
                break;
            }
        }
        let streams: Vec<PlayableLink> = answered
            .into_iter()
            .flat_map(playable_links_best_first)
            .collect();
        if streams.is_empty() && !trailers.is_empty() {
            // The page shows no Trailer button then; say why, so a broken extractor is seen.
            tracing::warn!(
                trailers = trailers.len(),
                "the title has trailers but none gave a stream; no Trailer button"
            );
        }
        tracing::debug!(streams = streams.len(), "trailer streams found");
        streams
    }

    /// Extracts every trailer of `batch` on its own thread; `None` for one that failed.
    fn extract_batch(&self, batch: &[Trailer]) -> Vec<Option<Vec<PlayableLink>>> {
        std::thread::scope(|scope| {
            let workers: Vec<_> = batch
                .iter()
                .map(|trailer| scope.spawn(move || self.streams_of(trailer)))
                .collect();
            workers
                .into_iter()
                .map(|worker| worker.join().unwrap_or(None))
                .collect()
        })
    }

    /// One trailer: what the extractors find, its own address when no extractor knows it and it
    /// is `raw`, or `None` when the extraction failed (the official app skips it then).
    fn streams_of(&self, trailer: &Trailer) -> Option<Vec<PlayableLink>> {
        let address = redact_url(&trailer.extractor_url);
        let extracted = match self
            .gateway
            .extract(&trailer.extractor_url, trailer.referer.as_deref())
        {
            Ok(extracted) => extracted,
            Err(error) => {
                tracing::warn!(%address, %error, "the trailer's extractor failed; skipping it");
                return None;
            }
        };
        // `success` is the library's `loadExtractor` answer: whether an extractor knew the address.
        if !extracted.success && trailer.is_raw {
            tracing::debug!(%address, "no extractor knows the raw trailer; playing its address");
            return Some(vec![raw_trailer_link(trailer)]);
        }
        Some(extracted.links)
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

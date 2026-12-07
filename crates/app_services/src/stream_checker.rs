//! Decides whether a stream is worth offering, by asking its host for the first bytes.
//!
//! Providers return dozens of links and many are dead (host gone, blocked, a web page instead
//! of a video). This runs only when a video is opened, so the picker lists what can play.

use std::sync::Arc;

use core_model::{PlayableLink, DEFAULT_STREAM_USER_AGENT};
use extension_api::ProviderGateway;
use extension_repo::{HttpProbe, ProbeResponse};

use crate::intercepted_probe::{probe_via_direct_tls, probe_via_interceptor};
use crate::seek_support::{seek_support, SeekSupport};
use crate::subtitle_scan::subtitle_languages;

/// Upper bound on parallel stream checks.
const MAX_WORKERS: usize = 12;
/// Floor so a single-core reading still overlaps a little I/O.
const MIN_WORKERS: usize = 2;

/// How many check workers to run for `available_parallelism` (clamped to 2…12).
pub fn check_worker_count(parallelism: usize) -> usize {
    parallelism.clamp(MIN_WORKERS, MAX_WORKERS)
}

/// Whether a stream answered like something a player can open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkHealth {
    /// The host answered with a video, playlist or manifest.
    Working {
        /// Size of the video file in bytes; unknown for playlists and when the host did not say.
        size_bytes: Option<u64>,
        /// Languages of the subtitles the stream itself carries, as it names them (`eng`, `ar`,
        /// `Arabic`); empty when it has none or says nothing at its start.
        subtitles: Vec<String>,
        /// Whether the player can jump into it, or only read it from its start.
        seek: SeekSupport,
    },
    /// The host did not answer properly; the reason is fit for a log line.
    Broken(String),
}

impl LinkHealth {
    /// True for [`LinkHealth::Working`].
    pub fn is_working(&self) -> bool {
        matches!(self, Self::Working { .. })
    }

    /// How a working stream can be sought; `None` for a broken one.
    pub fn seek(&self) -> Option<SeekSupport> {
        match self {
            Self::Working { seek, .. } => Some(*seek),
            Self::Broken(_) => None,
        }
    }
}

/// Probes streams over HTTP (and through the provider's video interceptor when one applies).
#[derive(Clone)]
pub struct StreamChecker {
    probe: Arc<dyn HttpProbe>,
    gateway: Option<Arc<dyn ProviderGateway>>,
}

impl StreamChecker {
    /// Creates a checker that asks through `probe`.
    pub fn new(probe: Arc<dyn HttpProbe>) -> Self {
        Self {
            probe,
            gateway: None,
        }
    }

    /// Creates a checker that probes intercepted links via `gateway` and plain links via `probe`.
    pub fn with_gateway(probe: Arc<dyn HttpProbe>, gateway: Arc<dyn ProviderGateway>) -> Self {
        Self {
            probe,
            gateway: Some(gateway),
        }
    }

    /// Asks the host of one stream for its first bytes.
    #[tracing::instrument(level = "debug", skip_all, fields(host = link.url.split('/').nth(2).unwrap_or_default()))]
    pub fn check(&self, link: &PlayableLink) -> LinkHealth {
        let headers = request_headers(link);
        let outcome = self.probe_link(link, &headers);
        let health = match outcome {
            Ok(response) => classify(&link.link_type, &response),
            Err(error) => LinkHealth::Broken(error.to_string()),
        };
        log_check_verdict(link, &health);
        health
    }

    fn probe_link(
        &self,
        link: &PlayableLink,
        headers: &[(String, String)],
    ) -> Result<ProbeResponse, extension_repo::RepoError> {
        if let Some(gateway) = self.gateway.as_ref() {
            if let Some(intercepted) = probe_via_interceptor(gateway, link, headers) {
                return intercepted;
            }
        }
        let plain = self.probe.probe(&link.url, headers);
        match (&plain, self.gateway.as_ref()) {
            (Ok(resp), Some(gateway)) if resp.status == 403 => {
                if let Some(Ok(tls_resp)) = probe_via_direct_tls(gateway, &link.url, headers) {
                    if tls_resp.status != 403 {
                        return Ok(tls_resp);
                    }
                }
                plain
            }
            _ => plain,
        }
    }
}

fn log_check_verdict(link: &PlayableLink, health: &LinkHealth) {
    let url = core_model::redact_url(&link.url);
    match health {
        LinkHealth::Working {
            size_bytes,
            subtitles,
            seek,
        } => tracing::debug!(
            source = %link.source,
            name = %link.name,
            quality = link.quality,
            link_type = %link.link_type,
            %url,
            ?seek,
            ?size_bytes,
            embedded_subs = subtitles.len(),
            "stream check working"
        ),
        LinkHealth::Broken(reason) => tracing::debug!(
            source = %link.source,
            name = %link.name,
            quality = link.quality,
            link_type = %link.link_type,
            %url,
            %reason,
            "stream check broken"
        ),
    }
}

/// The headers the player would send: the link's own, plus its referer and a user agent.
fn request_headers(link: &PlayableLink) -> Vec<(String, String)> {
    let mut headers: Vec<(String, String)> = link
        .headers
        .iter()
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect();
    let has = |wanted: &str, list: &[(String, String)]| {
        list.iter()
            .any(|(name, _)| name.eq_ignore_ascii_case(wanted))
    };
    if !link.referer.is_empty() && !has("referer", &headers) {
        headers.push(("Referer".to_owned(), link.referer.clone()));
    }
    if !has("user-agent", &headers) {
        headers.push((
            "User-Agent".to_owned(),
            DEFAULT_STREAM_USER_AGENT.to_owned(),
        ));
    }
    headers
}

/// Judges an answer: right status, and a body that looks like media rather than a web page.
pub(crate) fn classify(link_type: &str, response: &ProbeResponse) -> LinkHealth {
    if !(200..300).contains(&response.status) {
        return LinkHealth::Broken(format!("HTTP {}", response.status));
    }
    let head = String::from_utf8_lossy(&response.head);
    let head = head.trim_start();
    if head.starts_with("#EXTM3U") {
        return working_playlist(response);
    }
    if link_type == "M3U8" {
        return LinkHealth::Broken("not an HLS playlist".to_owned());
    }
    if link_type == "DASH" && looks_like_dash(head) {
        return working_playlist(response);
    }
    if response.head.is_empty() {
        return LinkHealth::Broken("empty answer".to_owned());
    }
    classify_body(link_type, head, response)
}

/// After playlist/DASH tips: container magic, then reject HTML/JSON noise.
fn classify_body(link_type: &str, head: &str, response: &ProbeResponse) -> LinkHealth {
    // Media magic wins over a mislabeled `text/html` Content-Type (some CDNs do this).
    if looks_like_container(&response.head) {
        return working(video_size(link_type, response), response);
    }
    if head.starts_with('<') || response.content_type.contains("text/html") {
        return LinkHealth::Broken("a web page, not a video".to_owned());
    }
    if head.starts_with('{') || head.starts_with('[') {
        return LinkHealth::Broken("data, not a video".to_owned());
    }
    working(video_size(link_type, response), response)
}

fn video_size(link_type: &str, response: &ProbeResponse) -> Option<u64> {
    if link_type == "VIDEO" {
        response.total_bytes
    } else {
        None
    }
}

/// DASH MPD tip, case-insensitive (`<mpd` / `<?xml`).
fn looks_like_dash(head: &str) -> bool {
    let lower = head.to_ascii_lowercase();
    lower.starts_with("<?xml") || lower.starts_with("<mpd")
}

/// Matroska EBML or ISO BMFF (`ftyp` at offset 4).
fn looks_like_container(head: &[u8]) -> bool {
    if head.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
        return true;
    }
    head.get(4..8) == Some(&b"ftyp"[..])
}

/// A file: its size, the subtitles at its start, and whether the host lets the player jump in it.
fn working(size_bytes: Option<u64>, response: &ProbeResponse) -> LinkHealth {
    LinkHealth::Working {
        size_bytes,
        subtitles: subtitle_languages(&response.head),
        seek: seek_support(false, response),
    }
}

/// A playlist (HLS, DASH): played piece by piece, so always seekable, and no single size.
fn working_playlist(response: &ProbeResponse) -> LinkHealth {
    LinkHealth::Working {
        size_bytes: None,
        subtitles: subtitle_languages(&response.head),
        seek: seek_support(true, response),
    }
}

#[cfg(test)]
#[path = "stream_checker_tests.rs"]
mod tests;

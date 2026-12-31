//! Decides whether a stream is worth offering, by asking its host for the first bytes.
//!
//! Providers return dozens of links and many are dead (host gone, blocked, a web page instead
//! of a video). This runs only when a video is opened, so the picker lists what can play.

use std::sync::Arc;

use core_model::{PlayableLink, DEFAULT_STREAM_USER_AGENT, FALLBACK_STREAM_USER_AGENT};
use extension_api::ProviderGateway;
use extension_repo::{HttpProbe, ProbeResponse};
use player_api::{Decoding, VideoDecoders};

use crate::intercepted_probe::{probe_via_direct_tls, probe_via_interceptor};
use crate::seek_support::{seek_support, SeekSupport};
use crate::source_flaw::{flaw_of, SourceFlaw};
use crate::subtitle_scan::subtitle_languages;
use crate::title_length::ExpectedLength;
use crate::video_format::video_format;

/// Upper bound on parallel stream checks.
const MAX_WORKERS: usize = 12;
/// Floor so a single-core reading still overlaps a little I/O.
const MIN_WORKERS: usize = 2;
/// The status with which hosts refuse a User-Agent (or anything else they dislike).
const HTTP_FORBIDDEN: u16 = 403;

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
        /// What decodes its video on this PC.
        decoding: Decoding,
        /// Why it is a bad choice although it works; `None` also when nothing tells.
        flaw: Option<SourceFlaw>,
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

    /// What decodes a working stream on this PC; `None` for a broken one.
    pub fn decoding(&self) -> Option<Decoding> {
        match self {
            Self::Working { decoding, .. } => Some(*decoding),
            Self::Broken(_) => None,
        }
    }

    /// Why a working stream is a bad choice; `None` for a good or a broken one.
    pub fn flaw(&self) -> Option<SourceFlaw> {
        match self {
            Self::Working { flaw, .. } => *flaw,
            Self::Broken(_) => None,
        }
    }

    /// True for a working stream that only the processor can decode here.
    pub fn is_heavy(&self) -> bool {
        self.decoding() == Some(Decoding::Processor)
    }
}

/// Probes streams over HTTP (and through the provider's video interceptor when one applies).
#[derive(Clone)]
pub struct StreamChecker {
    probe: Arc<dyn HttpProbe>,
    gateway: Option<Arc<dyn ProviderGateway>>,
    /// What this PC can decode; without it every stream counts as decodable.
    decoders: Option<Arc<dyn VideoDecoders>>,
    /// How long the title is whose streams are checked.
    expected_length: ExpectedLength,
}

impl StreamChecker {
    /// Creates a checker that asks through `probe`.
    pub fn new(probe: Arc<dyn HttpProbe>) -> Self {
        Self {
            probe,
            gateway: None,
            decoders: None,
            expected_length: ExpectedLength::Any,
        }
    }

    /// Creates a checker that probes intercepted links via `gateway` and plain links via `probe`.
    pub fn with_gateway(probe: Arc<dyn HttpProbe>, gateway: Arc<dyn ProviderGateway>) -> Self {
        Self {
            probe,
            gateway: Some(gateway),
            decoders: None,
            expected_length: ExpectedLength::Any,
        }
    }

    /// Also tells which streams `decoders` can decode.
    #[must_use]
    pub fn with_decoders(self, decoders: Option<Arc<dyn VideoDecoders>>) -> Self {
        Self { decoders, ..self }
    }

    /// Also tells which streams are far too short or too long for a title of this length.
    #[must_use]
    pub fn with_expected_length(self, expected_length: ExpectedLength) -> Self {
        Self {
            expected_length,
            ..self
        }
    }

    /// Asks the host of one stream for its first bytes.
    ///
    /// Takes the link mutably: when the host accepts only another User-Agent, the link is
    /// changed to send it, so the player and stream proxy send what the check sent.
    #[tracing::instrument(level = "debug", skip_all, fields(host = link.url.split('/').nth(2).unwrap_or_default()))]
    pub fn check(&self, link: &mut PlayableLink) -> LinkHealth {
        let health = self
            .ask(link)
            .unwrap_or_else(|error| LinkHealth::Broken(error.to_string()));
        log_check_verdict(link, &health);
        health
    }

    /// Like [`Self::check`], telling a host that refuses the stream (a broken [`LinkHealth`]) from
    /// one that could not be reached at all (an error).
    pub fn ask(&self, link: &mut PlayableLink) -> Result<LinkHealth, extension_repo::RepoError> {
        let first = self.probe_link(link, &request_headers(link, DEFAULT_STREAM_USER_AGENT));
        if let Some(rescued) = self.retry_with_player_agent(link, &first) {
            return Ok(rescued);
        }
        Ok(self.judge(link, &first?))
    }

    /// When the host refused the browser User-Agent and the link names none of its own, asks
    /// once more as a media player. If that works, the link keeps the player User-Agent so the
    /// player and stream proxy send it too. `None` keeps the first verdict.
    fn retry_with_player_agent(
        &self,
        link: &mut PlayableLink,
        first: &ProbeOutcome,
    ) -> Option<LinkHealth> {
        let refused = matches!(first, Ok(response) if response.status == HTTP_FORBIDDEN);
        if !refused || has_header(&link.headers, "user-agent") {
            return None;
        }
        let url = core_model::redact_url(&link.url);
        let retry = self.probe_link(link, &request_headers(link, FALLBACK_STREAM_USER_AGENT));
        let health = self.judge(link, &retry.ok()?);
        if !health.is_working() {
            tracing::debug!(%url, "the host refused the player User-Agent too");
            return None;
        }
        tracing::debug!(
            %url,
            "the host refused the browser User-Agent; the stream keeps the player User-Agent"
        );
        link.headers.insert(
            "User-Agent".to_owned(),
            FALLBACK_STREAM_USER_AGENT.to_owned(),
        );
        Some(health)
    }

    /// Judges a host's answer for `link`.
    fn judge(&self, link: &PlayableLink, response: &ProbeResponse) -> LinkHealth {
        let mut health = classify(&link.link_type, response);
        if let LinkHealth::Working { decoding, flaw, .. } = &mut health {
            *decoding = self.decoding_of(link, &response.head);
            *flaw = flaw_of(link, response, self.expected_length);
        }
        health
    }

    fn decoding_of(&self, link: &PlayableLink, head: &[u8]) -> Decoding {
        self.decoders
            .as_ref()
            .zip(video_format(link, head))
            .map(|(decoders, format)| decoders.decoding_of(format))
            .unwrap_or_default()
    }

    fn probe_link(&self, link: &PlayableLink, headers: &[(String, String)]) -> ProbeOutcome {
        if let Some(gateway) = self.gateway.as_ref() {
            if let Some(intercepted) = probe_via_interceptor(gateway, link, headers) {
                return intercepted;
            }
        }
        let plain = self.probe.probe(&link.url, headers);
        match (&plain, self.gateway.as_ref()) {
            (Ok(resp), Some(gateway)) if resp.status == HTTP_FORBIDDEN => {
                if let Some(Ok(tls_resp)) = probe_via_direct_tls(gateway, &link.url, headers) {
                    if tls_resp.status != HTTP_FORBIDDEN {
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
            decoding,
            flaw,
        } => tracing::debug!(
            source = %link.source,
            name = %link.name,
            quality = link.quality,
            link_type = %link.link_type,
            %url,
            ?seek,
            ?decoding,
            ?flaw,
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

/// What one probe of a stream gave.
type ProbeOutcome = Result<ProbeResponse, extension_repo::RepoError>;

/// Whether `headers` has `wanted`, whatever its case.
fn has_header<'a>(
    headers: impl IntoIterator<Item = (&'a String, &'a String)>,
    wanted: &str,
) -> bool {
    headers
        .into_iter()
        .any(|(name, _)| name.eq_ignore_ascii_case(wanted))
}

/// The headers the player would send: the link's own, plus its referer and, when the link
/// names no User-Agent, `user_agent`.
fn request_headers(link: &PlayableLink, user_agent: &str) -> Vec<(String, String)> {
    let mut headers: Vec<(String, String)> = link
        .headers
        .iter()
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect();
    if !link.referer.is_empty() && !has_header(&link.headers, "referer") {
        headers.push(("Referer".to_owned(), link.referer.clone()));
    }
    if !has_header(&link.headers, "user-agent") {
        headers.push(("User-Agent".to_owned(), user_agent.to_owned()));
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
        decoding: Decoding::default(),
        flaw: None,
    }
}

/// A playlist (HLS, DASH): played piece by piece, so always seekable, and no single size.
fn working_playlist(response: &ProbeResponse) -> LinkHealth {
    LinkHealth::Working {
        size_bytes: None,
        subtitles: subtitle_languages(&response.head),
        seek: seek_support(true, response),
        decoding: Decoding::default(),
        flaw: None,
    }
}

#[cfg(test)]
#[path = "stream_checker_tests.rs"]
mod tests;

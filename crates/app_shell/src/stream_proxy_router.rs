//! Sends HLS and header-bearing progressive streams through the local stream proxy when allowed,
//! and a video's separate audio files whenever they need headers of their own. Audio files that
//! cannot get their headers are left out and the player screen is told (a [`PlayerNotice`]).

use std::sync::{Arc, Mutex, PoisonError};

use app_services::RequestRouter;
use extension_api::{ProviderGateway, VideoInterceptorId};
use player_api::{AudioSource, PlaybackRequest, PlayerNotice, StreamKind};
use stream_proxy::{ManifestHint, ProxyConfig, StreamGroupSpec, StreamProxy, StreamSpec, Upstream};

use crate::intercepted_upstream::InterceptedUpstream;
use crate::tls_fallback_upstream::TlsFallbackUpstream;

/// Running loopback proxy paired with its optional browser-TLS fallback wrapper so `release()`
/// closes any lazily opened sidecar client handle immediately when playback ends.
struct ActiveProxy {
    proxy: StreamProxy,
    tls_fallback: Option<Arc<TlsFallbackUpstream>>,
}

/// Whether the viewer allows the proxy; asked before every stream, so the switch applies at once.
type Switch = Box<dyn Fn() -> bool + Send + Sync>;

/// The proxy is started on the first proxied stream and shut down when playback stops, so an idle
/// app never holds a listener thread, HTTP client pool, or rewritten segment map in memory.
pub(crate) struct StreamProxyRouter {
    enabled: Switch,
    gateway: Option<Arc<dyn ProviderGateway>>,
    proxy: Mutex<Option<ActiveProxy>>,
    /// What the viewer should be told about the last stream routed, until the screen takes it.
    notices: Mutex<Vec<PlayerNotice>>,
}

impl StreamProxyRouter {
    pub(crate) fn new(enabled: impl Fn() -> bool + Send + Sync + 'static) -> Self {
        Self {
            enabled: Box::new(enabled),
            gateway: None,
            proxy: Mutex::new(None),
            notices: Mutex::new(Vec::new()),
        }
    }

    pub(crate) fn with_gateway(mut self, gateway: Arc<dyn ProviderGateway>) -> Self {
        self.gateway = Some(gateway);
        self
    }

    fn start_proxy(&self) -> Result<ActiveProxy, stream_proxy::ProxyError> {
        let Some(gateway) = &self.gateway else {
            return Ok(ActiveProxy {
                proxy: StreamProxy::start(ProxyConfig::default())?,
                tls_fallback: None,
            });
        };
        let fallback = Arc::new(TlsFallbackUpstream::new(
            stream_proxy::default_upstream(),
            Arc::clone(gateway),
        ));
        let upstream = Arc::clone(&fallback) as Arc<dyn Upstream>;
        let proxy = StreamProxy::start_with_upstream(ProxyConfig::default(), upstream)?;
        Ok(ActiveProxy {
            proxy,
            tls_fallback: Some(fallback),
        })
    }

    /// Runs `action` against the active proxy, starting one on demand if none is running.
    fn with_proxy<T>(&self, action: impl FnOnce(&StreamProxy) -> T) -> Option<T> {
        let mut slot = self.proxy.lock().unwrap_or_else(PoisonError::into_inner);
        if slot.is_none() {
            match self.start_proxy() {
                Ok(active) => *slot = Some(active),
                Err(error) => {
                    tracing::warn!(%error, "the stream proxy cannot start; streams play directly");
                    return None;
                }
            }
        }
        slot.as_ref().map(|active| action(&active.proxy))
    }
}

/// True for a stream the proxy serves: the provider says HLS, or the address is a `.m3u8` file.
/// A DASH stream never goes through it.
pub(crate) fn is_hls(request: &PlaybackRequest) -> bool {
    match request.kind {
        StreamKind::Hls => true,
        StreamKind::Dash => false,
        StreamKind::Video | StreamKind::Unknown => {
            let path = request.url.split(['?', '#']).next().unwrap_or_default();
            path.to_ascii_lowercase().ends_with(".m3u8")
        }
    }
}

/// Whether this stream should go through the host loopback proxy (HLS, or progressive with
/// headers/referer the player may not attach on every request). DASH never does.
pub(crate) fn needs_proxy(request: &PlaybackRequest) -> bool {
    if matches!(request.kind, StreamKind::Dash) {
        return false;
    }
    if is_hls(request) {
        return true;
    }
    !request.headers.is_empty() || !request.referer.is_empty()
}

/// Whether a request goes through the proxy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ProxyNeed {
    /// The player opens it directly.
    Direct,
    /// The proxy serves it because the viewer allows it and it helps (HLS, headers).
    Allowed,
    /// Only the proxy can play it as the provider meant: separate audio files where some file
    /// sends headers. mpv sends one header set for a file and everything it adds to it, while each
    /// audio file must get only its own (as the official player); used even with the switch off.
    Required,
}

/// What `request` needs, given whether the viewer allows the proxy.
/// Plain DASH stays direct; intercepted DASH (a provider `getVideoInterceptor` hook) goes through
/// the proxy so the plugin's interceptor runs on the manifest and every segment.
pub(crate) fn proxy_need(request: &PlaybackRequest, allowed: bool) -> ProxyNeed {
    if request.interceptor_id.is_some() {
        ProxyNeed::Required
    } else if matches!(request.kind, StreamKind::Dash) {
        ProxyNeed::Direct
    } else if audio_needs_own_headers(request) {
        ProxyNeed::Required
    } else if allowed && needs_proxy(request) {
        ProxyNeed::Allowed
    } else {
        ProxyNeed::Direct
    }
}

/// Separate audio files where any file of the group sends headers.
fn audio_needs_own_headers(request: &PlaybackRequest) -> bool {
    !request.audio_files.is_empty()
        && (!request.headers.is_empty()
            || !request.referer.is_empty()
            || request
                .audio_files
                .iter()
                .any(|audio| !audio.headers.is_empty()))
}

/// The request as it plays without the proxy: audio files that need headers of their own cannot
/// be given them, so they are left out (logged); the rest play as they are.
pub(crate) fn played_directly(request: &PlaybackRequest) -> PlaybackRequest {
    let (kept, dropped): (Vec<AudioSource>, Vec<AudioSource>) = request
        .audio_files
        .iter()
        .cloned()
        .partition(|audio| audio.headers.is_empty());
    if !dropped.is_empty() {
        tracing::warn!(
            dropped = dropped.len(),
            kept = kept.len(),
            "separate audio files that need their own headers cannot play without the proxy"
        );
    }
    PlaybackRequest {
        audio_files: kept,
        ..request.clone()
    }
}

/// The group the proxy opens for `request`: the stream and each of its audio files.
/// When a video interceptor is active, both main and audio tracks share it while keeping their own
/// headers (matching official `CS3IPlayer.getAudioSources`).
fn group_spec(request: &PlaybackRequest, upstream: Option<Arc<dyn Upstream>>) -> StreamGroupSpec {
    let manifest_hint = if matches!(request.kind, StreamKind::Dash) {
        ManifestHint::Dash
    } else {
        ManifestHint::Auto
    };
    StreamGroupSpec {
        main: StreamSpec {
            url: request.url.clone(),
            headers: request.headers.clone(),
            referer: request.referer.clone(),
            upstream: upstream.clone(),
            manifest_hint,
        },
        extras: request
            .audio_files
            .iter()
            .map(|audio| StreamSpec {
                url: audio.url.clone(),
                headers: audio.headers.clone(),
                referer: String::new(),
                upstream: upstream.clone(),
                ..StreamSpec::default()
            })
            .collect(),
    }
}

impl StreamProxyRouter {
    fn upstream_for(&self, request: &PlaybackRequest) -> Option<Arc<dyn Upstream>> {
        let id = request.interceptor_id.as_ref()?;
        let gateway = self.gateway.as_ref()?;
        let adapter = InterceptedUpstream::new(Arc::clone(gateway), VideoInterceptorId(id.clone()));
        Some(Arc::new(adapter))
    }

    fn through_proxy(&self, request: &PlaybackRequest) -> PlaybackRequest {
        let upstream = self.upstream_for(request);
        let spec = group_spec(request, upstream);
        let Some(opened) = self.with_proxy(|proxy| proxy.open_group(&spec)) else {
            return played_directly(request);
        };
        match opened {
            // The headers go to each host through the proxy; the player needs none.
            Ok(group) => PlaybackRequest {
                url: group.main,
                headers: Vec::new(),
                referer: String::new(),
                audio_files: group
                    .extras
                    .into_iter()
                    .map(|url| AudioSource {
                        url,
                        headers: Vec::new(),
                    })
                    .collect(),
                ..request.clone()
            },
            Err(error) => {
                tracing::warn!(%error, "the stream cannot go through the proxy; playing it directly");
                played_directly(request)
            }
        }
    }
}

/// What the viewer should be told when `routed` plays instead of `request`.
pub(crate) fn notices_for(
    request: &PlaybackRequest,
    routed: &PlaybackRequest,
) -> Vec<PlayerNotice> {
    let count = request
        .audio_files
        .len()
        .saturating_sub(routed.audio_files.len());
    if count == 0 {
        Vec::new()
    } else {
        vec![PlayerNotice::AudioFilesLeftOut { count }]
    }
}

impl StreamProxyRouter {
    /// The notices of the stream just routed replace those of the one before: a notice the screen
    /// had not taken yet must never be shown under the next stream.
    fn remember_notices(&self, notices: Vec<PlayerNotice>) {
        *self.notices.lock().unwrap_or_else(PoisonError::into_inner) = notices;
    }

    fn routed(&self, request: &PlaybackRequest) -> PlaybackRequest {
        match proxy_need(request, (self.enabled)()) {
            ProxyNeed::Direct => played_directly(request),
            ProxyNeed::Allowed => self.through_proxy(request),
            ProxyNeed::Required => {
                if request.interceptor_id.is_some() {
                    tracing::info!(
                        audio_files = request.audio_files.len(),
                        "stream uses a provider video interceptor; routing through the local proxy"
                    );
                } else {
                    tracing::info!(
                        audio_files = request.audio_files.len(),
                        "separate audio files with their own headers go through the proxy"
                    );
                }
                self.through_proxy(request)
            }
        }
    }
}

impl RequestRouter for StreamProxyRouter {
    fn route(&self, request: &PlaybackRequest) -> PlaybackRequest {
        let routed = self.routed(request);
        self.remember_notices(notices_for(request, &routed));
        routed
    }

    fn take_notices(&self) -> Vec<PlayerNotice> {
        std::mem::take(&mut *self.notices.lock().unwrap_or_else(PoisonError::into_inner))
    }

    fn release(&self) {
        let stopped = self
            .proxy
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(active) = stopped {
            active.proxy.close();
            active.proxy.shutdown();
            if let Some(fallback) = active.tls_fallback {
                fallback.close();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(url: &str, kind: StreamKind) -> PlaybackRequest {
        PlaybackRequest {
            url: url.to_owned(),
            kind,
            title: "Episode".to_owned(),
            headers: vec![("X-Token".to_owned(), "t".to_owned())],
            referer: "https://site.test/".to_owned(),
            start_position_ms: 9_000,
            ..PlaybackRequest::default()
        }
    }

    fn plain(url: &str, kind: StreamKind) -> PlaybackRequest {
        PlaybackRequest {
            url: url.to_owned(),
            kind,
            title: "Episode".to_owned(),
            headers: Vec::new(),
            referer: String::new(),
            ..PlaybackRequest::default()
        }
    }

    #[test]
    fn is_hls_follows_the_providers_label_and_falls_back_to_the_address() {
        assert!(is_hls(&request("https://h/x", StreamKind::Hls)));
        assert!(is_hls(&request(
            "https://h/a/master.M3U8?t=1",
            StreamKind::Unknown
        )));
        assert!(is_hls(&request(
            "https://h/a/list.m3u8#x",
            StreamKind::Video
        )));
        assert!(!is_hls(&request(
            "https://h/a/movie.mp4",
            StreamKind::Video
        )));
        assert!(!is_hls(&request("https://h/a/movie", StreamKind::Unknown)));
        assert!(!is_hls(&request("https://h/a/list.m3u8", StreamKind::Dash)));
        assert!(!is_hls(&request(
            "https://h/play?file=x.m3u8",
            StreamKind::Unknown
        )));
    }

    #[test]
    fn needs_proxy_covers_hls_and_header_bearing_progressive_not_dash() {
        assert!(needs_proxy(&request(
            "https://h/a/master.m3u8",
            StreamKind::Hls
        )));
        assert!(needs_proxy(&request(
            "https://h/a/movie.mp4",
            StreamKind::Video
        )));
        assert!(!needs_proxy(&plain(
            "https://h/a/movie.mp4",
            StreamKind::Video
        )));
        assert!(!needs_proxy(&request(
            "https://h/a/manifest.mpd",
            StreamKind::Dash
        )));
    }

    #[test]
    fn route_an_hls_stream_goes_to_the_proxy_without_headers_and_keeps_everything_else() {
        let router = StreamProxyRouter::new(|| true);
        let original = request("https://h.test/a/master.m3u8", StreamKind::Hls);
        let routed = router.route(&original);
        assert!(
            routed.url.starts_with("http://127.0.0.1:"),
            "{}",
            routed.url
        );
        assert!(routed.headers.is_empty() && routed.referer.is_empty());
        assert_eq!(
            (routed.title.as_str(), routed.start_position_ms, routed.kind),
            ("Episode", 9_000, StreamKind::Hls)
        );
        router.release();
    }

    #[test]
    fn route_a_progressive_stream_with_headers_goes_to_the_proxy() {
        let router = StreamProxyRouter::new(|| true);
        let original = request("https://h.test/a/movie.mp4", StreamKind::Video);
        let routed = router.route(&original);
        assert!(
            routed.url.starts_with("http://127.0.0.1:"),
            "{}",
            routed.url
        );
        assert!(routed.headers.is_empty() && routed.referer.is_empty());
        router.release();
    }

    #[test]
    fn route_leaves_the_stream_alone_when_it_is_switched_off_or_plain() {
        let off = StreamProxyRouter::new(|| false);
        let hls = request("https://h.test/a/master.m3u8", StreamKind::Hls);
        assert_eq!(off.route(&hls), hls);
        assert!(
            off.proxy.lock().expect("proxy").is_none(),
            "switched off: no port was opened"
        );
        let on = StreamProxyRouter::new(|| true);
        assert_eq!(
            on.route(&plain("https://h.test/a/movie.mp4", StreamKind::Video)),
            plain("https://h.test/a/movie.mp4", StreamKind::Video)
        );
        assert_eq!(
            on.route(&request("https://h.test/a/manifest.mpd", StreamKind::Dash)),
            request("https://h.test/a/manifest.mpd", StreamKind::Dash)
        );
        assert!(
            on.proxy.lock().expect("proxy").is_none(),
            "no proxied stream: no port was opened"
        );
    }

    #[test]
    fn release_shuts_down_proxy_and_next_route_restarts_cleanly() {
        let router = StreamProxyRouter::new(|| true);
        let hls = request("https://h.test/a/master.m3u8", StreamKind::Hls);
        let first = router.route(&hls);
        assert!(first.url.starts_with("http://127.0.0.1:"));
        assert!(router.proxy.lock().expect("proxy").is_some());
        router.release();
        assert!(
            router.proxy.lock().expect("proxy").is_none(),
            "idle proxy is shut down on exit"
        );
        let second = router.route(&hls);
        assert!(second.url.starts_with("http://127.0.0.1:"));
        router.release();
    }

    #[test]
    fn route_the_switch_applies_to_the_next_stream_at_once() {
        let allowed = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let shared = std::sync::Arc::clone(&allowed);
        let router =
            StreamProxyRouter::new(move || shared.load(std::sync::atomic::Ordering::SeqCst));
        let hls = request("https://h.test/a/master.m3u8", StreamKind::Hls);
        assert_ne!(router.route(&hls), hls);
        allowed.store(false, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(router.route(&hls), hls);
        router.release();
    }

    #[test]
    fn route_a_stream_the_proxy_refuses_plays_directly() {
        let router = StreamProxyRouter::new(|| true);
        let local = request("file:///C:/video.m3u8", StreamKind::Hls);
        assert_eq!(router.route(&local), local);
    }

    fn audio(url: &str, headers: &[(&str, &str)]) -> AudioSource {
        AudioSource {
            url: url.to_owned(),
            headers: headers
                .iter()
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                .collect(),
        }
    }

    fn with_audio(mut base: PlaybackRequest, files: Vec<AudioSource>) -> PlaybackRequest {
        base.audio_files = files;
        base
    }

    #[test]
    fn proxy_need_audio_with_headers_is_required_even_when_switched_off() {
        let video = plain("https://h.test/v.mp4", StreamKind::Video);
        let needs = with_audio(
            video.clone(),
            vec![audio("https://h.test/a.m4a", &[("X", "y")])],
        );
        assert_eq!(proxy_need(&needs, false), ProxyNeed::Required);
        let main_headers = with_audio(
            request("https://h.test/v.mp4", StreamKind::Video),
            vec![audio("https://h.test/a.m4a", &[])],
        );
        assert_eq!(proxy_need(&main_headers, false), ProxyNeed::Required);
        let bare = with_audio(video, vec![audio("https://h.test/a.m4a", &[])]);
        assert_eq!(proxy_need(&bare, false), ProxyNeed::Direct);
    }

    #[test]
    fn proxy_need_dash_stays_direct_and_without_audio_follows_the_switch() {
        let dash = with_audio(
            request("https://h.test/m.mpd", StreamKind::Dash),
            vec![audio("https://h.test/a.m4a", &[("X", "y")])],
        );
        assert_eq!(proxy_need(&dash, true), ProxyNeed::Direct);
        let hls = request("https://h.test/m.m3u8", StreamKind::Hls);
        assert_eq!(proxy_need(&hls, true), ProxyNeed::Allowed);
        assert_eq!(proxy_need(&hls, false), ProxyNeed::Direct);
    }

    #[test]
    fn played_directly_leaves_out_only_audio_that_needs_headers() {
        let original = with_audio(
            plain("https://h.test/v.mp4", StreamKind::Video),
            vec![
                audio("https://h.test/en.m4a", &[("X", "y")]),
                audio("https://h.test/ja.m4a", &[]),
            ],
        );
        let direct = played_directly(&original);
        assert_eq!(direct.audio_files, [audio("https://h.test/ja.m4a", &[])]);
        assert_eq!(direct.url, original.url);
    }

    #[test]
    fn route_a_video_with_audio_files_goes_to_the_proxy_as_one_group() {
        let router = StreamProxyRouter::new(|| false);
        let original = with_audio(
            plain("https://h.test/v.mp4", StreamKind::Video),
            vec![
                audio("https://h.test/en.m4a", &[("X", "y")]),
                audio("https://h.test/ja.m4a", &[]),
            ],
        );
        let routed = router.route(&original);
        assert!(
            routed.url.starts_with("http://127.0.0.1:"),
            "{}",
            routed.url
        );
        assert_eq!(routed.audio_files.len(), 2);
        assert!(routed
            .audio_files
            .iter()
            .all(|file| file.url.starts_with("http://127.0.0.1:") && file.headers.is_empty()));
        router.release();
    }

    #[test]
    fn route_a_group_the_proxy_refuses_plays_directly_without_header_audio() {
        let router = StreamProxyRouter::new(|| true);
        let original = with_audio(
            plain("https://h.test/v.mp4", StreamKind::Video),
            vec![
                audio("file:///C:/en.m4a", &[("X", "y")]),
                audio("https://h.test/ja.m4a", &[]),
            ],
        );
        let routed = router.route(&original);
        assert_eq!(routed.url, original.url);
        assert_eq!(routed.audio_files, [audio("https://h.test/ja.m4a", &[])]);
    }

    #[test]
    fn release_before_any_stream_does_nothing() {
        StreamProxyRouter::new(|| true).release();
    }
}

#[cfg(test)]
#[path = "stream_proxy_live_tests.rs"]
mod live_tests;

#[cfg(test)]
#[path = "stream_drop_live_tests.rs"]
mod drop_live_tests;

#[cfg(test)]
#[path = "stream_proxy_router_notice_tests.rs"]
mod notice_tests;

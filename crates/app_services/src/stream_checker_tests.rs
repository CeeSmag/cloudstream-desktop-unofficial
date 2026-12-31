use std::collections::HashMap;

use core_model::FALLBACK_STREAM_USER_AGENT;

use super::*;

fn answer(status: u16, content_type: &str, body: &[u8]) -> ProbeResponse {
    ProbeResponse {
        status,
        content_type: content_type.to_owned(),
        head: body.to_vec(),
        total_bytes: None,
        ..ProbeResponse::default()
    }
}

#[test]
fn a_video_file_is_working() {
    let matroska = [0x1A, 0x45, 0xDF, 0xA3, 0x42];
    assert!(classify("VIDEO", &answer(206, "video/x-matroska", &matroska)).is_working());
}

#[test]
fn a_video_file_reports_its_size_but_a_playlist_does_not() {
    let mut video = answer(206, "video/mp4", b"\0\0\0\x18ftypmp42");
    video.total_bytes = Some(1_400_000_000);
    assert_eq!(
        classify("VIDEO", &video),
        LinkHealth::Working {
            size_bytes: Some(1_400_000_000),
            subtitles: Vec::new(),
            seek: SeekSupport::Seekable,
            decoding: Decoding::default(),
            flaw: None,
        }
    );
    let mut playlist = answer(200, "application/x-mpegurl", b"#EXTM3U\n");
    playlist.total_bytes = Some(300);
    assert_eq!(
        classify("M3U8", &playlist),
        LinkHealth::Working {
            size_bytes: None,
            subtitles: Vec::new(),
            seek: SeekSupport::Seekable,
            decoding: Decoding::default(),
            flaw: None,
        }
    );
}

#[test]
fn an_hls_playlist_is_working_even_when_served_as_html() {
    let playlist = answer(
        200,
        "text/html; charset=UTF-8",
        b"#EXTM3U\n#EXT-X-VERSION:3",
    );
    assert!(classify("M3U8", &playlist).is_working());
}

#[test]
fn error_statuses_are_broken() {
    let health = classify("VIDEO", &answer(403, "", b""));
    assert_eq!(health, LinkHealth::Broken("HTTP 403".to_owned()));
}

#[test]
fn a_web_page_in_place_of_a_video_is_broken() {
    assert!(!classify("VIDEO", &answer(200, "text/html", b"<!doctype html>")).is_working());
    assert!(!classify("VIDEO", &answer(200, "", b"<html>")).is_working());
    assert!(!classify("VIDEO", &answer(200, "application/json", b"{\"error\":1}")).is_working());
}

#[test]
fn a_playlist_link_that_is_not_a_playlist_is_broken() {
    assert!(!classify("M3U8", &answer(200, "video/mp4", b"\0\0\0\x18ftypmp42")).is_working());
}

#[test]
fn a_dash_manifest_is_working_and_an_empty_answer_is_not() {
    assert!(classify(
        "DASH",
        &answer(200, "application/dash+xml", b"<?xml version")
    )
    .is_working());
    assert!(!classify("VIDEO", &answer(200, "video/mp4", b"")).is_working());
}

#[test]
fn lowercase_mpd_is_a_working_dash_manifest() {
    assert!(classify(
        "DASH",
        &answer(
            200,
            "application/dash+xml",
            b"<mpd xmlns=\"urn:mpeg:dash:schema:mpd:2011\">"
        )
    )
    .is_working());
}

#[test]
fn html_content_type_with_ftyp_body_is_working() {
    let body = b"\0\0\0\x18ftypmp42";
    assert!(classify("VIDEO", &answer(200, "text/html", body)).is_working());
}

#[test]
fn request_headers_add_referer_and_user_agent_unless_the_link_has_them() {
    let link = PlayableLink {
        referer: "https://site.test".into(),
        headers: HashMap::from([("User-Agent".to_owned(), "MovieBlast".to_owned())]),
        ..PlayableLink::default()
    };
    let headers = request_headers(&link, DEFAULT_STREAM_USER_AGENT);
    assert!(headers.contains(&("Referer".to_owned(), "https://site.test".to_owned())));
    assert!(headers.contains(&("User-Agent".to_owned(), "MovieBlast".to_owned())));
    assert_eq!(headers.len(), 2);
}

#[test]
fn request_headers_default_user_agent_matches_cloudstream_chrome() {
    let headers = request_headers(&PlayableLink::default(), DEFAULT_STREAM_USER_AGENT);
    assert!(headers.contains(&(
        "User-Agent".to_owned(),
        core_model::DEFAULT_STREAM_USER_AGENT.to_owned()
    )));
}

#[test]
fn check_worker_count_stays_between_two_and_twelve() {
    assert_eq!(check_worker_count(1), 2);
    assert_eq!(check_worker_count(4), 4);
    assert_eq!(check_worker_count(12), 12);
    assert_eq!(check_worker_count(64), 12);
}

/// A host that sends the whole file for the player's range: the film plays, but only from its start.
#[test]
fn a_video_sent_whole_for_a_range_can_only_be_read_from_the_start() {
    let matroska = [0x1A, 0x45, 0xDF, 0xA3, 0x42];
    let mut whole = answer(200, "video/x-matroska", &matroska);
    whole.range = extension_repo::RangeAnswer::Whole;
    let health = classify("VIDEO", &whole);
    assert!(health.is_working());
    assert_eq!(health.seek(), Some(SeekSupport::FromStartOnly));
    whole.accepts_ranges = true;
    assert_eq!(
        classify("VIDEO", &whole).seek(),
        Some(SeekSupport::Seekable)
    );
}

#[test]
fn a_playlist_is_seekable_whatever_the_range_answer() {
    let mut playlist = answer(200, "application/x-mpegurl", b"#EXTM3U\n");
    playlist.range = extension_repo::RangeAnswer::Whole;
    assert_eq!(
        classify("M3U8", &playlist).seek(),
        Some(SeekSupport::Seekable)
    );
}

#[test]
fn a_broken_stream_has_no_seek_support() {
    assert_eq!(classify("VIDEO", &answer(404, "", b"")).seek(), None);
}

struct StubProbe(ProbeResponse);

impl HttpProbe for StubProbe {
    fn probe(
        &self,
        _url: &str,
        _headers: &[(String, String)],
    ) -> Result<ProbeResponse, extension_repo::RepoError> {
        Ok(self.0.clone())
    }
}

fn sample_secret_link() -> PlayableLink {
    PlayableLink {
        source: "SampleMirror".into(),
        name: "SampleMirror 1080p".into(),
        url: "https://cdn.video.test/ep59/master.m3u8?token=secret_ep_token".into(),
        quality: 1080,
        link_type: "M3U8".into(),
        ..PlayableLink::default()
    }
}

#[test]
fn stream_check_working_logs_source_quality_and_redacted_url() {
    let probe = Arc::new(StubProbe(answer(
        200,
        "application/x-mpegurl",
        b"#EXTM3U\n",
    )));
    let (health, logged) =
        log_capture::captured(|| StreamChecker::new(probe).check(&mut sample_secret_link()));
    assert!(health.is_working());
    assert!(logged.text.contains("stream check working"), "{logged:?}");
    assert!(logged.text.contains("source=SampleMirror"), "{logged:?}");
    assert!(logged.text.contains("quality=1080"), "{logged:?}");
    assert!(logged.text.contains("cdn.video.test#"), "{logged:?}");
    assert!(!logged.text.contains("secret_ep_token"), "{logged:?}");
}

#[test]
fn stream_check_broken_logs_reason_and_redacts_url() {
    let probe = Arc::new(StubProbe(answer(403, "text/plain", b"denied")));
    let (health, logged) =
        log_capture::captured(|| StreamChecker::new(probe).check(&mut sample_secret_link()));
    assert!(!health.is_working());
    assert!(logged.text.contains("stream check broken"), "{logged:?}");
    assert!(logged.text.contains("HTTP 403"), "{logged:?}");
    assert!(!logged.text.contains("secret_ep_token"), "{logged:?}");
}

/// The verdict on a playlist whose one variant has only a picture, checked for this title.
fn flaw_of_answer(playlist: &[u8], expected: ExpectedLength) -> Option<SourceFlaw> {
    let probe = Arc::new(StubProbe(answer(200, "application/x-mpegurl", playlist)));
    let checker = StreamChecker::new(probe).with_expected_length(expected);
    let health = checker.check(&mut sample_secret_link());
    assert!(health.is_working(), "a bad choice still works: {health:?}");
    health.flaw()
}

#[test]
fn a_check_tells_that_a_stream_has_no_sound() {
    let silent = b"#EXTM3U\n#EXT-X-STREAM-INF:CODECS=\"avc1.4d401f\"\na.m3u8\n";
    let flaw = flaw_of_answer(silent, ExpectedLength::Any);
    assert_eq!(flaw, Some(SourceFlaw::NoSound));
    let usual = b"#EXTM3U\n#EXT-X-STREAM-INF:CODECS=\"avc1.4d401f,mp4a.40.2\"\na.m3u8\n";
    assert_eq!(flaw_of_answer(usual, ExpectedLength::Any), None);
}

#[test]
fn a_check_tells_that_a_stream_is_another_video_than_the_title() {
    let notice = b"#EXTM3U\n#EXTINF:22,\na.ts\n#EXT-X-ENDLIST\n";
    let film = ExpectedLength::of_title("Movie", false, None);
    let flaw = flaw_of_answer(notice, film);
    assert_eq!(flaw, Some(SourceFlaw::WrongLength));
    assert_eq!(flaw_of_answer(notice, ExpectedLength::Any), None);
}

#[test]
fn a_broken_stream_has_no_flaw() {
    assert_eq!(LinkHealth::Broken("HTTP 404".to_owned()).flaw(), None);
}

struct DirectTlsStubGateway {
    status: u16,
    body: Vec<u8>,
    opened: std::sync::atomic::AtomicUsize,
    closed: std::sync::atomic::AtomicUsize,
    sent_body: std::sync::atomic::AtomicBool,
}

impl DirectTlsStubGateway {
    fn replying(status: u16, body: &[u8]) -> Self {
        Self {
            status,
            body: body.to_vec(),
            opened: std::sync::atomic::AtomicUsize::new(0),
            closed: std::sync::atomic::AtomicUsize::new(0),
            sent_body: std::sync::atomic::AtomicBool::new(false),
        }
    }
}

impl ProviderGateway for DirectTlsStubGateway {
    fn load_extension(
        &self,
        _: &std::path::Path,
        _: bool,
    ) -> Result<Vec<core_model::ProviderInfo>, extension_api::GatewayError> {
        Ok(Vec::new())
    }

    fn search(
        &self,
        _: &str,
        _: &str,
        _: u32,
    ) -> Result<core_model::SearchPage, extension_api::GatewayError> {
        Ok(core_model::SearchPage::default())
    }

    fn main_page(
        &self,
        _: &str,
        _: u32,
        _: &core_model::MainPageEntry,
    ) -> Result<Option<core_model::HomePage>, extension_api::GatewayError> {
        Ok(None)
    }

    fn load(
        &self,
        _: &str,
        _: &str,
    ) -> Result<Option<core_model::LoadDetails>, extension_api::GatewayError> {
        Ok(None)
    }

    fn load_links(
        &self,
        _: &str,
        _: &str,
    ) -> Result<core_model::PlayableLinks, extension_api::GatewayError> {
        Ok(core_model::PlayableLinks::default())
    }

    fn extract(
        &self,
        _: &str,
        _: Option<&str>,
    ) -> Result<core_model::PlayableLinks, extension_api::GatewayError> {
        Ok(core_model::PlayableLinks::default())
    }

    fn open_video_interceptor(
        &self,
        _: &PlayableLink,
    ) -> Result<Option<extension_api::VideoInterceptorId>, extension_api::GatewayError> {
        Ok(None)
    }

    fn open_direct_tls_client(
        &self,
    ) -> Result<Option<extension_api::VideoInterceptorId>, extension_api::GatewayError> {
        self.opened
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(Some(extension_api::VideoInterceptorId("tls-1".to_owned())))
    }

    fn intercepted_fetch(
        &self,
        _: &extension_api::VideoInterceptorId,
        _: &extension_api::InterceptedRequest,
    ) -> Result<extension_api::InterceptedResponseHead, extension_api::GatewayError> {
        self.sent_body
            .store(false, std::sync::atomic::Ordering::SeqCst);
        Ok(extension_api::InterceptedResponseHead {
            status: self.status,
            headers: vec![(
                "Content-Type".to_owned(),
                "application/vnd.apple.mpegurl".to_owned(),
            )],
            body_id: extension_api::InterceptedBodyId("vb-1".to_owned()),
        })
    }

    fn read_intercepted_body(
        &self,
        _: &extension_api::InterceptedBodyId,
        _: usize,
    ) -> Result<extension_api::InterceptedBodyChunk, extension_api::GatewayError> {
        if self
            .sent_body
            .swap(true, std::sync::atomic::Ordering::SeqCst)
        {
            Ok(extension_api::InterceptedBodyChunk {
                bytes: Vec::new(),
                eof: true,
            })
        } else {
            Ok(extension_api::InterceptedBodyChunk {
                bytes: self.body.clone(),
                eof: false,
            })
        }
    }

    fn close_video_interceptor(
        &self,
        _: &extension_api::VideoInterceptorId,
    ) -> Result<(), extension_api::GatewayError> {
        self.closed
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(())
    }
}

#[test]
fn http_403_on_plain_probe_falls_back_to_direct_tls_and_closes_handle() {
    let probe = Arc::new(StubProbe(answer(403, "text/html", b"blocked")));
    let gw = Arc::new(DirectTlsStubGateway::replying(
        200,
        b"#EXTM3U\n#EXT-X-VERSION:3\n",
    ));
    let checker = StreamChecker::with_gateway(probe, Arc::clone(&gw) as Arc<dyn ProviderGateway>);
    let health = checker.check(&mut sample_secret_link());
    assert!(
        health.is_working(),
        "expected working via direct TLS: {health:?}"
    );
    assert_eq!(gw.opened.load(std::sync::atomic::Ordering::SeqCst), 1);
    assert_eq!(gw.closed.load(std::sync::atomic::Ordering::SeqCst), 1);
}

#[test]
fn non_403_and_working_probes_never_open_direct_tls_client() {
    for status in [200_u16, 404_u16, 500_u16] {
        let body = if status == 200 {
            b"#EXTM3U\n".as_slice()
        } else {
            b"err".as_slice()
        };
        let probe = Arc::new(StubProbe(answer(status, "application/x-mpegurl", body)));
        let gw = Arc::new(DirectTlsStubGateway::replying(200, b"#EXTM3U\n"));
        let checker =
            StreamChecker::with_gateway(probe, Arc::clone(&gw) as Arc<dyn ProviderGateway>);
        let _ = checker.check(&mut sample_secret_link());
        assert_eq!(
            gw.opened.load(std::sync::atomic::Ordering::SeqCst),
            0,
            "status {status} must not touch direct TLS fallback"
        );
    }
}

/// A host that refuses some User-Agents with 403 (live-TV hosts refuse browsers) and records
/// every User-Agent it was sent.
struct AgentPickyProbe {
    refuses: fn(&str) -> bool,
    sent_agents: std::sync::Mutex<Vec<String>>,
}

impl AgentPickyProbe {
    fn refusing(refuses: fn(&str) -> bool) -> Self {
        Self {
            refuses,
            sent_agents: std::sync::Mutex::new(Vec::new()),
        }
    }

    fn sent_agents(&self) -> Vec<String> {
        self.sent_agents.lock().expect("agents").clone()
    }
}

impl HttpProbe for AgentPickyProbe {
    fn probe(
        &self,
        _url: &str,
        headers: &[(String, String)],
    ) -> Result<ProbeResponse, extension_repo::RepoError> {
        let agent = headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("user-agent"))
            .map(|(_, value)| value.clone())
            .unwrap_or_default();
        let refused = (self.refuses)(&agent);
        self.sent_agents.lock().expect("agents").push(agent);
        if refused {
            return Ok(answer(403, "text/html", b"<html>403 Forbidden</html>"));
        }
        Ok(answer(200, "application/vnd.apple.mpegurl", b"#EXTM3U\n"))
    }
}

fn refuses_browsers(agent: &str) -> bool {
    agent.starts_with("Mozilla/")
}

fn refuses_everyone(_: &str) -> bool {
    true
}

fn sample_live_link() -> PlayableLink {
    PlayableLink {
        source: "SampleLive".into(),
        name: "Sample Sports 1 (720p)".into(),
        url: "http://live.example.test/sports1/index.m3u8".into(),
        quality: 720,
        link_type: "M3U8".into(),
        ..PlayableLink::default()
    }
}

fn user_agent_of(link: &PlayableLink) -> Option<&str> {
    link.headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("user-agent"))
        .map(|(_, value)| value.as_str())
}

#[test]
fn check_a_host_refusing_browsers_works_with_the_player_user_agent_and_keeps_it() {
    let probe = Arc::new(AgentPickyProbe::refusing(refuses_browsers));
    let mut link = sample_live_link();
    let health = StreamChecker::new(Arc::clone(&probe) as Arc<dyn HttpProbe>).check(&mut link);
    assert!(health.is_working(), "{health:?}");
    assert_eq!(user_agent_of(&link), Some(FALLBACK_STREAM_USER_AGENT));
    assert_eq!(
        probe.sent_agents(),
        vec![
            DEFAULT_STREAM_USER_AGENT.to_owned(),
            FALLBACK_STREAM_USER_AGENT.to_owned()
        ]
    );
}

#[test]
fn check_keeps_the_link_unchanged_when_the_host_refuses_the_player_user_agent_too() {
    let probe = Arc::new(AgentPickyProbe::refusing(refuses_everyone));
    let mut link = sample_live_link();
    let health = StreamChecker::new(Arc::clone(&probe) as Arc<dyn HttpProbe>).check(&mut link);
    assert_eq!(health, LinkHealth::Broken("HTTP 403".to_owned()));
    assert_eq!(link, sample_live_link());
    assert_eq!(probe.sent_agents().len(), 2);
}

#[test]
fn check_never_replaces_a_user_agent_the_link_names() {
    let probe = Arc::new(AgentPickyProbe::refusing(refuses_browsers));
    let mut link = sample_live_link();
    link.headers
        .insert("User-Agent".to_owned(), "Mozilla/5.0 (Plugin)".to_owned());
    let expected = link.clone();
    let health = StreamChecker::new(Arc::clone(&probe) as Arc<dyn HttpProbe>).check(&mut link);
    assert_eq!(health, LinkHealth::Broken("HTTP 403".to_owned()));
    assert_eq!(link, expected);
    assert_eq!(probe.sent_agents(), vec!["Mozilla/5.0 (Plugin)".to_owned()]);
}

#[test]
fn check_asks_once_when_the_host_accepts_the_browser_user_agent_or_fails_otherwise() {
    for status in [200_u16, 404, 500] {
        let probe = Arc::new(CountingStubProbe::replying(answer(
            status,
            "application/vnd.apple.mpegurl",
            b"#EXTM3U\n",
        )));
        let mut link = sample_live_link();
        let _ = StreamChecker::new(Arc::clone(&probe) as Arc<dyn HttpProbe>).check(&mut link);
        assert_eq!(probe.calls(), 1, "status {status} must not retry");
        assert_eq!(
            link,
            sample_live_link(),
            "status {status} must not change the link"
        );
    }
}

#[test]
fn check_logs_when_the_player_user_agent_rescued_a_stream_without_its_address() {
    let probe = Arc::new(AgentPickyProbe::refusing(refuses_browsers));
    let mut link = sample_live_link();
    link.url = "http://live.example.test/sports1/index.m3u8?token=secret_live_token".to_owned();
    let (health, logged) = log_capture::captured(|| StreamChecker::new(probe).check(&mut link));
    assert!(health.is_working(), "{health:?}");
    assert!(logged.text.contains("player User-Agent"), "{logged:?}");
    assert!(!logged.text.contains("secret_live_token"), "{logged:?}");
}

/// Always gives the same answer and counts the requests.
struct CountingStubProbe {
    reply: ProbeResponse,
    calls: std::sync::atomic::AtomicUsize,
}

impl CountingStubProbe {
    fn replying(reply: ProbeResponse) -> Self {
        Self {
            reply,
            calls: std::sync::atomic::AtomicUsize::new(0),
        }
    }

    fn calls(&self) -> usize {
        self.calls.load(std::sync::atomic::Ordering::SeqCst)
    }
}

impl HttpProbe for CountingStubProbe {
    fn probe(
        &self,
        _url: &str,
        _headers: &[(String, String)],
    ) -> Result<ProbeResponse, extension_repo::RepoError> {
        self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(self.reply.clone())
    }
}

/// A host that serves the same file to everybody.
struct OneFile(Vec<u8>);

impl HttpProbe for OneFile {
    fn probe(
        &self,
        _: &str,
        _: &[(String, String)],
    ) -> Result<ProbeResponse, extension_repo::RepoError> {
        Ok(answer(206, "video/mp4", &self.0))
    }
}

/// A PC that decodes nothing but H.264.
struct OnlyH264;

impl VideoDecoders for OnlyH264 {
    fn decoding_of(&self, format: player_api::VideoFormat) -> Decoding {
        if format.codec == player_api::VideoCodec::H264 {
            Decoding::GraphicsCard
        } else {
            Decoding::Processor
        }
    }
}

#[test]
fn a_check_tells_whether_the_graphics_card_can_decode_the_stream() {
    let decoding = |body: &[u8], decoders: Option<Arc<dyn VideoDecoders>>| {
        let file = Arc::new(OneFile(body.to_vec()));
        let checker = StreamChecker::new(file).with_decoders(decoders);
        checker.check(&mut PlayableLink::default()).decoding()
    };
    let hevc = b"\0\0\0\x18ftypmp42moov..hvcC\x01\x02................";
    let h264 = b"\0\0\0\x18ftypmp42moov..avcC\x01\x64\0\x28";
    let unknown = b"\0\0\0\x18ftypmp42mdat";
    assert_eq!(
        decoding(hevc, Some(Arc::new(OnlyH264))),
        Some(Decoding::Processor)
    );
    assert_eq!(
        decoding(h264, Some(Arc::new(OnlyH264))),
        Some(Decoding::GraphicsCard)
    );
    assert_eq!(
        decoding(unknown, Some(Arc::new(OnlyH264))),
        Some(Decoding::GraphicsCard)
    );
    assert_eq!(
        decoding(hevc, None),
        Some(Decoding::GraphicsCard),
        "nothing is known"
    );
    assert_eq!(decoding(b"<html>", None), None, "broken");
}

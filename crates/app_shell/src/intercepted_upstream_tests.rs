use std::collections::{HashMap, VecDeque};
use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use app_services::RequestRouter;
use core_model::{HomePage, LoadDetails, MainPageEntry, PlayableLinks, ProviderInfo, SearchPage};
use extension_api::{
    GatewayError, InterceptedBodyChunk, InterceptedBodyId, InterceptedRequest,
    InterceptedResponseHead, ProviderGateway, VideoInterceptorId,
};
use player_api::{AudioSource, PlaybackRequest, StreamKind};

use crate::stream_proxy_router::{proxy_need, ProxyNeed, StreamProxyRouter};

struct FakeInterceptorGateway {
    seen_urls: Mutex<Vec<String>>,
    bodies: Mutex<HashMap<String, VecDeque<Vec<u8>>>>,
    next_body: AtomicUsize,
    closed: AtomicBool,
    paused_once: AtomicBool,
    chunk_pause: Option<Arc<Barrier>>,
}

impl FakeInterceptorGateway {
    fn new(chunk_pause: Option<Arc<Barrier>>) -> Self {
        Self {
            seen_urls: Mutex::new(Vec::new()),
            bodies: Mutex::new(HashMap::new()),
            next_body: AtomicUsize::new(1),
            closed: AtomicBool::new(false),
            paused_once: AtomicBool::new(false),
            chunk_pause,
        }
    }

    fn chunks_for(&self, url: &str) -> VecDeque<Vec<u8>> {
        if url.ends_with("master.m3u8") {
            let playlist =
                "#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"key.bin\"\n#EXTINF:4,\nseg.ts\n";
            VecDeque::from([playlist.as_bytes().to_vec()])
        } else if url.ends_with("stream.mpd") {
            let mpd = r#"<MPD type="static"><Period><AdaptationSet>
                <SegmentTemplate media="$RepresentationID$/seg-$Number$.m4s"/>
                <Representation id="1080p" bandwidth="4000000"/>
            </AdaptationSet></Period></MPD>"#;
            VecDeque::from([mpd.as_bytes().to_vec()])
        } else if url.ends_with("seg-1.m4s") {
            VecDeque::from([b"DASH-INTERCEPTED-SEG".to_vec()])
        } else if url.ends_with("key.bin") {
            VecDeque::from([b"0123456789abcdef".to_vec()])
        } else if url.ends_with("audio.m4a") {
            VecDeque::from([b"AUD-1".to_vec(), b"AUD-2".to_vec()])
        } else {
            VecDeque::from([b"PART-1-".to_vec(), b"PART-2".to_vec()])
        }
    }
}

impl ProviderGateway for FakeInterceptorGateway {
    fn load_extension(&self, _: &Path, _: bool) -> Result<Vec<ProviderInfo>, GatewayError> {
        Ok(Vec::new())
    }
    fn search(&self, _: &str, _: &str, _: u32) -> Result<SearchPage, GatewayError> {
        Ok(SearchPage::default())
    }
    fn main_page(
        &self,
        _: &str,
        _: u32,
        _: &MainPageEntry,
    ) -> Result<Option<HomePage>, GatewayError> {
        Ok(None)
    }
    fn load(&self, _: &str, _: &str) -> Result<Option<LoadDetails>, GatewayError> {
        Ok(None)
    }
    fn load_links(&self, _: &str, _: &str) -> Result<PlayableLinks, GatewayError> {
        Ok(PlayableLinks::default())
    }
    fn extract(&self, _: &str, _: Option<&str>) -> Result<PlayableLinks, GatewayError> {
        Ok(PlayableLinks::default())
    }

    fn intercepted_fetch(
        &self,
        _id: &VideoInterceptorId,
        request: &InterceptedRequest,
    ) -> Result<InterceptedResponseHead, GatewayError> {
        if self.closed.load(Ordering::SeqCst) {
            return Err(GatewayError::Transport("interceptor closed".to_owned()));
        }
        self.seen_urls
            .lock()
            .expect("lock")
            .push(request.url.clone());
        let id = format!("vb-{}", self.next_body.fetch_add(1, Ordering::SeqCst));
        self.bodies
            .lock()
            .expect("lock")
            .insert(id.clone(), self.chunks_for(&request.url));
        Ok(InterceptedResponseHead {
            status: 200,
            headers: vec![(
                "Content-Type".to_owned(),
                "application/octet-stream".to_owned(),
            )],
            body_id: InterceptedBodyId(id),
        })
    }

    fn read_intercepted_body(
        &self,
        body_id: &InterceptedBodyId,
        _max_bytes: usize,
    ) -> Result<InterceptedBodyChunk, GatewayError> {
        if let Some(barrier) = &self.chunk_pause {
            if !self.paused_once.swap(true, Ordering::SeqCst) {
                barrier.wait();
            }
        }
        if self.closed.load(Ordering::SeqCst) {
            return Err(GatewayError::Transport(
                "interceptor closed mid-read".to_owned(),
            ));
        }
        let next = self
            .bodies
            .lock()
            .expect("lock")
            .get_mut(body_id.as_str())
            .and_then(VecDeque::pop_front);
        match next {
            Some(bytes) => Ok(InterceptedBodyChunk { bytes, eof: false }),
            None => Ok(InterceptedBodyChunk {
                bytes: Vec::new(),
                eof: true,
            }),
        }
    }

    fn close_intercepted_body(&self, body_id: &InterceptedBodyId) -> Result<(), GatewayError> {
        self.bodies.lock().expect("lock").remove(body_id.as_str());
        Ok(())
    }

    fn close_video_interceptor(&self, _id: &VideoInterceptorId) -> Result<(), GatewayError> {
        self.closed.store(true, Ordering::SeqCst);
        Ok(())
    }
}

fn http_get(url: &str) -> (u16, Vec<u8>) {
    use std::io::Write;
    use std::net::TcpStream;

    let rest = url.strip_prefix("http://").expect("http url");
    let (host, path) = rest.split_once('/').expect("host/path");
    let mut stream = TcpStream::connect(host).expect("connect proxy");
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("timeout");
    write!(
        stream,
        "GET /{path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n"
    )
    .expect("send");
    let mut raw = Vec::new();
    let _ = stream.read_to_end(&mut raw);
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("http headers");
    let head = String::from_utf8_lossy(&raw[..split]);
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .expect("status code");
    (status, raw[split + 4..].to_vec())
}

#[test]
fn intercepted_hls_manifest_key_segment_and_audio_all_route_through_gateway_even_with_switch_off() {
    let gw = Arc::new(FakeInterceptorGateway::new(None));
    let router =
        StreamProxyRouter::new(|| false).with_gateway(Arc::clone(&gw) as Arc<dyn ProviderGateway>);
    let req = PlaybackRequest {
        url: "https://cdn.example/master.m3u8".to_owned(),
        kind: StreamKind::Hls,
        interceptor_id: Some("vi-1".to_owned()),
        audio_files: vec![AudioSource {
            url: "https://cdn.example/audio.m4a".to_owned(),
            headers: Vec::new(),
        }],
        ..PlaybackRequest::default()
    };
    assert_eq!(proxy_need(&req, false), ProxyNeed::Required);

    let routed = router.route(&req);
    assert!(routed.url.starts_with("http://127.0.0.1:"));
    let (status, body) = http_get(&routed.url);
    assert_eq!(status, 200);
    let text = String::from_utf8(body).expect("utf8");
    let key_url = text
        .lines()
        .find_map(|line| line.split("URI=\"").nth(1)?.split('"').next())
        .expect("rewritten key uri");
    let seg_url = text
        .lines()
        .find(|line| !line.starts_with('#') && !line.is_empty())
        .expect("rewritten segment url");
    assert_eq!(http_get(key_url), (200, b"0123456789abcdef".to_vec()));
    assert_eq!(http_get(seg_url), (200, b"PART-1-PART-2".to_vec()));
    assert_eq!(
        http_get(&routed.audio_files[0].url),
        (200, b"AUD-1AUD-2".to_vec())
    );
    assert_eq!(gw.seen_urls.lock().expect("lock").len(), 4);

    // Closing the interceptor makes subsequent fetches return 502 cleanly.
    gw.closed.store(true, Ordering::SeqCst);
    assert_eq!(http_get(seg_url).0, 502);
}

#[test]
fn intercepted_dash_routes_through_proxy_while_plain_dash_stays_direct() {
    let plain_dash = PlaybackRequest {
        url: "https://cdn.example/stream.mpd".to_owned(),
        kind: StreamKind::Dash,
        ..PlaybackRequest::default()
    };
    assert_eq!(proxy_need(&plain_dash, true), ProxyNeed::Direct);

    let gw = Arc::new(FakeInterceptorGateway::new(None));
    let router =
        StreamProxyRouter::new(|| false).with_gateway(Arc::clone(&gw) as Arc<dyn ProviderGateway>);
    let intercepted_dash = PlaybackRequest {
        interceptor_id: Some("vi-dash".to_owned()),
        ..plain_dash
    };
    assert_eq!(proxy_need(&intercepted_dash, false), ProxyNeed::Required);

    let routed = router.route(&intercepted_dash);
    assert!(routed.url.ends_with(".mpd"), "routed url: {}", routed.url);
    let (status, body) = http_get(&routed.url);
    assert_eq!(status, 200);
    let mpd = String::from_utf8(body).expect("utf8");
    let media_tpl = mpd
        .split(r#"media=""#)
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .expect("rewritten media template");
    let seg_url = media_tpl
        .replace("$RepresentationID$", "1080p")
        .replace("$Number$", "1");
    assert_eq!(http_get(&seg_url), (200, b"DASH-INTERCEPTED-SEG".to_vec()));
}

#[test]
fn race_source_switch_mid_chunk_read_finishes_cleanly_without_hanging() {
    let pause = Arc::new(Barrier::new(2));
    let gw = Arc::new(FakeInterceptorGateway::new(Some(Arc::clone(&pause))));
    let router = Arc::new(
        StreamProxyRouter::new(|| true).with_gateway(Arc::clone(&gw) as Arc<dyn ProviderGateway>),
    );
    let routed = router.route(&PlaybackRequest {
        url: "https://cdn.example/video.mp4".to_owned(),
        kind: StreamKind::Video,
        interceptor_id: Some("vi-race".to_owned()),
        ..PlaybackRequest::default()
    });

    let read_url = routed.url.clone();
    let reader = thread::spawn(move || {
        let _ = http_get(&read_url);
    });
    // Wait until the proxy worker is mid-read on chunk 1, then close the interceptor and switch.
    pause.wait();
    gw.closed.store(true, Ordering::SeqCst);
    router.release();
    // Unblock any second read attempt if the worker already moved past chunk 1.
    let unblock = thread::spawn(move || {
        let _ = pause;
    });
    let deadline = Instant::now() + Duration::from_secs(5);
    while !reader.is_finished() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(10));
    }
    assert!(reader.is_finished(), "mid-chunk switch must never hang");
    reader.join().expect("reader finished cleanly");
    unblock.join().expect("unblock finished");
}

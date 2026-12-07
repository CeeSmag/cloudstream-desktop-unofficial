use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{Cursor, Read};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Mutex};
use std::thread;

use core_model::{HomePage, LoadDetails, MainPageEntry, PlayableLinks, ProviderInfo, SearchPage};
use extension_api::{
    GatewayError, InterceptedBodyChunk, InterceptedBodyId, InterceptedRequest,
    InterceptedResponseHead, ProviderGateway, VideoInterceptorId,
};
use stream_proxy::{Hop, HopResponse, Upstream, UpstreamError};

use super::{host_of, TlsFallbackUpstream, MAX_TLS_HOSTS};

struct StubPrimary {
    statuses: Mutex<HashMap<String, u16>>,
    calls: AtomicUsize,
}

impl StubPrimary {
    fn with_statuses(entries: &[(&str, u16)]) -> Self {
        let map = entries
            .iter()
            .map(|(url, status)| ((*url).to_owned(), *status))
            .collect();
        Self {
            statuses: Mutex::new(map),
            calls: AtomicUsize::new(0),
        }
    }

    fn always(status: u16) -> Self {
        let mut map = HashMap::new();
        map.insert("*".to_owned(), status);
        Self {
            statuses: Mutex::new(map),
            calls: AtomicUsize::new(0),
        }
    }
}

impl Upstream for StubPrimary {
    fn get(&self, hop: &Hop) -> Result<HopResponse, UpstreamError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let guard = self.statuses.lock().expect("lock");
        let status = guard
            .get(&hop.url)
            .or_else(|| guard.get("*"))
            .copied()
            .unwrap_or(200);
        Ok(HopResponse {
            status,
            headers: vec![("Content-Type".to_owned(), "text/plain".to_owned())],
            body: Box::new(Cursor::new(format!("primary-{status}").into_bytes())),
        })
    }
}

struct StubTlsGateway {
    open_calls: AtomicUsize,
    close_calls: AtomicUsize,
    fetch_calls: AtomicUsize,
    next_id: AtomicUsize,
    next_body: AtomicUsize,
    live_handles: Mutex<HashSet<String>>,
    bodies: Mutex<HashMap<String, VecDeque<Vec<u8>>>>,
    fail_next_fetch_transport: AtomicBool,
    return_none_on_open: AtomicBool,
    reply_status: u16,
}

impl StubTlsGateway {
    fn new(reply_status: u16) -> Self {
        Self {
            open_calls: AtomicUsize::new(0),
            close_calls: AtomicUsize::new(0),
            fetch_calls: AtomicUsize::new(0),
            next_id: AtomicUsize::new(1),
            next_body: AtomicUsize::new(1),
            live_handles: Mutex::new(HashSet::new()),
            bodies: Mutex::new(HashMap::new()),
            fail_next_fetch_transport: AtomicBool::new(false),
            return_none_on_open: AtomicBool::new(false),
            reply_status,
        }
    }

    fn live_count(&self) -> usize {
        self.live_handles.lock().expect("lock").len()
    }
}

impl ProviderGateway for StubTlsGateway {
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

    fn open_direct_tls_client(&self) -> Result<Option<VideoInterceptorId>, GatewayError> {
        self.open_calls.fetch_add(1, Ordering::SeqCst);
        if self.return_none_on_open.load(Ordering::SeqCst) {
            return Ok(None);
        }
        let id = format!("tls-{}", self.next_id.fetch_add(1, Ordering::SeqCst));
        self.live_handles.lock().expect("lock").insert(id.clone());
        Ok(Some(VideoInterceptorId(id)))
    }

    fn intercepted_fetch(
        &self,
        id: &VideoInterceptorId,
        _request: &InterceptedRequest,
    ) -> Result<InterceptedResponseHead, GatewayError> {
        self.fetch_calls.fetch_add(1, Ordering::SeqCst);
        if self.fail_next_fetch_transport.swap(false, Ordering::SeqCst) {
            return Err(GatewayError::Transport("worker restarted".to_owned()));
        }
        if !self
            .live_handles
            .lock()
            .expect("lock")
            .contains(id.as_str())
        {
            return Err(GatewayError::Transport("unknown handle".to_owned()));
        }
        let body_id = format!("b-{}", self.next_body.fetch_add(1, Ordering::SeqCst));
        self.bodies.lock().expect("lock").insert(
            body_id.clone(),
            VecDeque::from([b"#EXTM3U\n#EXTINF:4,\nseg.ts\n".to_vec()]),
        );
        Ok(InterceptedResponseHead {
            status: self.reply_status,
            headers: vec![(
                "Content-Type".to_owned(),
                "application/vnd.apple.mpegurl".to_owned(),
            )],
            body_id: InterceptedBodyId(body_id),
        })
    }

    fn read_intercepted_body(
        &self,
        body_id: &InterceptedBodyId,
        _max_bytes: usize,
    ) -> Result<InterceptedBodyChunk, GatewayError> {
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

    fn close_video_interceptor(&self, id: &VideoInterceptorId) -> Result<(), GatewayError> {
        self.close_calls.fetch_add(1, Ordering::SeqCst);
        self.live_handles.lock().expect("lock").remove(id.as_str());
        Ok(())
    }
}

fn hop(url: &str) -> Hop {
    Hop {
        url: url.to_owned(),
        headers: Vec::new(),
        range: None,
    }
}

fn read_body(mut resp: HopResponse) -> (u16, String) {
    let mut text = String::new();
    resp.body.read_to_string(&mut text).expect("read body");
    (resp.status, text)
}

#[test]
fn non_403_responses_stay_on_primary_and_never_open_tls_client() {
    let primary = Arc::new(StubPrimary::with_statuses(&[
        ("https://cdn.example.test/ok.ts", 200),
        ("https://cdn.example.test/missing.ts", 404),
    ]));
    let gw = Arc::new(StubTlsGateway::new(200));
    let upstream = TlsFallbackUpstream::new(
        Arc::clone(&primary) as Arc<dyn Upstream>,
        Arc::clone(&gw) as Arc<dyn ProviderGateway>,
    );

    assert_eq!(
        read_body(
            upstream
                .get(&hop("https://cdn.example.test/ok.ts"))
                .expect("ok")
        )
        .0,
        200
    );
    assert_eq!(
        read_body(
            upstream
                .get(&hop("https://cdn.example.test/missing.ts"))
                .expect("404")
        )
        .0,
        404
    );
    assert_eq!(primary.calls.load(Ordering::SeqCst), 2);
    assert_eq!(gw.open_calls.load(Ordering::SeqCst), 0);
}

#[test]
fn http_403_promotes_only_that_host_and_keeps_other_hosts_on_primary() {
    let primary = Arc::new(StubPrimary::with_statuses(&[
        ("https://playlist.example.test/master.m3u8", 403),
        ("https://playlist.example.test/index.m3u8", 403),
        ("https://segments.example.test/seg-1.ts", 200),
    ]));
    let gw = Arc::new(StubTlsGateway::new(200));
    let upstream = TlsFallbackUpstream::new(
        Arc::clone(&primary) as Arc<dyn Upstream>,
        Arc::clone(&gw) as Arc<dyn ProviderGateway>,
    );

    // First playlist request hits primary (403), falls back to browser-TLS (200), remembers host.
    let (status, body) = read_body(
        upstream
            .get(&hop("https://playlist.example.test/master.m3u8"))
            .expect("master"),
    );
    assert_eq!(status, 200);
    assert!(body.starts_with("#EXTM3U"));

    // Second request to the same host skips primary completely and reuses the open TLS handle.
    let (status2, _) = read_body(
        upstream
            .get(&hop("https://playlist.example.test/index.m3u8"))
            .expect("child"),
    );
    assert_eq!(status2, 200);

    // Segments on a different host stay on primary with zero sidecar IPC.
    let (seg_status, seg_body) = read_body(
        upstream
            .get(&hop("https://segments.example.test/seg-1.ts"))
            .expect("segment"),
    );
    assert_eq!((seg_status, seg_body.as_str()), (200, "primary-200"));
    assert_eq!(
        (
            primary.calls.load(Ordering::SeqCst),
            gw.open_calls.load(Ordering::SeqCst),
            gw.fetch_calls.load(Ordering::SeqCst),
        ),
        (2, 1, 2)
    );
    upstream.close();
}

#[test]
fn close_releases_lazily_opened_tls_handle() {
    let primary = Arc::new(StubPrimary::always(403));
    let gw = Arc::new(StubTlsGateway::new(200));
    let upstream = TlsFallbackUpstream::new(
        Arc::clone(&primary) as Arc<dyn Upstream>,
        Arc::clone(&gw) as Arc<dyn ProviderGateway>,
    );

    let (status, _) = read_body(
        upstream
            .get(&hop("https://playlist.example.test/master.m3u8"))
            .expect("master"),
    );
    assert_eq!((status, gw.live_count()), (200, 1));
    upstream.close();
    assert_eq!(
        (gw.live_count(), gw.close_calls.load(Ordering::SeqCst)),
        (0, 1)
    );
}

#[test]
fn transport_error_invalidates_stale_handle_so_next_request_recovers() {
    let primary = Arc::new(StubPrimary::always(403));
    let gw = Arc::new(StubTlsGateway::new(200));
    let upstream = TlsFallbackUpstream::new(
        Arc::clone(&primary) as Arc<dyn Upstream>,
        Arc::clone(&gw) as Arc<dyn ProviderGateway>,
    );

    assert_eq!(
        upstream
            .get(&hop("https://playlist.example.test/a.m3u8"))
            .expect("initial")
            .status,
        200
    );
    assert_eq!(gw.open_calls.load(Ordering::SeqCst), 1);

    // Simulate a sidecar crash/restart on the next request to the remembered host.
    gw.fail_next_fetch_transport.store(true, Ordering::SeqCst);
    assert!(upstream
        .get(&hop("https://playlist.example.test/b.m3u8"))
        .is_err());

    // The stale handle was invalidated, so the next request opens a fresh one and succeeds.
    assert_eq!(
        upstream
            .get(&hop("https://playlist.example.test/c.m3u8"))
            .expect("recovered")
            .status,
        200
    );
    assert_eq!(gw.open_calls.load(Ordering::SeqCst), 2);
    upstream.close();
}

#[test]
fn unavailable_worker_returns_original_403_without_remembering_host() {
    let primary = Arc::new(StubPrimary::always(403));
    let gw = Arc::new(StubTlsGateway::new(200));
    gw.return_none_on_open.store(true, Ordering::SeqCst);
    let upstream = TlsFallbackUpstream::new(
        Arc::clone(&primary) as Arc<dyn Upstream>,
        Arc::clone(&gw) as Arc<dyn ProviderGateway>,
    );

    let (status, _) = read_body(
        upstream
            .get(&hop("https://playlist.example.test/master.m3u8"))
            .expect("403"),
    );
    assert_eq!(status, 403);
    assert!(!upstream.uses_tls("playlist.example.test"));
}

#[test]
fn host_of_parses_ports_userinfo_and_ipv6_safely() {
    assert_eq!(
        host_of("https://User:Pass@Stream.Example.Test:8443/live/a.m3u8?k=1").as_deref(),
        Some("stream.example.test")
    );
    assert_eq!(host_of("http://[::1]:9000/a.ts").as_deref(), Some("[::1]"));
    assert_eq!(host_of("not-a-url"), None);
}

#[test]
fn race_concurrent_403_promotions_and_close_never_deadlock_or_leak_handles() {
    let primary = Arc::new(StubPrimary::always(403));
    let gw = Arc::new(StubTlsGateway::new(200));
    let upstream = Arc::new(TlsFallbackUpstream::new(
        Arc::clone(&primary) as Arc<dyn Upstream>,
        Arc::clone(&gw) as Arc<dyn ProviderGateway>,
    ));

    let threads = 6;
    let barrier = Arc::new(Barrier::new(threads));
    let mut handles = Vec::new();
    for worker in 0..threads {
        let up = Arc::clone(&upstream);
        let gate = Arc::clone(&barrier);
        handles.push(thread::spawn(move || {
            gate.wait();
            for step in 0..60 {
                if worker == 0 && step % 5 == 0 {
                    up.close();
                } else {
                    let host = format!("https://h-{}-{}.example.test/p.m3u8", worker, step);
                    let _ = up.get(&hop(&host));
                }
            }
        }));
    }
    for handle in handles {
        handle.join().expect("worker joined cleanly");
    }

    upstream.close();
    assert_eq!(
        gw.live_count(),
        0,
        "every lazily opened handle must be closed after final close()"
    );
    let remembered = upstream.tls_hosts.lock().expect("lock").len();
    assert!(
        remembered <= MAX_TLS_HOSTS,
        "remembered TLS hosts ({remembered}) exceeded cap ({MAX_TLS_HOSTS})"
    );
}

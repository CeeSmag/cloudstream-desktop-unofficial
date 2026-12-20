use std::collections::VecDeque;
use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use core_model::{
    HomePage, LoadDetails, MainPageEntry, PlayableLink, PlayableLinks, ProviderInfo, SearchPage,
};
use extension_api::{
    GatewayError, InterceptedBodyChunk, InterceptedBodyId, InterceptedRequest,
    InterceptedResponseHead, ProviderGateway, VideoInterceptorId,
};
use extension_repo::{HttpProbe, ProbeResponse, RepoError};

use super::*;
use crate::stream_checker::{LinkHealth, StreamChecker};

struct ChunkGateway {
    chunks: Mutex<VecDeque<Vec<u8>>>,
    closed_bodies: AtomicUsize,
    closed_interceptors: AtomicUsize,
    fail_reads: AtomicBool,
}

impl ChunkGateway {
    fn new(chunks: Vec<Vec<u8>>) -> Self {
        Self {
            chunks: Mutex::new(chunks.into()),
            closed_bodies: AtomicUsize::new(0),
            closed_interceptors: AtomicUsize::new(0),
            fail_reads: AtomicBool::new(false),
        }
    }
}

impl ProviderGateway for ChunkGateway {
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

    fn open_video_interceptor(
        &self,
        _link: &PlayableLink,
    ) -> Result<Option<VideoInterceptorId>, GatewayError> {
        Ok(Some(VideoInterceptorId("vi-1".to_owned())))
    }

    fn intercepted_fetch(
        &self,
        _id: &VideoInterceptorId,
        _request: &InterceptedRequest,
    ) -> Result<InterceptedResponseHead, GatewayError> {
        Ok(InterceptedResponseHead {
            status: 200,
            headers: vec![(
                "Content-Type".to_owned(),
                "application/vnd.apple.mpegurl".to_owned(),
            )],
            body_id: InterceptedBodyId("vb-1".to_owned()),
        })
    }

    fn read_intercepted_body(
        &self,
        _body_id: &InterceptedBodyId,
        _max_bytes: usize,
    ) -> Result<InterceptedBodyChunk, GatewayError> {
        if self.fail_reads.load(Ordering::SeqCst) {
            return Err(GatewayError::Transport("worker crashed".to_owned()));
        }
        match self.chunks.lock().expect("lock").pop_front() {
            Some(bytes) => Ok(InterceptedBodyChunk { bytes, eof: false }),
            None => Ok(InterceptedBodyChunk {
                bytes: Vec::new(),
                eof: true,
            }),
        }
    }

    fn close_intercepted_body(&self, _body_id: &InterceptedBodyId) -> Result<(), GatewayError> {
        self.closed_bodies.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    fn close_video_interceptor(&self, _id: &VideoInterceptorId) -> Result<(), GatewayError> {
        self.closed_interceptors.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

struct FailingProbe;

impl HttpProbe for FailingProbe {
    fn probe(&self, _url: &str, _headers: &[(String, String)]) -> Result<ProbeResponse, RepoError> {
        Ok(ProbeResponse {
            status: 403,
            ..ProbeResponse::default()
        })
    }
}

#[test]
fn intercepted_fetcher_streams_multi_chunk_body_and_closes_on_early_drop() {
    let gw = Arc::new(ChunkGateway::new(vec![
        b"hello ".to_vec(),
        b"world!".to_vec(),
    ]));
    let fetcher = InterceptedFetcher::new(
        Arc::clone(&gw) as Arc<dyn ProviderGateway>,
        VideoInterceptorId("vi-1".into()),
    );
    let req = InterceptedRequest {
        url: "https://cdn.example/a.ts".to_owned(),
        headers: Vec::new(),
        range: None,
    };
    let mut resp = fetcher.fetch(&req).expect("fetch");
    let mut all = String::new();
    resp.body.read_to_string(&mut all).expect("read");
    assert_eq!(all, "hello world!");
    assert_eq!(
        gw.closed_bodies.load(Ordering::SeqCst),
        0,
        "EOF does not need extra close"
    );

    let gw2 = Arc::new(ChunkGateway::new(vec![
        b"abcdef".to_vec(),
        b"ghijkl".to_vec(),
    ]));
    let fetcher2 = InterceptedFetcher::new(
        Arc::clone(&gw2) as Arc<dyn ProviderGateway>,
        VideoInterceptorId("vi-1".into()),
    );
    let mut partial = fetcher2.fetch(&req).expect("fetch2");
    let mut buf = [0u8; 3];
    let n = partial.body.read(&mut buf).expect("partial read");
    assert_eq!(&buf[..n], b"abc");
    drop(partial);
    assert_eq!(
        gw2.closed_bodies.load(Ordering::SeqCst),
        1,
        "early drop closes body handle"
    );
}

#[test]
fn stream_checker_probes_intercepted_link_through_gateway_and_closes_interceptor() {
    let gw = Arc::new(ChunkGateway::new(vec![
        b"#EXTM3U\n#EXTINF:4,\na.ts\n".to_vec()
    ]));
    let checker = StreamChecker::with_gateway(
        Arc::new(FailingProbe),
        Arc::clone(&gw) as Arc<dyn ProviderGateway>,
    );
    let mut link = PlayableLink {
        source: "SampleCine".to_owned(),
        url: "https://cdn.example/master.m3u8".to_owned(),
        link_type: "M3U8".to_owned(),
        ..PlayableLink::default()
    };
    assert!(matches!(
        checker.check(&mut link),
        LinkHealth::Working { .. }
    ));
    assert_eq!(
        gw.closed_interceptors.load(Ordering::SeqCst),
        1,
        "probe must close the interceptor immediately after checking"
    );
}

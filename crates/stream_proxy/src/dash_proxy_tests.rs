//! T2 & race tests for MPEG-DASH manifests (static, templated, dynamic live refresh) through
//! `StreamProxy` against a real loopback `FakeOrigin`.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier};
use std::thread;
use std::time::{Duration, Instant};

use crate::fake_origin::{request, Answer, FakeOrigin};
use crate::proxy_test_support::proxy;
use crate::{ManifestHint, StreamSpec};

fn extract_attr(xml: &str, attr: &str) -> String {
    let needle = format!(r#"{attr}=""#);
    xml.split(&needle)
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .expect("expected attribute")
        .to_owned()
}

const STATIC_MPD: &str = r#"<?xml version="1.0"?>
<MPD type="static">
  <Period>
    <AdaptationSet mimeType="video/mp4">
      <SegmentTemplate initialization="$RepresentationID$/init.mp4" media="$RepresentationID$/seg-$Number$.m4s"/>
      <Representation id="v720" bandwidth="2000000"/>
      <Representation id="v1080" bandwidth="5000000"/>
    </AdaptationSet>
  </Period>
</MPD>"#;

fn start_static_dash_origin() -> FakeOrigin {
    FakeOrigin::start(|req| {
        if req.header("x-dash-auth") != Some("ok") {
            return Answer::status(403);
        }
        match req.target.as_str() {
            "/dash/stream.mpd" => Answer::ok(STATIC_MPD),
            "/dash/v1080/init.mp4" => Answer::ok("INIT-1080"),
            "/dash/v1080/seg-1.m4s" => Answer::ok("SEG-1080-1"),
            "/dash/v720/seg-2.m4s" => Answer::ok("SEG-720-2"),
            _ => Answer::status(404),
        }
    })
}

fn assert_body(url: &str, expected: &[u8]) {
    let reply = request("GET", url, &[]).expect("proxied dash resource");
    assert_eq!((reply.status, reply.body.as_slice()), (200, expected));
}

#[test]
fn static_multi_rep_dash_proxies_manifest_init_and_templated_segments_with_headers() {
    let origin = start_static_dash_origin();
    let proxy = proxy();
    let mpd_url = proxy
        .open(&StreamSpec {
            url: origin.url("/dash/stream.mpd"),
            headers: vec![("X-Dash-Auth".to_owned(), "ok".to_owned())],
            manifest_hint: ManifestHint::Dash,
            ..StreamSpec::default()
        })
        .expect("opens");
    assert!(
        mpd_url.ends_with(".mpd"),
        "DASH entry exposes .mpd: {mpd_url}"
    );

    let resp = request("GET", &mpd_url, &[]).expect("mpd");
    assert_eq!(resp.status, 200);
    assert_eq!(resp.header("content-type"), Some("application/dash+xml"));
    assert_eq!(resp.header("cache-control"), Some("no-store"));
    let text = resp.text();
    let init_tpl = extract_attr(&text, "initialization");
    let media_tpl = extract_attr(&text, "media");

    assert_body(
        &init_tpl.replace("$RepresentationID$", "v1080"),
        b"INIT-1080",
    );
    assert_body(
        &media_tpl
            .replace("$RepresentationID$", "v1080")
            .replace("$Number$", "1"),
        b"SEG-1080-1",
    );
    assert_body(
        &media_tpl
            .replace("$RepresentationID$", "v720")
            .replace("$Number$", "2"),
        b"SEG-720-2",
    );
}

fn start_dynamic_dash_origin(version: Arc<AtomicUsize>) -> FakeOrigin {
    FakeOrigin::start(move |req| match req.target.as_str() {
        "/live.mpd" => {
            let v = version.fetch_add(1, Ordering::SeqCst);
            Answer::ok(format!(
                r#"<MPD type="dynamic" publishTime="2026-12-01T00:00:{v:02}Z">
  <Period><AdaptationSet>
    <SegmentTemplate media="chunk-$Number$.m4s" startNumber="{v}"/>
    <Representation id="live" bandwidth="1000000"/>
  </AdaptationSet></Period>
</MPD>"#
            ))
        }
        other if other.starts_with("/chunk-") => Answer::ok(other),
        _ => Answer::status(404),
    })
}

#[test]
fn race_dynamic_mpd_refreshes_while_segments_are_read_concurrently() {
    let version = Arc::new(AtomicUsize::new(1));
    let origin = start_dynamic_dash_origin(Arc::clone(&version));
    let proxy = Arc::new(proxy());
    let mpd_url = proxy
        .open(&StreamSpec {
            url: origin.url("/live.mpd"),
            manifest_hint: ManifestHint::Dash,
            ..StreamSpec::default()
        })
        .expect("opens");
    let first = request("GET", &mpd_url, &[]).expect("first mpd").text();
    let media_tpl = extract_attr(&first, "media");

    let barrier = Arc::new(Barrier::new(6));
    let mut handles = Vec::new();
    for _ in 0..2 {
        handles.push(spawn_mpd_refresher(mpd_url.clone(), Arc::clone(&barrier)));
    }
    for worker in 0..4 {
        handles.push(spawn_segment_reader(
            media_tpl.clone(),
            worker,
            Arc::clone(&barrier),
        ));
    }
    join_within(handles, Duration::from_secs(15));
    assert!(version.load(Ordering::SeqCst) > 10);
}

fn spawn_mpd_refresher(mpd_url: String, barrier: Arc<Barrier>) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        barrier.wait();
        for _ in 0..20 {
            let resp = request("GET", &mpd_url, &[]).expect("mpd refresh");
            assert_eq!(resp.status, 200);
            assert!(resp.text().contains("$Number$"));
        }
    })
}

fn spawn_segment_reader(
    media_tpl: String,
    worker: usize,
    barrier: Arc<Barrier>,
) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        barrier.wait();
        for step in 0..25 {
            let number = worker * 100 + step;
            let url = media_tpl.replace("$Number$", &number.to_string());
            let resp = request("GET", &url, &[]).expect("segment");
            assert_eq!(resp.status, 200);
            assert_eq!(resp.text(), format!("/chunk-{number}.m4s"));
        }
    })
}

fn join_within(handles: Vec<thread::JoinHandle<()>>, limit: Duration) {
    let deadline = Instant::now() + limit;
    for handle in handles {
        while !handle.is_finished() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
        assert!(handle.is_finished(), "DASH race thread timed out");
        handle.join().expect("DASH race thread panicked");
    }
}

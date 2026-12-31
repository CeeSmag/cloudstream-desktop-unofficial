use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use super::*;

static NEXT_DIR: AtomicU64 = AtomicU64::new(1);

fn temp_exchange(label: &str) -> (PathBuf, ExchangeFolders) {
    let seq = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "cs-resolve-exchange-{label}-{}-{seq}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp dir");
    (dir.clone(), dir.into())
}

#[test]
fn parse_resolve_request_reads_valid_fields_and_clamps_timeout() {
    let raw = "id=res-1\nurl=https://embed.example/p\nmethod=GET\nreferer=https://site.example/\n\
               header=X-Test: 42\nheader=: ignored\ninterceptUrl=(?i)\\.m3u8\nadditionalUrl=\\.vtt\n\
               userAgent=MyUA/1\nscript=MQ==\ntimeoutMs=999999\n";
    let req = parse_resolve_request(raw).expect("valid");
    assert_eq!(req.id, "res-1");
    assert_eq!(req.method, "GET");
    assert_eq!(req.referer.as_deref(), Some("https://site.example/"));
    assert_eq!(req.headers, vec![("X-Test".into(), "42".into())]);
    assert_eq!(req.intercept_url, r"(?i)\.m3u8");
    assert_eq!(req.additional_urls, vec![r"\.vtt".to_owned()]);
    assert_eq!(req.user_agent.as_deref(), Some("MyUA/1"));
    assert_eq!(req.script_base64.as_deref(), Some("MQ=="));
    assert_eq!(req.timeout_ms, MAX_RESOLVE_TIMEOUT_MS);
}

#[test]
fn parse_resolve_request_defaults_method_and_clamps_low_timeout_and_additional_cap() {
    let mut raw =
        String::from("id=res-min\nurl=http://embed.example/v\ninterceptUrl=a\ntimeoutMs=50\n");
    for i in 0..40 {
        raw.push_str(&format!("additionalUrl=pat-{i}\n"));
    }
    let req = parse_resolve_request(&raw).expect("valid");
    assert_eq!(req.method, "GET");
    assert_eq!(req.timeout_ms, MIN_TIMEOUT_MS);
    assert_eq!(req.additional_urls.len(), MAX_ADDITIONAL_URLS);

    let default_timeout =
        parse_resolve_request("id=res-def\nurl=https://embed.example/v\ninterceptUrl=a\n")
            .expect("valid");
    assert_eq!(default_timeout.timeout_ms, DEFAULT_TIMEOUT_MS);
}

#[test]
fn parse_resolve_request_rejects_unsafe_ids_and_non_http_schemes() {
    assert_eq!(
        parse_resolve_request("id=../evil\nurl=https://a.example/\ninterceptUrl=a\n"),
        None
    );
    assert_eq!(
        parse_resolve_request("id=ok-1\nurl=file:///etc/passwd\ninterceptUrl=a\n"),
        None
    );
    assert_eq!(
        parse_resolve_request("id=ok-2\nurl=https://user:pass@a.example/\ninterceptUrl=a\n"),
        None
    );
    assert_eq!(
        parse_resolve_request("id=ok-3\nurl=https://a.example/\n"),
        None
    );
}

#[test]
fn pending_and_read_resolve_request_enforce_filename_and_id_match() {
    let (dir, exchange) = temp_exchange("pending");
    let valid = "id=req-1\nurl=https://embed.example/p\ninterceptUrl=\\.m3u8\n";
    std::fs::write(dir.join("resolve-req-1.txt"), valid).expect("write valid");
    std::fs::write(
        dir.join("resolve-mismatch.txt"),
        "id=other-id\nurl=https://embed.example/p\ninterceptUrl=\\.m3u8\n",
    )
    .expect("write mismatch");

    let mut seen = HashSet::new();
    let first = pending_resolves(&exchange, &mut seen);
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].id, "req-1");
    assert!(pending_resolves(&exchange, &mut seen).is_empty());

    assert!(read_resolve_request(&exchange, "req-1").is_some());
    assert_eq!(read_resolve_request(&exchange, "mismatch"), None);
    assert_eq!(read_resolve_request(&exchange, "../escape"), None);
    assert_eq!(read_resolve_request(&exchange, "missing"), None);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn format_resolve_event_covers_intercept_additional_and_sanitization() {
    let req_event = ResolveEvent::Request {
        matched_intercept: true,
        request: MatchedUrl {
            url: "https://cdn.example/master.m3u8".into(),
            method: "GET".into(),
            headers: vec![
                (
                    "Referer".into(),
                    "https://embed.example/\r\ninjected".into(),
                ),
                ("   ".into(), "skip-empty-name".into()),
            ],
        },
    };
    let ev = format_resolve_event(&req_event);
    assert!(ev.contains("kind=request\nmatched=intercept\n"));
    assert!(ev.contains("header=Referer: https://embed.example/  injected\n"));
    assert!(!ev.contains("skip-empty-name"));

    let add_event = ResolveEvent::Request {
        matched_intercept: false,
        request: MatchedUrl {
            url: "https://cdn.example/sub.vtt".into(),
            method: "POST".into(),
            headers: Vec::new(),
        },
    };
    assert!(format_resolve_event(&add_event).contains("matched=additional\nmethod=POST\n"));
}

#[test]
fn write_resolve_event_and_read_resolve_reply_round_trip() {
    let (dir, exchange) = temp_exchange("events");
    let script_event = ResolveEvent::Script {
        value_base64: "aGVsbG8=".into(),
    };
    write_resolve_event(&exchange, "r-1", 0, &script_event).expect("write script event");
    let written = std::fs::read_to_string(dir.join("resolveevent-r-1-0.txt")).expect("read");
    assert_eq!(written, "kind=script\nvalue=aGVsbG8=\n");

    assert_eq!(read_resolve_reply(&exchange, "r-1", 0), None);
    std::fs::write(dir.join("resolvereply-r-1-0.txt"), "action=continue\n").expect("write");
    assert_eq!(
        read_resolve_reply(&exchange, "r-1", 0),
        Some(ResolveReply::Continue)
    );
    std::fs::write(dir.join("resolvereply-r-1-1.txt"), "action=stop\n").expect("write");
    assert_eq!(
        read_resolve_reply(&exchange, "r-1", 1),
        Some(ResolveReply::Stop)
    );
    std::fs::write(dir.join("resolvereply-r-1-2.txt"), "action=bogus\n").expect("write");
    assert_eq!(read_resolve_reply(&exchange, "r-1", 2), None);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn format_and_write_resolve_results_cover_done_gone_and_failed() {
    let (dir, exchange) = temp_exchange("results");

    let done = ResolveOutcome::Done {
        user_agent: Some("UA/1.0".into()),
        fixed: Some(MatchedUrl {
            url: "https://cdn.example/stream.m3u8".into(),
            method: "GET".into(),
            headers: vec![("Origin".into(), "https://embed.example".into())],
        }),
    };
    write_resolve_result(&exchange, "done-1", &done).expect("write done");
    let done_text = std::fs::read_to_string(dir.join("resolveresult-done-1.txt")).expect("read");
    assert!(done_text.contains("ok=true\ngone=false\nuserAgent=UA/1.0\n"));
    assert!(done_text.contains("method=GET\nurl=https://cdn.example/stream.m3u8\n"));
    assert!(done_text.contains("header=Origin: https://embed.example\n"));

    let gone = format_resolve_result(&ResolveOutcome::Gone {
        reason: "WebView2 missing".into(),
    });
    assert_eq!(gone, "ok=false\ngone=true\nreason=WebView2 missing\n");

    let failed = format_resolve_result(&ResolveOutcome::Failed {
        reason: "load error".into(),
        user_agent: Some("UA/2.0".into()),
    });
    assert_eq!(
        failed,
        "ok=false\ngone=false\nreason=load error\nuserAgent=UA/2.0\n"
    );

    let failed_no_ua = format_resolve_result(&ResolveOutcome::Failed {
        reason: "load error".into(),
        user_agent: Some(String::new()),
    });
    assert_eq!(failed_no_ua, "ok=false\ngone=false\nreason=load error\n");

    let _ = std::fs::remove_dir_all(&dir);
}

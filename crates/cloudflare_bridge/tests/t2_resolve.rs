//! T2 tests for silent `WebViewResolver` request forwarding, cancellation, and missing-runtime
//! reporting in `cloudflare_bridge::spawn_watcher`.
#![forbid(unsafe_code)]
#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use cloudflare_bridge::{spawn_watcher, AllowedHosts, CloudflareEvent, HelperLaunch, WatchConfig};

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("cs-t2-resolve-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn fake_helper(dir: &Path) -> HelperLaunch {
    HelperLaunch {
        program: PathBuf::from(env!("CARGO_BIN_EXE_fake_verify_helper")),
        args: vec![
            "--mode".into(),
            "watch".into(),
            "--exchange".into(),
            dir.to_string_lossy().into_owned(),
        ],
    }
}

fn write_resolve_request(dir: &Path, id: &str) {
    let body = format!(
        "id={id}\nurl=https://embed.example/video\nmethod=GET\ninterceptUrl=\\.m3u8\ntimeoutMs=10000\n"
    );
    let tmp = dir.join(format!("resolve-{id}.txt.tmp"));
    let dest = dir.join(format!("resolve-{id}.txt"));
    std::fs::write(&tmp, body).expect("write tmp");
    std::fs::rename(&tmp, &dest).expect("rename resolve request");
}

fn wait_for_file(path: &Path, limit: Duration) -> Option<String> {
    let deadline = Instant::now() + limit;
    while Instant::now() < deadline {
        if let Ok(text) = std::fs::read_to_string(path) {
            return Some(text);
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    None
}

#[test]
fn resolve_request_forwards_silently_without_permission_banner() {
    let dir = folder("silent");
    let watch = spawn_watcher(WatchConfig {
        exchange: dir.clone().into(),
        allowed: AllowedHosts::default(),
        helper: Some(fake_helper(&dir)),
        passes: None,
    });

    write_resolve_request(&dir, "ok-1");
    let result = wait_for_file(&dir.join("resolveresult-ok-1.txt"), Duration::from_secs(5))
        .expect("resolve result written");
    assert!(result.contains("ok=true"), "{result}");
    assert!(
        result.contains("https://cdn.example/master.m3u8"),
        "{result}"
    );
    assert!(
        watch
            .events
            .recv_timeout(Duration::from_millis(300))
            .is_err(),
        "successful resolve must not emit a Cloudflare banner event"
    );

    drop(watch);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn withdrawing_resolve_request_cancels_the_active_helper_job() {
    let dir = folder("cancel");
    let watch = spawn_watcher(WatchConfig {
        exchange: dir.clone().into(),
        allowed: AllowedHosts::default(),
        helper: Some(fake_helper(&dir)),
        passes: None,
    });

    write_resolve_request(&dir, "hold-cancel");
    assert!(
        wait_for_file(
            &dir.join("resolve-hold-cancel.received"),
            Duration::from_secs(5)
        )
        .is_some(),
        "helper received resolve command"
    );
    std::fs::remove_file(dir.join("resolve-hold-cancel.txt")).expect("withdraw resolve file");
    assert!(
        wait_for_file(
            &dir.join("cancel-resolve-hold-cancel.received"),
            Duration::from_secs(5)
        )
        .is_some(),
        "helper received cancel-resolve command after withdrawal"
    );

    drop(watch);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn helper_reporting_gone_surfaces_resolve_runtime_missing_event() {
    let dir = folder("gone");
    let watch = spawn_watcher(WatchConfig {
        exchange: dir.clone().into(),
        allowed: AllowedHosts::default(),
        helper: Some(fake_helper(&dir)),
        passes: None,
    });

    write_resolve_request(&dir, "gone-rt");
    let event = watch
        .events
        .recv_timeout(Duration::from_secs(5))
        .expect("runtime missing event");
    assert!(
        matches!(
            event,
            CloudflareEvent::ResolveRuntimeMissing { ref id, ref reason }
                if id == "gone-rt" && reason.contains("MISSING_RUNTIME")
        ),
        "unexpected event: {event:?}"
    );

    drop(watch);
    let _ = std::fs::remove_dir_all(&dir);
}

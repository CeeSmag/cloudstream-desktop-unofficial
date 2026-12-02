use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use crate::{AllowedHosts, CloudflareEvent, HelperLaunch, VerifyHelper};

use super::super::watch::Watcher;
use super::*;

static NEXT_DIR: AtomicU64 = AtomicU64::new(1);

fn temp_dir(label: &str) -> PathBuf {
    let seq = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "cs-watch-resolves-{label}-{}-{seq}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn sample_request(id: &str) -> ResolveRequest {
    ResolveRequest {
        id: id.into(),
        url: "https://embed.example/v".into(),
        method: "GET".into(),
        referer: None,
        headers: Vec::new(),
        intercept_url: r"\.m3u8".into(),
        additional_urls: Vec::new(),
        user_agent: None,
        script_base64: None,
        timeout_ms: 5_000,
    }
}

#[test]
fn route_resolve_without_helper_writes_gone_and_emits_runtime_missing_without_banner() {
    let dir = temp_dir("nohelper");
    let (tx, rx) = mpsc::channel();
    let mut watcher = Watcher::for_tests(dir.clone(), AllowedHosts::default(), &tx, None);

    watcher.route_resolve(sample_request("r-gone"));

    let result_text =
        std::fs::read_to_string(dir.join("resolveresult-r-gone.txt")).expect("result written");
    assert!(result_text.contains("gone=true"), "{result_text}");
    let event = rx.try_recv().expect("event");
    assert!(matches!(
        event,
        CloudflareEvent::ResolveRuntimeMissing { id, .. } if id == "r-gone"
    ));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn route_resolve_with_unstartable_helper_writes_gone_and_emits_runtime_missing() {
    let dir = temp_dir("badhelper");
    let (tx, rx) = mpsc::channel();
    let (status_tx, _status_rx) = mpsc::channel();
    let helper = VerifyHelper::new(
        HelperLaunch {
            program: dir.join("definitely-missing-helper-bin"),
            args: Vec::new(),
        },
        status_tx,
        Arc::new(AtomicBool::new(false)),
        Arc::new(AtomicUsize::new(0)),
    );
    let mut watcher = Watcher::for_tests(dir.clone(), AllowedHosts::default(), &tx, None);
    watcher.helper = Some(helper);

    watcher.route_resolve(sample_request("r-fail-start"));

    let result_text =
        std::fs::read_to_string(dir.join("resolveresult-r-fail-start.txt")).expect("written");
    assert!(result_text.contains("gone=true"), "{result_text}");
    assert!(matches!(
        rx.try_recv().expect("event"),
        CloudflareEvent::ResolveRuntimeMissing { id, .. } if id == "r-fail-start"
    ));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn finish_resolve_removes_entry_and_emits_only_when_gone() {
    let dir = temp_dir("finish");
    let (tx, rx) = mpsc::channel();
    let mut watcher = Watcher::for_tests(dir.clone(), AllowedHosts::default(), &tx, None);
    let future = Instant::now() + Duration::from_secs(60);

    watcher.resolves.insert(
        "r-ok".into(),
        ActiveResolve {
            pid: 1,
            expires: future,
        },
    );
    watcher.finish_resolve("r-ok".into(), false, None);
    assert!(!watcher.resolves.contains_key("r-ok"));
    assert!(rx.try_recv().is_err());

    watcher.resolves.insert(
        "r-gone".into(),
        ActiveResolve {
            pid: 1,
            expires: future,
        },
    );
    watcher.finish_resolve("r-gone".into(), true, None);
    assert!(!watcher.resolves.contains_key("r-gone"));
    assert!(matches!(
        rx.try_recv().expect("gone event"),
        CloudflareEvent::ResolveRuntimeMissing { id, reason }
            if id == "r-gone" && reason.contains("unavailable")
    ));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn expire_resolves_handles_helper_exit_with_and_without_existing_result() {
    let dir = temp_dir("expire");
    let (tx, _rx) = mpsc::channel();
    let mut watcher = Watcher::for_tests(dir.clone(), AllowedHosts::default(), &tx, None);

    // Helper is None (`current_pid == None != Some(99)`), so both entries see `helper_gone == true`.
    std::fs::write(dir.join("resolve-r-no-result.txt"), "id=r-no-result\n").expect("write");
    std::fs::write(dir.join("resolve-r-has-result.txt"), "id=r-has-result\n").expect("write");
    std::fs::write(
        dir.join("resolveresult-r-has-result.txt"),
        "ok=true\ngone=false\n",
    )
    .expect("write existing result");

    let future = Instant::now() + Duration::from_secs(60);
    watcher.resolves.insert(
        "r-no-result".into(),
        ActiveResolve {
            pid: 99,
            expires: future,
        },
    );
    watcher.resolves.insert(
        "r-has-result".into(),
        ActiveResolve {
            pid: 99,
            expires: future,
        },
    );

    watcher.expire_resolves();

    assert!(watcher.resolves.is_empty());
    let written =
        std::fs::read_to_string(dir.join("resolveresult-r-no-result.txt")).expect("gone written");
    assert!(written.contains("gone=true"));
    let preserved = std::fs::read_to_string(dir.join("resolveresult-r-has-result.txt"))
        .expect("existing preserved");
    assert_eq!(preserved, "ok=true\ngone=false\n");

    let _ = std::fs::remove_dir_all(&dir);
}

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use url::Url;

use crate::resolve_exchange::ResolveRequest;
use crate::wall_clock::FixedClock;
use crate::watch::{spawn_watcher, WatchConfig, Watcher};
use crate::watch_requests::{PendingRequest, RequestStage};
use crate::watch_resolves::ActiveResolve;
use crate::{
    AllowedHosts, CloudflareEvent, CookieExpiry, CookieParts, CookieValue, HelperStatus,
    MemoryPassBook, PassBook, PassCookie, PassParts, RunId, SavedPass, SavedPasses, VerifyRequest,
    PLAYBACK_QUIET_REASON,
};

static NEXT_DIR: AtomicU64 = AtomicU64::new(1);

fn temp_dir(label: &str) -> PathBuf {
    let seq = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "cs-watch-playback-{label}-{}-{seq}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn verify_request(id: &str, host: &str) -> VerifyRequest {
    VerifyRequest {
        id: id.into(),
        host: host.into(),
        url: format!("https://{host}/watch/1"),
        method: "GET".into(),
        standalone: false,
        reason: Default::default(),
    }
}

fn resolve_request(id: &str) -> ResolveRequest {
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

fn saved_passes_for(host: &str) -> SavedPasses {
    let now = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    let book = MemoryPassBook::default();
    let cookie = PassCookie::new(CookieParts {
        name: "cf_clearance".into(),
        value: CookieValue::new("saved-token"),
        domain: host.into(),
        path: "/".into(),
        secure: true,
        http_only: true,
        expires: CookieExpiry::At(now + Duration::from_secs(3600)),
    })
    .expect("cookie");
    let run = RunId::for_run(now, 42);
    let pass = SavedPass::new(PassParts {
        id: crate::PassId::parse("p-saved-1").expect("id"),
        issued_for: Url::parse(&format!("https://{host}/")).expect("url"),
        user_agent: "TestBrowser/1".into(),
        cookies: vec![cookie],
        headers: Vec::new(),
        obtained_at: now,
        run: run.clone(),
    })
    .expect("pass");
    book.save(pass, now).expect("save");
    SavedPasses {
        book: Box::new(book),
        clock: Box::new(FixedClock::at(now)),
        run,
    }
}

#[test]
fn playback_quiet_still_serves_saved_passes_and_defers_new_checks_without_decline_poisoning() {
    let dir = temp_dir("saved-and-defer");
    let (tx, rx) = mpsc::channel();
    let allowed = AllowedHosts::default();
    allowed.allow("saved.example");
    let mut watcher = Watcher::for_tests(
        dir.clone(),
        allowed,
        &tx,
        Some(saved_passes_for("saved.example")),
    );
    watcher.set_playback_quiet(true);

    watcher.route(verify_request("r-saved", "saved.example"));
    let saved_res = std::fs::read_to_string(dir.join("result-r-saved.txt")).expect("saved result");
    assert!(saved_res.starts_with("ok=true\n"), "{saved_res}");
    assert!(saved_res.contains("source=saved\n"), "{saved_res}");

    watcher.route(verify_request("r-new", "fresh.example"));
    let deferred = std::fs::read_to_string(dir.join("result-r-new.txt")).expect("deferred result");
    assert!(deferred.contains("ok=false\n"), "{deferred}");
    assert!(deferred.contains("retry=true\n"), "{deferred}");
    assert!(deferred.contains(PLAYBACK_QUIET_REASON), "{deferred}");
    assert!(rx.try_recv().is_err(), "no banner shown in quiet mode");

    // Leaving quiet mode restores normal permission routing.
    watcher.set_playback_quiet(false);
    watcher.route(verify_request("r-after", "fresh.example"));
    assert!(matches!(
        rx.try_recv().expect("permission event"),
        CloudflareEvent::NeedsPermission { id, .. } if id == "r-after"
    ));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn playback_quiet_finishes_incoming_and_active_resolves_empty_without_runtime_missing() {
    let dir = temp_dir("resolves");
    let (tx, rx) = mpsc::channel();
    let mut watcher = Watcher::for_tests(dir.clone(), AllowedHosts::default(), &tx, None);
    watcher.resolves.insert(
        "res-active".into(),
        ActiveResolve {
            pid: 77,
            expires: Instant::now() + Duration::from_secs(30),
        },
    );

    watcher.set_playback_quiet(true);
    assert!(watcher.resolves.is_empty());
    let cancelled =
        std::fs::read_to_string(dir.join("resolveresult-res-active.txt")).expect("active result");
    assert!(cancelled.contains("ok=true\n"), "{cancelled}");
    assert!(cancelled.contains("gone=false\n"), "{cancelled}");

    watcher.route_resolve(resolve_request("res-new"));
    let incoming =
        std::fs::read_to_string(dir.join("resolveresult-res-new.txt")).expect("new result");
    assert!(incoming.contains("ok=true\n"), "{incoming}");
    assert!(incoming.contains("gone=false\n"), "{incoming}");
    assert!(
        rx.try_recv().is_err(),
        "quiet resolve must not emit ResolveRuntimeMissing"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

fn seed_mixed_checks(watcher: &mut Watcher<'_>) {
    watcher.requests.insert(
        "hidden-perm".into(),
        PendingRequest::new(
            verify_request("hidden-perm", "a.example"),
            RequestStage::Permission,
        ),
    );
    watcher.requests.insert(
        "hidden-auto".into(),
        PendingRequest::new(
            verify_request("hidden-auto", "b.example"),
            RequestStage::Helper(11),
        ),
    );
    watcher.requests.insert(
        "visible-input".into(),
        PendingRequest::new(
            verify_request("visible-input", "c.example"),
            RequestStage::Helper(11),
        ),
    );
    watcher.browser_status(HelperStatus::NeedsInput {
        host: "c.example".into(),
        id: "visible-input".into(),
    });
}

#[test]
fn playback_quiet_withdraws_hidden_checks_but_preserves_interactive_ones() {
    let dir = temp_dir("interactive");
    let (tx, rx) = mpsc::channel();
    let mut watcher = Watcher::for_tests(dir.clone(), AllowedHosts::default(), &tx, None);
    seed_mixed_checks(&mut watcher);
    let _ = rx.try_recv();

    watcher.set_playback_quiet(true);

    assert!(!watcher.requests.contains_key("hidden-perm"));
    let perm_res = std::fs::read_to_string(dir.join("result-hidden-perm.txt")).expect("perm");
    assert!(perm_res.contains("retry=true\n"), "{perm_res}");

    let auto = watcher.requests.get("hidden-auto").expect("withdrawing");
    assert!(matches!(auto.stage, RequestStage::Withdrawing(11)));
    let auto_res = std::fs::read_to_string(dir.join("result-hidden-auto.txt")).expect("auto");
    assert!(auto_res.contains("retry=true\n"), "{auto_res}");

    let visible = watcher.requests.get("visible-input").expect("preserved");
    assert!(matches!(visible.stage, RequestStage::Helper(11)));
    assert!(visible.interactive);
    assert!(!dir.join("result-visible-input.txt").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Every check that ran leaves exactly one line saying how it went, a skipped one too.
#[test]
fn a_skipped_check_is_logged_once() {
    let dir = temp_dir("skipped-log");
    let (tx, _rx) = mpsc::channel();
    let mut watcher = Watcher::for_tests(dir.clone(), AllowedHosts::default(), &tx, None);
    seed_mixed_checks(&mut watcher);
    let ((), logged) = log_capture::captured(|| {
        watcher.dismiss("visible-input");
        // The helper's own report about the check it was told to stop.
        watcher.browser_status(HelperStatus::Failed {
            host: "c.example".into(),
            id: "visible-input".into(),
            reason: "verification was cancelled".into(),
        });
        watcher.dismiss("hidden-perm");
    });
    assert_eq!(logged.text.matches("site check finished").count(), 1);
    assert!(logged.text.contains("skipped"), "{}", logged.text);
    let _ = std::fs::remove_dir_all(&dir);
}

fn toggle_quiet_worker(handle: Arc<Mutex<crate::WatchHandle>>, worker: usize) {
    for step in 0..30 {
        let guard = handle.lock().expect("handle lock");
        guard.set_playback_quiet((step + worker).is_multiple_of(2));
        if step.is_multiple_of(3) {
            guard.park_helper_if_idle();
        }
        drop(guard);
        thread::sleep(Duration::from_millis(2));
    }
    let guard = handle.lock().expect("handle lock");
    guard.set_playback_quiet(true);
    guard.park_helper_if_idle();
}

fn write_resolve_burst(dir: PathBuf, count: usize) {
    for idx in 0..count {
        let id = format!("race-res-{idx}");
        let body = format!(
            "id={id}\nurl=https://embed.example/{idx}\nmethod=GET\ninterceptUrl=\\.m3u8\ntimeoutMs=5000\n"
        );
        let tmp = dir.join(format!("resolve-{id}.tmp"));
        std::fs::write(&tmp, body).expect("write tmp");
        std::fs::rename(&tmp, dir.join(format!("resolve-{id}.txt"))).expect("rename");
        thread::sleep(Duration::from_millis(3));
    }
}

fn wait_for_resolve_answers(dir: &std::path::Path, count: usize) -> usize {
    let deadline = SystemTime::now() + Duration::from_secs(3);
    let mut answered = 0;
    while SystemTime::now() < deadline {
        answered = (0..count)
            .filter(|idx| {
                dir.join(format!("resolveresult-race-res-{idx}.txt"))
                    .is_file()
            })
            .count();
        if answered == count {
            break;
        }
        thread::sleep(Duration::from_millis(25));
    }
    answered
}

#[test]
fn race_concurrent_playback_quiet_toggles_and_arrivals_never_deadlock_or_corrupt() {
    let dir = temp_dir("race");
    let handle = Arc::new(Mutex::new(spawn_watcher(WatchConfig {
        exchange: dir.clone().into(),
        allowed: AllowedHosts::default(),
        helper: None,
        passes: None,
    })));
    let mut threads = Vec::new();
    for worker in 0..3 {
        let shared = Arc::clone(&handle);
        threads.push(thread::spawn(move || toggle_quiet_worker(shared, worker)));
    }
    let writer_dir = dir.clone();
    threads.push(thread::spawn(move || write_resolve_burst(writer_dir, 12)));
    for join in threads {
        join.join().expect("thread");
    }
    assert_eq!(
        wait_for_resolve_answers(&dir, 12),
        12,
        "all concurrent resolves must be answered"
    );
    handle.lock().expect("handle lock").stop();
    let _ = std::fs::remove_dir_all(&dir);
}

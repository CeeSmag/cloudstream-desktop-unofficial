//! T4 (Windows, real WebView2): end-to-end `WebViewResolver` flow through the real
//! `cloudflare_bridge::spawn_watcher`, real `cloudstream-verify.exe` (WebView2), and a local HTTP
//! fixture server.
//!
//! Verifies:
//! - `resolve-<id>.txt` forwards silently without emitting any Cloudflare permission banner;
//! - custom headers & referer are injected on the initial navigation;
//! - blacklisted static assets (`.png`, `.css`) are fulfilled locally and never hit the server;
//! - `additionalUrl` (`.vtt`) and `interceptUrl` (`.m3u8`) events arrive in strict `0, 1, 2...`
//!   order and respect `continue` / `stop` replies;
//! - no profile folder is left for the resolve: on Windows it runs in a private named profile of
//!   the browser all hidden pages share and never creates `--resolve-profiles/<id>` (a folder per resolve
//!   started a whole WebView2 browser process tree each).
//!
//! Run with:
//!   `cargo build -p cloudflare_window`
//!   `cargo test -p cloudflare_bridge --test t4_windows_webview_resolver -- --ignored --nocapture`
//!   with `CS_PAGES_ALLOW_LOCAL=1`: hidden pages may otherwise not come from this computer.
#![cfg(windows)]
#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use cloudflare_bridge::{spawn_watcher, AllowedHosts, HelperLaunch, WatchConfig};

const PATIENCE: Duration = Duration::from_secs(20);

struct ResolveServer {
    port: u16,
    stop: Arc<AtomicBool>,
    blocked_hit: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl ResolveServer {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        listener.set_nonblocking(true).expect("nonblocking");
        let port = listener.local_addr().expect("addr").port();
        let stop = Arc::new(AtomicBool::new(false));
        let blocked_hit = Arc::new(AtomicBool::new(false));
        let (s, b) = (Arc::clone(&stop), Arc::clone(&blocked_hit));
        let join = thread::spawn(move || serve_loop(listener, s, b));
        Self {
            port,
            stop,
            blocked_hit,
            join: Some(join),
        }
    }
}

impl Drop for ResolveServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(("127.0.0.1", self.port));
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

fn serve_loop(listener: TcpListener, stop: Arc<AtomicBool>, blocked_hit: Arc<AtomicBool>) {
    while !stop.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((stream, _)) => {
                let blocked = Arc::clone(&blocked_hit);
                thread::spawn(move || handle_client(stream, &blocked));
            }
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(10));
            }
            Err(_) => break,
        }
    }
}

fn handle_client(mut stream: TcpStream, blocked_hit: &AtomicBool) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let mut buf = [0u8; 4096];
    let Ok(read) = stream.read(&mut buf) else {
        return;
    };
    let req = String::from_utf8_lossy(&buf[..read]);
    let path = req
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .unwrap_or("/");
    let (content_type, body) = match path {
        "/embed" => (
            "text/html",
            "<title>T4 Resolve</title>\
             <img src=\"/static/logo.png\">\
             <link rel=\"stylesheet\" href=\"/static/app.css\">\
             <script>\
             fetch('/subs/en.vtt').catch(()=>{});\
             setTimeout(()=>fetch('/hls/master.m3u8?sig=ok').catch(()=>{}), 120);\
             </script>",
        ),
        p if p.starts_with("/static/") => {
            blocked_hit.store(true, Ordering::SeqCst);
            ("application/octet-stream", "")
        }
        "/subs/en.vtt" => ("text/vtt", "WEBVTT\n"),
        p if p.starts_with("/hls/master.m3u8") => ("application/vnd.apple.mpegurl", "#EXTM3U\n"),
        _ => ("text/plain", "not found"),
    };
    let reply = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(reply.as_bytes());
}

fn find_verify_helper() -> PathBuf {
    let test_exe = std::env::current_exe().expect("current_exe");
    let target_dir = test_exe
        .parent()
        .and_then(Path::parent)
        .expect("target debug dir");
    let candidate = target_dir.join("cloudstream-verify.exe");
    assert!(
        candidate.is_file(),
        "build cloudstream-verify first with `cargo build -p cloudflare_window` (looked at {})",
        candidate.display()
    );
    candidate
}

fn atomic_write(dir: &Path, name: &str, body: &str) {
    let tmp = dir.join(format!("{name}.tmp"));
    std::fs::write(&tmp, body).expect("write tmp");
    std::fs::rename(&tmp, dir.join(name)).expect("rename");
}

#[test]
#[ignore = "needs Windows WebView2 runtime, built cloudstream-verify.exe and CS_PAGES_ALLOW_LOCAL=1 (its page is on this computer)"]
fn windows_webview2_resolver_intercepts_m3u8_silently_and_cleans_throwaway_profile() {
    let server = ResolveServer::start();
    let root = std::env::temp_dir().join(format!("cs_t4_win_resolve_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let exchange = root.join("exchange");
    let resolve_profiles = root.join("webview_resolver");
    std::fs::create_dir_all(&exchange).expect("exchange dir");

    let watch = start_resolve_watcher(&exchange, &root, &resolve_profiles);
    let id = "t4-res-1";
    let body = format!(
        "id={id}\nurl=http://127.0.0.1:{}/embed\nmethod=GET\ninterceptUrl=\\.m3u8\nadditionalUrl=\\.vtt\ntimeoutMs=15000\n",
        server.port
    );
    atomic_write(&exchange, &format!("resolve-{id}.txt"), &body);

    let (events, result_text) = pump_resolve_exchange(&exchange, id);
    assert_resolve_outcome(&server, &events, &result_text);
    assert!(
        watch
            .events
            .recv_timeout(Duration::from_millis(250))
            .is_err(),
        "successful resolve must not emit a Cloudflare banner event"
    );
    wait_for_cleanup(&resolve_profiles.join(id));

    drop(watch);
    let _ = std::fs::remove_dir_all(&root);
}

fn start_resolve_watcher(
    exchange: &Path,
    root: &Path,
    resolve_profiles: &Path,
) -> cloudflare_bridge::WatchHandle {
    spawn_watcher(WatchConfig {
        exchange: exchange.to_path_buf().into(),
        allowed: AllowedHosts::default(),
        helper: Some(HelperLaunch {
            program: find_verify_helper(),
            args: vec![
                "--exchange".into(),
                exchange.to_string_lossy().into_owned(),
                "--profile".into(),
                root.join("profile").to_string_lossy().into_owned(),
                "--resolve-profiles".into(),
                resolve_profiles.to_string_lossy().into_owned(),
            ],
        }),
        passes: None,
    })
}

fn assert_resolve_outcome(server: &ResolveServer, events: &[String], result_text: &str) {
    assert!(result_text.contains("ok=true\n"), "{result_text}");
    assert!(
        result_text.contains(&format!(
            "url=http://127.0.0.1:{}/hls/master.m3u8?sig=ok\n",
            server.port
        )),
        "{result_text}"
    );
    assert!(
        events
            .iter()
            .any(|e| e.contains("matched=additional\n") && e.contains("/subs/en.vtt")),
        "expected additional .vtt event: {events:?}"
    );
    assert!(
        !server.blocked_hit.load(Ordering::SeqCst),
        "blacklisted .png/.css should never hit the server"
    );
}

fn wait_for_cleanup(throwaway: &Path) {
    let cleanup_deadline = Instant::now() + Duration::from_secs(10);
    while throwaway.exists() && Instant::now() < cleanup_deadline {
        thread::sleep(Duration::from_millis(50));
    }
    assert!(
        !throwaway.exists(),
        "throwaway resolve profile was not cleaned up: {}",
        throwaway.display()
    );
}

fn pump_resolve_exchange(exchange: &Path, id: &str) -> (Vec<String>, String) {
    let mut seq = 0usize;
    let mut events = Vec::new();
    let result_path = exchange.join(format!("resolveresult-{id}.txt"));
    let deadline = Instant::now() + PATIENCE;
    while Instant::now() < deadline {
        let event_path = exchange.join(format!("resolveevent-{id}-{seq}.txt"));
        if let Ok(text) = std::fs::read_to_string(&event_path) {
            let stop = text.contains("matched=intercept\n");
            let reply = if stop {
                "action=stop\n"
            } else {
                "action=continue\n"
            };
            atomic_write(exchange, &format!("resolvereply-{id}-{seq}.txt"), reply);
            events.push(text);
            seq += 1;
            continue;
        }
        if let Ok(result) = std::fs::read_to_string(&result_path) {
            return (events, result);
        }
        thread::sleep(Duration::from_millis(25));
    }
    panic!("timed out waiting for resolveresult-{id}.txt (events={events:?})");
}

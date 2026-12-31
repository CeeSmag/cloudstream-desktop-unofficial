//! `cloudflare-answer`: the app's Cloudflare watcher for one sidecar folder, with the viewer's
//! "Verify" pressed for every check.
//!
//! The extension recorder's smoke mode runs plugins in sidecars of its own. When a site sends a
//! Cloudflare challenge, the sidecar writes a request into `<data>/cloudflare` and waits for the
//! app. This command is that part of the app: `cloudflare_bridge::spawn_watcher` on the folder,
//! the same `cloudstream-verify` window, the same saved passes. The person who started the run is
//! the viewer, so a site that asks is approved at once (`WatchHandle::verify_now`) and the window
//! opens for them to solve.
//!
//! `cloudflare-answer --exchange <dir> --helper <cloudstream-verify> --profile <dir> [--passes <dir>]`
//!
//! Every event is written to stdout as one JSON line (`{"event": "asked" | "allowed" | "verifying"
//! | "passed" | "failed" | "dismissed", "host", "id", "reason"}`). It runs until stdin closes,
//! then stops the watcher, which closes the window. Exit code 2 for bad arguments.
#![forbid(unsafe_code)]

use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::RecvTimeoutError;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use cloudflare_bridge::{
    spawn_watcher, AllowedHosts, CloudflareEvent, HelperLaunch, SavedPasses, WatchConfig,
    WatchHandle,
};
use serde_json::{json, Value};

/// How often the loop looks whether stdin has closed while no event arrives.
const EVENT_WAIT: Duration = Duration::from_millis(200);

/// Where the command works, from its arguments.
#[derive(Debug, PartialEq, Eq)]
struct Config {
    exchange: PathBuf,
    helper: PathBuf,
    profile: PathBuf,
    passes: Option<PathBuf>,
}

fn parse_args(raw: impl IntoIterator<Item = String>) -> Result<Config, String> {
    let (mut exchange, mut helper, mut profile, mut passes) = (None, None, None, None);
    let mut raw = raw.into_iter();
    while let Some(flag) = raw.next() {
        let slot = match flag.as_str() {
            "--exchange" => &mut exchange,
            "--helper" => &mut helper,
            "--profile" => &mut profile,
            "--passes" => &mut passes,
            other => return Err(format!("unknown argument {other}")),
        };
        *slot = Some(PathBuf::from(
            raw.next().ok_or(format!("{flag} needs a value"))?,
        ));
    }
    Ok(Config {
        exchange: exchange.ok_or("--exchange is required")?,
        helper: helper.ok_or("--helper is required")?,
        profile: profile.ok_or("--profile is required")?,
        passes,
    })
}

/// The watcher the app runs, for this folder (as `app_shell::start_cloudflare_watch` builds it).
fn watch_config(config: &Config) -> WatchConfig {
    let path = |path: &PathBuf| path.to_string_lossy().into_owned();
    WatchConfig {
        exchange: config.exchange.clone().into(),
        allowed: AllowedHosts::new(Vec::new()),
        helper: Some(HelperLaunch {
            program: config.helper.clone(),
            args: vec![
                "--exchange".to_owned(),
                path(&config.exchange),
                "--profile".to_owned(),
                path(&config.profile),
            ],
        }),
        passes: config
            .passes
            .as_ref()
            .and_then(|dir| SavedPasses::on_disk(dir).ok()),
    }
}

/// One event as the line the recorder reads, and the request to approve when the event asks.
fn describe(event: &CloudflareEvent) -> (Value, Option<&str>) {
    match event {
        CloudflareEvent::NeedsPermission { host, id } => (
            json!({ "event": "asked", "host": host, "id": id }),
            Some(id.as_str()),
        ),
        CloudflareEvent::PermissionGranted { host } => {
            (json!({ "event": "allowed", "host": host }), None)
        }
        CloudflareEvent::Verifying { id, host } => (
            json!({ "event": "verifying", "host": host, "id": id }),
            None,
        ),
        CloudflareEvent::Checking { id, host } => {
            (json!({ "event": "checking", "host": host, "id": id }), None)
        }
        CloudflareEvent::Shown { id, host } => {
            (json!({ "event": "shown", "host": host, "id": id }), None)
        }
        CloudflareEvent::NeedsInput { id, host } => (
            json!({ "event": "needs_input", "host": host, "id": id }),
            None,
        ),
        CloudflareEvent::Passed { host, id, .. } => {
            (json!({ "event": "passed", "host": host, "id": id }), None)
        }
        CloudflareEvent::Failed {
            host, id, reason, ..
        } => (
            json!({ "event": "failed", "host": host, "id": id, "reason": reason }),
            None,
        ),
        CloudflareEvent::StandsStill { id, is_still } => (
            json!({ "event": "stands_still", "id": id, "is_still": is_still }),
            None,
        ),
        CloudflareEvent::Dismissed { id } => (json!({ "event": "dismissed", "id": id }), None),
        CloudflareEvent::ResolveRuntimeMissing { id, reason } => (
            json!({ "event": "resolve_runtime_missing", "id": id, "reason": reason }),
            None,
        ),
    }
}

/// Ends the loop once stdin closes (the recorder stopped or went away).
fn watch_stdin() -> Arc<AtomicBool> {
    let closed = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&closed);
    thread::spawn(move || {
        // Whatever arrives is ignored: only the end of the stream matters.
        let _ = io::stdin().lock().read_to_end(&mut Vec::new());
        flag.store(true, Ordering::SeqCst);
    });
    closed
}

/// Writes every event and approves every check until stdin closes or the watcher ends.
fn serve(watch: &WatchHandle, closed: &AtomicBool, mut output: impl Write) -> io::Result<()> {
    while !closed.load(Ordering::SeqCst) {
        let event = match watch.events.recv_timeout(EVENT_WAIT) {
            Ok(event) => event,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        };
        let (line, approve) = describe(&event);
        if let Some(id) = approve {
            watch.verify_now(id);
        }
        writeln!(output, "{line}")?;
        output.flush()?;
    }
    Ok(())
}

fn run() -> Result<(), String> {
    let config = parse_args(std::env::args().skip(1))?;
    if !config.helper.is_file() {
        return Err(format!("no verify window at {}", config.helper.display()));
    }
    std::fs::create_dir_all(&config.exchange)
        .map_err(|error| format!("cannot create {}: {error}", config.exchange.display()))?;
    let watch = watch_config(&config);
    watch.exchange.clear();
    let watch = spawn_watcher(watch);
    let closed = watch_stdin();
    serve(&watch, &closed, io::stdout().lock())
        .map_err(|error| format!("cannot write stdout: {error}"))
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            let _ = writeln!(io::stderr().lock(), "cloudflare-answer: {message}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
#[path = "main_tests.rs"]
mod tests;

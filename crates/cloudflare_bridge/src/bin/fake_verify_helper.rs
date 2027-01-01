//! Cross-platform scripted verification helper binary for `cloudflare_bridge` T2 tests.
//!
//! Built only when the `test-support` feature is enabled (via `[dev-dependencies]`), never in
//! production builds. Replaces POSIX `sh -c` scripts so T2 watcher, saved-pass, and race tests run
//! identically on Windows and Linux.
#![forbid(unsafe_code)]

use std::fs::{self, OpenOptions};
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use cloudflare_bridge::{PictureHeader, PicturePart};

struct Args {
    mode: String,
    exchange: PathBuf,
    extra: Vec<String>,
}

fn parse_args(mut raw: impl Iterator<Item = String>) -> Option<Args> {
    let (mut mode, mut exchange, mut extra) = (None, None, Vec::new());
    while let Some(arg) = raw.next() {
        match arg.as_str() {
            "--mode" => mode = raw.next(),
            "--exchange" => exchange = raw.next().map(PathBuf::from),
            _ => extra.push(arg),
        }
    }
    Some(Args {
        mode: mode?,
        exchange: exchange?,
        extra,
    })
}

fn atomic_write(dir: &Path, name: &str, content: &str) -> io::Result<()> {
    let tmp = dir.join(format!("{name}.tmp"));
    let dest = dir.join(name);
    fs::write(&tmp, content)?;
    fs::rename(&tmp, &dest)
}

fn send_line(line: &str) {
    let mut out = io::stdout().lock();
    let _ = out.write_all(line.as_bytes());
    let _ = out.flush();
}

/// The pixels of a picture two pixels wide and high. They look like lines of the protocol, which they
/// must never be read as.
const PIXELS: [u8; 12] = *b"\nquit\npassed";

/// Announces a picture of 2x2 pixels and sends `pixels`.
fn send_picture(page: u64, pixels: &[u8]) {
    let part = PicturePart {
        left: 0,
        top: 0,
        width: 2,
        height: 2,
    };
    let Some(header) = PictureHeader::new(page, (2, 2), part) else {
        return;
    };
    let mut bytes = header.to_line().into_bytes();
    bytes.extend_from_slice(pixels);
    bytes.push(b'\n');
    let mut out = io::stdout().lock();
    let _ = out.write_all(&bytes);
    let _ = out.flush();
}

fn pass_payload(domain: &str) -> String {
    let expires = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis())
        .saturating_add(3_600_000);
    let clearance = format!(
        r#"{{"name":"cf_clearance","value":"clear-value","domain":"{domain}","path":"/","secure":true,"http_only":true,"expires_ms":{expires}}}"#
    );
    let session = format!(
        r#"{{"name":"sess","value":"session-value","domain":"{domain}","path":"/","secure":true,"http_only":true}}"#
    );
    format!(r#"{{"user_agent":"Fake/1","cookies":[{clearance},{session}]}}"#)
}

fn run_saved_passes(dir: &Path) -> ExitCode {
    let stdin = io::stdin();
    for line in stdin.lock().lines().map_while(Result::ok) {
        let fields: Vec<&str> = line.split('\t').collect();
        let kind = fields.first().copied().unwrap_or_default();
        if kind == "quit" {
            break;
        }
        let id = fields.get(1).copied().unwrap_or_default();
        if kind == "resolve" {
            // What the page would open with, for the test to read.
            let pass = fields.get(2..).unwrap_or_default().join(" ");
            let _ = atomic_write(dir, &format!("resolve-{id}.received"), &pass);
        }
        if matches!(kind, "verify" | "present") {
            let host = fields.get(2).copied().unwrap_or_default();
            let _ = fs::write(dir.join(format!("{kind}-{id}.received")), "");
            let body = "ok=true\nuserAgent=Fake/1\ncookie=cf_clearance=clear-value\n";
            let _ = atomic_write(dir, &format!("result-{id}.txt"), body);
            let domain = if host.ends_with("solo.test") {
                "www.solo.test"
            } else {
                ".site.test"
            };
            send_line(&format!("passed\t{host}\t{id}\t{}\n", pass_payload(domain)));
        }
    }
    ExitCode::SUCCESS
}

fn publish_watch_result(dir: &Path, id: &str) {
    let body = "ok=true\nuserAgent=Fake\ncookie=cf_clearance=x\n";
    let _ = atomic_write(dir, &format!("result-{id}.txt"), body);
}

fn finish_watch(dir: &Path, host: &str, id: &str) {
    publish_watch_result(dir, id);
    send_line(&format!("passed\t{host}\t{id}\n"));
}

fn handle_watch_verify(dir: &Path, host: &str, id: &str) -> Option<ExitCode> {
    send_line(&format!("open\t{host}\t{id}\n"));
    match id {
        "failed-first" => send_line(&format!("failed\t{host}\t{id}\tfixture failure\n")),
        "refused-first" => send_line(&format!(
            "failed\t{host}\t{id}\t{}\n",
            cloudflare_bridge::CHECK_REFUSED
        )),
        "first" => {}
        // On the card as a picture, with a status before and after it.
        other if other.starts_with("drawn-") => {
            send_line(&format!("shown\t{host}\t{id}\n"));
            send_picture(1, &PIXELS);
            send_line(&format!("stands-still\t{host}\t{id}\t1\n"));
        }
        // Ends in the middle of its second picture.
        other if other.starts_with("cut-") => {
            send_line(&format!("shown\t{host}\t{id}\n"));
            send_picture(1, &PIXELS);
            send_picture(2, b"half");
            return Some(ExitCode::FAILURE);
        }
        other if other.starts_with("app-retry-") || other.starts_with("hold-") => {}
        // On the card until the app closes it (`run_watch`).
        other if other.starts_with("seen-") => send_line(&format!("shown\t{host}\t{id}\n")),
        // On the card, but nothing happens in it until it is loaded again.
        other if other.starts_with("still-") => {
            send_line(&format!("shown\t{host}\t{id}\n"));
            send_line(&format!("stands-still\t{host}\t{id}\t1\n"));
        }
        // Out of sight until the app closes the card, which passes them too; opening it brings up the
        // box of the `box-` ones.
        other if other.starts_with("run-") || other.starts_with("box-") => {
            send_line(&format!("checking\t{host}\t{id}\n"));
        }
        "second" => {
            finish_watch(dir, host, id);
            finish_watch(dir, host, "first");
        }
        "committed" => {
            publish_watch_result(dir, id);
            return Some(ExitCode::FAILURE);
        }
        _ => finish_watch(dir, host, id),
    }
    None
}

fn handle_watch_resolve(dir: &Path, id: &str) {
    let _ = fs::write(dir.join(format!("resolve-{id}.received")), "\n");
    if id.starts_with("gone-") {
        let body = "ok=false\ngone=true\nreason=MISSING_RUNTIME\n";
        let _ = atomic_write(dir, &format!("resolveresult-{id}.txt"), body);
        send_line(&format!("resolved\t{id}\t1\tMISSING_RUNTIME\n"));
        return;
    }
    if id.starts_with("hold-") {
        return;
    }
    let body =
        "ok=true\ngone=false\nuserAgent=Fake/1\nmethod=GET\nurl=https://cdn.example/master.m3u8\n";
    let _ = atomic_write(dir, &format!("resolveresult-{id}.txt"), body);
    send_line(&format!("resolved\t{id}\t0\n"));
}

/// Notes the card in the order the commands came, and passes the held checks once it closes.
fn handle_watch_card(dir: &Path, line: &str, seen: &mut Vec<(String, String)>) {
    note_command(dir, line);
    if line.starts_with("card\t0\t") {
        for (host, id) in seen.drain(..) {
            finish_watch(dir, &host, &id);
        }
        return;
    }
    for (host, id) in seen.iter().filter(|(_, id)| id.starts_with("box-")) {
        send_line(&format!("needs-input\t{host}\t{id}\n"));
    }
}

fn note_command(dir: &Path, line: &str) {
    let log = OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("commands.log"));
    if let Ok(mut file) = log {
        let _ = file.write_all(format!("{line}\n").as_bytes());
    }
}

fn run_watch(dir: &Path) -> ExitCode {
    let mut seen = Vec::new();
    let stdin = io::stdin();
    for line in stdin.lock().lines().map_while(Result::ok) {
        let fields: Vec<&str> = line.split('\t').collect();
        let kind = fields.first().copied().unwrap_or_default();
        let id = fields.get(1).copied().unwrap_or_default();
        let host = fields.get(2).copied().unwrap_or_default();
        let url = fields.get(3).copied().unwrap_or_default();
        match kind {
            "quit" => break,
            "activate" | "show" => {}
            "card" => handle_watch_card(dir, &line, &mut seen),
            "log" | "input" => note_command(dir, &line),
            "load-again" => send_line(&format!("stands-still\tsite.test\t{id}\t0\n")),
            "cancel" => {
                let _ = fs::write(dir.join(format!("cancel-{id}.received")), "\n");
                let held = seen.iter().position(|(_, held)| held == id);
                let host = held.map_or_else(|| "site.test".to_owned(), |at| seen.remove(at).0);
                send_line(&format!("failed\t{host}\t{id}\tcancelled\n"));
            }
            "resolve" => handle_watch_resolve(dir, id),
            "cancel-resolve" => {
                let _ = fs::write(dir.join(format!("cancel-resolve-{id}.received")), "\n");
                send_line(&format!("resolved\t{id}\t0\tcancelled\n"));
            }
            "verify" | "present" => {
                let _ = fs::write(
                    dir.join(format!("{kind}-{id}.received")),
                    format!("{url}\n"),
                );
                note_command(dir, &format!("{kind}\t{id}"));
                if ["seen-", "run-", "box-"]
                    .iter()
                    .any(|kind| id.starts_with(kind))
                {
                    seen.push((host.to_owned(), id.to_owned()));
                }
                if let Some(code) = handle_watch_verify(dir, host, id) {
                    return code;
                }
            }
            _ => {}
        }
    }
    ExitCode::SUCCESS
}

fn run_record_args(dir: &Path, extra: &[String]) -> ExitCode {
    let _ = atomic_write(dir, "args.txt", &format!("{}\n", extra.join(" ")));
    let stdin = io::stdin();
    for line in stdin.lock().lines().map_while(Result::ok) {
        if line.split('\t').next() == Some("quit") {
            break;
        }
    }
    ExitCode::SUCCESS
}

fn spawn_beater(dir: PathBuf, host: String, stop: Arc<AtomicBool>) -> JoinHandle<()> {
    thread::spawn(move || {
        while !stop.load(Ordering::Relaxed) {
            send_line(&format!("fetched\t{host}\tf-1\n"));
            if let Ok(mut file) = OpenOptions::new()
                .create(true)
                .append(true)
                .open(dir.join("beats.txt"))
            {
                let _ = file.write_all(b"beat\n");
            }
            thread::sleep(Duration::from_millis(200));
        }
    })
}

fn run_fetch_beats(dir: &Path) -> ExitCode {
    let stop = Arc::new(AtomicBool::new(false));
    let mut beaters = Vec::new();
    let stdin = io::stdin();
    for line in stdin.lock().lines().map_while(Result::ok) {
        let fields: Vec<&str> = line.split('\t').collect();
        let kind = fields.first().copied().unwrap_or_default();
        if kind == "quit" {
            break;
        }
        if matches!(kind, "verify" | "present") {
            let id = fields.get(1).copied().unwrap_or_default();
            let host = fields.get(2).copied().unwrap_or_default();
            finish_watch(dir, host, id);
            beaters.push(spawn_beater(
                dir.to_path_buf(),
                host.to_owned(),
                Arc::clone(&stop),
            ));
        }
    }
    stop.store(true, Ordering::Relaxed);
    for beater in beaters {
        let _ = beater.join();
    }
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    let Some(args) = parse_args(std::env::args().skip(1)) else {
        return ExitCode::FAILURE;
    };
    match args.mode.as_str() {
        "saved-passes" => run_saved_passes(&args.exchange),
        "watch" => run_watch(&args.exchange),
        "record-args" => run_record_args(&args.exchange, &args.extra),
        "fetch-beats" => run_fetch_beats(&args.exchange),
        _ => ExitCode::FAILURE,
    }
}

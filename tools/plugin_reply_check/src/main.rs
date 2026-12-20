//! `plugin-reply-check`: the app's own reading of plugin replies and its stream check, for tools.
//!
//! `tools/extension_recorder` (smoke mode) drives plugins in a sidecar itself; this command tells it
//! whether the app could read each reply and whether the app would find the streams playable, with
//! the same code the app runs (nothing is reimplemented in the tool).
//!
//! One JSON request per line on stdin, one JSON answer per line on stdout, until stdin closes:
//! - `{"decode": "<sidecar method>", "result": <the reply's result>}` →
//!   `{"ok": true, "summary": {...}}` or `{"ok": false, "reason": "<why the app cannot read it>"}`
//!   (`extension_runtime::check_reply`, the types `RpcProviderGateway` decodes into).
//! - `{"check": [<links as the sidecar sends them>], "best": 3}` → the links the player can open,
//!   best first (`playable_links_best_first`), and the best `best` of them probed like the app
//!   probes before playing (`StreamChecker` over `UreqProbe`):
//!   `{"ok": true, "playable": n, "checked": [{"host", "quality", "type", "working", "detail"}]}`.
//!   Hosts are redacted (`core_model::redact_url`); no stream address is ever written.
//!
//! A line that is not such a request is answered with `{"ok": false, "reason": ...}`.

#![forbid(unsafe_code)]

use std::io::{self, BufRead, Write};
use std::process::ExitCode;
use std::sync::Arc;

use app_services::{playable_links_best_first, LinkHealth, StreamChecker};
use core_model::{redact_url, PlayableLink};
use extension_repo::{HttpProbe, UreqProbe};
use serde_json::{json, Value};

/// Links probed when the request does not say.
const DEFAULT_BEST: usize = 3;

fn answer(request: Value, checker: &StreamChecker) -> Value {
    if let Some(method) = request.get("decode").and_then(Value::as_str) {
        let reply = request.get("result").cloned().unwrap_or(Value::Null);
        return match extension_runtime::check_reply(method, reply) {
            Ok(summary) => json!({ "ok": true, "summary": summary }),
            Err(reason) => json!({ "ok": false, "reason": reason }),
        };
    }
    if let Some(links) = request.get("check") {
        let best = request
            .get("best")
            .and_then(Value::as_u64)
            .and_then(|best| usize::try_from(best).ok())
            .unwrap_or(DEFAULT_BEST);
        return check(links.clone(), best, checker);
    }
    json!({ "ok": false, "reason": "expected a \"decode\" or a \"check\" request" })
}

fn check(links: Value, best: usize, checker: &StreamChecker) -> Value {
    let links: Vec<PlayableLink> = match serde_json::from_value(links) {
        Ok(links) => links,
        Err(error) => return json!({ "ok": false, "reason": error.to_string() }),
    };
    let playable = playable_links_best_first(links);
    let playable_count = playable.len();
    let checked: Vec<Value> = playable
        .into_iter()
        .take(best)
        .map(|mut link| {
            let health = checker.check(&mut link);
            describe(&link, &health)
        })
        .collect();
    json!({ "ok": true, "playable": playable_count, "checked": checked })
}

fn describe(link: &PlayableLink, health: &LinkHealth) -> Value {
    let (working, detail) = match health {
        LinkHealth::Working { size_bytes, .. } => (
            true,
            size_bytes.map_or_else(
                || "working".to_owned(),
                |size| format!("working, {size} bytes"),
            ),
        ),
        LinkHealth::Broken(reason) => (false, reason.clone()),
    };
    json!({
        "host": redact_url(&link.url), "source": link.source, "quality": link.quality,
        "type": link.link_type, "working": working, "detail": detail,
    })
}

fn serve(input: impl BufRead, mut output: impl Write, probe: Arc<dyn HttpProbe>) -> io::Result<()> {
    let checker = StreamChecker::new(probe);
    for line in input.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(request) => answer(request, &checker),
            Err(error) => json!({ "ok": false, "reason": format!("not JSON: {error}") }),
        };
        writeln!(output, "{reply}")?;
        output.flush()?;
    }
    Ok(())
}

fn main() -> ExitCode {
    let stdin = io::stdin();
    match serve(
        stdin.lock(),
        io::stdout().lock(),
        Arc::new(UreqProbe::default()),
    ) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let _ = writeln!(io::stderr().lock(), "plugin-reply-check: {error}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
#[path = "main_tests.rs"]
mod tests;

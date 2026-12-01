//! Test double for the JVM sidecar: speaks the same JSON-lines protocol with scripted behavior,
//! and like the real sidecar runs each request on its own thread, answering in the order calls
//! finish. Methods: `ping`, `echo` (returns params), `fail` (error reply), `noise` (junk line then
//! reply), `hang` (this call never replies), `sleep` (`{"ms", "value"}`: replies `value` after
//! `ms`), `busy` (answered `Busy`), `freeze` (the whole process stops reading and answering for a
//! minute: a stuck JVM), `crash` (exits), `reply_then_die` (replies then exits), `handled` (how many
//! requests this process has seen), `cancel_call` / `cancelled` (the ids the app gave up on), and
//! the streaming link search (`start_link_search` with data `"<count>,<gap ms>,<tail ms>"`,
//! `poll_link_search`, `cancel_link_search`, `search_stats`).
#![forbid(unsafe_code)]

use std::io::{BufRead, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use extension_runtime::fake_link_search::{FakeLinkSearches, SearchScript};
use serde_json::{json, Value};

/// Reads a top-level field, yielding `null` when absent.
fn field(request: &Value, name: &str) -> Value {
    request.get(name).cloned().unwrap_or(Value::Null)
}

fn reply_for(method: &str, id: &Value, params: &Value, handled: u64) -> Option<Value> {
    match method {
        "handled" => Some(json!({"id": id, "result": handled})),
        "ping" => Some(json!({"id": id, "result": "pong"})),
        "set_debug_logging" => Some(json!({"id": id, "result": params.get("enabled")})),
        "echo" => Some(json!({"id": id, "result": params})),
        "fail" => Some(json!({"id": id, "error": {"type": "TestFailure", "message": "scripted"}})),
        "busy" => Some(json!({"id": id, "error": {"type": "Busy", "message": "too many calls"}})),
        "sleep" => {
            let ms = params.get("ms").and_then(Value::as_u64).unwrap_or_default();
            std::thread::sleep(Duration::from_millis(ms));
            Some(json!({"id": id, "result": params.get("value")}))
        }
        _ => plugin_reply(method, id, params),
    }
}

/// The plugin calls: a plugin `<dir>/<Name>.cs3` registers one provider called `Name`, and a
/// search answers with this process's id, so a test can tell a restarted worker from the old one.
fn plugin_reply(method: &str, id: &Value, params: &Value) -> Option<Value> {
    let text = |name: &str| params.get(name).and_then(Value::as_str).unwrap_or_default();
    match method {
        "load_extension" => {
            let provider = std::path::Path::new(text("path"))
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_default();
            Some(json!({"id": id, "result": [{"name": provider}]}))
        }
        "unload_extension" => Some(json!({"id": id, "result": null})),
        "search" => {
            let name = format!("{}:{}", std::process::id(), text("query"));
            Some(json!({"id": id, "result": {"items": [{"name": name, "url": "u"}]}}))
        }
        _ => None,
    }
}

/// The streaming link search methods, answered like the real sidecar answers them.
fn search_reply(
    method: &str,
    id: &Value,
    params: &Value,
    searches: &FakeLinkSearches,
) -> Option<Value> {
    let text = |name: &str| {
        params
            .get(name)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    let number = |name: &str| params.get(name).and_then(Value::as_u64).unwrap_or_default();
    match method {
        "start_link_search" => Some(json!({"id": id, "result": searches.start(&text("data"))})),
        "poll_link_search" => {
            let polled = searches.poll(
                &text("id"),
                core_model::LinkSearchCursor {
                    links: usize::try_from(number("fromLink")).unwrap_or(0),
                    subtitles: usize::try_from(number("fromSubtitle")).unwrap_or(0),
                },
                std::time::Duration::from_millis(number("waitMs")),
            );
            Some(match polled {
                Ok(update) => json!({"id": id, "result": update}),
                Err(message) => {
                    json!({"id": id, "error": {"type": "IllegalStateException", "message": message}})
                }
            })
        }
        "cancel_link_search" => {
            searches.cancel(&text("id"));
            Some(json!({"id": id, "result": null}))
        }
        "search_stats" => {
            let stats = searches.stats();
            Some(json!({"id": id, "result": {
                "started": stats.started, "cancelled": stats.cancelled, "active": stats.active
            }}))
        }
        _ => None,
    }
}

/// Scripted process exits and noise; returns `true` when the match arm already wrote.
fn special_method(method: &str, request: &Value, out: &mut impl Write) -> bool {
    match method {
        "crash" => std::process::exit(3),
        "reply_then_die" => {
            let _ = writeln!(
                out,
                "{}",
                json!({"id": field(request, "id"), "result": "bye"})
            );
            let _ = out.flush();
            std::process::exit(0);
        }
        "noise" => {
            let _ = writeln!(out, "[main] INFO this is not json");
            let _ = writeln!(
                out,
                "{}",
                json!({"id": field(request, "id"), "result": "after-noise"})
            );
            true
        }
        _ => false,
    }
}

/// What every request thread of this process shares.
struct Shared {
    searches: FakeLinkSearches,
    out: Mutex<std::io::Stdout>,
    handled: AtomicU64,
    cancelled: Mutex<Vec<Value>>,
}

impl Shared {
    fn write(&self, reply: &Value) {
        let mut out = self.out.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = writeln!(out, "{reply}");
        let _ = out.flush();
    }

    /// `cancel_call` and `cancelled`: the ids the app gave up on, in order.
    fn cancel_reply(&self, method: &str, id: &Value, params: &Value) -> Option<Value> {
        let mut cancelled = self
            .cancelled
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        match method {
            "cancel_call" => {
                cancelled.push(field(params, "id"));
                Some(json!({"id": id, "result": null}))
            }
            "cancelled" => Some(json!({"id": id, "result": *cancelled})),
            _ => None,
        }
    }
}

/// Answers one request on its own thread, as the real sidecar's call threads do.
fn answer(shared: &Shared, request: &Value, handled: u64) {
    let method = field(request, "method")
        .as_str()
        .unwrap_or_default()
        .to_owned();
    if method == "hang" {
        std::thread::sleep(Duration::from_secs(60));
        return;
    }
    let mut out = shared.out.lock().unwrap_or_else(PoisonError::into_inner);
    if special_method(&method, request, &mut *out) {
        let _ = out.flush();
        return;
    }
    drop(out);
    let (id, params) = (field(request, "id"), field(request, "params"));
    let reply = shared
        .cancel_reply(&method, &id, &params)
        .or_else(|| search_reply(&method, &id, &params, &shared.searches))
        .or_else(|| reply_for(&method, &id, &params, handled));
    if let Some(reply) = reply {
        shared.write(&reply);
    }
}

fn main() {
    let shared = Arc::new(Shared {
        searches: FakeLinkSearches::new(SearchScript::from_data),
        out: Mutex::new(std::io::stdout()),
        handled: AtomicU64::new(0),
        cancelled: Mutex::new(Vec::new()),
    });
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let Ok(request) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let handled = shared.handled.fetch_add(1, Ordering::SeqCst) + 1;
        if field(&request, "method") == json!("freeze") {
            std::thread::sleep(Duration::from_secs(60));
            continue;
        }
        let shared = Arc::clone(&shared);
        std::thread::spawn(move || answer(&shared, &request, handled));
    }
}

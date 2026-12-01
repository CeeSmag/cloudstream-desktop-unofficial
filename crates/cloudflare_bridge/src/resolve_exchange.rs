//! Atomic file exchange for desktop `WebViewResolver` requests (`resolve-<id>.txt`,
//! `resolveevent-<id>-<n>.txt`, `resolvereply-<id>-<n>.txt`, `resolveresult-<id>.txt`).
//!
//! Plain `key=value` text matching `exchange.rs` and `fetch_exchange.rs`.

use std::collections::HashSet;
use std::io;
use std::path::Path;

use url::Url;

use crate::exchange::{fresh_files, write_named};

/// Minimum allowed resolve timeout (ms).
const MIN_TIMEOUT_MS: u64 = 1_000;
/// Maximum allowed resolve timeout (ms) accepted from a plugin.
pub const MAX_RESOLVE_TIMEOUT_MS: u64 = 120_000;
/// Default resolve timeout (ms), matching Android `WebViewResolver.DEFAULT_TIMEOUT`.
const DEFAULT_TIMEOUT_MS: u64 = 60_000;
/// Cap on additional URL regexes per resolve request.
const MAX_ADDITIONAL_URLS: usize = 32;

/// One `WebViewResolver` request written by the sidecar (`resolve-<id>.txt`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolveRequest {
    /// Safe request identifier (letters, digits, `-`, up to 64 chars).
    pub id: String,
    /// Initial `http` or `https` URL to load in the hidden isolated window.
    pub url: String,
    /// Initial HTTP method (usually `GET`).
    pub method: String,
    /// Optional `Referer` header.
    pub referer: Option<String>,
    /// Extra initial request headers.
    pub headers: Vec<(String, String)>,
    /// Regex pattern that stops the resolve when matched.
    pub intercept_url: String,
    /// Additional regex patterns whose matching requests are streamed back as events.
    pub additional_urls: Vec<String>,
    /// Optional custom `User-Agent`; `None` uses the browser default.
    pub user_agent: Option<String>,
    /// Optional custom JS snippet (UTF-8 encoded as Base64) to evaluate on observed requests.
    pub script_base64: Option<String>,
    /// Timeout requested by the plugin, clamped to `1_000..=120_000` ms.
    pub timeout_ms: u64,
}

/// One matched request reported to the sidecar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchedUrl {
    /// Matched `http` or `https` URL.
    pub url: String,
    /// HTTP method (`GET`, `POST`, ...).
    pub method: String,
    /// Observed request headers.
    pub headers: Vec<(String, String)>,
}

/// One ordered event written to `resolveevent-<id>-<n>.txt` by the verify helper.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolveEvent {
    /// A request matched either `interceptUrl` or one of `additionalUrls`.
    Request {
        /// `true` when matched by `interceptUrl`; `false` for `additionalUrls`.
        matched_intercept: bool,
        /// Matched request details.
        request: MatchedUrl,
    },
    /// Output of evaluating the custom `script` (UTF-8 encoded as Base64).
    Script {
        /// Base64-encoded UTF-8 result string.
        value_base64: String,
    },
}

/// Reply written by the sidecar to `resolvereply-<id>-<n>.txt` after running its callback.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolveReply {
    /// Keep the resolver window open for more events.
    Continue,
    /// Callback returned `true` (or `interceptUrl` matched): destroy the window immediately.
    Stop,
}

/// Terminal outcome written to `resolveresult-<id>.txt`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolveOutcome {
    /// Resolve finished (matched, stopped early, or timed out cleanly).
    Done {
        /// Browser's effective `User-Agent` (updates `WebViewResolver.webViewUserAgent`).
        user_agent: Option<String>,
        /// Matched `interceptUrl` request if not already delivered as an event.
        fixed: Option<MatchedUrl>,
    },
    /// The browser runtime or helper is unavailable (`gone=true`).
    Gone {
        /// Human-readable reason (e.g. WebView2 missing).
        reason: String,
    },
    /// Resolve failed for another reason (bad page, load failure).
    Failed {
        /// Human-readable reason.
        reason: String,
        /// Observed browser `User-Agent`, if available.
        user_agent: Option<String>,
    },
}

/// Reads a `resolve-<id>.txt` file; `None` if malformed, missing required fields, or unsafe.
pub fn parse_resolve_request(text: &str) -> Option<ResolveRequest> {
    let one = |key: &str| {
        text.lines()
            .find_map(|line| line.strip_prefix(key))
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
    };
    let id = one("id=")?;
    let url = one("url=")?;
    let intercept_url = one("interceptUrl=")?;
    if !is_safe_id(&id) || !is_http_url(&url) {
        return None;
    }
    let method = one("method=").unwrap_or_else(|| "GET".to_owned());
    let timeout_ms = one("timeoutMs=")
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(DEFAULT_TIMEOUT_MS)
        .clamp(MIN_TIMEOUT_MS, MAX_RESOLVE_TIMEOUT_MS);
    let additional_urls = text
        .lines()
        .filter_map(|line| line.strip_prefix("additionalUrl="))
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
        .take(MAX_ADDITIONAL_URLS)
        .collect();
    Some(ResolveRequest {
        id,
        url,
        method,
        referer: one("referer="),
        headers: parse_headers(text),
        intercept_url,
        additional_urls,
        user_agent: one("userAgent="),
        script_base64: one("script="),
        timeout_ms,
    })
}

/// Reads new, unexpired `resolve-*.txt` files in `dir`, remembering seen request ids in `seen`.
pub fn pending_resolves(dir: &Path, seen: &mut HashSet<String>) -> Vec<ResolveRequest> {
    fresh_files(dir, "resolve-")
        .into_iter()
        .filter_map(|(text, file)| {
            parse_resolve_request(&text)
                .filter(|request| file == format!("resolve-{}.txt", request.id))
        })
        .filter(|request| seen.insert(request.id.clone()))
        .collect()
}

/// Loads one `resolve-<id>.txt` file by id (used by `cloudstream-verify` when commanded).
pub fn read_resolve_request(dir: &Path, id: &str) -> Option<ResolveRequest> {
    if !is_safe_id(id) {
        return None;
    }
    let text = std::fs::read_to_string(dir.join(format!("resolve-{id}.txt"))).ok()?;
    let request = parse_resolve_request(&text)?;
    (request.id == id).then_some(request)
}

/// Formats `resolveevent-<id>-<n>.txt`.
pub fn format_resolve_event(event: &ResolveEvent) -> String {
    match event {
        ResolveEvent::Request {
            matched_intercept,
            request,
        } => {
            let matched = if *matched_intercept {
                "intercept"
            } else {
                "additional"
            };
            let mut text = format!(
                "kind=request\nmatched={matched}\nmethod={}\nurl={}\n",
                clean_line(&request.method),
                clean_line(&request.url),
            );
            append_headers(&mut text, &request.headers);
            text
        }
        ResolveEvent::Script { value_base64 } => {
            format!("kind=script\nvalue={}\n", clean_line(value_base64))
        }
    }
}

/// Atomically writes `resolveevent-<id>-<seq>.txt`.
pub fn write_resolve_event(
    dir: &Path,
    id: &str,
    seq: usize,
    event: &ResolveEvent,
) -> io::Result<()> {
    write_named(
        dir,
        &format!("resolveevent-{id}-{seq}"),
        &format_resolve_event(event),
    )
    .map(|_| ())
}

/// Reads `resolvereply-<id>-<seq>.txt` if present; `None` if not written yet.
pub fn read_resolve_reply(dir: &Path, id: &str, seq: usize) -> Option<ResolveReply> {
    let text = std::fs::read_to_string(dir.join(format!("resolvereply-{id}-{seq}.txt"))).ok()?;
    let action = text
        .lines()
        .find_map(|line| line.strip_prefix("action="))?
        .trim();
    match action {
        "stop" => Some(ResolveReply::Stop),
        "continue" => Some(ResolveReply::Continue),
        _ => None,
    }
}

/// Formats `resolveresult-<id>.txt`.
pub fn format_resolve_result(outcome: &ResolveOutcome) -> String {
    match outcome {
        ResolveOutcome::Done { user_agent, fixed } => {
            let mut text = String::from("ok=true\ngone=false\n");
            if let Some(ua) = user_agent.as_deref().filter(|s| !s.is_empty()) {
                text.push_str(&format!("userAgent={}\n", clean_line(ua)));
            }
            if let Some(matched) = fixed {
                text.push_str(&format!(
                    "method={}\nurl={}\n",
                    clean_line(&matched.method),
                    clean_line(&matched.url),
                ));
                append_headers(&mut text, &matched.headers);
            }
            text
        }
        ResolveOutcome::Gone { reason } => {
            format!("ok=false\ngone=true\nreason={}\n", clean_line(reason))
        }
        ResolveOutcome::Failed { reason, user_agent } => {
            let mut text = format!("ok=false\ngone=false\nreason={}\n", clean_line(reason));
            if let Some(ua) = user_agent.as_deref().filter(|s| !s.is_empty()) {
                text.push_str(&format!("userAgent={}\n", clean_line(ua)));
            }
            text
        }
    }
}

/// Atomically writes `resolveresult-<id>.txt`.
pub fn write_resolve_result(dir: &Path, id: &str, outcome: &ResolveOutcome) -> io::Result<()> {
    write_named(
        dir,
        &format!("resolveresult-{id}"),
        &format_resolve_result(outcome),
    )
    .map(|_| ())
}

fn parse_headers(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|line| line.strip_prefix("header="))
        .filter_map(|pair| pair.split_once(':'))
        .map(|(name, value)| (name.trim().to_owned(), value.trim().to_owned()))
        .filter(|(name, _)| !name.is_empty())
        .collect()
}

fn append_headers(text: &mut String, headers: &[(String, String)]) {
    for (name, value) in headers {
        if !name.trim().is_empty() {
            text.push_str(&format!(
                "header={}: {}\n",
                clean_line(name),
                clean_line(value)
            ));
        }
    }
}

fn clean_line(raw: &str) -> String {
    raw.replace(['\r', '\n'], " ")
}

fn is_safe_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

fn is_http_url(raw: &str) -> bool {
    Url::parse(raw).is_ok_and(|url| {
        matches!(url.scheme(), "http" | "https")
            && url.username().is_empty()
            && url.password().is_none()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_resolve_request_reads_valid_fields_and_clamps_timeout() {
        let raw =
            "id=res-1\nurl=https://embed.example/p\nmethod=GET\nreferer=https://site.example/\n\
                   header=X-Test: 42\ninterceptUrl=(?i)\\.m3u8\nadditionalUrl=\\.vtt\n\
                   userAgent=MyUA/1\nscript=MQ==\ntimeoutMs=999999\n";
        let req = parse_resolve_request(raw).expect("valid");
        assert_eq!(req.id, "res-1");
        assert_eq!(req.referer.as_deref(), Some("https://site.example/"));
        assert_eq!(req.headers, vec![("X-Test".into(), "42".into())]);
        assert_eq!(req.intercept_url, r"(?i)\.m3u8");
        assert_eq!(req.additional_urls, vec![r"\.vtt".to_owned()]);
        assert_eq!(req.user_agent.as_deref(), Some("MyUA/1"));
        assert_eq!(req.script_base64.as_deref(), Some("MQ=="));
        assert_eq!(req.timeout_ms, MAX_RESOLVE_TIMEOUT_MS);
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
    }

    #[test]
    fn format_resolve_event_and_result_round_trip() {
        let ev = format_resolve_event(&ResolveEvent::Request {
            matched_intercept: true,
            request: MatchedUrl {
                url: "https://cdn.example/master.m3u8".into(),
                method: "GET".into(),
                headers: vec![("Referer".into(), "https://embed.example/".into())],
            },
        });
        assert!(ev.contains("kind=request\nmatched=intercept\n"));
        assert!(ev.contains("header=Referer: https://embed.example/\n"));

        let gone = format_resolve_result(&ResolveOutcome::Gone {
            reason: "WebView2 missing".into(),
        });
        assert_eq!(gone, "ok=false\ngone=true\nreason=WebView2 missing\n");
    }
}

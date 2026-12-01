//! URL classification and resource blacklist for `WebViewResolver`.
//!
//! Mirrors official `WebViewResolver.android.kt`:
//! - `interceptUrl` and `additionalUrls` regexes are ALWAYS evaluated BEFORE the blacklist, so a
//!   plugin resolving `.mp4`, `.ts`, or `.vtt` still intercepts them.
//! - Non-matching blacklisted static assets (images, fonts, CSS, media segments, `wss://`,
//!   `/favicon.ico`) are fulfilled/blocked without hitting the network.

use regex::{Regex, RegexBuilder};
use url::Url;

/// Maximum compiled regex size to keep untrusted plugin patterns bounded in memory.
const REGEX_SIZE_LIMIT: usize = 256 * 1024;

/// Path substrings blocked unless matched by `interceptUrl` or `additionalUrls` (ported verbatim
/// from `WebViewResolver.android.kt:177-206`).
const BLACKLISTED_PATH_PARTS: &[&str] = &[
    ".jpg", ".png", ".webp", ".mpg", ".mpeg", ".jpeg", ".webm", ".mp4", ".mp3", ".gifv", ".flv",
    ".asf", ".mov", ".mng", ".mkv", ".ogg", ".avi", ".wav", ".woff2", ".woff", ".ttf", ".css",
    ".vtt", ".srt", ".ts", ".gif",
];

/// Outcome of inspecting one sub-request or navigation URL during a `WebViewResolver` run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UrlDisposition {
    /// Matched `interceptUrl`: report as the fixed match and finish the resolve.
    Intercept,
    /// Matched one of `additionalUrls`: report to `requestCallBack` (may stop or continue).
    Additional,
    /// Blacklisted static asset that did not match any target pattern: drop without fetching.
    Block,
    /// Ordinary page/script/API request: let the browser fetch it.
    Allow,
}

/// Compiled `interceptUrl` + `additionalUrls` matcher for one `WebViewResolver` request.
#[derive(Debug, Clone)]
pub struct ResolveMatcher {
    intercept: Regex,
    additional: Vec<Regex>,
}

impl ResolveMatcher {
    /// Compiles `intercept_pattern` and every `additional_patterns` entry with a memory ceiling.
    pub fn compile(
        intercept_pattern: &str,
        additional_patterns: &[String],
    ) -> Result<Self, String> {
        let intercept = compile_one(intercept_pattern)?;
        let mut additional = Vec::with_capacity(additional_patterns.len());
        for pattern in additional_patterns {
            additional.push(compile_one(pattern)?);
        }
        Ok(Self {
            intercept,
            additional,
        })
    }

    /// Classifies `url` in official Android precedence order (`intercept` -> `additional` ->
    /// `blacklist` -> `allow`).
    pub fn classify(&self, url: &str) -> UrlDisposition {
        if self.intercept.is_match(url) {
            return UrlDisposition::Intercept;
        }
        if self.additional.iter().any(|re| re.is_match(url)) {
            return UrlDisposition::Additional;
        }
        if is_blacklisted(url) {
            return UrlDisposition::Block;
        }
        UrlDisposition::Allow
    }
}

/// Returns `true` when `url` is a blacklisted static asset (images, fonts, CSS, media, `wss://`,
/// or `/favicon.ico`) matching official `WebViewResolver.android.kt:177-216`.
pub fn is_blacklisted(url: &str) -> bool {
    let lower_url = url.to_ascii_lowercase();
    if lower_url.starts_with("wss://") || lower_url.ends_with("/favicon.ico") {
        return true;
    }
    let decoded_path = decoded_path_lower(url);
    if decoded_path.ends_with("/favicon.ico") {
        return true;
    }
    BLACKLISTED_PATH_PARTS
        .iter()
        .any(|part| decoded_path.contains(part))
}

fn compile_one(pattern: &str) -> Result<Regex, String> {
    RegexBuilder::new(pattern)
        .size_limit(REGEX_SIZE_LIMIT)
        .dfa_size_limit(REGEX_SIZE_LIMIT)
        .build()
        .map_err(|error| format!("invalid resolver regex: {error}"))
}

fn decoded_path_lower(url: &str) -> String {
    let path = Url::parse(url)
        .map(|parsed| parsed.path().to_owned())
        .unwrap_or_else(|_| url.to_owned());
    percent_decode_ascii_lower(&path)
}

fn percent_decode_ascii_lower(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes.get(i) == Some(&b'%') {
            if let (Some(hi), Some(lo)) = (
                bytes.get(i + 1).copied().and_then(hex_val),
                bytes.get(i + 2).copied().and_then(hex_val),
            ) {
                out.push(((hi << 4) | lo).to_ascii_lowercase());
                i += 3;
                continue;
            }
        }
        if let Some(&b) = bytes.get(i) {
            out.push(b.to_ascii_lowercase());
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intercept_and_additional_take_precedence_over_blacklist() {
        let matcher = ResolveMatcher::compile(r"\.mp4($|\?)", &[r"\.vtt($|\?)".into()])
            .expect("valid regexes");
        assert_eq!(
            matcher.classify("https://cdn.example/video.mp4?token=1"),
            UrlDisposition::Intercept
        );
        assert_eq!(
            matcher.classify("https://cdn.example/subs/en.vtt"),
            UrlDisposition::Additional
        );
        assert_eq!(
            matcher.classify("https://cdn.example/banner.png"),
            UrlDisposition::Block
        );
        assert_eq!(
            matcher.classify("https://cdn.example/api/manifest.m3u8"),
            UrlDisposition::Allow
        );
    }

    #[test]
    fn blacklist_covers_extensions_percent_encoding_wss_and_favicon() {
        assert!(is_blacklisted("https://site.example/assets/logo.PNG"));
        assert!(is_blacklisted("https://site.example/assets/logo%2epng"));
        assert!(is_blacklisted("https://site.example/style.css?v=2"));
        assert!(is_blacklisted("https://site.example/font.woff2"));
        assert!(is_blacklisted("https://site.example/favicon.ico"));
        assert!(is_blacklisted("wss://socket.example/live"));
        assert!(!is_blacklisted("https://site.example/embed/player.js"));
        assert!(!is_blacklisted("https://site.example/stream/master.m3u8"));
    }

    #[test]
    fn invalid_regex_is_rejected_cleanly() {
        assert!(ResolveMatcher::compile("[unclosed", &[]).is_err());
        assert!(ResolveMatcher::compile(r"\.m3u8", &["(unclosed".into()]).is_err());
    }
}

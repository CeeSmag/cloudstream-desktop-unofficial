//! Makes a stream address safe to put in a log: stream links often carry tokens in the path or the
//! query, so only the host and a short fingerprint are kept. The fingerprint tells two different
//! links of one host apart.

use crate::stable_key;

const FINGERPRINT_CHARS: usize = 8;

/// `host#fingerprint` for `url`; never the path, the query, the credentials or the port.
pub fn redact_url(url: &str) -> String {
    let fingerprint: String = stable_key(url).chars().take(FINGERPRINT_CHARS).collect();
    format!("{}#{fingerprint}", host_of(url))
}

/// `text` with every `http://` or `https://` address in it replaced by [`redact_url`] of it, for
/// free text that names addresses (the player's own log lines: "Opening https://…").
pub fn redact_urls_in_text(text: &str) -> String {
    let mut redacted = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, from)) =
        next_address_start(rest).and_then(|at| rest.split_at_checked(at))
    {
        redacted.push_str(before);
        let end = from.find(ends_address).unwrap_or(from.len());
        let (address, after) = from.split_at_checked(end).unwrap_or((from, ""));
        redacted.push_str(&redact_url(address));
        rest = after;
    }
    redacted.push_str(rest);
    redacted
}

/// Where the next web address in `text` starts. Lowercasing ASCII keeps every byte offset.
fn next_address_start(text: &str) -> Option<usize> {
    let lower = text.to_ascii_lowercase();
    [lower.find("https://"), lower.find("http://")]
        .into_iter()
        .flatten()
        .min()
}

/// Characters that end an address written in a sentence or quoted.
fn ends_address(character: char) -> bool {
    character.is_whitespace() || matches!(character, '\'' | '"' | '<' | '>' | '`')
}

fn host_of(url: &str) -> &str {
    let after_scheme = url.split_once("://").map_or(url, |(_, rest)| rest);
    let authority = after_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default();
    let host_and_port = authority.rsplit('@').next().unwrap_or_default();
    let host = match host_and_port.strip_prefix('[') {
        Some(inside) => inside.split(']').next().unwrap_or_default(),
        None => host_and_port.split(':').next().unwrap_or_default(),
    };
    let looks_like_a_host = !host.is_empty()
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ':'));
    if looks_like_a_host {
        host
    } else {
        "unknown-host"
    }
}

#[cfg(test)]
#[path = "redact_url_tests.rs"]
mod tests;

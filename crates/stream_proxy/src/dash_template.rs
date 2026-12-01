//! MPEG-DASH §5.3.9.4.4 `SegmentTemplate` URL templates: keeps `$Number$`, `$Time$`,
//! `$RepresentationID$`, `$Bandwidth$`, and `$SubNumber$` placeholders on the proxy URL without
//! exposing any part of the upstream host, path, or query string.

use crate::entry_kind::EntryKind;
use crate::hls_rewrite::RewriteError;
use crate::url_parts::is_http;

/// Recognized DASH template variable names (ISO/IEC 23009-1 §5.3.9.4.4).
const DASH_VARS: &[&str] = &[
    "RepresentationID",
    "Number",
    "Bandwidth",
    "Time",
    "SubNumber",
];

/// Maximum placeholders accepted in one template URL (bounds path segments).
const MAX_PLACEHOLDERS: usize = 8;

/// A validated upstream URL template split around its DASH `$...$` placeholders.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct DashTemplate {
    /// Static text pieces surrounding the placeholders; always `placeholders.len() + 1` items.
    literals: Vec<String>,
    /// Exact DASH placeholder tokens (e.g. `"$RepresentationID$"`, `"$Number%05d$"`).
    placeholders: Vec<String>,
    /// What kind of media resource an expanded URL fetches (`Segment` or `Init`).
    kind: EntryKind,
    /// Safe file extension for the proxy template URL (e.g. `"m4s"`, `"mp4"`).
    extension: &'static str,
}

impl DashTemplate {
    /// Parses a resolved upstream URL. Returns `Ok(None)` when it has no DASH placeholders
    /// (caller should register it as a normal static entry).
    pub(crate) fn parse(url: &str, kind: EntryKind) -> Result<Option<Self>, RewriteError> {
        if !is_http(url) {
            return Err(RewriteError::UnsupportedAddress(url.to_owned()));
        }
        let (literals, placeholders) = split_placeholders(url)?;
        if placeholders.is_empty() {
            return Ok(None);
        }
        let extension = template_extension(url, kind);
        Ok(Some(Self {
            literals,
            placeholders,
            kind,
            extension,
        }))
    }

    /// The proxy URL handed to the player: `/s/<token>/t/<id>/<p0>/.../<pn>.<ext>`.
    pub(crate) fn proxy_url(&self, port: u16, token: &str, id: usize) -> String {
        let joined = self.placeholders.join("/");
        format!(
            "http://127.0.0.1:{port}/s/{token}/t/{id}/{joined}.{}",
            self.extension
        )
    }

    /// Reconstructs the upstream URL from the player's substituted placeholder arguments.
    pub(crate) fn expand(&self, args: &[String]) -> Option<String> {
        if args.len() != self.placeholders.len() {
            return None;
        }
        if args.iter().any(|arg| !is_safe_arg(arg)) {
            return None;
        }
        let mut out = String::new();
        for (idx, literal) in self.literals.iter().enumerate() {
            out.push_str(literal);
            if let Some(arg) = args.get(idx) {
                out.push_str(arg);
            }
        }
        is_http(&out).then_some(out)
    }

    pub(crate) fn kind(&self) -> EntryKind {
        self.kind
    }
}

fn split_placeholders(url: &str) -> Result<(Vec<String>, Vec<String>), RewriteError> {
    let mut literals = Vec::new();
    let mut placeholders = Vec::new();
    let mut current = String::new();
    let bytes = url.as_bytes();
    let mut pos = 0;
    while pos < bytes.len() {
        let Some(next_dollar) = url.get(pos..).and_then(|s| s.find('$')) else {
            if let Some(rest) = url.get(pos..) {
                current.push_str(rest);
            }
            break;
        };
        if let Some(prefix) = url.get(pos..pos + next_dollar) {
            current.push_str(prefix);
        }
        pos += next_dollar;
        match consume_dollar_token(url, pos)? {
            DollarToken::Escaped(end) => {
                current.push('$');
                pos = end;
            }
            DollarToken::Placeholder { token, end } => {
                if placeholders.len() >= MAX_PLACEHOLDERS {
                    return Err(RewriteError::TooManyAddresses);
                }
                literals.push(std::mem::take(&mut current));
                placeholders.push(token);
                pos = end;
            }
            DollarToken::Literal(end) => {
                if let Some(chunk) = url.get(pos..end) {
                    current.push_str(chunk);
                }
                pos = end;
            }
        }
    }
    literals.push(current);
    Ok((literals, placeholders))
}

enum DollarToken {
    Escaped(usize),
    Placeholder { token: String, end: usize },
    Literal(usize),
}

fn consume_dollar_token(url: &str, start: usize) -> Result<DollarToken, RewriteError> {
    let Some(after) = url.get(start + 1..) else {
        return Ok(DollarToken::Literal(url.len()));
    };
    if after.starts_with('$') {
        return Ok(DollarToken::Escaped(start + 2));
    }
    let Some(rel_end) = after.find('$') else {
        return Ok(DollarToken::Literal(start + 1));
    };
    let inside = after.get(..rel_end).unwrap_or_default();
    let end = start + 1 + rel_end + 1;
    if is_dash_identifier(inside) {
        let token = url.get(start..end).unwrap_or_default().to_owned();
        Ok(DollarToken::Placeholder { token, end })
    } else {
        Ok(DollarToken::Literal(start + 1))
    }
}

fn is_dash_identifier(inside: &str) -> bool {
    let (name, fmt) = match inside.split_once('%') {
        Some((n, f)) => (n, Some(f)),
        None => (inside, None),
    };
    if !DASH_VARS.contains(&name) {
        return false;
    }
    match fmt {
        None => true,
        Some(spec) => is_printf_width(spec),
    }
}

fn is_printf_width(spec: &str) -> bool {
    let Some(last) = spec.as_bytes().last().copied() else {
        return false;
    };
    let valid_conv = matches!(last, b'd' | b'x' | b'X' | b'o');
    let digits = spec.get(..spec.len().saturating_sub(1)).unwrap_or_default();
    valid_conv && digits.bytes().all(|b| b.is_ascii_digit())
}

fn template_extension(url: &str, kind: EntryKind) -> &'static str {
    let without_query = url.split(['?', '#']).next().unwrap_or(url);
    let sanitized = without_query.replace('$', "");
    kind.extension(&sanitized)
}

fn is_safe_arg(arg: &str) -> bool {
    !arg.is_empty()
        && arg != "."
        && arg != ".."
        && !arg.contains("..")
        && arg
            .bytes()
            .all(|b| b.is_ascii_graphic() && !matches!(b, b'/' | b'\\' | b'?' | b'#' | b'"' | b'<'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_placeholders_and_expands_without_leaking_origin() {
        let tpl = DashTemplate::parse(
            "https://cdn.example/secret/$RepresentationID$/chunk_$Number%05d$.m4s?sig=abc",
            EntryKind::Segment,
        )
        .expect("ok")
        .expect("has placeholders");
        let proxied = tpl.proxy_url(8080, "deadbeef", 3);
        assert_eq!(
            proxied,
            "http://127.0.0.1:8080/s/deadbeef/t/3/$RepresentationID$/$Number%05d$.m4s"
        );
        assert!(!proxied.contains("cdn.example") && !proxied.contains("sig=abc"));

        let expanded = tpl
            .expand(&["v1080".to_owned(), "00042".to_owned()])
            .expect("expands");
        assert_eq!(
            expanded,
            "https://cdn.example/secret/v1080/chunk_00042.m4s?sig=abc"
        );
    }

    #[test]
    fn literal_url_without_placeholders_returns_none_and_escaped_dollar_stays_literal() {
        assert_eq!(
            DashTemplate::parse("https://cdn.example/init.mp4", EntryKind::Init).expect("ok"),
            None
        );
        let tpl = DashTemplate::parse(
            "https://cdn.example/price$$/$Number$.m4s",
            EntryKind::Segment,
        )
        .expect("ok")
        .expect("template");
        assert_eq!(
            tpl.expand(&["7".to_owned()]).as_deref(),
            Some("https://cdn.example/price$/7.m4s")
        );
    }

    #[test]
    fn rejects_non_http_and_unsafe_expansion_args() {
        assert!(matches!(
            DashTemplate::parse("file:///tmp/$Number$.m4s", EntryKind::Segment),
            Err(RewriteError::UnsupportedAddress(_))
        ));
        let tpl = DashTemplate::parse("https://cdn.example/$Number$.m4s", EntryKind::Segment)
            .expect("ok")
            .expect("template");
        for bad in ["", "..", "../x", "a/b", "a\\b", "1?x=2", "1#frag", "a b"] {
            assert_eq!(tpl.expand(&[bad.to_owned()]), None, "bad arg: {bad:?}");
        }
        assert_eq!(tpl.expand(&[]), None, "wrong arity");
    }
}

//! Allowlisted browser identity headers carried alongside a Cloudflare pass.
//!
//! Only headers the verification browser itself reported (for example `Accept-Language` and
//! Chromium's `Sec-CH-UA*` hints) are kept, so the sidecar's OkHttp retries stay consistent with
//! the browser's `User-Agent` without ever fabricating headers for engines that do not send them.

/// Ordered `(Name, Value)` pairs of safe browser identity headers.
pub type IdentityHeaders = Vec<(String, String)>;

/// Maximum number of identity headers kept on one pass (one per allowlisted name).
pub const MAX_IDENTITY_HEADERS: usize = ALLOWED.len();

/// Maximum byte length of one sanitized header value.
const MAX_VALUE_LEN: usize = 512;

const ALLOWED: [&str; 4] = [
    "accept-language",
    "sec-ch-ua",
    "sec-ch-ua-mobile",
    "sec-ch-ua-platform",
];

/// Filters `headers` to allowlisted names with clean, non-empty values, deduplicated case-insensitively.
pub fn sanitize_identity_headers(headers: IdentityHeaders) -> IdentityHeaders {
    let mut cleaned: IdentityHeaders = Vec::new();
    for (name, value) in headers {
        let name = name.trim();
        let value = value.trim();
        if !is_allowed(name) || !is_clean_value(value) {
            continue;
        }
        if let Some(slot) = cleaned
            .iter_mut()
            .find(|(existing, _)| existing.eq_ignore_ascii_case(name))
        {
            slot.1 = value.to_owned();
        } else {
            cleaned.push((name.to_owned(), value.to_owned()));
        }
    }
    cleaned
}

fn is_allowed(name: &str) -> bool {
    ALLOWED
        .iter()
        .any(|allowed| allowed.eq_ignore_ascii_case(name))
}

fn is_clean_value(value: &str) -> bool {
    !value.is_empty() && value.len() <= MAX_VALUE_LEN && !value.chars().any(char::is_control)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_keeps_only_allowlisted_clean_headers_and_deduplicates() {
        let input = vec![
            ("Accept-Language".into(), "en-US,en;q=0.9".into()),
            ("Sec-CH-UA".into(), "\"Chromium\";v=\"130\"".into()),
            ("Sec-CH-UA-Mobile".into(), "?0".into()),
            ("Sec-CH-UA-Platform".into(), "\"Windows\"".into()),
            ("Sec-Fetch-Dest".into(), "document".into()),
            ("Authorization".into(), "Bearer x".into()),
            ("accept-language".into(), "en-GB".into()),
            ("Sec-CH-UA".into(), "bad\nline".into()),
        ];
        assert_eq!(
            sanitize_identity_headers(input),
            vec![
                ("Accept-Language".into(), "en-GB".into()),
                ("Sec-CH-UA".into(), "\"Chromium\";v=\"130\"".into()),
                ("Sec-CH-UA-Mobile".into(), "?0".into()),
                ("Sec-CH-UA-Platform".into(), "\"Windows\"".into()),
            ]
        );
    }

    #[test]
    fn sanitize_enforces_empty_and_length_bounds_and_trims_whitespace() {
        let exact = "a".repeat(MAX_VALUE_LEN);
        let too_long = "a".repeat(MAX_VALUE_LEN + 1);
        let input = vec![
            (" Accept-Language ".into(), "  en-US  ".into()),
            ("Sec-CH-UA".into(), exact.clone()),
            ("Sec-CH-UA-Platform".into(), too_long),
            ("Sec-CH-UA-Mobile".into(), "   ".into()),
        ];
        assert_eq!(
            sanitize_identity_headers(input),
            vec![
                ("Accept-Language".into(), "en-US".into()),
                ("Sec-CH-UA".into(), exact),
            ]
        );
    }
}

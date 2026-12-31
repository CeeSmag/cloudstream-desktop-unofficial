//! The Cloudflare verification helper's logic that needs no window (tested on its own).
#![forbid(unsafe_code)]

use cloudflare_bridge::{sanitize_identity_headers, IdentityHeaders};
use serde::Deserialize;

pub mod fetch_script;
pub mod home_guard;
pub mod page_address;
pub mod page_identity;
pub mod resolve_base64;
pub mod resolve_blacklist;
pub mod resolve_queue;
pub mod runtime_errors;
pub mod webview_memory;

/// Captures `navigator.userAgent`, `Accept-Language`, and (on Chromium/WebView2) `Sec-CH-UA*`.
pub const IDENTITY_SCRIPT: &str = "(function(){\
var h=[];\
var ls=Array.isArray(navigator.languages)&&navigator.languages.length?navigator.languages:(navigator.language?[navigator.language]:[]);\
if(ls.length){h.push(['Accept-Language',ls.slice(0,4).map(function(l,i){return i===0?l:l+';q='+(1-i*0.1).toFixed(1);}).join(',')]);}\
var d=navigator.userAgentData;\
if(d){\
if(Array.isArray(d.brands)&&d.brands.length){h.push(['Sec-CH-UA',d.brands.map(function(b){return '\"'+String(b.brand).replace(/\"/g,'')+'\";v=\"'+String(b.version).replace(/\"/g,'')+'\"';}).join(', ')]);}\
if(typeof d.mobile==='boolean'){h.push(['Sec-CH-UA-Mobile',d.mobile?'?1':'?0']);}\
if(typeof d.platform==='string'&&d.platform){h.push(['Sec-CH-UA-Platform','\"'+d.platform.replace(/\"/g,'')+'\"']);}\
}\
return JSON.stringify({ua:navigator.userAgent||'',headers:h});})()";

#[derive(Deserialize)]
struct IdentityPayload {
    ua: String,
    #[serde(default)]
    headers: IdentityHeaders,
}

/// A script's string answer: WebView2 hands it JSON-encoded (`"text"`), WebKitGTK plain (`text`).
pub fn script_text(raw: &str) -> String {
    serde_json::from_str::<String>(raw).unwrap_or_else(|_| raw.trim().to_owned())
}

/// Parses [`IDENTITY_SCRIPT`]'s JSON output into `(user_agent, sanitized_headers)`, falling back
/// to plain [`script_text`] with no extra headers when given a bare user-agent string.
pub fn parse_identity_script(raw: &str) -> (String, IdentityHeaders) {
    let text = script_text(raw);
    match serde_json::from_str::<IdentityPayload>(&text) {
        Ok(payload) => (
            payload.ua.trim().to_owned(),
            sanitize_identity_headers(payload.headers),
        ),
        Err(_) => (text, Vec::new()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_text_accepts_json_and_plain_answers() {
        assert_eq!(script_text("\"Mozilla/5.0 (X11)\""), "Mozilla/5.0 (X11)");
        assert_eq!(script_text("Mozilla/5.0 (X11)\n"), "Mozilla/5.0 (X11)");
        assert_eq!(script_text(""), "");
    }

    #[test]
    fn parse_identity_script_extracts_ua_and_sanitizes_headers() {
        let payload = serde_json::json!({
            "ua": "EdgeWV/130",
            "headers": [
                ["Accept-Language", "en-US,en;q=0.9"],
                ["Sec-CH-UA-Platform", "\"Windows\""],
                ["Authorization", "Bearer x"],
            ]
        })
        .to_string();
        // WebView2 ExecuteScript returns a JSON-encoded string of the JS return value.
        let encoded = serde_json::to_string(&payload).expect("encode");
        let (ua, headers) = parse_identity_script(&encoded);
        assert_eq!(ua, "EdgeWV/130");
        assert_eq!(
            headers,
            vec![
                ("Accept-Language".into(), "en-US,en;q=0.9".into()),
                ("Sec-CH-UA-Platform".into(), "\"Windows\"".into()),
            ]
        );
        let (plain_ua, plain_headers) = parse_identity_script("\"Mozilla/5.0 (X11)\"");
        assert_eq!(plain_ua, "Mozilla/5.0 (X11)");
        assert!(plain_headers.is_empty());
    }
}

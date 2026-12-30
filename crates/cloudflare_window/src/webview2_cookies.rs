//! Reads the cookies the browser would send with the challenged page, with each one's attributes.
//!
//! WebView2's own cookie list goes by the page the window is on: read from the empty page a check
//! starts with, it leaves out every cookie that is bound to the site it was got on (partitioned),
//! although the browser then sends it. The passes of today are such cookies. DevTools lists them all.

use cloudflare_bridge::{CookieParts, CookieValue};
use serde::Deserialize;
use serde_json::Value;
use url::Url;
use windows_webview::WebView;

use crate::browser_cookies::{checked, expiry_from_fractional_seconds};
use crate::verification::Cookies;

pub(super) fn read_cookies(
    webview: &WebView,
    target: &Url,
    done: impl FnOnce(Result<Cookies, String>) + 'static,
) -> windows_webview::Result<()> {
    let target = target.clone();
    webview.call_dev_tools_protocol_method("Storage.getCookies", "{}", move |answer| {
        let answer = answer.map_err(|error| error.to_string());
        done(answer.and_then(|answer| parse(&answer, &target)));
    })
}

#[derive(Deserialize)]
struct Answer {
    cookies: Vec<Cookie>,
}

/// DevTools' cookie. A leading dot marks one for the whole domain, as in WebKit.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Cookie {
    name: String,
    value: String,
    domain: String,
    path: String,
    #[serde(default)]
    expires: Option<f64>,
    #[serde(default)]
    secure: bool,
    #[serde(default)]
    http_only: bool,
    #[serde(default)]
    partition_key: Option<Value>,
    #[serde(default)]
    partition_key_opaque: bool,
}

/// The cookies in `answer` that go with `target`. The answer itself is never quoted.
fn parse(answer: &str, target: &Url) -> Result<Cookies, String> {
    let answer: Answer = serde_json::from_str(answer)
        .map_err(|error| format!("unreadable at column {}", error.column()))?;
    Ok(answer
        .cookies
        .into_iter()
        .filter(|cookie| cookie.goes_with(target))
        .filter_map(|cookie| checked(cookie.into(), target))
        .collect())
}

impl Cookie {
    /// True unless it is bound to the pages of another site.
    fn goes_with(&self, target: &Url) -> bool {
        let Some(key) = self.partition_key.as_ref().filter(|key| !key.is_null()) else {
            return !self.partition_key_opaque;
        };
        // Older runtimes name the site alone.
        let site = key.get("topLevelSite").unwrap_or(key).as_str();
        let is_in_frame = key.get("hasCrossSiteAncestor").and_then(Value::as_bool);
        let site = site.and_then(|site| Url::parse(site).ok());
        is_in_frame != Some(true) && site.is_some_and(|site| is_of_site(target, &site))
    }
}

/// True when `target` lies on `site`, a scheme and a domain without its subdomains.
fn is_of_site(target: &Url, site: &Url) -> bool {
    let (Some(host), Some(domain)) = (target.host_str(), site.host_str()) else {
        return false;
    };
    let is_within = host
        .strip_suffix(domain)
        .is_some_and(|rest| rest.is_empty() || rest.ends_with('.'));
    target.scheme() == site.scheme() && is_within
}

impl From<Cookie> for CookieParts {
    fn from(cookie: Cookie) -> Self {
        Self {
            name: cookie.name,
            value: CookieValue::new(cookie.value),
            domain: cookie.domain,
            path: cookie.path,
            secure: cookie.secure,
            http_only: cookie.http_only,
            expires: expiry_from_fractional_seconds(cookie.expires),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, UNIX_EPOCH};

    use cloudflare_bridge::{CookieDomain, CookieExpiry};
    use serde_json::json;

    use super::*;

    const TARGET: &str = "https://www.site.test/watch/1";

    fn raw(name: &str, domain: &str, more: &Value) -> Value {
        let mut cookie = json!({"name": name, "value": "token-1", "domain": domain, "path": "/",
            "expires": 1_800_000_000.5, "size": 19, "httpOnly": true, "secure": true,
            "session": false, "sameSite": "None", "priority": "Medium"});
        for (key, value) in more.as_object().into_iter().flatten() {
            cookie[key] = value.clone();
        }
        cookie
    }

    fn read(cookies: &[Value], target: &str) -> Cookies {
        let answer = json!({ "cookies": cookies }).to_string();
        parse(&answer, &Url::parse(target).expect("url")).expect("answer")
    }

    fn bound_to(site: &str, in_frame: bool) -> Value {
        json!({"partitionKey": {"topLevelSite": site, "hasCrossSiteAncestor": in_frame}})
    }

    #[test]
    fn a_cookie_keeps_its_attributes() {
        let session = json!({"secure": false, "httpOnly": false, "expires": -1});
        let kept = read(
            &[
                raw("cf_clearance", ".site.test", &json!({})),
                raw("sess", "www.site.test", &session),
            ],
            TARGET,
        );
        assert_eq!(kept.len(), 2);
        assert_eq!(kept[0].name(), "cf_clearance");
        assert_eq!(kept[0].value().expose(), "token-1");
        assert_eq!(kept[0].domain(), &CookieDomain::Domain("site.test".into()));
        assert!(kept[0].is_secure() && kept[0].is_http_only());
        assert_eq!(
            kept[0].expires(),
            CookieExpiry::At(UNIX_EPOCH + Duration::from_millis(1_800_000_000_500))
        );
        let host_only = CookieDomain::HostOnly("www.site.test".into());
        assert_eq!(kept[1].domain(), &host_only);
        assert!(!kept[1].is_secure() && !kept[1].is_http_only());
        assert_eq!(kept[1].expires(), CookieExpiry::Session);
    }

    #[test]
    fn only_cookies_that_go_with_the_page_are_kept() {
        let none = json!({});
        let others = [
            raw("other_sub", "api.site.test", &none),
            raw("foreign", ".other.test", &none),
            raw("bad name", ".site.test", &none),
            raw("scoped", ".site.test", &json!({"path": "/admin"})),
        ];
        assert_eq!(read(&others, TARGET), Vec::new());
        let secure = [raw("cf_clearance", ".site.test", &none)];
        assert_eq!(read(&secure, "http://www.site.test/watch/1"), Vec::new());
    }

    /// A pass bound to its site was not seen when a check began, so one the site had refused counted
    /// as new.
    #[test]
    fn a_pass_bound_to_its_site_is_seen_and_one_of_another_is_not() {
        let pass = |more: &Value| read(&[raw("cf_clearance", ".site.test", more)], TARGET).len();
        assert_eq!(pass(&bound_to("https://site.test", false)), 1);
        assert_eq!(pass(&bound_to("https://www.site.test", false)), 1);
        assert_eq!(pass(&json!({"partitionKey": "https://site.test"})), 1);
        assert_eq!(pass(&json!({ "partitionKey": null })), 1);
        for elsewhere in [
            bound_to("https://site.test", true),
            bound_to("https://other.test", false),
            bound_to("https://not-site.test", false),
            bound_to("http://site.test", false),
            json!({"partitionKeyOpaque": true}),
            json!({"partitionKey": "nonsense"}),
        ] {
            assert_eq!(pass(&elsewhere), 0, "{elsewhere}");
        }
    }

    #[test]
    fn an_unreadable_answer_is_an_error_that_quotes_nothing() {
        let error = parse(
            "{\"cookies\": [\"SECRET\"]}",
            &Url::parse(TARGET).expect("url"),
        );
        assert!(!error.expect_err("no cookie").contains("SECRET"));
    }
}

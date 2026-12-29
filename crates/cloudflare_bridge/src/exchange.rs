//! The files the sidecar and the app use to hand a Cloudflare verification over.
//!
//! The sidecar writes `request-<id>.txt` (`id`, `host`, `url`, one `key=value` per line) in
//! `<data>/sidecar/cloudflare` when a site answers a plugin with a "verify you are human" page, and
//! waits for `result-<id>.txt` (`ok=true|false`, `userAgent`, one `cookie=name=value` per cookie).
//! Plain text on purpose: the sidecar side needs no JSON library for it.

use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use url::Url;

use crate::ask_reason::AskReason;
use crate::identity_headers::{sanitize_identity_headers, IdentityHeaders};
use crate::pass_cookie::{clearance_expiry, PassCookie};
use crate::saved_pass::ServedPass;

/// A site the sidecar wants verified.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifyRequest {
    /// Names the files of this request.
    pub id: String,
    /// The site's host.
    pub host: String,
    /// The page that answered with the challenge; the window opens on it.
    pub url: String,
    /// The effective browser-facing method of the challenged response.
    pub method: String,
    /// A viewer retry after the original sidecar call ended has no result-file consumer.
    pub standalone: bool,
    /// Why the sidecar asks (a refused saved pass, a browser-only origin).
    pub reason: AskReason,
}

impl VerifyRequest {
    /// The scheme, host and port of the challenged address. Cloudflare's clearance, the viewer's prompt
    /// and the browser document all belong to this, not to a request: requests that share it share one check.
    pub fn origin_key(&self) -> Option<String> {
        Url::parse(&self.url)
            .ok()
            .map(|url| url.origin().ascii_serialization())
    }

    /// The viewer's browser may open only a credential-free GET for the exact host.
    pub fn can_navigate(&self) -> bool {
        self.method == "GET"
            && Url::parse(&self.url).is_ok_and(|url| {
                matches!(url.scheme(), "http" | "https")
                    && url
                        .host_str()
                        .is_some_and(|host| host.eq_ignore_ascii_case(&self.host))
                    && url.username().is_empty()
                    && url.password().is_none()
            })
    }
}

/// What the viewer did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The check was passed: the browser's cookies and `User-Agent`.
    Passed {
        /// The `User-Agent` the browser sent; Cloudflare ties its cookie to it.
        user_agent: String,
        /// Every cookie the browser holds for the challenged address, with its attributes.
        cookies: Vec<PassCookie>,
        /// Optional allowlisted browser identity headers (`Accept-Language`, `Sec-CH-UA*`).
        headers: IdentityHeaders,
    },
    /// The browser was not challenged, so there are no cookies to give: the sidecar reaches this origin
    /// through the browser document (`transport=browser` in the result file).
    BrowserClear {
        /// The `User-Agent` of the browser that was let through.
        user_agent: String,
    },
    /// The browser was not challenged and the origin itself redirected this request to another origin
    /// (for example a domain move). No cookies are kept and no window stays open; the sidecar follows
    /// `location` through its own guarded HTTP client (`transport=redirect` in the result file).
    Redirect {
        /// HTTP redirect status code (`301`, `302`, `303`, `307`, or `308`).
        status: u16,
        /// The absolute `http`/`https` destination from the origin's `Location` header.
        location: String,
    },
    /// Nothing was passed (window closed, time ran out, window could not open).
    Declined(String),
    /// Not asked for yet: the viewer has not said this site may open a window. The sidecar fails the
    /// request without holding it against the site, and asks again next time.
    Waiting(String),
}

/// Requests older than this were left by a sidecar that is gone.
const REQUEST_MAX_AGE: Duration = Duration::from_secs(10 * 60);

/// Reads a request file; None when it lacks a field or names something that is not a web page.
pub fn parse_request(text: &str) -> Option<VerifyRequest> {
    let field = |key: &str| {
        text.lines()
            .find_map(|line| line.strip_prefix(key))
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
    };
    let request = VerifyRequest {
        id: field("id=")?,
        host: field("host=")?,
        url: field("url=")?,
        method: field("method=")?,
        standalone: false,
        reason: AskReason::parse(text),
    };
    let safe_id = request
        .id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-');
    let web_page = request.url.starts_with("https://") || request.url.starts_with("http://");
    (safe_id && web_page).then_some(request)
}

/// The text of a result file.
pub fn format_result(outcome: &Outcome) -> String {
    match outcome {
        Outcome::Declined(reason) => format!("ok=false\nreason={}\n", reason.replace('\n', " ")),
        Outcome::Waiting(reason) => format!(
            "ok=false\nreason={}\nretry=true\n",
            reason.replace('\n', " ")
        ),
        Outcome::BrowserClear { user_agent } => format!(
            "ok=true\nuserAgent={}\ntransport=browser\n",
            user_agent.replace('\n', " ")
        ),
        Outcome::Redirect { status, location } => format!(
            "ok=true\ntransport=redirect\nstatus={status}\nlocation={}\n",
            location.replace(['\r', '\n'], "")
        ),
        Outcome::Passed {
            user_agent,
            cookies,
            headers,
        } => {
            let mut text = format!("ok=true\nuserAgent={}\n", user_agent.replace('\n', " "));
            if let Some(until) = clearance_expiry(cookies).and_then(epoch_millis) {
                text.push_str(&format!("validUntil={until}\n"));
            }
            for (name, value) in sanitize_identity_headers(headers.clone()) {
                text.push_str(&format!("header={name}: {value}\n"));
            }
            for cookie in cookies {
                text.push_str(&format!(
                    "cookie={}={}\n",
                    cookie.name(),
                    cookie.value().expose()
                ));
            }
            text
        }
    }
}

/// The text of a result answered from a saved pass: like a passed check, plus `source=saved` and the
/// pass's id (the sidecar names it in `rejected=` if the site refuses it).
pub fn format_saved_result(served: &ServedPass) -> String {
    let mut text = format!(
        "ok=true\nuserAgent={}\nsource=saved\npass={}\n",
        served.user_agent.replace('\n', " "),
        served.id
    );
    if let Some(until) = epoch_millis(served.valid_until) {
        text.push_str(&format!("validUntil={until}\n"));
    }
    for (name, value) in sanitize_identity_headers(served.headers.clone()) {
        text.push_str(&format!("header={name}: {value}\n"));
    }
    for cookie in &served.cookies {
        text.push_str(&format!(
            "cookie={}={}\n",
            cookie.name(),
            cookie.value().expose()
        ));
    }
    text
}

/// Hands a saved pass to the sidecar for request `id`.
pub fn write_saved_result(dir: &Path, id: &str, served: &ServedPass) -> io::Result<PathBuf> {
    write_named(dir, &format!("result-{id}"), &format_saved_result(served))
}

/// `time` as milliseconds since 1970, the sidecar's clock unit; None before 1970.
pub(crate) fn epoch_millis(time: SystemTime) -> Option<u128> {
    time.duration_since(UNIX_EPOCH)
        .ok()
        .map(|since| since.as_millis())
}

/// Recent files of the exchange folder named `<prefix><id>.txt` whose id is not in `seen`, oldest first:
/// their text and file name.
///
/// The folder is looked at many times a second and also holds whole pages on their way to the sidecar,
/// so a file is opened only when its name says that it is wanted.
pub fn fresh_files(dir: &Path, prefix: &str, seen: &HashSet<String>) -> Vec<(String, String)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found: Vec<(SystemTime, String, String)> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let id = name.strip_prefix(prefix)?.strip_suffix(".txt")?;
            if seen.contains(id) {
                return None;
            }
            let modified = entry.metadata().and_then(|meta| meta.modified()).ok()?;
            if !modified.elapsed().is_ok_and(|age| age < REQUEST_MAX_AGE) {
                return None;
            }
            let text = std::fs::read_to_string(entry.path()).ok()?;
            Some((modified, text, name))
        })
        .collect();
    found.sort_by_key(|(modified, _, _)| *modified);
    found
        .into_iter()
        .map(|(_, text, name)| (text, name))
        .collect()
}

/// Verification requests that are new since `seen` (which is updated), oldest first.
pub fn pending_requests(dir: &Path, seen: &mut HashSet<String>) -> Vec<VerifyRequest> {
    fresh_files(dir, "request-", seen)
        .into_iter()
        .filter_map(|(text, file)| {
            parse_request(&text).filter(|request| file == format!("request-{}.txt", request.id))
        })
        .filter(|request| seen.insert(request.id.clone()))
        .collect()
}

/// Hands an answer to the sidecar: written whole, then renamed, so the sidecar never reads half of it.
pub fn write_named(dir: &Path, name: &str, text: &str) -> io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let partial = dir.join(format!("{name}.tmp"));
    let done = dir.join(format!("{name}.txt"));
    std::fs::write(&partial, text)?;
    std::fs::rename(&partial, &done)?;
    Ok(done)
}

/// Hands the verification answer for request `id` to the sidecar.
pub fn write_result(dir: &Path, id: &str, outcome: &Outcome) -> io::Result<PathBuf> {
    write_named(dir, &format!("result-{id}"), &format_result(outcome))
}

/// Empties the folder at start-up: whatever is in it belongs to a sidecar that no longer runs.
pub fn clear_folder(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let _ = std::fs::remove_file(entry.path());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CookieExpiry, CookieParts, CookieValue};

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("cs_cfx_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create folder");
        dir
    }

    #[test]
    fn a_request_needs_an_id_a_host_and_a_web_page() {
        let good = parse_request(
            "id=abc-123\nhost=site.test\nurl=https://site.test/api?x=1\nmethod=GET\n",
        );
        assert_eq!(good.map(|r| r.host), Some("site.test".to_owned()));
        assert_eq!(parse_request("id=a\nhost=h\n"), None);
        assert_eq!(parse_request("id=a\nhost=h\nurl=file:///c:/secret\n"), None);
        assert_eq!(parse_request("id=../x\nhost=h\nurl=https://h/\n"), None);
    }

    fn cookie(name: &str, value: &str, expires: CookieExpiry) -> PassCookie {
        PassCookie::new(CookieParts {
            name: name.into(),
            value: CookieValue::new(value),
            domain: ".site.test".into(),
            path: "/".into(),
            secure: true,
            http_only: true,
            expires,
        })
        .expect("valid cookie")
    }

    #[test]
    fn results_carry_the_cookies_and_the_agent_or_the_reason() {
        let passed = Outcome::Passed {
            user_agent: "Agent/1".to_owned(),
            cookies: vec![cookie("cf_clearance", "a=b", CookieExpiry::Session)],
            headers: vec![("Accept-Language".into(), "en-US,en;q=0.9".into())],
        };
        assert_eq!(
            format_result(&passed),
            "ok=true\nuserAgent=Agent/1\nheader=Accept-Language: en-US,en;q=0.9\ncookie=cf_clearance=a=b\n"
        );
        assert_eq!(
            format_result(&Outcome::Declined("closed".into())),
            "ok=false\nreason=closed\n"
        );
    }

    #[test]
    fn a_pass_says_until_when_its_clearance_lasts_the_earliest_one_wins() {
        let at = |secs: u64| CookieExpiry::At(UNIX_EPOCH + Duration::from_secs(secs));
        let passed = Outcome::Passed {
            user_agent: "Agent/1".to_owned(),
            cookies: vec![
                cookie("__cf_bm", "x", at(10)),
                cookie("cf_clearance", "late", at(3_000)),
                cookie("cf_clearance", "early", at(2_000)),
                cookie("cf_clearance", "", at(1_000)),
            ],
            headers: Vec::new(),
        };
        assert_eq!(
            format_result(&passed),
            "ok=true\nuserAgent=Agent/1\nvalidUntil=2000000\ncookie=__cf_bm=x\n\
             cookie=cf_clearance=late\ncookie=cf_clearance=early\ncookie=cf_clearance=\n"
        );
    }

    #[test]
    fn epoch_millis_counts_from_1970_and_refuses_earlier_times() {
        assert_eq!(
            epoch_millis(UNIX_EPOCH + Duration::from_millis(1_234)),
            Some(1_234)
        );
        assert_eq!(epoch_millis(UNIX_EPOCH - Duration::from_secs(1)), None);
    }

    #[test]
    fn only_new_files_of_the_wanted_kind_are_read() {
        let dir = folder("fresh");
        for name in ["fetch-a", "fetch-b", "fetchresult-c", "request-d"] {
            std::fs::write(dir.join(format!("{name}.txt")), name).expect("write");
        }
        std::fs::write(dir.join("fetch-e.tmp"), "half written").expect("write");
        let seen = HashSet::from(["a".to_owned()]);
        let found = fresh_files(&dir, "fetch-", &seen);
        assert_eq!(found, [("fetch-b".to_owned(), "fetch-b.txt".to_owned())]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn requests_for_different_paths_of_one_origin_share_its_key() {
        let at = |url: &str| VerifyRequest {
            id: "a".into(),
            host: "site.test".into(),
            url: url.into(),
            method: "GET".into(),
            standalone: false,
            reason: Default::default(),
        };
        let key = at("https://site.test/one?x=1").origin_key();
        assert_eq!(key, at("https://site.test/two/three").origin_key());
        assert_eq!(key, at("https://site.test:443/").origin_key());
        assert_ne!(key, at("http://site.test/one").origin_key());
        assert_ne!(key, at("https://site.test:8443/one").origin_key());
        assert_ne!(key, at("https://cdn.site.test/one").origin_key());
        assert_eq!(at("not a url").origin_key(), None);
    }

    #[test]
    fn a_browser_that_was_not_challenged_hands_over_no_cookies() {
        let text = format_result(&Outcome::BrowserClear {
            user_agent: "Agent/1".into(),
        });
        assert_eq!(text, "ok=true\nuserAgent=Agent/1\ntransport=browser\n");
    }

    #[test]
    fn a_redirect_answer_carries_its_status_and_location_without_newlines() {
        let text = format_result(&Outcome::Redirect {
            status: 301,
            location: "https://moviesitef.garden/?s=odyssey&p=1\r\nignored=1".into(),
        });
        assert_eq!(
            text,
            "ok=true\ntransport=redirect\nstatus=301\nlocation=https://moviesitef.garden/?s=odyssey&p=1ignored=1\n"
        );
    }

    #[test]
    fn a_waiting_answer_tells_the_sidecar_to_ask_again_next_time() {
        let text = format_result(&Outcome::Waiting("press Verify".into()));
        assert_eq!(text, "ok=false\nreason=press Verify\nretry=true\n");
    }

    #[test]
    fn new_requests_are_found_once_oldest_first_and_stray_files_are_ignored() {
        let dir = folder("scan");
        std::fs::write(
            dir.join("request-one.txt"),
            "id=one\nhost=a.test\nurl=https://a.test/\nmethod=GET\n",
        )
        .expect("one");
        std::fs::write(dir.join("request-bad.txt"), "garbage").expect("bad");
        std::fs::write(dir.join("result-one.txt"), "ok=true").expect("result");
        let mut seen = HashSet::new();
        let first = pending_requests(&dir, &mut seen);
        assert_eq!(
            first.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            vec!["one"]
        );
        assert!(
            pending_requests(&dir, &mut seen).is_empty(),
            "already handled"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_result_is_written_whole_and_the_start_up_clean_up_empties_the_folder() {
        let dir = folder("write");
        let path = write_result(&dir, "abc", &Outcome::Declined("closed".into())).expect("write");
        assert_eq!(
            std::fs::read_to_string(&path).expect("read"),
            "ok=false\nreason=closed\n"
        );
        assert!(!dir.join("result-abc.tmp").exists());
        clear_folder(&dir);
        assert_eq!(std::fs::read_dir(&dir).expect("dir").count(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

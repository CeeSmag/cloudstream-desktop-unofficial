//! What the browser's own reports say about a check's page, for the detailed log (pure).
//!
//! Nobody listens to these reports while the detailed log is off. They hold addresses with tokens,
//! cookies and answers, so everything is reduced here to what may be written down: hosts are named by
//! their part in the check, kinds and errors come from short lists or are cut to plain words, and a
//! pass keeps its value only as a `CookieValue`, which cannot be printed. `CheckStory` tells the
//! passes of one check apart with it and calls them "pass 1", "pass 2".

use std::collections::HashMap;
use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

use cloudflare_bridge::{CookieValue, CLEARANCE_COOKIE};
use cloudflare_window::check_box::WidgetReport;
use serde_json::Value;

const WIDGET_HOST: &str = "challenges.cloudflare.com";
/// Where Cloudflare serves its check from on the site's own address.
const CHALLENGE_FILES: &str = "/cdn-cgi/";
/// Most requests of one page kept in mind; a page that asks for more is not followed further.
const MAX_REQUESTS: usize = 64;
const HOUR: u64 = 60 * 60;
const DAY: u64 = 24 * HOUR;

/// The network reports listened to.
pub(crate) const NETWORK_EVENTS: [&str; 5] = [
    "Network.requestWillBeSent",
    "Network.requestWillBeSentExtraInfo",
    "Network.responseReceived",
    "Network.responseReceivedExtraInfo",
    "Network.loadingFailed",
];

/// `text` from a page or a server as it may stand in the log: plain characters, and not many.
pub(crate) fn plain(text: &str, longest: usize) -> String {
    text.chars()
        .filter(|c| c.is_ascii_alphanumeric() || " _-.:/()".contains(*c))
        .take(longest)
        .collect()
}

/// Something about a page that the check itself does not go by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PageNote {
    Widget(WidgetReport),
    NotLoaded {
        what: Part,
        kind: String,
        why: String,
    },
    /// The page was asked for; these passes were there to go with it.
    AskedWith(Vec<PassSeen>),
    PassCame(PassSeen),
    Gate(Gate),
    ProcessEnded(String),
}

/// Whose file it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Part {
    Page,
    ChallengeFile,
    Widget,
}

impl fmt::Display for Part {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Page => "the page",
            Self::ChallengeFile => "a file of the site's check",
            Self::Widget => "a file of Cloudflare's widget",
        })
    }
}

/// A pass and what decides where it is sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PassSeen {
    pub(crate) value: CookieValue,
    pub(crate) reach: Reach,
    /// Why the browser did not send or keep it.
    pub(crate) held_back: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Reach {
    pub(crate) whole_domain: bool,
    pub(crate) path: String,
    pub(crate) secure: bool,
    /// None when the browser did not say.
    pub(crate) partitioned: Option<bool>,
    pub(crate) secs_left: Option<u64>,
}

impl fmt::Display for Reach {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let domain = if self.whole_domain {
            "whole domain"
        } else {
            "this host only"
        };
        write!(formatter, "{domain}, path {}", plain(&self.path, 40))?;
        if self.secure {
            formatter.write_str(", secure")?;
        }
        if self.partitioned == Some(true) {
            formatter.write_str(", partitioned")?;
        }
        match self.secs_left {
            Some(secs) if secs >= 2 * DAY => write!(formatter, ", {} days left", secs / DAY),
            Some(secs) if secs >= 2 * HOUR => write!(formatter, ", {} hours left", secs / HOUR),
            Some(secs) => write!(formatter, ", {} minutes left", secs / 60),
            None => Ok(()),
        }
    }
}

/// Whole seconds from `now` until `end`, in seconds since 1970.
pub(crate) fn secs_until(end: f64, now: SystemTime) -> Option<u64> {
    let now = now.duration_since(UNIX_EPOCH).ok()?.as_secs_f64();
    let left = end - now;
    // The largest day count kept is far beyond what a cookie may last.
    (end > 0.0 && left.is_finite()).then(|| {
        std::time::Duration::try_from_secs_f64(left.max(0.0)).map_or(0, |left| left.as_secs())
    })
}

/// What Cloudflare's gate wrote on its answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Gate {
    pub(crate) server: String,
    pub(crate) mitigated: String,
    /// Its reference and the data centre that answered.
    pub(crate) reference: Option<(String, String)>,
}

impl Gate {
    pub(crate) fn from_headers(header: impl Fn(&str) -> Option<String>) -> Self {
        let word = |name| header(name).map_or_else(|| "none".to_owned(), |text| plain(&text, 24));
        Self {
            server: word("server"),
            mitigated: word("cf-mitigated"),
            reference: header("cf-ray").as_deref().and_then(read_reference),
        }
    }
}

/// Reads `<hex digits>-<three letters of the data centre>`; anything else is not Cloudflare's.
fn read_reference(text: &str) -> Option<(String, String)> {
    let (number, centre) = text.trim().split_once('-')?;
    let is_number =
        (8..=20).contains(&number.len()) && number.chars().all(|c| c.is_ascii_hexdigit());
    let is_centre = centre.len() == 3 && centre.chars().all(|c| c.is_ascii_uppercase());
    (is_number && is_centre).then(|| (number.to_owned(), centre.to_owned()))
}

struct Asked {
    part: Part,
    kind: String,
}

/// Follows the requests of a check's pages.
pub(crate) struct Traffic {
    site: String,
    asked: HashMap<String, Asked>,
    /// Passes of requests that nobody has said yet what they are for.
    passes: HashMap<String, Vec<PassSeen>>,
}

fn text<'a>(event: &'a Value, path: &str) -> &'a str {
    event
        .pointer(path)
        .and_then(Value::as_str)
        .unwrap_or_default()
}

impl Traffic {
    pub(crate) fn new(site: &str) -> Self {
        Self {
            site: site.to_owned(),
            asked: HashMap::new(),
            passes: HashMap::new(),
        }
    }

    /// Reads the report `name` of [`NETWORK_EVENTS`]; `frame` is the page's own frame.
    pub(crate) fn hear(
        &mut self,
        name: &str,
        event: &Value,
        frame: &str,
        now: SystemTime,
    ) -> Option<PageNote> {
        let id = text(event, "/requestId").to_owned();
        match name {
            "Network.requestWillBeSent" => self.asked_for(id, event, frame),
            "Network.requestWillBeSentExtraInfo" => self.passes_of(id, event, now),
            "Network.responseReceived" => self.answered(&id, event),
            "Network.responseReceivedExtraInfo" => pass_that_came(event),
            "Network.loadingFailed" => self.failed(&id, event),
            _ => None,
        }
    }

    fn asked_for(&mut self, id: String, event: &Value, frame: &str) -> Option<PageNote> {
        let is_page = text(event, "/type") == "Document" && text(event, "/frameId") == frame;
        let part = if is_page {
            self.asked.clear();
            self.passes.retain(|other, _| *other == id);
            Part::Page
        } else {
            self.part_of(text(event, "/request/url"))?
        };
        if self.asked.len() < MAX_REQUESTS {
            let kind = plain(text(event, "/type"), 20);
            self.asked.insert(id.clone(), Asked { part, kind });
        }
        self.pass_note(&id)
    }

    fn part_of(&self, address: &str) -> Option<Part> {
        let url = url::Url::parse(address).ok()?;
        match url.host_str()? {
            WIDGET_HOST => Some(Part::Widget),
            host if host == self.site && url.path().starts_with(CHALLENGE_FILES) => {
                Some(Part::ChallengeFile)
            }
            _ => None,
        }
    }

    fn passes_of(&mut self, id: String, event: &Value, now: SystemTime) -> Option<PageNote> {
        let cookies = event.get("associatedCookies")?.as_array()?;
        if self.passes.len() >= MAX_REQUESTS {
            self.passes.clear();
        }
        let passes = cookies.iter().filter_map(|entry| pass_sent(entry, now));
        self.passes.insert(id.clone(), passes.collect());
        self.pass_note(&id)
    }

    /// The two reports of a request come in any order; only those for the page itself count.
    fn pass_note(&mut self, id: &str) -> Option<PageNote> {
        if self.asked.get(id)?.part != Part::Page {
            self.passes.remove(id);
            return None;
        }
        self.passes.remove(id).map(PageNote::AskedWith)
    }

    fn answered(&self, id: &str, event: &Value) -> Option<PageNote> {
        let status = event.pointer("/response/status")?.as_u64()?;
        if status < 400 {
            return None;
        }
        self.not_loaded(id, format!("status {status}"))
    }

    fn failed(&self, id: &str, event: &Value) -> Option<PageNote> {
        if event.get("canceled").and_then(Value::as_bool) == Some(true) {
            return None; // the page moved on
        }
        let blocked = plain(text(event, "/blockedReason"), 40);
        let error = plain(text(event, "/errorText"), 60);
        let why = if blocked.is_empty() {
            error
        } else {
            format!("{error} ({blocked})")
        };
        self.not_loaded(id, why)
    }

    fn not_loaded(&self, id: &str, why: String) -> Option<PageNote> {
        let asked = self
            .asked
            .get(id)
            .filter(|asked| asked.part != Part::Page)?;
        Some(PageNote::NotLoaded {
            what: asked.part,
            kind: asked.kind.clone(),
            why,
        })
    }
}

/// A pass among the cookies the browser had for a request.
fn pass_sent(entry: &Value, now: SystemTime) -> Option<PassSeen> {
    let cookie = entry.get("cookie")?;
    if text(cookie, "/name") != CLEARANCE_COOKIE {
        return None;
    }
    let reasons = entry.get("blockedReasons").and_then(Value::as_array);
    let reasons: Vec<String> = reasons
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(|reason| plain(reason, 40))
        .collect();
    let has = |name: &str| cookie.get(name).and_then(Value::as_bool) == Some(true);
    Some(PassSeen {
        value: CookieValue::new(text(cookie, "/value")),
        reach: Reach {
            whole_domain: text(cookie, "/domain").starts_with('.'),
            path: text(cookie, "/path").to_owned(),
            secure: has("secure"),
            partitioned: Some(cookie.get("partitionKey").is_some_and(|key| !key.is_null())),
            secs_left: cookie
                .get("expires")
                .and_then(Value::as_f64)
                .and_then(|end| secs_until(end, now)),
        },
        held_back: (!reasons.is_empty()).then(|| reasons.join(", ")),
    })
}

/// The pass a response sets, whichever file it came with.
fn pass_that_came(event: &Value) -> Option<PageNote> {
    let headers = event.get("headers")?.as_object()?;
    let line = headers
        .iter()
        .filter(|(name, _)| name.eq_ignore_ascii_case("set-cookie"))
        .filter_map(|(_, lines)| lines.as_str())
        .flat_map(str::lines)
        .rfind(|line| line.split('=').next().map(str::trim) == Some(CLEARANCE_COOKIE))?;
    let mut parts = line.split(';').map(str::trim);
    let value = parts.next()?.split_once('=')?.1;
    let rest: Vec<(String, &str)> = parts
        .map(|part| part.split_once('=').unwrap_or((part, "")))
        .map(|(name, value)| (name.trim().to_ascii_lowercase(), value.trim()))
        .collect();
    let find = |name: &str| {
        rest.iter()
            .find(|(known, _)| known == name)
            .map(|(_, value)| *value)
    };
    let refused = event
        .pointer("/blockedCookies/0/blockedReasons/0")
        .and_then(Value::as_str);
    (!value.is_empty()).then(|| {
        PageNote::PassCame(PassSeen {
            value: CookieValue::new(value),
            reach: Reach {
                whole_domain: find("domain").is_some(),
                path: find("path").unwrap_or("/").to_owned(),
                secure: find("secure").is_some(),
                partitioned: Some(find("partitioned").is_some()),
                secs_left: find("max-age").and_then(|age| age.parse::<u64>().ok()),
            },
            held_back: refused.map(|reason| plain(reason, 40)),
        })
    })
}

#[cfg(test)]
#[path = "page_notes_tests.rs"]
mod tests;

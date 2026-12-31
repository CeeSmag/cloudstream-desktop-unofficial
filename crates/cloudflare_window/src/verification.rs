//! Evidence from the browser's main navigation and the verification lifecycle.

use cloudflare_bridge::{IdentityHeaders, PassCookie, CLEARANCE_COOKIE};
use url::Url;

use crate::page_notes::PageNote;

/// The browser's cookies for the challenged address, with their attributes.
pub(crate) type Cookies = Vec<PassCookie>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct DocumentId(pub(crate) u64);

/// Statuses that Cloudflare's gate itself answers with (a block, a rate limit, an overloaded or paused
/// site). The site can send them too, so the status alone does not say who answered.
const GATE_STATUSES: [u16; 3] = [403, 429, 503];

/// What kind of body a response declares in its `Content-Type`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum BodyKind {
    /// `text/html`: a page, which is also how Cloudflare answers a browser navigation itself.
    Html,
    /// `text/plain`: how Cloudflare answers a non-browser client itself (`error code: 1020`).
    PlainText,
    /// Any other declared type (JSON, XML…): data written by the site, never one of Cloudflare's pages.
    Structured,
    /// No type, or an empty one.
    Undeclared,
}

impl BodyKind {
    fn from_content_type(value: Option<&str>) -> Self {
        let mime = value
            .and_then(|value| value.split(';').next())
            .map(str::trim)
            .unwrap_or_default();
        if mime.is_empty() {
            Self::Undeclared
        } else if mime.eq_ignore_ascii_case("text/html") {
            Self::Html
        } else if mime.eq_ignore_ascii_case("text/plain") {
            Self::PlainText
        } else {
            Self::Structured
        }
    }
}

#[derive(Debug)]
pub(crate) struct MainResponse {
    pub(crate) url: Url,
    pub(crate) status: u16,
    pub(crate) challenge: bool,
    pub(crate) body: BodyKind,
    pub(crate) attachment: bool,
    pub(crate) redirect: Option<Url>,
}

impl MainResponse {
    pub(crate) fn from_headers(
        url: Url,
        status: u16,
        header: impl Fn(&str) -> Option<String>,
    ) -> Self {
        let redirect = (300..400)
            .contains(&status)
            .then(|| url.join(&header("location")?).ok())
            .flatten();
        Self {
            url,
            status,
            redirect,
            challenge: header("cf-mitigated")
                .as_deref()
                .is_some_and(is_challenge_header),
            body: BodyKind::from_content_type(header("content-type").as_deref()),
            attachment: header("content-disposition")
                .as_deref()
                .is_some_and(is_attachment),
        }
    }

    pub(crate) fn is_interstitial(&self) -> bool {
        self.challenge && self.body == BodyKind::Html && !self.attachment
    }

    /// The site itself answered, whatever it said: Cloudflare's gate is behind the browser. A 404 or a
    /// 500 is the site's own answer. A [`GATE_STATUSES`] status can still be the gate's (a block or a
    /// rate limit, which no cookie opens), so it counts only when its body says the site wrote it.
    ///
    /// The window's navigation asks for HTML, and Cloudflare answers a browser with an HTML page (a
    /// non-browser client with plain text). A site's API that refuses a request without its own headers
    /// answers with data instead (JSON, XML), and that is the site speaking. A site that set up a
    /// Cloudflare block rule with a custom JSON body would be read as the site too; the cost is small,
    /// because no credentials are handed over for it and the plugin then gets, through the browser, the
    /// same answer a browser gets.
    pub(crate) fn site_answered(&self) -> bool {
        !self.challenge
            && self.status >= 200
            && (!GATE_STATUSES.contains(&self.status) || self.body == BodyKind::Structured)
    }

    pub(crate) fn leaves_origin(&self, target: &Url) -> bool {
        self.url.origin() != target.origin()
            || self
                .redirect
                .as_ref()
                .is_some_and(|url| url.origin() != target.origin())
    }
}

#[derive(Debug)]
pub(crate) struct BrowserIdentity {
    pub(crate) agent: String,
    pub(crate) headers: IdentityHeaders,
    pub(crate) cookies: Cookies,
}

#[derive(Debug)]
pub(crate) struct ObservedResponse {
    pub(crate) document: DocumentId,
    pub(crate) response: MainResponse,
    pub(crate) cookies: Cookies,
}

#[derive(Debug)]
pub(crate) enum BrowserEvent {
    Ready,
    Started(DocumentId),
    Committed(DocumentId, Url),
    Response(ObservedResponse),
    Identity(Result<BrowserIdentity, String>),
    /// The viewer pressed in this page. On Windows the keyboard tells it, which goes to the page then:
    /// the card never takes it by itself.
    Pressed(DocumentId),
    /// A computer in the viewer's own network answered under this public name.
    #[cfg_attr(not(windows), allow(dead_code))]
    LedHome(String),
    /// Something for the detailed log alone.
    #[cfg_attr(not(windows), allow(dead_code))]
    Note(PageNote),
    Unavailable(String),
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Decision {
    Wait,
    /// A challenge was passed: the cookies (and browser identity) are the credentials to hand over.
    Passed(Cookies),
    /// The browser was never challenged: only the sidecar's own connection is. There is nothing to hand
    /// over, so the sidecar must make this origin's requests through the browser document.
    BrowserClear,
    /// The browser was never challenged and the target origin redirected this request to another origin
    /// (for example a permanent domain move). The browser aborts the off-origin load and returns the
    /// redirect so the sidecar's guarded HTTP client can validate and follow it.
    Redirect {
        status: u16,
        location: Url,
    },
    Unconfirmed,
}

pub(crate) struct Verification {
    target: Url,
    effective_target: Url,
    /// What the browser held before the check.
    baseline: Cookies,
    /// What it held when the site last sent a challenge page: the site did not take those passes.
    refused: Cookies,
    current: Option<DocumentId>,
    challenge: Option<DocumentId>,
    committed: Option<DocumentId>,
    /// The document in the window may be seen while the next one is on its way: it is a challenge
    /// page as well, or there is none yet.
    may_see_last: bool,
    encountered_challenge: bool,
}

impl Verification {
    pub(crate) fn new(target: Url, baseline: Cookies) -> Self {
        Self {
            effective_target: target.clone(),
            target,
            baseline,
            refused: Vec::new(),
            current: None,
            challenge: None,
            committed: None,
            may_see_last: true,
            encountered_challenge: false,
        }
    }

    pub(crate) fn start(&mut self, document: DocumentId) {
        if let Some(last) = self.committed {
            self.may_see_last = self.challenge == Some(last);
        }
        self.current = Some(document);
        self.challenge = None;
        self.committed = None;
    }

    pub(crate) fn commit(&mut self, document: DocumentId) {
        if self.current == Some(document) {
            self.committed = Some(document);
        }
    }

    pub(crate) fn visible_document(&self) -> Option<DocumentId> {
        self.challenge.filter(|id| self.committed == Some(*id))
    }

    /// The challenge page that comes next, once its response is there. The viewer may see it from
    /// its first script on, unless something they may not see would shine through until then.
    pub(crate) fn next_document(&self) -> Option<DocumentId> {
        self.challenge
            .filter(|_| self.committed.is_none() && self.may_see_last)
    }

    pub(crate) fn response(
        &mut self,
        document: DocumentId,
        response: &MainResponse,
        cookies: Cookies,
    ) -> Decision {
        if self.current != Some(document) {
            return Decision::Wait;
        }
        self.challenge = None;
        if self.target.origin() != response.url.origin() {
            return Decision::Unconfirmed;
        }
        if response.is_interstitial() && matches_target(&self.effective_target, &response.url) {
            self.encountered_challenge = true;
            self.challenge = Some(document);
            self.refused = cookies;
            return Decision::Wait;
        }
        if self.is_passage(response, &cookies) {
            return Decision::Passed(self.without_old_passes(cookies));
        }
        if self.is_browser_clear(response) {
            return Decision::BrowserClear;
        }
        if let Some((status, location)) = self.browser_redirect(response) {
            return Decision::Redirect { status, location };
        }
        self.follow_same_origin_hop(response);
        self.unsettled(response)
    }

    /// Advances `effective_target` across a verified same-origin HTTP redirect so canonicalization
    /// (for example `/title` -> `/title/`) can still display and pass a challenge on the destination.
    fn follow_same_origin_hop(&mut self, response: &MainResponse) {
        if response.challenge
            || !matches!(response.status, 301 | 302 | 303 | 307 | 308)
            || !matches_target(&self.effective_target, &response.url)
        {
            return;
        }
        if let Some(location) = response
            .redirect
            .as_ref()
            .filter(|location| location.origin() == self.target.origin())
        {
            self.effective_target = location.clone();
        }
    }

    /// Neither passed nor clear: a redirect or a challenge page is still in progress, anything else is
    /// not evidence of a passage.
    fn unsettled(&self, response: &MainResponse) -> Decision {
        if response.leaves_origin(&self.target)
            || (!response.challenge && !(300..400).contains(&response.status))
        {
            Decision::Unconfirmed
        } else {
            Decision::Wait
        }
    }

    /// The browser went straight through (no challenge was ever shown to it) and the approved origin
    /// answered with an HTTP redirect to another HTTP(S) origin. A redirect after a challenge without a
    /// fresh clearance cookie is *never* this: it stays unconfirmed.
    fn browser_redirect(&self, response: &MainResponse) -> Option<(u16, Url)> {
        if self.encountered_challenge
            || response.challenge
            || response.attachment
            || !matches!(response.status, 301 | 302 | 303 | 307 | 308)
            || response.url.origin() != self.target.origin()
        {
            return None;
        }
        let location = response.redirect.as_ref()?;
        let valid_target = matches!(location.scheme(), "http" | "https")
            && location.username().is_empty()
            && location.password().is_none()
            && location.origin() != self.target.origin();
        valid_target.then(|| (response.status, location.clone()))
    }

    /// The browser went straight through (no challenge was ever shown to it) and landed on a same-origin
    /// document. A challenge followed by a missing or stale cookie is *not* this: that stays unconfirmed.
    fn is_browser_clear(&self, response: &MainResponse) -> bool {
        !self.encountered_challenge
            && !response.challenge
            && !response.attachment
            && response.site_answered()
            && !(300..400).contains(&response.status)
            && response.url.origin() == self.target.origin()
    }

    fn is_passage(&self, response: &MainResponse, cookies: &Cookies) -> bool {
        let url_matches = if self.encountered_challenge {
            response.url.origin() == self.target.origin()
        } else {
            matches_target(&self.effective_target, &response.url)
        };
        response.site_answered()
            && url_matches
            && cookies
                .iter()
                .any(|cookie| is_pass(cookie) && !self.is_from_before(cookie))
    }

    /// True for what the browser held already when a site that then challenged it was first asked.
    fn is_from_before(&self, cookie: &PassCookie) -> bool {
        self.encountered_challenge && self.baseline.iter().any(|old| old.same_credential(cookie))
    }

    /// `cookies` without the passes the site did not take. They can lie beside the new one, when only
    /// one of the two is bound to the site it was got on.
    fn without_old_passes(&self, cookies: Cookies) -> Cookies {
        cookies
            .into_iter()
            .filter(|cookie| !(is_pass(cookie) && self.is_from_before(cookie)))
            .collect()
    }

    /// True when `cookies` hold a pass that came after the last challenge page, so the one that comes
    /// now was sent in spite of it. One from before that page says nothing of the viewer's answer.
    pub(crate) fn has_untried_pass(&self, cookies: &Cookies) -> bool {
        let is_known = |cookie: &PassCookie| {
            let mut known = self.baseline.iter().chain(&self.refused);
            known.any(|old| old.same_credential(cookie))
        };
        cookies
            .iter()
            .any(|cookie| is_pass(cookie) && !is_known(cookie))
    }
}

fn is_pass(cookie: &PassCookie) -> bool {
    cookie.name() == CLEARANCE_COOKIE && !cookie.value().is_empty()
}

/// Every answer of the site itself is worth a look: one that lets the browser in because of the pass it
/// holds, and a challenge page because of the passes it was sent in spite of.
pub(crate) fn should_read_cookies(target: &Url, response: &MainResponse) -> bool {
    response.url.origin() == target.origin()
}

pub(crate) fn matches_target(target: &Url, candidate: &Url) -> bool {
    target.origin() == candidate.origin()
        && target.path() == candidate.path()
        && target
            .query_pairs()
            .filter(|(name, _)| !name.starts_with("__cf_chl_"))
            .all(|pair| candidate.query_pairs().any(|found| found == pair))
}

pub(crate) fn is_challenge_header(value: &str) -> bool {
    value.trim().eq_ignore_ascii_case("challenge")
}

fn is_attachment(value: &str) -> bool {
    value
        .split(';')
        .next()
        .is_some_and(|kind| kind.trim().eq_ignore_ascii_case("attachment"))
}

#[cfg(test)]
#[path = "verification_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "verification_race_tests.rs"]
mod race_tests;

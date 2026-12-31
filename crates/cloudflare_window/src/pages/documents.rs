//! Keeps documents of the viewer's own network out of a plugin's browser windows: the answer for a
//! document waits here, before there is a page, and one that a computer at home gave is refused.
//!
//! The browser names the computer in a message of its own just before the answer waits. For what it
//! kept from an earlier visit there is no such message; it names the computer it once got that from
//! only when the page is let come ([`Answer`]).

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;

use cloudflare_window::page_address::came_from_home;
use serde::Deserialize;
use serde_json::{json, Value};
use url::Url;
use windows_webview::{WebView, WebViewHost};

use super::tab_events::report;

/// Every document waits when its answer is there.
pub(super) const HOLD_ANSWERS: &str =
    r#"{"patterns":[{"resourceType":"Document","requestStage":"Response"}]}"#;
/// The same, and before it is asked for: the plugin may bring the page itself.
pub(super) const HOLD_REQUESTS_TOO: &str = r#"{"patterns":[{"resourceType":"Document","requestStage":"Request"},{"resourceType":"Document","requestStage":"Response"}]}"#;

/// The browser's messages about the computers that answered.
pub(super) const TOLD: &str = "Network.responseReceivedExtraInfo";
pub(super) const WAITS: &str = "Fetch.requestPaused";
pub(super) const ANSWERED: &str = "Network.responseReceived";

const FORGET: &str = "Network.clearBrowserCache";

/// These come for every file of a page; only a document's is asked for, right after it came.
const MOST_TOLD: usize = 32;
/// The page has not changed since the browser kept it: what it kept is what will be shown.
const NOT_MODIFIED: u16 = 304;

/// Which computer the answer for a document came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Source {
    /// One in the viewer's own network.
    Home,
    /// One on the internet, or it came through a proxy.
    Elsewhere,
    /// The browser kept it from an earlier visit, or it did not say.
    Memory,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Told {
    request_id: String,
    status_code: Option<u16>,
    #[serde(rename = "resourceIPAddressSpace")]
    network: Option<String>,
}

/// What the browser said about the last answers.
#[derive(Default)]
pub(super) struct Sources {
    told: RefCell<VecDeque<(String, Source)>>,
}

impl Sources {
    pub(super) fn hear(&self, message: &str) {
        let Ok(told) = serde_json::from_str::<Told>(message) else {
            return;
        };
        let source = match told.network.as_deref() {
            // The computer that says "not modified" is not the one that once sent the page.
            _ if told.status_code == Some(NOT_MODIFIED) => return,
            Some("Public" | "Unknown") => Source::Elsewhere,
            Some(_) => Source::Home,
            None => return,
        };
        let mut all = self.told.borrow_mut();
        if all.len() >= MOST_TOLD {
            all.pop_front();
        }
        all.push_back((told.request_id, source));
    }

    /// Where the waiting answer came from. Each is told once: the next answer to the same request,
    /// after a redirect, has a message of its own.
    pub(super) fn of(&self, waiting: &Waiting) -> Source {
        let mut source = Source::Memory;
        self.told.borrow_mut().retain(|(request, told)| {
            let is_it = Some(request) == waiting.network_id.as_ref();
            if is_it && source != Source::Home {
                source = *told;
            }
            !is_it
        });
        source
    }
}

/// A document's request or answer that the browser holds back until it is told how to go on.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Waiting {
    request_id: String,
    network_id: Option<String>,
    pub(super) frame_id: String,
    request: Request,
    response_status_code: Option<u16>,
    response_error_reason: Option<String>,
}

#[derive(Deserialize)]
struct Request {
    url: String,
}

impl Waiting {
    pub(super) fn url(&self) -> Option<Url> {
        Url::parse(&self.request.url).ok()
    }

    /// The name that cookies of its site have.
    pub(super) fn site(&self) -> String {
        site(&self.request.url)
    }

    pub(super) fn has_answer(&self) -> bool {
        self.response_status_code.is_some() || self.response_error_reason.is_some()
    }

    pub(super) fn is_redirect(&self) -> bool {
        self.response_status_code
            .is_some_and(|status| (300..400).contains(&status))
    }

    pub(super) fn go_on(&self, page: &WebView) {
        let details = json!({"requestId": self.request_id});
        command(page, "Fetch.continueRequest", &details);
    }

    /// Whether a site's page is there, not only a word where it has moved to or that nobody answered.
    pub(super) fn is_a_page(&self) -> bool {
        self.response_status_code.is_some() && !self.is_redirect()
    }

    /// The browser forgets what it kept and asks the site: then it names the computer before the page
    /// is there, and scripts meant for the page still reach it.
    pub(super) fn ask_again(self, page: &WebView) {
        let same = json!([{"name": "Location", "value": self.request.url}]);
        let details =
            json!({"requestId": self.request_id, "responseCode": 307, "responseHeaders": same});
        let window = page.clone();
        let forgotten = page.call_dev_tools_protocol_method(FORGET, "{}", move |_| {
            command(&window, "Fetch.fulfillRequest", &details);
        });
        report(FORGET, forgotten);
    }

    /// The browser shows a note of its own in the place of the page.
    pub(super) fn refuse(&self, page: &WebView) {
        let details = json!({"requestId": self.request_id, "errorReason": "BlockedByClient"});
        command(page, "Fetch.failRequest", &details);
    }

    /// Shows the plugin's page in the place of the site's, which is not asked.
    pub(super) fn answer_with(&self, page: &WebView, body: &str) {
        let kind = json!([{"name": "Content-Type", "value": "text/html; charset=utf-8"}]);
        let details = json!({"requestId": self.request_id, "responseCode": 200, "responseHeaders": kind, "body": body});
        command(page, "Fetch.fulfillRequest", &details);
    }
}

/// Waits until the browser has said what it had to say so far: about once in a thousand pages it names
/// the computer only after the answer waits.
pub(super) fn when_told(page: &WebView, done: impl FnOnce() + 'static) {
    let asked = page.call_dev_tools_protocol_method("Page.getNavigationHistory", "{}", |_| done());
    report("a second look at a page", asked);
}

/// Deletes the answers the browser kept, one from home among them: such an answer may only say where
/// the page has moved to, and the browser would go there without asking again.
pub(super) fn forget_answers(page: &WebView) {
    command(page, FORGET, &json!({}));
}

/// Makes a window hold back the answers for its documents; `done` hears whether it does.
pub(super) fn hold_answers(page: &WebView, done: impl FnOnce(bool) + 'static) {
    let steps = [("Network.enable", "{}"), ("Fetch.enable", HOLD_ANSWERS)];
    let (left, done) = (
        Rc::new(Cell::new(steps.len())),
        Rc::new(Cell::new(Some(done))),
    );
    for (method, details) in steps {
        let (left, all_done) = (Rc::clone(&left), Rc::clone(&done));
        // The browser does not answer in order.
        let finish = move |result: windows_webview::Result<String>| {
            left.set(left.get().saturating_sub(1));
            if result.is_ok() && left.get() > 0 {
                return;
            }
            if let Some(done) = all_done.take() {
                done(result.is_ok());
            }
        };
        let asked = page.call_dev_tools_protocol_method(method, details, finish);
        if asked.is_err() {
            return done.take().into_iter().for_each(|done| done(false));
        }
    }
}

fn command(page: &WebView, method: &'static str, details: &Value) {
    let done = move |result| {
        if let Err(error) = result {
            // The page may have been left meanwhile, and its request with it.
            tracing::debug!(%error, method, "the page browser refused a step");
        }
    };
    let asked = page.call_dev_tools_protocol_method(method, &details.to_string(), done);
    report(method, asked);
}

/// Something of a page has arrived; for a document this comes before the page is there.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Answer {
    #[serde(rename = "type")]
    kind: String,
    pub(super) frame_id: Option<String>,
    response: Response,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Response {
    url: String,
    #[serde(default, rename = "remoteIPAddress")]
    remote_ip: String,
    #[serde(default)]
    remote_port: i64,
    #[serde(default)]
    from_service_worker: bool,
}

impl Answer {
    pub(super) fn site(&self) -> String {
        site(&self.response.url)
    }

    fn url(&self) -> Option<Url> {
        Url::parse(&self.response.url).ok()
    }

    /// Whether this is the document at `address`; the place in the page does not count.
    pub(super) fn is_page_at(&self, address: &str) -> bool {
        let page = Url::parse(address).ok().map(|mut page| {
            page.set_fragment(None);
            page
        });
        self.kind == "Document" && page.is_some() && page == self.url()
    }

    pub(super) fn is_from_home(&self) -> bool {
        let port = u16::try_from(self.response.remote_port).unwrap_or(0);
        self.url()
            .is_some_and(|url| came_from_home(&url, &self.response.remote_ip, port))
    }

    /// Whether the browser said at all where this is from. It does so for what it kept, too; a
    /// script that a site left in the browser to answer for it has no address.
    pub(super) fn is_told(&self) -> bool {
        !self.response.remote_ip.is_empty() || self.response.from_service_worker
    }
}

/// The name that cookies of this address have; empty for an address without one.
fn site(address: &str) -> String {
    let url = Url::parse(address).ok();
    let host = url.as_ref().and_then(Url::host_str);
    host.unwrap_or_default().to_owned()
}

/// Listens to the browser's messages of one kind.
pub(super) fn listen<T: serde::de::DeserializeOwned>(
    host: &WebViewHost,
    message: &'static str,
    mut hear: impl FnMut(T) + 'static,
) -> windows_webview::Result<()> {
    let heard = host
        .webview()
        .on_dev_tools_protocol_event(message, move |args| {
            match serde_json::from_str(&args.parameter_object_as_json()) {
                Ok(event) => hear(event),
                Err(error) => tracing::warn!(%error, message, "the browser said something unknown"),
            }
        })?;
    host.retain(heard);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn waiting(request: &str, status: Option<u16>) -> Waiting {
        let paused = json!({
            "requestId": "interception-1", "networkId": request, "frameId": "F",
            "request": {"url": "http://shop.test:81/a#b", "method": "GET"},
            "responseStatusCode": status,
        });
        serde_json::from_value(paused).expect("a waiting document")
    }

    fn told(sources: &Sources, request: &str, status: u16, network: &str) {
        let message = json!({"requestId": request, "statusCode": status, "resourceIPAddressSpace": network, "headers": {}});
        sources.hear(&message.to_string());
    }

    fn answer(kind: &str, response: Value) -> Answer {
        let mut all =
            json!({"type": kind, "frameId": "F", "response": {"url": "http://shop.test/a"}});
        let known = all.get_mut("response").and_then(Value::as_object_mut);
        known
            .expect("fields")
            .extend(response.as_object().cloned().unwrap_or_default());
        serde_json::from_value(all).expect("an answer")
    }

    #[test]
    fn the_computer_that_answered_is_known_before_the_page_is_there() {
        for (network, source) in [
            ("Public", Source::Elsewhere),
            ("Unknown", Source::Elsewhere), // through a proxy
            ("Local", Source::Home),
            ("Private", Source::Home),
            ("Loopback", Source::Home),
            ("SomethingNew", Source::Home),
        ] {
            let sources = Sources::default();
            told(&sources, "1", 200, network);
            assert_eq!(sources.of(&waiting("2", Some(200))), Source::Memory);
            assert_eq!(sources.of(&waiting("1", Some(200))), source, "{network}");
            let again = sources.of(&waiting("1", Some(200)));
            assert_eq!(again, Source::Memory, "the next answer has its own word");
        }
    }

    #[test]
    fn a_word_that_says_nothing_of_the_page_does_not_count() {
        let sources = Sources::default();
        told(&sources, "1", NOT_MODIFIED, "Public");
        sources.hear(r#"{"requestId":"1","statusCode":200}"#);
        sources.hear("nonsense");
        assert_eq!(sources.of(&waiting("1", Some(200))), Source::Memory);
        told(&sources, "1", 200, "Local");
        told(&sources, "1", 200, "Public");
        assert_eq!(sources.of(&waiting("1", Some(200))), Source::Home);
    }

    #[test]
    fn a_page_with_many_files_does_not_fill_the_memory() {
        let sources = Sources::default();
        for file in 0..MOST_TOLD * 3 {
            told(&sources, &file.to_string(), 200, "Public");
        }
        assert_eq!(sources.told.borrow().len(), MOST_TOLD);
        let last = (MOST_TOLD * 3 - 1).to_string();
        assert_eq!(sources.of(&waiting(&last, Some(200))), Source::Elsewhere);
    }

    #[test]
    fn a_waiting_document_is_read() {
        assert!(!waiting("1", None).has_answer());
        assert!(waiting("1", Some(200)).has_answer());
        assert!(!waiting("1", Some(200)).is_redirect());
        assert!(waiting("1", Some(301)).is_redirect());
        assert!(waiting("1", Some(200)).is_a_page() && waiting("1", Some(404)).is_a_page());
        assert!(!waiting("1", Some(301)).is_a_page());
        assert_eq!(waiting("1", None).site(), "shop.test");
        let dead = json!({"requestId": "1", "frameId": "F", "request": {"url": "x"}, "responseErrorReason": "Failed"});
        let dead: Waiting = serde_json::from_value(dead).expect("a dead address");
        assert!(dead.has_answer() && !dead.is_a_page());
        assert_eq!((dead.url(), dead.site()), (None, String::new()));
    }

    #[test]
    fn an_answer_says_whose_page_it_is() {
        let from = |ip: &str, port: i64| {
            answer(
                "Document",
                json!({"remoteIPAddress": ip, "remotePort": port}),
            )
        };
        assert!(from("192.168.1.1", 80).is_from_home());
        assert!(from("[::1]", 80).is_from_home());
        assert!(!from("127.0.0.1", 3128).is_from_home(), "a proxy");
        assert!(!from("93.184.216.34", 80).is_from_home());
        assert!(from("93.184.216.34", 80).is_told());
        assert!(!from("", 0).is_told());
        assert!(!answer("Document", json!({"fromDiskCache": true})).is_told());
        assert!(answer("Document", json!({"fromServiceWorker": true})).is_told());
    }

    #[test]
    fn only_the_document_at_the_address_is_the_page() {
        let page = answer("Document", json!({}));
        assert!(page.is_page_at("http://shop.test/a"));
        assert!(page.is_page_at("http://shop.test/a#place"));
        assert!(!page.is_page_at("http://shop.test/b"));
        assert!(!page.is_page_at(""));
        assert!(!answer("Script", json!({})).is_page_at("http://shop.test/a"));
    }
}

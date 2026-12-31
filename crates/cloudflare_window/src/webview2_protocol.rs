//! Correlates WebView2's top-level document and intercepts its response before it can paint.
//!
//! A page's first script runs 1 to 4 ms after the page arrived. Showing the page only then was a race
//! that pages the app itself had asked for lost: they began as hidden ones. So the response waits
//! here until the check has judged it and, if its page may be seen, shown it (`Observer::admit`).
//!
//! The page itself is left to the browser and the viewer: no script of ours runs in it and nothing is
//! listened to that it could say. In the viewer's own test, checks with a script in the page were
//! refused and the same checks without one passed (`tests/check_pages_are_left_alone.rs`).

#[path = "webview2_reports.rs"]
mod reports;
#[path = "webview2_response.rs"]
mod response;

use serde_json::{json, Value};

use super::*;
use cloudflare_window::page_address::came_from_home;

use crate::page_notes::PageNote;
use crate::verification::{should_read_cookies, MainResponse, ObservedResponse};
use response::PausedResponse;

pub(super) struct Observer {
    pub(super) source: BrowserSource,
    host: Weak<WebViewHost>,
    pub(super) committed: Cell<Option<DocumentId>>,
    document: Cell<Option<DocumentId>>,
    frame: RefCell<String>,
    loader: RefCell<Option<MainLoader>>,
    /// The response the check has been told of and has not let in yet.
    held: RefCell<Option<HeldResponse>>,
    /// The page of that response, until it is in the window.
    next: Cell<Option<DocumentId>>,
    /// The window has moved to the site's small page, whose contents are our own.
    pub(super) is_small_page: Cell<bool>,
}

struct MainLoader {
    request: String,
    loader: String,
    document: DocumentId,
}

struct HeldResponse {
    request: String,
    refuse: bool,
}

impl Observer {
    pub(super) fn new(source: BrowserSource, host: Weak<WebViewHost>) -> Self {
        Self {
            source,
            host,
            committed: Cell::new(None),
            document: Cell::new(None),
            frame: RefCell::default(),
            loader: RefCell::default(),
            held: RefCell::default(),
            next: Cell::new(None),
            is_small_page: Cell::new(false),
        }
    }

    pub(super) fn initialize(self: &Rc<Self>) {
        let observer = Rc::clone(self);
        self.call("Page.enable", "{}", move |_| observer.identify_frame());
    }

    /// The page got the keyboard: the viewer pressed in it.
    fn focused(&self) {
        if let Some(document) = self.committed.get() {
            self.source.send(BrowserEvent::Pressed(document));
        }
    }

    fn identify_frame(self: &Rc<Self>) {
        let observer = Rc::clone(self);
        self.call("Page.getFrameTree", "{}", move |raw| {
            let frame = serde_json::from_str::<Value>(&raw).ok().and_then(|tree| {
                tree.pointer("/frameTree/frame/id")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            });
            let Some(frame) = frame else {
                observer.source.unavailable(
                    "interactive verification is unavailable",
                    "no top-level frame",
                );
                return;
            };
            observer.frame.replace(frame);
            observer.enable_responses();
        });
    }

    fn enable_responses(self: &Rc<Self>) {
        let observer = Rc::clone(self);
        self.call("Network.enable", "{}", move |_| {
            let source = observer.source.clone();
            observer.call(
                "Fetch.enable",
                r#"{"patterns":[{"resourceType":"Document","requestStage":"Response"}]}"#,
                move |_| {
                    source.send(BrowserEvent::Ready);
                },
            );
        });
    }

    pub(super) fn started(&self, document: DocumentId) {
        let Some(host) = self.host.upgrade() else {
            return;
        };
        self.committed.set(None);
        if let Err(error) = host.controller().set_visible(false) {
            self.source
                .unavailable("could not hide the verification document", error);
            return;
        }
        if self.document.replace(Some(document)) != Some(document) {
            self.loader.replace(None);
            self.forget_next();
            self.source.send(BrowserEvent::Started(document));
        }
    }

    /// Looks only at the computer that answered: a fetch for a plugin may not read one at home.
    fn answered(&self, event: &Value) {
        let text = |at: &str| event.pointer(at).and_then(Value::as_str);
        let port = event
            .pointer("/response/remotePort")
            .and_then(Value::as_u64);
        let port = port.and_then(|port| u16::try_from(port).ok()).unwrap_or(0);
        let url = text("/response/url").and_then(|url| Url::parse(url).ok());
        let ip = text("/response/remoteIPAddress").unwrap_or_default();
        let from_home = url.filter(|url| came_from_home(url, ip, port));
        if let Some(name) = from_home.as_ref().and_then(Url::host_str) {
            self.source.send(BrowserEvent::LedHome(name.to_owned()));
        }
    }

    fn request(&self, event: &Value) {
        if event.get("type").and_then(Value::as_str) != Some("Document")
            || event.get("frameId").and_then(Value::as_str) != Some(&*self.frame.borrow())
        {
            return;
        }
        let (Some(request), Some(loader), Some(document)) = (
            event.get("requestId").and_then(Value::as_str),
            event.get("loaderId").and_then(Value::as_str),
            self.document.get(),
        ) else {
            return;
        };
        self.loader.replace(Some(MainLoader {
            request: request.to_owned(),
            loader: loader.to_owned(),
            document,
        }));
    }

    fn committed(&self, event: &Value) {
        if event.pointer("/frame/id").and_then(Value::as_str) != Some(&*self.frame.borrow()) {
            return;
        }
        let loader = self.loader.borrow();
        let Some(loader) = loader.as_ref().filter(|loader| {
            event.pointer("/frame/loaderId").and_then(Value::as_str) == Some(loader.loader.as_str())
                && self.document.get() == Some(loader.document)
        }) else {
            return;
        };
        if let Some(url) = event
            .pointer("/frame/url")
            .and_then(Value::as_str)
            .and_then(|url| Url::parse(url).ok())
        {
            self.committed.set(Some(loader.document));
            self.source
                .send(BrowserEvent::Committed(loader.document, url));
        }
    }

    fn paused(self: &Rc<Self>, paused: PausedResponse) {
        if paused.frame_id != *self.frame.borrow() {
            self.resume(&paused.request_id, false);
            return;
        }
        let Some((document, response)) = self.read_paused(&paused) else {
            self.resume(&paused.request_id, true);
            return;
        };
        if should_read_cookies(&self.source.target, &response) {
            self.observe_cookies(document, paused.request_id, response);
        } else {
            self.release(
                &paused.request_id,
                ObservedResponse {
                    document,
                    response,
                    cookies: Vec::new(),
                },
            );
        }
    }

    fn read_paused(&self, paused: &PausedResponse) -> Option<(DocumentId, MainResponse)> {
        if paused.network_id.is_none() {
            self.source.unavailable(
                "interactive verification is unavailable",
                "the main response has no navigation identifier",
            );
            return None;
        }
        // The loader may already have been replaced by a newer document.
        let document = self
            .loader
            .borrow()
            .as_ref()
            .filter(|loader| Some(loader.request.as_str()) == paused.network_id.as_deref())
            .map(|loader| loader.document)?;
        let response = paused.response().or_else(|| {
            self.source.unavailable(
                "could not read the verification response",
                "the main document had no HTTP response",
            );
            None
        })?;
        if self.source.is_detailed {
            self.source
                .send(BrowserEvent::Note(PageNote::Gate(paused.gate())));
        }
        Some((document, response))
    }

    fn observe_cookies(
        self: &Rc<Self>,
        document: DocumentId,
        request: String,
        response: MainResponse,
    ) {
        let Some(host) = self.host.upgrade() else {
            return;
        };
        let observer = Rc::clone(self);
        let on_error = request.clone();
        if let Err(error) = read_cookies(host.webview(), &self.source.target, move |result| {
            let cookies = result.unwrap_or_else(|error| {
                tracing::warn!(%error, "WebView2 could not read scoped verification cookies");
                Vec::new()
            });
            observer.release(
                &request,
                ObservedResponse {
                    document,
                    response,
                    cookies,
                },
            );
        }) {
            self.resume(&on_error, true);
            self.source
                .unavailable("could not inspect verification cookies", error);
        }
    }

    fn release(&self, request: &str, observed: ObservedResponse) {
        let refuse =
            observed.response.attachment || observed.response.leaves_origin(&self.source.target);
        if self.document.get() != Some(observed.document) {
            self.resume(request, refuse);
            return;
        }
        self.next.set((!refuse).then_some(observed.document));
        self.held.replace(Some(HeldResponse {
            request: request.to_owned(),
            refuse,
        }));
        self.source.send(BrowserEvent::Response(observed));
    }

    /// Lets the page in whose response the check has judged.
    pub(super) fn admit(&self) {
        let held = self.held.take();
        if let Some(held) = held {
            self.resume(&held.request, held.refuse);
        }
    }

    /// Another page is asked for: the browser drops the load of the one that was to come.
    pub(super) fn forget_next(&self) {
        self.held.replace(None);
        self.next.set(None);
    }

    /// True for the page in the window and for the one that comes next.
    pub(super) fn can_show(&self, document: DocumentId) -> bool {
        [self.committed.get(), self.next.get()].contains(&Some(document))
    }

    fn resume(&self, request: &str, refuse: bool) {
        if refuse {
            self.call(
                "Fetch.failRequest",
                &json!({"requestId": request, "errorReason": "Aborted"}).to_string(),
                |_| {},
            );
        } else {
            self.fulfil_or_continue(request);
        }
    }

    /// The site is asked for its small page, but what it answers is not run: a site without one may
    /// send a "not found" page as heavy as any other.
    fn fulfil_or_continue(&self, request: &str) {
        if self.is_small_page.get() {
            self.call("Fetch.fulfillRequest", &small_page(request), |_| {});
        } else {
            self.call(
                "Fetch.continueRequest",
                &json!({"requestId": request}).to_string(),
                |_| {},
            );
        }
    }

    fn call(&self, method: &'static str, params: &str, done: impl FnOnce(String) + 'static) {
        let Some(host) = self.host.upgrade() else {
            return;
        };
        let source = self.source.clone();
        let sent = host
            .webview()
            .call_dev_tools_protocol_method(method, params, move |result| match result {
                Ok(raw) => done(raw),
                Err(error) => source.unavailable(method, error),
            });
        if let Err(error) = sent {
            self.source.unavailable(method, error);
        }
    }
}

/// `<!doctype html><title>.</title>` in base64. Without a body the browser would use the site's.
const EMPTY_PAGE: &str = "PCFkb2N0eXBlIGh0bWw+PHRpdGxlPi48L3RpdGxlPg==";

/// An empty page in the place of the one the site sent.
fn small_page(request: &str) -> String {
    json!({
        "requestId": request,
        "responseCode": 200,
        "responseHeaders": [{"name": "Content-Type", "value": "text/html"}],
        "body": EMPTY_PAGE,
    })
    .to_string()
}

pub(super) fn subscribe(
    native: &WebViewHost,
    observer: &Rc<Observer>,
) -> windows_webview::Result<()> {
    if observer.source.is_detailed {
        reports::listen(native, observer);
    }
    let request = Rc::clone(observer);
    let commit = Rc::clone(observer);
    let paused = Rc::clone(observer);
    let focus = Rc::clone(observer);
    let answer = Rc::clone(observer);
    native.retain_all([
        native.controller().on_got_focus(move || focus.focused())?,
        native
            .webview()
            .on_dev_tools_protocol_event("Network.requestWillBeSent", move |args| {
                if let Ok(event) = serde_json::from_str(&args.parameter_object_as_json()) {
                    request.request(&event);
                }
            })?,
        native
            .webview()
            .on_dev_tools_protocol_event("Network.responseReceived", move |args| {
                if let Ok(event) = serde_json::from_str(&args.parameter_object_as_json()) {
                    answer.answered(&event);
                }
            })?,
        native
            .webview()
            .on_dev_tools_protocol_event("Page.frameNavigated", move |args| {
                if let Ok(event) = serde_json::from_str(&args.parameter_object_as_json()) {
                    commit.committed(&event);
                }
            })?,
        native
            .webview()
            .on_dev_tools_protocol_event("Fetch.requestPaused", move |args| {
                match serde_json::from_str(&args.parameter_object_as_json()) {
                    Ok(event) => paused.paused(event),
                    Err(error) => paused
                        .source
                        .unavailable("could not classify the verification document", error),
                }
            })?,
    ]);
    Ok(())
}

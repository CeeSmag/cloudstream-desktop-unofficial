//! Windows WebView2 hidden isolated resolver powered by CDP `Fetch.enable`.
//!
//! Opens in the helper's one WebView2 browser (`webview2_environment`) with a private named profile
//! per resolve (own cookies and storage, nothing on disk), at the low memory level since nobody
//! sees the page. Blocks blacklisted sub-resources via
//! `Fetch.fulfillRequest`, injects initial request headers on the first document navigation, and
//! reports `interceptUrl` / `additionalUrls` matches plus optional `script` results.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::sync::Arc;

use cloudflare_bridge::MatchedUrl;
use cloudflare_window::resolve_blacklist::{is_blacklisted, ResolveMatcher, UrlDisposition};
use cloudflare_window::runtime_errors::missing_runtime_reason;
use cloudflare_window::webview_memory::{resolve_profile_name, WindowUse};
use serde_json::{json, Value};
use tao::platform::windows::WindowExtWindows;
use tao::window::Window;
use url::Url;
use windows_webview::{ControllerOptions, WebViewHost};

use crate::browser_view::BrowserContext;
use crate::webview2_environment::{set_memory_use, shared_options};

use super::{ResolveBrowserEvent, ResolveBrowserSource, ResolveLaunchSpec};

pub(crate) struct ResolveView {
    slot: Rc<RefCell<Option<Rc<WebViewHost>>>>,
}

impl ResolveView {
    pub(crate) fn open(
        _context: &BrowserContext,
        window: &Rc<Window>,
        spec: ResolveLaunchSpec,
        source: ResolveBrowserSource,
    ) -> Result<Self, (bool, String)> {
        let slot = Rc::new(RefCell::new(None));
        let weak_slot = Rc::downgrade(&slot);
        let env = shared_options(&spec.browser_profile);
        let private = ControllerOptions::new()
            .profile_name(resolve_profile_name(&spec.id))
            .in_private_mode(true);
        let window_ref = Rc::clone(window);
        let err_source = source.clone();
        WebViewHost::builder()
            .environment_options(env)
            .controller_options(private)
            .create_for_hwnd(window.hwnd() as *mut _, move |result| {
                let Some(slot) = weak_slot.upgrade() else {
                    return;
                };
                match result.and_then(|host| install_host(host, &window_ref, spec, source)) {
                    Ok((host, observer)) => {
                        slot.replace(Some(host));
                        observer.initialize();
                    }
                    Err(error) => {
                        let (gone, reason) = map_open_error(error.code().0, &error);
                        err_source.unavailable(gone, reason);
                    }
                }
            })
            .map_err(|error| map_open_error(error.code().0, &error))?;
        Ok(Self { slot })
    }

    pub(crate) fn evaluate(&self, script: &str, done: impl Fn(String) + Send + 'static) {
        let Some(host) = self.slot.borrow().as_ref().map(Rc::clone) else {
            return;
        };
        let _ = host
            .webview()
            .execute_script(script, move |res| done(res.unwrap_or_default()));
    }
}

struct ResolveObserver {
    host: Weak<WebViewHost>,
    source: ResolveBrowserSource,
    initial_url: Url,
    initial_headers: Vec<(String, String)>,
    user_agent_override: Option<String>,
    script: Option<String>,
    matcher: Arc<ResolveMatcher>,
    injected_initial: Cell<bool>,
}

impl ResolveObserver {
    fn new(host: Weak<WebViewHost>, source: ResolveBrowserSource, spec: ResolveLaunchSpec) -> Self {
        let mut initial_headers = spec.headers;
        if let Some(referer) = spec.referer.filter(|r| !r.is_empty()) {
            let has_ref = initial_headers
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case("referer"));
            if !has_ref {
                initial_headers.push(("Referer".to_owned(), referer));
            }
        }
        Self {
            host,
            source,
            initial_url: spec.url,
            initial_headers,
            user_agent_override: spec.user_agent,
            script: spec.script,
            matcher: spec.matcher,
            injected_initial: Cell::new(false),
        }
    }

    fn initialize(self: &Rc<Self>) {
        let obs = Rc::clone(self);
        self.call("Page.enable", "{}", move || obs.enable_network());
    }

    fn enable_network(self: &Rc<Self>) {
        let obs = Rc::clone(self);
        self.call("Network.enable", "{}", move || obs.enable_fetch());
    }

    fn enable_fetch(self: &Rc<Self>) {
        let obs = Rc::clone(self);
        let params = r#"{"patterns":[{"requestStage":"Request"}]}"#;
        self.call("Fetch.enable", params, move || obs.read_default_ua());
    }

    fn read_default_ua(self: &Rc<Self>) {
        let Some(host) = self.host.upgrade() else {
            return;
        };
        let obs = Rc::clone(self);
        let fallback = Rc::clone(self);
        let sent = host
            .webview()
            .execute_script("navigator.userAgent", move |res| {
                if let Ok(raw) = res {
                    let ua = cloudflare_window::script_text(&raw);
                    if !ua.is_empty() {
                        obs.source.send(ResolveBrowserEvent::UserAgent(ua));
                    }
                }
                obs.apply_ua_and_navigate();
            });
        if sent.is_err() {
            fallback.apply_ua_and_navigate();
        }
    }

    fn apply_ua_and_navigate(self: &Rc<Self>) {
        if let Some(ua) = self.user_agent_override.as_deref() {
            let obs = Rc::clone(self);
            let params = json!({"userAgent": ua}).to_string();
            self.call("Network.setUserAgentOverride", &params, move || {
                obs.navigate();
            });
        } else {
            self.navigate();
        }
    }

    fn navigate(&self) {
        let Some(host) = self.host.upgrade() else {
            return;
        };
        if let Err(error) = host.webview().navigate(self.initial_url.as_str()) {
            self.source
                .unavailable(false, format!("resolve navigation failed: {error}"));
        }
    }

    fn on_request_paused(&self, event: &Value) {
        let Some(parsed) = PausedRequest::parse(event) else {
            return;
        };
        if self.script.is_some() {
            self.source.send(ResolveBrowserEvent::RunScript);
        }
        let is_doc = parsed.resource_type == "Document";
        match self.matcher.classify(&parsed.matched.url) {
            UrlDisposition::Intercept => {
                self.source
                    .send(ResolveBrowserEvent::Intercept(parsed.matched));
                self.abort_request(&parsed.request_id);
            }
            UrlDisposition::Additional => {
                let block = !is_doc && is_blacklisted(&parsed.matched.url);
                self.source
                    .send(ResolveBrowserEvent::Additional(parsed.matched));
                if block {
                    self.fulfill_empty(&parsed.request_id);
                } else {
                    self.continue_request(&parsed.request_id, &parsed.raw_headers, is_doc);
                }
            }
            UrlDisposition::Block if !is_doc => self.fulfill_empty(&parsed.request_id),
            UrlDisposition::Block | UrlDisposition::Allow => {
                self.continue_request(&parsed.request_id, &parsed.raw_headers, is_doc);
            }
        }
    }

    fn continue_request(&self, request_id: &str, existing: &[(String, String)], is_doc: bool) {
        let params =
            if is_doc && !self.initial_headers.is_empty() && !self.injected_initial.replace(true) {
                let merged = merge_headers(existing, &self.initial_headers);
                let entries: Vec<Value> = merged
                    .into_iter()
                    .map(|(name, value)| json!({"name": name, "value": value}))
                    .collect();
                json!({"requestId": request_id, "headers": entries}).to_string()
            } else {
                json!({"requestId": request_id}).to_string()
            };
        self.fire_and_forget("Fetch.continueRequest", &params);
    }

    fn fulfill_empty(&self, request_id: &str) {
        let params = json!({
            "requestId": request_id,
            "responseCode": 200,
            "responseHeaders": [{"name": "Content-Type", "value": "text/plain"}],
            "body": ""
        })
        .to_string();
        self.fire_and_forget("Fetch.fulfillRequest", &params);
    }

    fn abort_request(&self, request_id: &str) {
        let params = json!({"requestId": request_id, "errorReason": "Aborted"}).to_string();
        self.fire_and_forget("Fetch.failRequest", &params);
    }

    fn call(&self, method: &'static str, params: &str, done: impl FnOnce() + 'static) {
        let Some(host) = self.host.upgrade() else {
            return;
        };
        let source = self.source.clone();
        let sent = host
            .webview()
            .call_dev_tools_protocol_method(method, params, move |res| match res {
                Ok(_) => done(),
                Err(error) => source.unavailable(false, format!("{method}: {error}")),
            });
        if let Err(error) = sent {
            self.source.unavailable(false, format!("{method}: {error}"));
        }
    }

    fn fire_and_forget(&self, method: &'static str, params: &str) {
        if let Some(host) = self.host.upgrade() {
            let _ = host
                .webview()
                .call_dev_tools_protocol_method(method, params, |_| {});
        }
    }
}

struct PausedRequest {
    request_id: String,
    resource_type: String,
    raw_headers: Vec<(String, String)>,
    matched: MatchedUrl,
}

impl PausedRequest {
    fn parse(event: &Value) -> Option<Self> {
        let request_id = event.get("requestId")?.as_str()?.to_owned();
        let req = event.get("request")?;
        let url = req.get("url")?.as_str()?.to_owned();
        let method = req
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or("GET")
            .to_owned();
        let resource_type = event
            .get("resourceType")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let raw_headers = parse_cdp_headers(req.get("headers"));
        let matched = MatchedUrl {
            url,
            method,
            headers: raw_headers.clone(),
        };
        Some(Self {
            request_id,
            resource_type,
            raw_headers,
            matched,
        })
    }
}

fn parse_cdp_headers(value: Option<&Value>) -> Vec<(String, String)> {
    let Some(map) = value.and_then(Value::as_object) else {
        return Vec::new();
    };
    map.iter()
        .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned())))
        .collect()
}

fn merge_headers(
    existing: &[(String, String)],
    overrides: &[(String, String)],
) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = existing
        .iter()
        .filter(|(name, _)| {
            !overrides
                .iter()
                .any(|(over, _)| over.eq_ignore_ascii_case(name))
        })
        .cloned()
        .collect();
    out.extend(overrides.iter().cloned());
    out
}

fn install_host(
    native: WebViewHost,
    window: &Window,
    spec: ResolveLaunchSpec,
    source: ResolveBrowserSource,
) -> windows_webview::Result<(Rc<WebViewHost>, Rc<ResolveObserver>)> {
    let size = window.inner_size().cast::<i32>();
    native.controller().set_visible(false)?;
    native
        .controller()
        .set_bounds(0, 0, size.width, size.height)?;
    set_memory_use(native.webview(), WindowUse::Resolve);
    let native = Rc::new(native);
    let observer = Rc::new(ResolveObserver::new(Rc::downgrade(&native), source, spec));
    subscribe_handlers(&native, &observer)?;
    Ok((native, observer))
}

fn subscribe_handlers(
    native: &WebViewHost,
    observer: &Rc<ResolveObserver>,
) -> windows_webview::Result<()> {
    let paused = Rc::clone(observer);
    native.retain_all([
        native.webview().on_navigation_starting(|args| {
            let allowed = matches!(
                Url::parse(&args.uri()).as_ref().map(Url::scheme),
                Ok("http" | "https")
            );
            if !allowed {
                let _ = args.set_cancel(true);
            }
        })?,
        native.webview().on_new_window_requested(|args| {
            let _ = args.set_handled(true);
        })?,
        native.webview().on_download_starting(|args| {
            let _ = args.set_cancel(true).and_then(|()| args.set_handled(true));
        })?,
        native
            .webview()
            .on_dev_tools_protocol_event("Fetch.requestPaused", move |args| {
                if let Ok(value) = serde_json::from_str::<Value>(&args.parameter_object_as_json()) {
                    paused.on_request_paused(&value);
                }
            })?,
    ]);
    Ok(())
}

fn map_open_error(code: i32, error: impl std::fmt::Display) -> (bool, String) {
    match missing_runtime_reason(code) {
        Some(reason) => (true, reason.to_owned()),
        None => (false, format!("cannot create resolve WebView2: {error}")),
    }
}

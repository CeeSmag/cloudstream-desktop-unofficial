//! Linux WebKitGTK hidden isolated resolver backed by an ephemeral `WebView` on the shared
//! `WebContext` (in-memory only, zero disk folders, never sharing cookies with the pass profile; the
//! site's clearance is put into it before the page loads).
//!
//! Uses `connect_resource_load_started` and `connect_decide_policy` to observe sub-resources and
//! navigations, blocks non-`http`/`https` schemes, pop-ups, and downloads, and injects initial
//! request headers via `URIRequest` + `MessageHeaders`.

use std::rc::Rc;
use std::sync::Arc;
use std::time::SystemTime;

use cloudflare_bridge::{CookieExpiry, MatchedUrl, PassCookie};
use cloudflare_window::home_guard::HomeGuard;
use cloudflare_window::resolve_blacklist::{ResolveMatcher, UrlDisposition};
use tao::platform::unix::WindowExtUnix;
use tao::window::Window;
use url::Url;
use webkit2gtk::glib::prelude::*;
use webkit2gtk::{
    gio::Cancellable, CookieManagerExt, NavigationPolicyDecision, NavigationPolicyDecisionExt,
    NetworkProxyMode, NetworkProxySettings, PolicyDecision, PolicyDecisionExt, PolicyDecisionType,
    ResponsePolicyDecision, ResponsePolicyDecisionExt, SettingsExt, URIRequest, URIRequestExt,
    URIResponseExt, WebView, WebViewExt, WebsiteDataManagerExt,
};

use crate::browser_view::BrowserContext;
use crate::verification::is_challenge_header;
use crate::webkit_environment::{detach_view, eval_javascript, open_ephemeral_gtk_view};

use super::{ResolveBrowserEvent, ResolveBrowserSource, ResolveLaunchSpec};

/// libsoup's lifetime of a cookie that ends with its browser.
const SESSION: i32 = -1;

pub(crate) struct ResolveView {
    view: WebView,
    container: gtk::Box,
}

impl ResolveView {
    pub(crate) fn open(
        context: &BrowserContext,
        window: &Rc<Window>,
        spec: ResolveLaunchSpec,
        source: ResolveBrowserSource,
    ) -> Result<Self, (bool, String)> {
        let container = window
            .default_vbox()
            .ok_or_else(|| (false, "resolve window has no GTK container".to_owned()))?
            .clone();
        let view = open_ephemeral_gtk_view(context.raw(), &container);
        if !send_through(&view, &spec.guard) {
            detach_view(&container, &view);
            let reason = "nothing keeps the page out of the viewer's network";
            return Err((false, reason.to_owned()));
        }
        configure_user_agent(&view, spec.user_agent.as_deref(), &source);
        install_observers(&view, spec.matcher, spec.script.is_some(), source);
        let request = initial_request(&spec.url, spec.referer.as_deref(), &spec.headers);
        load_with_clearance(&view, spec.clearance.as_ref(), request);
        Ok(Self { view, container })
    }

    pub(crate) fn evaluate(&self, script: &str, done: impl Fn(String) + Send + 'static) {
        eval_javascript(&self.view, script, done);
    }
}

/// Leads every connection of this page to the guard of the viewer's own network. The page's data are
/// its own, so the checks go on as they were.
fn send_through(view: &WebView, guard: &HomeGuard) -> bool {
    let Some(data) = view
        .website_data_manager()
        .filter(|data| data.is_ephemeral())
    else {
        return false;
    };
    let mut way_out = NetworkProxySettings::new(Some(&guard.address()), &[]);
    data.set_network_proxy_settings(NetworkProxyMode::Custom, Some(&mut way_out));
    true
}

impl Drop for ResolveView {
    fn drop(&mut self) {
        detach_view(&self.container, &self.view);
    }
}

fn configure_user_agent(view: &WebView, override_ua: Option<&str>, source: &ResolveBrowserSource) {
    let Some(settings) = WebViewExt::settings(view) else {
        return;
    };
    if let Some(default_ua) = settings.user_agent() {
        source.send(ResolveBrowserEvent::UserAgent(default_ua.to_string()));
    }
    if let Some(custom) = override_ua.filter(|ua| !ua.is_empty()) {
        settings.set_user_agent(Some(custom));
    }
}

fn install_observers(
    view: &WebView,
    matcher: Arc<ResolveMatcher>,
    has_script: bool,
    source: ResolveBrowserSource,
) {
    observe_navigation(view, Arc::clone(&matcher), has_script, source.clone());
    observe_resources(view, matcher, has_script, source.clone());
    observe_termination(view, source);
}

fn observe_termination(view: &WebView, source: ResolveBrowserSource) {
    view.connect_web_process_terminated(move |_, reason| {
        source.unavailable(
            false,
            format!("WebKit resolve web process terminated ({reason:?})"),
        );
    });
}

fn observe_navigation(
    view: &WebView,
    matcher: Arc<ResolveMatcher>,
    has_script: bool,
    source: ResolveBrowserSource,
) {
    view.connect_decide_policy(move |_, decision, kind| {
        if kind == PolicyDecisionType::Response {
            report_answer(decision, &source);
        }
        if kind != PolicyDecisionType::NavigationAction {
            return false;
        }
        let Some(policy) = decision.downcast_ref::<NavigationPolicyDecision>() else {
            return false;
        };
        let Some(request) = policy
            .navigation_action()
            .and_then(|action| action.request())
        else {
            return false;
        };
        let Some(uri) = request.uri().map(|u| u.to_string()) else {
            return false;
        };
        if !matches!(
            Url::parse(&uri).as_ref().map(Url::scheme),
            Ok("http" | "https")
        ) {
            decision.ignore();
            return true;
        }
        report_request(&request, &matcher, has_script, &source);
        false
    });
}

/// The page's own answer says whether the site or its check is on show.
fn report_answer(decision: &PolicyDecision, source: &ResolveBrowserSource) {
    let answer = decision
        .downcast_ref::<ResponsePolicyDecision>()
        .filter(|policy| policy.is_main_frame_main_resource())
        .and_then(|policy| policy.response()?.http_headers());
    if let Some(headers) = answer {
        let is_challenge = headers
            .one("cf-mitigated")
            .is_some_and(|value| is_challenge_header(&value));
        source.send(ResolveBrowserEvent::Answered(is_challenge));
    }
}

fn observe_resources(
    view: &WebView,
    matcher: Arc<ResolveMatcher>,
    has_script: bool,
    source: ResolveBrowserSource,
) {
    view.connect_resource_load_started(move |_, _, request| {
        report_request(request, &matcher, has_script, &source);
    });
}

fn report_request(
    request: &URIRequest,
    matcher: &ResolveMatcher,
    has_script: bool,
    source: &ResolveBrowserSource,
) {
    let Some(url) = request.uri().map(|u| u.to_string()) else {
        return;
    };
    if has_script {
        source.send(ResolveBrowserEvent::RunScript);
    }
    match matcher.classify(&url) {
        UrlDisposition::Intercept => {
            source.send(ResolveBrowserEvent::Intercept(extract_matched(
                request, url,
            )));
        }
        UrlDisposition::Additional => {
            source.send(ResolveBrowserEvent::Additional(extract_matched(
                request, url,
            )));
        }
        UrlDisposition::Block | UrlDisposition::Allow => {}
    }
}

fn extract_matched(request: &URIRequest, url: String) -> MatchedUrl {
    let method = request
        .http_method()
        .map(|m| m.to_string())
        .unwrap_or_else(|| "GET".to_owned());
    let mut headers = Vec::new();
    if let Some(raw) = request.http_headers() {
        raw.foreach(|name, value| headers.push((name.to_owned(), value.to_owned())));
    }
    MatchedUrl {
        url,
        method,
        headers,
    }
}

/// Loads `request` once the view has the clearance. A cookie the view does not take leaves the page
/// where it would be without one: it meets the site's check, and says so.
fn load_with_clearance(view: &WebView, clearance: Option<&PassCookie>, request: URIRequest) {
    let store = view
        .website_data_manager()
        .and_then(|data| data.cookie_manager());
    let Some((cookie, store)) = clearance.zip(store) else {
        return view.load_request(&request);
    };
    let weak = view.downgrade();
    let mut cookie = soup_cookie(cookie);
    store.add_cookie(&mut cookie, None::<&Cancellable>, move |added| {
        if let Err(error) = added {
            tracing::warn!(%error, "a hidden page did not take its site's pass");
        }
        if let Some(view) = weak.upgrade() {
            view.load_request(&request);
        }
    });
}

/// WebKit's cookie, with the reach the site gave it (a leading dot marks a domain cookie).
fn soup_cookie(cookie: &PassCookie) -> soup::Cookie {
    let (name, value) = (cookie.name(), cookie.value().expose());
    let domain = cookie.domain().to_browser();
    let mut made = soup::Cookie::new(name, value, &domain, cookie.path(), SESSION);
    made.set_secure(cookie.is_secure());
    made.set_http_only(cookie.is_http_only());
    if let CookieExpiry::At(end) = cookie.expires() {
        let left = end.duration_since(SystemTime::now()).unwrap_or_default();
        made.set_max_age(i32::try_from(left.as_secs()).unwrap_or(i32::MAX));
    }
    made
}

fn initial_request(
    url: &Url,
    referer: Option<&str>,
    extra_headers: &[(String, String)],
) -> URIRequest {
    let request = URIRequest::new(url.as_str());
    if let Some(headers) = request.http_headers() {
        if let Some(ref_val) = referer.filter(|r| !r.is_empty()) {
            let has_ref = extra_headers
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case("referer"));
            if !has_ref {
                headers.append("Referer", ref_val);
            }
        }
        for (name, value) in extra_headers {
            headers.append(name, value);
        }
    }
    request
}

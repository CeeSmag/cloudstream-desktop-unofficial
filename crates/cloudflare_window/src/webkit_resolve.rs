//! Linux WebKitGTK hidden isolated resolver backed by a throwaway `wry::WebContext`.
//!
//! Uses `connect_resource_load_started` and `connect_decide_policy` to observe sub-resources and
//! navigations, blocks non-`http`/`https` schemes, pop-ups, and downloads, and injects initial
//! request headers via `URIRequest` + `MessageHeaders`.

use std::rc::Rc;
use std::sync::Arc;

use cloudflare_bridge::MatchedUrl;
use cloudflare_window::resolve_blacklist::{ResolveMatcher, UrlDisposition};
use tao::platform::unix::WindowExtUnix;
use tao::window::Window;
use url::Url;
use webkit2gtk::glib::prelude::*;
use webkit2gtk::{
    NavigationPolicyDecision, NavigationPolicyDecisionExt, PolicyDecisionExt, PolicyDecisionType,
    SettingsExt, URIRequest, URIRequestExt, WebView, WebViewExt,
};
use wry::{NewWindowResponse, WebViewBuilder, WebViewBuilderExtUnix, WebViewExtUnix};

use super::{ResolveBrowserEvent, ResolveBrowserSource, ResolveLaunchSpec};

pub(crate) struct ResolveView {
    view: wry::WebView,
    _context: wry::WebContext,
}

impl ResolveView {
    pub(crate) fn open(
        window: &Rc<Window>,
        spec: ResolveLaunchSpec,
        source: ResolveBrowserSource,
    ) -> Result<Self, (bool, String)> {
        let container = window
            .default_vbox()
            .ok_or_else(|| (false, "resolve window has no GTK container".to_owned()))?;
        let mut context = wry::WebContext::new(Some(spec.profile_dir.clone()));
        let view = WebViewBuilder::new_with_web_context(&mut context)
            .with_focused(false)
            .with_visible(false)
            .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
            .with_download_started_handler(|_, _| false)
            .build_gtk(container)
            .map_err(|error| (true, format!("cannot open WebKit resolve browser: {error}")))?;
        let gtk_view = view.webview();
        configure_user_agent(&gtk_view, spec.user_agent.as_deref(), &source);
        install_observers(&gtk_view, spec.matcher, spec.script.is_some(), source);
        load_initial_request(&gtk_view, &spec.url, spec.referer.as_deref(), &spec.headers);
        Ok(Self {
            view,
            _context: context,
        })
    }

    pub(crate) fn evaluate(&self, script: &str, done: impl Fn(String) + Send + 'static) {
        let _ = self.view.evaluate_script_with_callback(script, done);
    }
}

impl Drop for ResolveView {
    fn drop(&mut self) {
        self.view.webview().stop_loading();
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

fn load_initial_request(
    view: &WebView,
    url: &Url,
    referer: Option<&str>,
    extra_headers: &[(String, String)],
) {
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
    view.load_request(&request);
}

//! What happens in a plugin's page, as the browser tells it.

use std::rc::Rc;

use cloudflare_window::page_address::came_from_home;
use cloudflare_window::resolve_base64;
use core_model::PageEvent;
use serde_json::{json, Value};
use url::Url;
use windows_webview::{
    NavigationStartingArgs, NewWindowRequestedArgs, PermissionState, WebViewHost,
};

use super::gate::{PageCall, Trust};
use super::tab::TabCore;
use crate::webview2_environment::prefer_dark;

/// How much of a page is there, as far as the browser tells.
const ASKED_FOR: u8 = 10;
const SHOWING: u8 = 60;
const LOADED: u8 = 100;

/// Sets the browser up and listens to it.
pub(super) fn prepare(core: &Rc<TabCore>, host: &Rc<WebViewHost>) -> windows_webview::Result<()> {
    host.controller().set_visible(false)?;
    harden(host)?;
    listen_to_loading(core, host)?;
    listen_to_page(core, host)?;
    listen_to_windows(core, host)
}

fn listen_to_loading(core: &Rc<TabCore>, host: &WebViewHost) -> windows_webview::Result<()> {
    let showing = Rc::new(std::cell::Cell::new(None));
    let page = host.webview();
    let c = Rc::clone(core);
    host.retain(page.on_navigation_starting(move |args| c.leaves(&args))?);
    let (c, shown) = (Rc::clone(core), Rc::clone(&showing));
    host.retain(page.on_content_loading(move |args| {
        shown.set(Some(args.navigation_id()));
        c.starts_to_show();
    })?);
    let c = Rc::clone(core);
    host.retain(page.on_navigation_completed(move |args| {
        // A download, or an address that is not for a browser, leaves the page as it was.
        c.loaded(showing.get() == Some(args.navigation_id()));
    })?);
    let c = Rc::clone(core);
    host.retain(
        page.on_dev_tools_protocol_event("Network.responseReceived", move |args| {
            if let Ok(event) = serde_json::from_str(&args.parameter_object_as_json()) {
                c.answered(&event);
            }
        })?,
    );
    let c = Rc::clone(core);
    host.retain(
        page.on_dev_tools_protocol_event("Fetch.requestPaused", move |args| {
            if let Ok(event) = serde_json::from_str(&args.parameter_object_as_json()) {
                c.bring_own_page(&event);
            }
        })?,
    );
    Ok(())
}

fn listen_to_page(core: &Rc<TabCore>, host: &WebViewHost) -> windows_webview::Result<()> {
    let c = Rc::clone(core);
    let title = move |title| {
        c.send(&PageEvent::Title {
            page: c.page,
            title,
        });
    };
    let c = Rc::clone(core);
    let message = move |args: windows_webview::WebMessageReceivedArgs| {
        if let Ok(call) = serde_json::from_str::<PageCall>(&args.web_message_as_json()) {
            c.called(call);
        }
    };
    let c = Rc::clone(core);
    let failed = move |args: windows_webview::ProcessFailedArgs| {
        tracing::warn!(kind = ?args.kind(), "a process of the page browser failed");
        c.fail("The web page closed unexpectedly");
    };
    host.retain_all([
        host.webview().on_document_title_changed(title)?,
        host.webview().on_web_message_received(message)?,
        host.webview().on_process_failed(failed)?,
    ]);
    Ok(())
}

/// A page may want to show something in a window of its own, such as another site's sign-in. Pages
/// that do so without a click only want to advertise.
fn listen_to_windows(core: &Rc<TabCore>, host: &WebViewHost) -> windows_webview::Result<()> {
    let c = Rc::clone(core);
    let window = move |args: NewWindowRequestedArgs| {
        let is_public = Url::parse(&args.uri()).is_ok_and(|url| c.browser.allows(&url));
        if is_public && args.is_user_initiated() && c.opens_windows.get() {
            return c.browser.want_window(c.page, args);
        }
        report("a window", args.set_handled(true));
        if is_public && args.is_user_initiated() {
            c.next.replace(Some(args.uri()));
            c.browser.wake();
        }
    };
    host.retain(host.webview().on_new_window_requested(window)?);
    Ok(())
}

/// What every browser window of a plugin is refused: downloads, the camera and the like, and the
/// browser's own extras. Its pages are asked for in the app's dark colours.
pub(super) fn harden(host: &WebViewHost) -> windows_webview::Result<()> {
    prefer_dark(host.webview());
    let settings = host.webview().settings()?;
    settings.set_dev_tools_enabled(false)?;
    settings.set_host_objects_allowed(false)?;
    settings.set_status_bar_enabled(false)?;
    // Another browser's keys, for example for printing, make no sense inside the app.
    settings.set_browser_accelerator_keys_enabled(false)?;
    settings.set_general_autofill_enabled(false)?;
    settings.set_password_autosave_enabled(false)?;
    let download = |args: windows_webview::DownloadStartingArgs| {
        let refused = args.set_cancel(true).and_then(|()| args.set_handled(true));
        report("a download", refused);
    };
    let permission = |args: windows_webview::PermissionRequestedArgs| {
        report("a permission", args.set_state(PermissionState::Deny));
    };
    host.retain_all([
        host.webview().on_download_starting(download)?,
        host.webview().on_permission_requested(permission)?,
    ]);
    Ok(())
}

pub(super) fn report(what: &str, result: windows_webview::Result<()>) {
    if let Err(error) = result {
        tracing::warn!(%error, what, "the page browser did not do as told");
    }
}

impl TabCore {
    fn leaves(&self, args: &NavigationStartingArgs) {
        let address = args.uri();
        let url = Url::parse(&address).ok();
        let is_web = url
            .as_ref()
            .is_some_and(|url| matches!(url.scheme(), "http" | "https"));
        let is_asked_for = self.is_asked_for.take();
        if !is_asked_for && (is_web || url.as_ref().is_some_and(is_for_an_app)) {
            self.send(&PageEvent::Leaving {
                page: self.page,
                url: address.clone(),
            });
        }
        let is_allowed = url.as_ref().is_some_and(|url| self.browser.allows(url));
        if is_allowed || (is_asked_for && !is_web) {
            // The plugin's own page comes from nowhere; one of a site has to say where it is from.
            let trust = if is_web { Trust::Unknown } else { Trust::Open };
            self.gate.begin(trust);
            self.address.replace(address);
            self.send(&PageEvent::Progress {
                page: self.page,
                percent: ASKED_FOR,
            });
            return;
        }
        if let Err(error) = args.set_cancel(true) {
            tracing::warn!(%error, "could not stop a page that is not for plugins");
            self.gate.bar();
        }
        if is_web {
            self.fail("The page leads to your own network, which plugins may not see");
        }
    }

    fn starts_to_show(self: &Rc<Self>) {
        self.notice_history();
        if let Some(host) = self.host() {
            let url = host.webview().source();
            self.address.replace(url.clone());
            self.send(&PageEvent::Started {
                page: self.page,
                url,
            });
        }
        self.send(&PageEvent::Progress {
            page: self.page,
            percent: SHOWING,
        });
    }

    fn loaded(self: &Rc<Self>, has_page: bool) {
        if self.gate.trust() == Trust::Unknown {
            self.let_in();
        }
        let core = Rc::clone(self);
        self.cookies.tell_then(move || {
            core.send(&PageEvent::Progress {
                page: core.page,
                percent: LOADED,
            });
            let url = core.address.borrow().clone();
            if has_page && core.gate.trust() == Trust::Open {
                core.send(&PageEvent::Finished {
                    page: core.page,
                    url,
                });
            }
            core.browser.wake();
        });
    }

    /// A site answered. The page itself is the document at the address the browser went to.
    fn answered(&self, event: &Value) {
        let text = |at: &str| {
            event
                .pointer(at)
                .and_then(Value::as_str)
                .unwrap_or_default()
        };
        let page = Url::parse(&self.address.borrow()).ok();
        let answer = Url::parse(text("/response/url")).ok();
        let (Some(mut page), Some(answer)) = (page, answer) else {
            return;
        };
        page.set_fragment(None);
        if text("/type") != "Document" || page != answer || self.gate.trust() != Trust::Unknown {
            return;
        }
        let port = event
            .pointer("/response/remotePort")
            .and_then(Value::as_u64);
        let port = port.and_then(|port| u16::try_from(port).ok()).unwrap_or(0);
        let is_home = came_from_home(&page, text("/response/remoteIPAddress"), port);
        if !is_home || self.browser.allow_home {
            self.let_in();
            return self.browser.wake();
        }
        self.gate.bar();
        self.fail("The page leads to your own network, which plugins may not see");
        if let Some(Err(error)) = self.host().map(|host| host.webview().stop()) {
            tracing::warn!(%error, "could not stop a page from the viewer's own network");
        }
        self.browser.wake();
    }

    /// The browser asks for a document: the plugin's own page, or one that goes on as usual.
    fn bring_own_page(&self, event: &Value) {
        let text = |at: &str| {
            event
                .pointer(at)
                .and_then(Value::as_str)
                .unwrap_or_default()
        };
        let request = text("/requestId");
        let is_it =
            |address: &Url| Url::parse(text("/request/url")).is_ok_and(|url| url == *address);
        let own = self.own_page.take();
        let (method, details) = match own {
            Some(own) if is_it(&own.address) => {
                self.let_in();
                let kind = json!([{"name": "Content-Type", "value": "text/html; charset=utf-8"}]);
                let body = resolve_base64::encode(own.html.as_bytes());
                let answer = json!({"requestId": request, "responseCode": 200, "responseHeaders": kind, "body": body});
                ("Fetch.fulfillRequest", answer)
            }
            other => {
                self.own_page.replace(other);
                ("Fetch.continueRequest", json!({"requestId": request}))
            }
        };
        let Some(host) = self.host() else {
            return;
        };
        let asked =
            host.webview()
                .call_dev_tools_protocol_method(method, &details.to_string(), |_| {});
        if let Err(error) = asked {
            tracing::warn!(%error, method, "the page browser refused a step");
        }
    }

    /// The page is not from the viewer's own network, or the plugin's.
    fn let_in(&self) {
        let calls = self.gate.let_in();
        calls.into_iter().for_each(|call| self.tell_call(call));
    }

    fn called(&self, call: PageCall) {
        if !self.objects.borrow().contains(&call.object) {
            return;
        }
        if let Some(call) = self.gate.pass(call) {
            self.tell_call(call);
        }
    }

    fn tell_call(&self, call: PageCall) {
        self.send(&PageEvent::Called {
            page: self.page,
            object: call.object,
            method: call.method,
            arguments: Value::from(call.arguments).to_string(),
        });
    }
}

/// Addresses such as `shop://signed-in?code=1`, with which sites hand a sign-in to an app.
fn is_for_an_app(url: &Url) -> bool {
    !matches!(
        url.scheme(),
        "about" | "data" | "javascript" | "blob" | "file" | "edge" | "chrome"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sign_in_handed_to_an_app_is_told_from_the_browsers_own_addresses() {
        let is_for = |text: &str| is_for_an_app(&Url::parse(text).expect("an address"));
        assert!(is_for("shop://signed-in?code=1"));
        assert!(is_for("intent://signed-in#Intent;scheme=shop;end"));
        assert!(!is_for("about:blank"));
        assert!(!is_for("data:text/html,hi"));
        assert!(!is_for("file:///c:/x"));
    }

    #[test]
    fn a_call_from_a_page_is_read() {
        let call: PageCall = serde_json::from_str(
            r#"{"object":"Android","method":"onToken","arguments":["abc",1,null]}"#,
        )
        .expect("a call");
        assert_eq!((&*call.object, &*call.method), ("Android", "onToken"));
        assert_eq!(Value::from(call.arguments).to_string(), r#"["abc",1,null]"#);
    }
}

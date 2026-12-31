//! What happens in a plugin's page, as the browser tells it.

use std::rc::Rc;

use core_model::PageEvent;
use serde::Deserialize;
use serde_json::Value;
use url::Url;
use windows_webview::{
    NavigationStartingArgs, NewWindowRequestedArgs, PermissionState, WebViewHost,
};

use super::documents::{listen, ANSWERED, TOLD, WAITS};
use super::gate::{Trust, Untold};
use super::tab::TabCore;
use super::tab_documents::{FROM_HOME, UNTOLD};
use crate::webview2_environment::prefer_dark;

/// How much of a page is there, as far as the browser tells.
const ASKED_FOR: u8 = 10;
const SHOWING: u8 = 60;
const LOADED: u8 = 100;

/// A call of one of the plugin's objects, as `tab_scripts::EXPOSE` sends it.
#[derive(Debug, Deserialize)]
struct PageCall {
    object: String,
    method: String,
    arguments: Vec<Value>,
}

/// Sets the browser up and listens to it.
pub(super) fn prepare(core: &Rc<TabCore>, host: &Rc<WebViewHost>) -> windows_webview::Result<()> {
    host.controller().set_visible(false)?;
    harden(host)?;
    listen_to_loading(core, host)?;
    listen_to_page(core, host)?;
    listen_to_windows(core, host)
}

fn listen_to_loading(core: &Rc<TabCore>, host: &WebViewHost) -> windows_webview::Result<()> {
    let page = host.webview();
    let c = Rc::clone(core);
    host.retain(page.on_navigation_starting(move |args| c.leaves(&args))?);
    // The page that shows last, and whether it is the browser's own note instead of a site's.
    let showing = Rc::new(std::cell::Cell::new(None));
    let (c, shown) = (Rc::clone(core), Rc::clone(&showing));
    host.retain(page.on_content_loading(move |args| {
        shown.set(Some((args.navigation_id(), args.is_error_page())));
        c.starts_to_show(args.navigation_id());
    })?);
    let c = Rc::clone(core);
    host.retain(page.on_navigation_completed(move |args| {
        // A download, or an address that is not for a browser, leaves the page as it was.
        let shown = showing
            .get()
            .filter(|(page, _)| *page == args.navigation_id());
        c.loaded(args.navigation_id(), shown.map(|(_, is_note)| is_note));
    })?);
    let c = Rc::clone(core);
    host.retain(page.on_dev_tools_protocol_event(TOLD, move |args| {
        c.sources.hear(&args.parameter_object_as_json());
    })?);
    let c = Rc::clone(core);
    listen(host, WAITS, move |waiting| c.document_waits(waiting))?;
    let c = Rc::clone(core);
    listen(host, ANSWERED, move |answer| c.answered(&answer))
}

fn listen_to_page(core: &Rc<TabCore>, host: &WebViewHost) -> windows_webview::Result<()> {
    let c = Rc::clone(core);
    let title = move |title| {
        let page = c.page;
        c.hear(PageEvent::Title { page, title });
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
        let asked = self.asked.take();
        if !args.is_redirected() {
            // These were about a page that another one has replaced.
            self.is_asked_again.set(false);
            self.is_kept_redirect.set(false);
        }
        if asked.is_none() && (is_web || url.as_ref().is_some_and(is_for_an_app)) {
            self.leads_on(args, address.clone());
        }
        let is_allowed = url.as_ref().is_some_and(|url| self.browser.allows(url));
        if is_allowed || (asked.is_some() && !is_web) {
            // The plugin's own page comes from nowhere; one of a site has to say where it is from.
            let trust = asked.filter(|_| !is_web).unwrap_or(Trust::Unknown);
            self.gate.begin(args.navigation_id(), trust);
            if let Some(site) = url.as_ref().filter(|_| is_web).and_then(Url::host_str) {
                self.browser.sites.is_asked(site);
            }
            self.address.replace(address);
            if trust != Trust::Barred {
                self.tell_progress(ASKED_FOR);
            }
            return;
        }
        if let Err(error) = args.set_cancel(true) {
            tracing::warn!(%error, "could not stop a page that is not for plugins");
            self.gate.bar();
        }
        if is_web {
            self.fail(FROM_HOME);
        }
    }

    /// The page, or a redirect on the way to it, leads to another address.
    fn leads_on(&self, args: &NavigationStartingArgs, url: String) {
        let page = self.page;
        let event = PageEvent::Leaving { page, url };
        if !args.is_redirected() {
            if self.gate.may_lead_on() {
                self.send(&event);
            }
        } else if self.is_asked_again.take() {
            // The page is where it was.
        } else if self.is_kept_redirect.take() {
            self.gate.keep(event);
        } else {
            self.send(&event); // a redirect from home is not followed
        }
    }

    fn starts_to_show(self: &Rc<Self>, navigation: u64) {
        self.gate.shows(navigation);
        if self.gate.is_shut_out() {
            return; // the app shows why there is no page, until it hears of another one
        }
        self.notice_history();
        if let Some(host) = self.host() {
            let url = host.webview().source();
            self.address.replace(url.clone());
            let page = self.page;
            self.hear(PageEvent::Started { page, url });
        }
        self.tell_progress(SHOWING);
    }

    /// `is_note`: the browser shows a note of its own; `None` when the view kept its page.
    fn loaded(self: &Rc<Self>, navigation: u64, is_note: Option<bool>) {
        match self.gate.ended(navigation, is_note == Some(true)) {
            Ok(said) => said.iter().for_each(|event| self.send(event)),
            Err(Untold) => self.leave(UNTOLD),
        }
        let core = Rc::clone(self);
        self.cookies.tell_then(move || {
            core.tell_progress(LOADED);
            let url = core.address.borrow().clone();
            if is_note.is_some() && core.gate.is_open(navigation) {
                core.send(&PageEvent::Finished {
                    page: core.page,
                    url,
                });
            }
            core.browser.wake();
        });
    }

    fn tell_progress(&self, percent: u8) {
        self.send(&PageEvent::Progress {
            page: self.page,
            percent,
        });
    }

    fn called(&self, call: PageCall) {
        if !self.objects.borrow().contains(&call.object) {
            return;
        }
        self.hear(PageEvent::Called {
            page: self.page,
            object: call.object,
            method: call.method,
            arguments: Value::from(call.arguments).to_string(),
        });
    }

    /// The page says something, which the plugin hears once it may.
    fn hear(&self, said: PageEvent) {
        if let Some(event) = self.gate.hear(said) {
            self.send(&event);
        }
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

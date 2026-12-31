//! The cookies and stored data of the plugin's browser profile.
//!
//! A hidden, empty browser window keeps the profile open, so that a plugin can sign its viewer out
//! without a page. The plugin is told every cookie of its own profile whenever one changed, because
//! Android lets it ask for them at any moment and expects the answer at once.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use core_model::{PageCookie, PageEvent};
use tao::event_loop::EventLoopWindowTarget;
use tao::platform::windows::{WindowBuilderExtWindows, WindowExtWindows};
use tao::window::{Window, WindowBuilder};
use windows_webview::{Cookie, CookieManager, WebViewHost};

use super::{Browser, Wake};

pub(super) struct CookieDesk {
    browser: Rc<Browser>,
    _window: Window,
    host: RefCell<Option<Rc<WebViewHost>>>,
    /// The browser starts, or stored data is being deleted.
    is_busy: Cell<bool>,
    /// The plugin's last change that is carried out.
    revision: Cell<u64>,
    /// What the plugin was told last.
    told: RefCell<Option<(u64, Vec<PageCookie>)>>,
    is_looking: Cell<bool>,
    /// The last change the browser has certainly carried out.
    settled: Cell<u64>,
}

impl CookieDesk {
    pub(super) fn open(
        target: &EventLoopWindowTarget<Wake>,
        browser: &Rc<Browser>,
    ) -> Result<Rc<Self>, String> {
        let window = WindowBuilder::new()
            .with_visible(false)
            .with_skip_taskbar(true)
            .build(target)
            .map_err(|error| error.to_string())?;
        let parent = window.hwnd() as *mut _;
        let desk = Rc::new(Self {
            browser: Rc::clone(browser),
            _window: window,
            host: RefCell::new(None),
            is_busy: Cell::new(true),
            revision: Cell::new(0),
            told: RefCell::new(None),
            is_looking: Cell::new(false),
            settled: Cell::new(0),
        });
        let waiting = Rc::downgrade(&desk);
        WebViewHost::builder()
            .environment_options(browser.environment.clone())
            .controller_options(browser.controller())
            .create_for_hwnd(parent, move |result| {
                if let Some(desk) = waiting.upgrade() {
                    desk.opened(result);
                }
            })
            .map_err(|error| error.to_string())?;
        Ok(desk)
    }

    fn opened(self: &Rc<Self>, result: windows_webview::Result<WebViewHost>) {
        let host = match result.and_then(|host| host.controller().set_visible(false).map(|()| host))
        {
            Ok(host) => Rc::new(host),
            Err(error) => {
                tracing::warn!(%error, "the browser for the plugin's pages did not start");
                let reason = "This web page cannot be shown".to_owned();
                return self
                    .browser
                    .out
                    .send(&PageEvent::Failed { page: None, reason });
            }
        };
        self.host.replace(Some(Rc::clone(&host)));
        // What an earlier visit left is told before any page is asked for: see `Sites::sort`.
        self.tell_then(|| {});
        let desk = Rc::clone(self);
        let named = host
            .webview()
            .execute_script("navigator.userAgent", move |name| {
                let name = cloudflare_window::script_text(&name.unwrap_or_default());
                desk.browser
                    .out
                    .send(&PageEvent::Ready { user_agent: name });
                desk.be_free();
            });
        if let Err(error) = named {
            tracing::warn!(%error, "the browser did not say its name");
            self.be_free();
        }
    }

    pub(super) fn is_busy(&self) -> bool {
        self.is_busy.get()
    }

    fn be_free(&self) {
        self.is_busy.set(false);
        self.browser.wake();
    }

    pub(super) fn set(&self, revision: u64, cookie: &PageCookie) {
        if has_ended(cookie) {
            self.browser.sites.deleted(Some(cookie));
        } else {
            self.browser.sites.made(cookie);
        }
        self.put(revision, cookie);
    }

    fn put(&self, revision: u64, cookie: &PageCookie) {
        self.change(revision, |manager| {
            if has_ended(cookie) {
                delete(manager, cookie)
            } else {
                manager.add_or_update_cookie(&to_browser(cookie))
            }
        });
    }

    pub(super) fn clear(&self, revision: u64) {
        self.browser.sites.deleted(None);
        self.change(revision, |manager| manager.delete_all_cookies());
    }

    fn change(
        &self,
        revision: u64,
        change: impl FnOnce(&CookieManager) -> windows_webview::Result<()>,
    ) {
        self.revision.set(revision);
        let Some(host) = self.host() else {
            return;
        };
        let changed = host
            .webview()
            .cookie_manager()
            .and_then(|manager| change(&manager));
        if let Err(error) = changed {
            tracing::warn!(%error, "could not change a cookie of a plugin's page");
        }
    }

    /// Deletes what pages stored. The browser deletes the cookies with it, so they are put back.
    pub(super) fn clear_storage(self: &Rc<Self>) {
        self.is_busy.set(true);
        let desk = Rc::clone(self);
        self.read(move |cookies| {
            let Some(cookies) = cookies else {
                return desk.be_free();
            };
            let again = Rc::clone(&desk);
            let done = move |result: windows_webview::Result<()>| {
                if let Err(error) = result {
                    tracing::warn!(%error, "could not delete what a plugin's pages stored");
                }
                let revision = again.revision.get();
                cookies
                    .iter()
                    .for_each(|cookie| again.put(revision, cookie));
                again.be_free();
            };
            let profile = desk.host().map(|host| host.webview().profile());
            let started = match profile {
                Some(profile) => profile.and_then(|it| it.clear_browsing_data_all(done)),
                None => Ok(()),
            };
            if let Err(error) = started {
                tracing::warn!(%error, "could not delete what a plugin's pages stored");
                desk.be_free();
            }
        });
    }

    /// Tells the plugin its cookies when they changed.
    pub(super) fn look(self: &Rc<Self>) {
        if !self.is_busy() && !self.is_looking.replace(true) {
            let desk = Rc::clone(self);
            self.tell_then(move || desk.is_looking.set(false));
        }
    }

    /// Whether every change is carried out. The browser does so in its own time and answers in
    /// order: what it was asked before it named its cookies is done.
    pub(super) fn is_settled(self: &Rc<Self>) -> bool {
        let is_settled = self.settled.get() == self.revision.get();
        if !is_settled {
            self.look();
        }
        is_settled
    }

    /// Tells the plugin its cookies when they changed, and then does the next thing.
    pub(super) fn tell_then(self: &Rc<Self>, next: impl FnOnce() + 'static) {
        // What was asked for before a change may arrive after it; the number tells.
        let revision = self.revision.get();
        let desk = Rc::clone(self);
        self.read(move |cookies| {
            desk.settled.set(revision);
            let now = cookies.map(|cookies| (revision, desk.sort(cookies)));
            if now.is_some() && *desk.told.borrow() != now {
                desk.told.replace(now.clone());
                if let Some((revision, cookies)) = now {
                    let event = PageEvent::Cookies { revision, cookies };
                    desk.browser.out.send(&event);
                }
            }
            next();
        });
    }

    /// The cookies the plugin may know. Those of sites in the viewer's own network are deleted.
    fn sort(&self, cookies: Vec<PageCookie>) -> Vec<PageCookie> {
        let sorted = self.browser.sites.sort(cookies);
        let revision = self.revision.get();
        for cookie in &sorted.home {
            self.change(revision, |manager| delete(manager, cookie));
        }
        sorted.may_know
    }

    fn read(&self, done: impl FnOnce(Option<Vec<PageCookie>>) + 'static) {
        let done = Rc::new(Cell::new(Some(done)));
        let answer = Rc::clone(&done);
        let manager = self.host().map(|host| host.webview().cookie_manager());
        let asked = manager.map(|manager| {
            manager?.get_cookies("", move |cookies| {
                let cookies = cookies.ok();
                let cookies = cookies.map(|all| all.into_iter().map(from_browser).collect());
                if let Some(done) = answer.take() {
                    done(cookies);
                }
            })
        });
        if !matches!(asked, Some(Ok(()))) {
            tracing::warn!("could not read the cookies of a plugin's pages");
            if let Some(done) = done.take() {
                done(None);
            }
        }
    }

    fn host(&self) -> Option<Rc<WebViewHost>> {
        self.host.borrow().clone()
    }
}

fn delete(manager: &CookieManager, cookie: &PageCookie) -> windows_webview::Result<()> {
    manager.delete_cookies_with_domain_and_path(&cookie.name, &cookie.domain, &cookie.path)
}

fn has_ended(cookie: &PageCookie) -> bool {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let now = now.map_or(0.0, |since| since.as_secs_f64());
    cookie.expires.is_some_and(|end| end <= now)
}

fn to_browser(cookie: &PageCookie) -> Cookie {
    let mut kept = Cookie::new(&cookie.name, &cookie.value, &cookie.domain, &cookie.path);
    kept.is_secure = cookie.secure;
    kept.is_http_only = cookie.http_only;
    kept.expires = cookie.expires;
    kept
}

fn from_browser(cookie: Cookie) -> PageCookie {
    PageCookie {
        name: cookie.name,
        value: cookie.value,
        domain: cookie.domain,
        path: cookie.path,
        secure: cookie.is_secure,
        http_only: cookie.is_http_only,
        expires: cookie.expires,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cookie(expires: Option<f64>) -> PageCookie {
        PageCookie {
            name: "session".into(),
            value: "abc".into(),
            domain: ".site.test".into(),
            path: "/".into(),
            secure: true,
            http_only: true,
            expires,
        }
    }

    #[test]
    fn a_cookie_survives_the_trip_through_the_browser() {
        for expires in [None, Some(4_000_000_000.0)] {
            assert_eq!(from_browser(to_browser(&cookie(expires))), cookie(expires));
        }
    }

    #[test]
    fn a_cookie_whose_end_has_passed_is_one_to_delete() {
        assert!(has_ended(&cookie(Some(0.0))));
        assert!(has_ended(&cookie(Some(-1.0))));
        assert!(!has_ended(&cookie(Some(4_000_000_000.0))));
        assert!(!has_ended(&cookie(None)));
    }
}

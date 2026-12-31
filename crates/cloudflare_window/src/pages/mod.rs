//! The page browser (`cloudstream-verify --pages`): shows the web pages of one plugin's settings
//! on top of the app's window, where the plugin has its web views (docs/PLUGIN_SETTINGS.md).
//!
//! - The app says what the plugin wants and where a page is seen, one [`PageOrder`] a line; it is
//!   told what happens in the pages, one [`PageEvent`] a line.
//! - Every plugin has a browser folder of its own, so it never sees another one's sign-ins.
//! - The browser reaches everything through a guard that keeps it out of the viewer's own network
//!   (`home_guard`), so no page, script or window of a plugin can bring anything from there.
//! - Nothing in a page is clicked or typed for the viewer.
//! - The program ends when its input does.

mod cookies;
mod output;
mod popup;
mod tab;
mod tab_events;
mod tab_scripts;

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::io::BufRead;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use cloudflare_window::home_guard::{allows_home, HomeGuard};
use cloudflare_window::page_address::is_public_page;
use core_model::{PageCommand, PageEvent};
use plugin_pages::{own_folder, read_order, PageOrder, PagePlace};
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy, EventLoopWindowTarget};
use tao::window::WindowId;
use url::Url;
use windows_webview::{ControllerOptions, EnvironmentOptions, NewWindowRequestedArgs};

use crate::system_routes::guard_browser;
use crate::webview2_environment::guarded_options;
use cookies::CookieDesk;
use output::Output;
use popup::{Popup, WantedWindow};
use tab::Tab;

/// How often a shown page is moved along with the app's window.
const FOLLOW: Duration = Duration::from_millis(16);
/// How often the plugin's cookies and the pages' addresses are looked at: scripts change both
/// without loading a page.
const LOOK: Duration = Duration::from_millis(400);
/// How long the orders that are left may take when the settings are closed.
const LAST_ORDERS: Duration = Duration::from_millis(1500);
/// Web views one plugin may have at a time.
const MOST_PAGES: usize = 8;
/// Windows the plugin's pages may have open at a time.
const MOST_POPUPS: usize = 3;

pub(crate) struct PagesConfig {
    /// Where all plugins have their browser folders.
    pub(crate) folder: PathBuf,
    /// The plugin's own folder in it, and the name of the profile there.
    pub(crate) profile: String,
    /// The app's window.
    pub(crate) owner: isize,
}

/// What wakes the loop besides its windows.
#[derive(Debug)]
enum Wake {
    Order(PageOrder),
    InputClosed,
    /// The browser finished something the waiting orders depend on.
    Continue,
}

/// How each browser window of this program is opened.
struct Browser {
    environment: EnvironmentOptions,
    profile: String,
    owner: isize,
    guard: HomeGuard,
    out: Output,
    proxy: EventLoopProxy<Wake>,
    /// Windows that pages asked for since the loop looked.
    wanted: RefCell<Vec<WantedWindow>>,
}

impl Browser {
    fn controller(&self) -> ControllerOptions {
        ControllerOptions::new().profile_name(self.profile.clone())
    }

    /// Whether pages of this address may be loaded.
    fn allows(&self, url: &Url) -> bool {
        let is_web = matches!(url.scheme(), "http" | "https");
        is_public_page(url) || (is_web && allows_home())
    }

    fn want_window(&self, page: u32, args: NewWindowRequestedArgs) {
        match WantedWindow::new(page, args) {
            Ok(wanted) => self.wanted.borrow_mut().push(wanted),
            Err(error) => tracing::warn!(%error, "a page's window cannot be opened"),
        }
        self.wake();
    }

    fn wake(&self) {
        if self.proxy.send_event(Wake::Continue).is_err() {
            tracing::debug!("the page browser is closing");
        }
    }
}

struct Pages {
    browser: Rc<Browser>,
    cookies: Option<Rc<CookieDesk>>,
    /// What the plugin wants, in its order; cookies have to be in place before the next page loads.
    orders: VecDeque<PageCommand>,
    tabs: HashMap<u32, Tab>,
    popups: Vec<Popup>,
    shown: Option<PagePlace>,
    next_follow: Instant,
    next_look: Instant,
    /// The settings are closed; when the last orders have to be done.
    ends_at: Option<Instant>,
}

pub(crate) fn run(config: PagesConfig) -> ! {
    let event_loop = EventLoopBuilder::<Wake>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    read_orders(proxy.clone());
    // Of its own, because browsers that share a folder have to share their guard as well.
    let folder = own_folder(&config.folder, &config.profile);
    let guard = guard_browser(&folder).unwrap_or_else(|error| {
        tracing::error!(%error, "nothing keeps pages out of the viewer's network, so there are none");
        std::process::exit(1)
    });
    let browser = Browser {
        environment: guarded_options(&folder, &guard),
        profile: config.profile,
        owner: config.owner,
        guard,
        out: Output,
        proxy,
        wanted: RefCell::default(),
    };
    let now = Instant::now();
    let mut pages = Pages {
        browser: Rc::new(browser),
        cookies: None,
        orders: VecDeque::new(),
        tabs: HashMap::new(),
        popups: Vec::new(),
        shown: None,
        next_follow: now,
        next_look: now + LOOK,
        ends_at: None,
    };
    event_loop.run(move |event, target, flow| {
        pages.handle(event, target);
        pages.tick();
        *flow = if pages.is_over() {
            ControlFlow::Exit
        } else {
            ControlFlow::WaitUntil(pages.next_tick())
        };
    })
}

fn read_orders(proxy: EventLoopProxy<Wake>) {
    let read = move || {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else {
                break;
            };
            match read_order(&line) {
                Ok(order) => {
                    if proxy.send_event(Wake::Order(order)).is_err() {
                        return;
                    }
                }
                Err(error) => tracing::warn!(%error, "left out an unreadable order"),
            }
        }
        let _closing = proxy.send_event(Wake::InputClosed);
    };
    let reader = std::thread::Builder::new().name("pages-stdin".into());
    if let Err(error) = reader.spawn(read) {
        tracing::error!(%error, "could not listen to the app");
    }
}

impl Pages {
    fn handle(&mut self, event: Event<'_, Wake>, target: &EventLoopWindowTarget<Wake>) {
        match event {
            Event::UserEvent(Wake::InputClosed) => self.start_to_end(),
            Event::UserEvent(Wake::Order(PageOrder::Plugin(command))) => {
                self.orders.push_back(command);
                self.carry_out(target);
            }
            Event::UserEvent(Wake::Order(PageOrder::Show(place))) => {
                self.shown = place;
                self.arrange();
            }
            Event::UserEvent(Wake::Continue) => {
                self.carry_out(target);
                self.open_popups(target);
                for tab in self.tabs.values() {
                    tab.carry_out();
                }
                self.arrange();
            }
            Event::WindowEvent {
                window_id, event, ..
            } => self.on_window(window_id, &event),
            _ => {}
        }
    }

    /// Many plugins sign their viewer out and close at once: that still has to reach the browser,
    /// which may only be starting.
    fn start_to_end(&mut self) {
        self.ends_at = Some(Instant::now() + LAST_ORDERS);
        self.popups.clear();
        self.tabs.clear();
        self.orders.retain(|order| order.page().is_none());
    }

    fn is_over(&self) -> bool {
        let Some(end) = self.ends_at else {
            return false;
        };
        let cookies = self.cookies.as_ref();
        let is_done = cookies.is_none_or(|cookies| !cookies.is_busy() && cookies.is_settled());
        (self.orders.is_empty() && is_done) || Instant::now() >= end
    }

    fn on_window(&mut self, window: WindowId, event: &WindowEvent<'_>) {
        match event {
            WindowEvent::Focused(true) => {
                if let Some(tab) = self.tabs.values().find(|tab| tab.is_in(window)) {
                    tab.take_keyboard();
                }
            }
            WindowEvent::CloseRequested => self.popups.retain(|popup| !popup.is_in(window)),
            WindowEvent::Resized(size) => {
                if let Some(popup) = self.popups.iter().find(|popup| popup.is_in(window)) {
                    popup.resize(*size);
                }
            }
            WindowEvent::Moved(_) => {
                if let Some(tab) = self.tabs.values().find(|tab| tab.is_in(window)) {
                    tab.moved();
                } else if let Some(popup) = self.popups.iter().find(|popup| popup.is_in(window)) {
                    popup.moved();
                }
            }
            _ => {}
        }
    }

    fn open_popups(&mut self, target: &EventLoopWindowTarget<Wake>) {
        self.popups.retain(|popup| !popup.is_over());
        for wanted in self.browser.wanted.take() {
            if self.popups.len() >= MOST_POPUPS || !self.tabs.contains_key(&wanted.page) {
                continue; // letting go of it refuses it
            }
            match Popup::open(wanted, target, &self.browser) {
                Ok(popup) => self.popups.push(popup),
                Err(error) => tracing::warn!(%error, "could not open a window for a page"),
            }
        }
    }

    fn close(&mut self, page: u32) {
        self.popups.retain(|popup| popup.page != page);
        self.tabs.remove(&page);
    }

    fn carry_out(&mut self, target: &EventLoopWindowTarget<Wake>) {
        while let Some(command) = self.orders.pop_front() {
            let Some(cookies) = self.cookie_desk(target) else {
                self.fail(None);
                continue;
            };
            if cookies.is_busy() {
                return self.orders.push_front(command);
            }
            match command {
                PageCommand::SetCookie { revision, cookie } => cookies.set(revision, &cookie),
                PageCommand::ClearCookies { revision } => cookies.clear(revision),
                PageCommand::ClearStorage => cookies.clear_storage(),
                PageCommand::Close { page } => self.close(page),
                command => self.on_tab(command, &cookies, target),
            }
        }
    }

    /// The hidden window that keeps the profile open; it is there before every page.
    fn cookie_desk(&mut self, target: &EventLoopWindowTarget<Wake>) -> Option<Rc<CookieDesk>> {
        if self.cookies.is_none() {
            self.cookies = CookieDesk::open(target, &self.browser)
                .map_err(|error| tracing::warn!(%error, "no browser for the plugin's pages"))
                .ok();
        }
        self.cookies.clone()
    }

    fn on_tab(
        &mut self,
        command: PageCommand,
        cookies: &Rc<CookieDesk>,
        target: &EventLoopWindowTarget<Wake>,
    ) {
        let Some(page) = command.page() else {
            return;
        };
        if !self.tabs.contains_key(&page) {
            let opened = if self.tabs.len() >= MOST_PAGES {
                Err("the plugin has too many pages open".to_owned())
            } else {
                Tab::open(page, target, &self.browser, cookies)
            };
            match opened {
                Ok(tab) => drop(self.tabs.insert(page, tab)),
                Err(error) => {
                    tracing::warn!(%error, page, "cannot open a page");
                    return self.fail(Some(page));
                }
            }
        }
        if let Some(tab) = self.tabs.get(&page) {
            tab.give(command);
        }
    }

    fn fail(&self, page: Option<u32>) {
        self.browser.out.send(&PageEvent::Failed {
            page,
            reason: "This web page cannot be shown".to_owned(),
        });
    }

    fn arrange(&self) {
        for (page, tab) in &self.tabs {
            match self.shown.filter(|place| place.page == *page) {
                Some(place) => tab.show_at(self.browser.owner, &place),
                None => tab.hide(),
            }
        }
    }

    fn tick(&mut self) {
        let now = Instant::now();
        if now >= self.next_follow {
            self.next_follow = now + FOLLOW;
            self.arrange();
        }
        if now >= self.next_look {
            self.next_look = now + LOOK;
            if let Some(cookies) = self.cookies.as_ref().filter(|_| !self.tabs.is_empty()) {
                cookies.look();
            }
            self.tabs.values().for_each(Tab::look);
        }
    }

    fn next_tick(&self) -> Instant {
        if self.shown.is_some() || self.ends_at.is_some() {
            self.next_look.min(self.next_follow)
        } else {
            self.next_look
        }
    }
}

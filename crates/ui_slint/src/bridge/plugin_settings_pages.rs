//! The web page in a plugin's settings window, for example to sign in to a site
//! (docs/PLUGIN_SETTINGS.md). Another program shows it (`plugin_pages`) on top of the app's window;
//! this places it where the plugin has its web view and draws the bar with its address above it.
//! The address is what the browser says, never what the plugin says: the viewer may be about to
//! type a password.

use std::collections::HashMap;

use core_model::{PageEvent, PageView};
use plugin_pages::{PageBrowser, PageOrder, PageOrders, PagePlace};
use slint::ComponentHandle;

use crate::settings_ui_place::{on_display, page_parts, AppWindow, PageParts, Place};
use crate::{CloudStream, PluginSettingsSurface};

use super::app_window::app_window as window_handle;
use super::bridge_context::BridgeContext;
use super::plugin_settings_input::host_of_http_url;
use super::plugin_settings_surface::{app_window, OpenSession};

/// Room for a question at the bottom of the app: pages lie over everything the app draws.
const QUESTION_ROOM: f32 = 110.0;
/// The end of a long name says whose site it is.
const LONGEST_HOST: usize = 34;

/// The pages of the settings that are open.
#[derive(Default)]
pub(crate) struct ShownPages {
    orders: Option<PageOrders>,
    view: Option<PageView>,
    pages: HashMap<u32, KnownPage>,
    /// Where the browser was told to show one.
    pub(super) shown: Option<PagePlace>,
}

/// What the browser said about a page.
#[derive(Debug, Clone, Default, PartialEq)]
struct KnownPage {
    address: String,
    is_loading: bool,
    has_failed: bool,
}

impl ShownPages {
    pub(crate) fn of(browser: Option<&PageBrowser>) -> Self {
        Self {
            orders: browser.map(PageBrowser::orders),
            ..Self::default()
        }
    }

    pub(crate) fn see(&mut self, view: Option<PageView>) {
        self.view = view;
    }

    pub(crate) fn hide(&mut self) {
        self.view = None;
        self.show(None);
    }

    fn show(&mut self, place: Option<PagePlace>) {
        if self.shown != place {
            self.shown = place;
            if let Some(orders) = &self.orders {
                orders.give(PageOrder::Show(place));
            }
        }
    }

    fn hear(&mut self, event: &PageEvent) {
        let Some(page) = event.page() else {
            if matches!(event, PageEvent::Failed { .. }) {
                // The browser is gone, and with it every page.
                self.pages
                    .values_mut()
                    .for_each(|page| page.has_failed = true);
                self.orders = None;
            }
            return;
        };
        let known = self.pages.entry(page).or_default();
        match event {
            PageEvent::Started { url, .. } | PageEvent::Moved { url, .. } => {
                known.address.clone_from(url);
                known.has_failed = false;
            }
            PageEvent::Progress { percent, .. } => {
                known.is_loading = *percent < 100;
                known.has_failed &= !known.is_loading;
            }
            PageEvent::Failed { .. } => known.has_failed = true,
            _ => {}
        }
    }

    /// The page to be seen and where it is.
    fn seen(&self, open: &OpenSession, bottom: f32) -> Option<(&KnownPage, PageView, PageParts)> {
        let view = self.view.filter(|_| self.orders.is_some())?;
        let page = self.pages.get(&view.page).filter(|page| !page.has_failed)?;
        let parts = page_parts(view, open.screen, open.place, bottom)?;
        Some((page, view, parts))
    }
}

/// Something happened in the pages (the dispatcher checked that their session is still open).
pub(crate) fn hear_of_pages(ctx: &BridgeContext, ui: &CloudStream, events: &[PageEvent]) {
    if let Some(open) = ctx.session.borrow_mut().settings_surface.session.as_mut() {
        events.iter().for_each(|event| open.pages.hear(event));
    }
    place_page(ctx, ui, app_window(ui));
}

/// Shows the page where its web view is now, or hides it when there is none to be seen.
pub(crate) fn place_page(ctx: &BridgeContext, ui: &CloudStream, window: AppWindow) {
    let surface = ui.global::<PluginSettingsSurface>();
    let is_asking = !surface.get_web_host().is_empty() || surface.get_asks_clipboard();
    let bottom = window.height - if is_asking { QUESTION_ROOM } else { 0.0 };
    let bar = {
        let mut session = ctx.session.borrow_mut();
        let Some(open) = session.settings_surface.session.as_mut() else {
            return;
        };
        let seen = open.pages.seen(open, bottom);
        let seen = seen.map(|(page, view, parts)| {
            let bar = (page.clone(), parts.bar);
            (bar, browser_place(view, parts, window))
        });
        let (bar, place) = seen.unzip();
        open.pages.show(place);
        bar
    };
    surface.set_page_shown(bar.is_some());
    if let Some((page, place)) = bar {
        show_bar(&surface, &page, place);
    }
}

fn browser_place(view: PageView, parts: PageParts, window: AppWindow) -> PagePlace {
    let (left, top, width, height) = on_display(parts.page, window.scale);
    PagePlace {
        page: view.page,
        left,
        top,
        width,
        height,
        zoom: view.zoom,
    }
}

fn show_bar(surface: &PluginSettingsSurface<'_>, page: &KnownPage, bar: Place) {
    surface.set_page_x(bar.x);
    surface.set_page_y(bar.y);
    surface.set_page_width(bar.width);
    surface.set_page_host(shown_host(&page.address).into());
    surface.set_page_is_secure(page.address.starts_with("https://"));
    surface.set_page_is_loading(page.is_loading);
}

/// Whose page it is; empty for the plugin's own and before there is one.
fn shown_host(address: &str) -> String {
    let host = host_of_http_url(address).unwrap_or_default();
    let too_long = host.chars().count().saturating_sub(LONGEST_HOST);
    if too_long == 0 {
        return host;
    }
    let end: String = host.chars().skip(too_long + 1).collect();
    format!("…{end}")
}

/// The browser for the pages of a plugin's settings, if there can be one here.
pub(crate) fn browser_for(
    ctx: &BridgeContext,
    ui: &CloudStream,
    file: &str,
) -> Option<PageBrowser> {
    let extras = ctx.extras.borrow();
    let program = extras.page_browser.as_ref()?;
    let owner = window_handle(ui)?;
    Some(PageBrowser::new(Some(program.launch(file, owner))))
}

/// A removed plugin leaves no sign-ins behind.
pub(crate) fn forget_pages(program: Option<&plugin_pages::PageProgram>, file: &str) {
    if let Some(Err(error)) = program.map(|program| program.forget(file)) {
        tracing::warn!(%error, file, "could not delete what the pages of a removed plugin stored");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn started(page: u32, url: &str) -> PageEvent {
        PageEvent::Started {
            page,
            url: url.to_owned(),
        }
    }

    fn failed(page: Option<u32>) -> PageEvent {
        PageEvent::Failed {
            page,
            reason: "x".to_owned(),
        }
    }

    #[test]
    fn a_long_name_keeps_its_end() {
        assert_eq!(shown_host("https://site.test/login?a=1"), "site.test");
        assert_eq!(shown_host("about:blank"), "");
        let long = shown_host(&format!(
            "https://www.bank.test.{}.evil.test/",
            "a".repeat(60)
        ));
        assert!(
            long.starts_with("…a") && long.ends_with(".evil.test"),
            "{long}"
        );
        assert_eq!(long.chars().count(), LONGEST_HOST);
    }

    #[test]
    fn a_page_is_known_by_what_the_browser_says() {
        let mut pages = ShownPages::default();
        pages.hear(&PageEvent::Progress {
            page: 1,
            percent: 10,
        });
        pages.hear(&started(1, "https://one.test/"));
        pages.hear(&started(2, "https://two.test/"));
        pages.hear(&failed(Some(2)));
        let known = |id: u32| pages.pages.get(&id);
        assert_eq!(
            known(1),
            Some(&KnownPage {
                address: "https://one.test/".to_owned(),
                is_loading: true,
                has_failed: false
            })
        );
        assert!(known(2).is_some_and(|page| page.has_failed));
        // Trying again is a new chance.
        pages.hear(&PageEvent::Progress {
            page: 2,
            percent: 10,
        });
        assert!(pages.pages.values().all(|page| !page.has_failed));
        pages.hear(&failed(None));
        assert!(pages.pages.values().all(|page| page.has_failed));
    }
}

//! Keeps the check card, the check program and the prompts in step, and fetches what a check
//! that passed too late was needed for.

use slint::ComponentHandle;

use cloudflare_bridge::{CardHost, CardPlacement};

use crate::check_card_layout::{CardLayout, CardRoom, HEADER, INSET, MARGIN};
use crate::cloudflare_prompts::BannerCommand;
use crate::layer_stack::MainTab;
use crate::{
    CheckCardState, CloudStream, CloudflareBannerState, PluginSettingsDialog,
    PluginSettingsSurface, SecurityDialog, WebViewDialog,
};

use super::app_window::card_host;
use super::bridge_context::BridgeContext;
use super::catalog_callbacks::search_titles;
use super::check_page::DrawnPage;
use super::cloudflare_drain::render_banner;
use super::layer_lifecycle::is_tab_foreground;
use super::stream_refresh::refetch_sources;

/// How often late passes may start another search for the sources of one video. A site that never
/// accepts its passes would otherwise keep the search going.
const MAX_REFETCHES: u8 = 2;

/// What the UI remembers about the card.
#[derive(Debug, Default)]
pub(crate) struct CheckCardSession {
    /// The page the app draws on the card.
    pub(super) page: DrawnPage,
    /// What the check program was told last.
    told: Option<CardPlacement>,
    larger: bool,
    /// The viewer opened the card over the video.
    in_player: bool,
    /// A check passed after its search was over.
    passed_late: bool,
    refetches: u8,
    /// The last search that was run again by itself; a search is repeated once.
    repeated_search: Option<String>,
}

/// What a check that passed too late was needed for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Refetch {
    Sources,
    Search,
}

impl CheckCardSession {
    /// A different video opens, or the player closes.
    pub(crate) fn reset_for_video(&mut self) {
        self.in_player = false;
        self.passed_late = false;
        self.refetches = 0;
    }

    pub(crate) fn note_late_pass(&mut self) {
        self.passed_late = true;
    }

    /// What to fetch again now, once per late pass.
    fn take_refetch(&mut self, now: RefetchMoment) -> Option<Refetch> {
        if !self.passed_late || now.is_checking || now.is_searching {
            return None;
        }
        self.passed_late = false;
        if !now.is_playing {
            return Some(Refetch::Search);
        }
        if self.refetches >= MAX_REFETCHES {
            return None;
        }
        self.refetches += 1;
        Some(Refetch::Sources)
    }

    /// True the first time `query` is asked about.
    fn may_repeat_search(&mut self, query: &str) -> bool {
        if self.repeated_search.as_deref() == Some(query) {
            return false;
        }
        self.repeated_search = Some(query.to_owned());
        true
    }
}

/// What decides whether a late pass starts another search.
#[derive(Debug, Clone, Copy)]
struct RefetchMoment {
    /// Another check may still pass: one search for all of them is enough.
    is_checking: bool,
    is_searching: bool,
    is_playing: bool,
}

pub(crate) fn wire_check_card(ctx: &BridgeContext, ui: &CloudStream) {
    let c = ctx.clone();
    ui.global::<CheckCardState>().on_toggle_size(move || {
        let mut session = c.session.borrow_mut();
        session.check_card.larger = !session.check_card.larger;
        drop(session);
        with_window(&c, sync_check_card);
    });
    let c = ctx.clone();
    ui.global::<CheckCardState>()
        .on_load_again(move || with_window(&c, load_page_again));
    let c = ctx.clone();
    ui.global::<CloudflareBannerState>()
        .on_open_in_player(move || {
            tracing::debug!("viewer opened the check card over the video");
            c.session.borrow_mut().check_card.in_player = true;
            allow_waiting_checks(&c);
            with_window(&c, sync_check_card);
        });
}

/// The viewer took up the offer to load the page on the card once more.
fn load_page_again(ctx: &BridgeContext, ui: &CloudStream) {
    let mut prompts = ctx.prompts.borrow_mut();
    let Some(BannerCommand::LoadAgain { id }) = prompts.load_again() else {
        return;
    };
    render_banner(ui, &prompts);
    tracing::debug!(request_id = %id, "viewer loads the check's page again");
    if let Some(watch) = ctx.extras.borrow().cloudflare.as_ref() {
        watch.load_again(&id);
    }
}

/// Opening the card is the go-ahead for the checks that waited for one.
fn allow_waiting_checks(ctx: &BridgeContext) {
    let waiting = ctx.prompts.borrow().awaiting_permission();
    if let Some(watch) = ctx.extras.borrow().cloudflare.as_ref() {
        for id in &waiting {
            watch.verify_now(id);
        }
    }
}

fn with_window(ctx: &BridgeContext, act: fn(&BridgeContext, &CloudStream)) {
    if let Some(ui) = ctx.window() {
        act(ctx, &ui);
    }
}

/// Tells the check program about the card whenever its place, size or visibility changed.
pub(crate) fn sync_check_card(ctx: &BridgeContext, ui: &CloudStream) {
    let (needing, is_starting) = {
        let prompts = ctx.prompts.borrow();
        (
            prompts.needing_viewer(),
            prompts.is_viewers_check_starting(),
        )
    };
    if needing == 0 && !is_starting {
        ctx.session.borrow_mut().check_card.in_player = false;
    }
    let banner = ui.global::<CloudflareBannerState>();
    banner.set_player_count(i32::try_from(needing).unwrap_or(i32::MAX));
    let own_window = ctx.extras.borrow().own_check_window;
    let Some(host) = card_host(ui, own_window) else {
        return; // the window is not on screen yet
    };
    banner.set_in_window(host == CardHost::OwnWindow);
    let layout = show_layout(ctx, ui);
    let visible = has_room(ctx, ui) && is_drawn(ui, host);
    let placement = layout.placement(visible, host, ui.window().scale_factor());
    if ctx.session.borrow().check_card.told == Some(placement) {
        return;
    }
    if let Some(watch) = ctx.extras.borrow().cloudflare.as_ref() {
        watch.place_card(placement);
    }
    ctx.session.borrow_mut().check_card.told = Some(placement);
    let mut prompts = ctx.prompts.borrow_mut();
    if !placement.visible && prompts.card_closed() {
        render_banner(ui, &prompts);
    }
}

/// False while nobody sees what the app draws. The check program notices by itself when a window it
/// put into the app's goes with it.
fn is_drawn(ui: &CloudStream, host: CardHost) -> bool {
    !matches!(host, CardHost::Picture { .. }) || !ui.window().is_minimized()
}

fn show_layout(ctx: &BridgeContext, ui: &CloudStream) -> CardLayout {
    let size = ui.window().size().to_logical(ui.window().scale_factor());
    let larger = ctx.session.borrow().check_card.larger;
    let layout = CardLayout::fit(CardRoom {
        window: (size.width, size.height),
        in_player: ui.get_player_open(),
        larger,
    });
    let card = ui.global::<CheckCardState>();
    card.set_larger(larger);
    card.set_page_width(layout.width);
    card.set_page_height(layout.height);
    card.set_bottom_gap(layout.bottom_gap);
    card.set_margin(MARGIN);
    card.set_inset(INSET);
    card.set_header(HEADER);
    layout
}

/// The card would cover a dialog, and it opens over a video only when the viewer asks for it.
fn has_room(ctx: &BridgeContext, ui: &CloudStream) -> bool {
    let is_dialog_open = ui.global::<SecurityDialog>().get_open()
        || ui.global::<WebViewDialog>().get_open()
        || ui.global::<PluginSettingsDialog>().get_open()
        || ui.global::<PluginSettingsSurface>().get_open()
        || ui.get_show_wipe_confirm();
    let is_watching = ui.get_player_open() && !ctx.session.borrow().check_card.in_player;
    !is_dialog_open && !is_watching
}

/// Fetches once more what checks that passed too late were needed for: the playing video's
/// sources, or the search on screen (an empty Home reloads itself, `cloudflare_drain`).
pub(crate) fn refetch_after_late_pass(ctx: &BridgeContext, ui: &CloudStream) {
    let is_checking = ctx.prompts.borrow().is_checking();
    let refetch = {
        let mut session = ctx.session.borrow_mut();
        let moment = RefetchMoment {
            is_checking,
            is_searching: session.sources_loading || ui.get_search_loading(),
            is_playing: ui.get_player_open(),
        };
        session.check_card.take_refetch(moment)
    };
    match refetch {
        Some(Refetch::Sources) => {
            tracing::info!(
                "a site check passed after the search was over; looking for sources again"
            );
            refetch_sources(ctx);
        }
        Some(Refetch::Search) => repeat_failed_search(ctx, ui),
        None => {}
    }
}

/// Runs the search on screen again when a provider could not answer it.
fn repeat_failed_search(ctx: &BridgeContext, ui: &CloudStream) {
    if !is_tab_foreground(ui, MainTab::Search) {
        return;
    }
    let query = {
        let mut session = ctx.session.borrow_mut();
        let failed = session
            .last_search
            .as_ref()
            .filter(|summary| !summary.failed.is_empty())
            .map(|summary| summary.query.clone());
        failed.filter(|query| session.check_card.may_repeat_search(query))
    };
    if let Some(query) = query {
        tracing::info!("a site check passed after the search was over; searching again");
        search_titles(ctx, query);
    }
}

#[cfg(test)]
#[path = "check_card_tests.rs"]
mod tests;

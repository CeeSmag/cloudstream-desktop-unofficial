//! Viewport-aware image hydration, scroll eviction, and inactive-tab release.
//!
//! Keeps decoded `slint::Image` handles and `ImageStore` pins strictly bounded to the visible
//! window (plus overscan/keep hysteresis) of the single active screen.

use std::collections::HashMap;

use slint::{ComponentHandle, Image, Model};

use crate::ui_events::{IconList, PosterKind};
use crate::viewport_window::{
    compute_window, is_top_band_visible, row_window_to_items, ViewportMetrics, WindowBounds,
};
use crate::{
    CloudStream, HomeExpanded, HomeLayout, HomePreview, LiveGuide, RepoDetail, ViewportEvents,
};

use super::artwork_suspend::{
    clear_available_icons, clear_plugin_icons, clear_poster_model, clear_repo_icons,
    resume_active_screen_artwork, resume_extensions,
};
use super::bridge_context::BridgeContext;
use super::details_viewport_hydration::{wire_details_viewport_events, DetailsViewportState};
use super::home_preview::{cancel_home_preview_artwork, rehydrate_current_slide_artwork};
use super::icon_hydrate::{hydrate_icons, release_icons};
use super::poster_hydrate::{hydrate_poster_images, release_poster_images};

/// Home shelf vertical pitch (36px header + 8px gap + 294px PosterRow + 28px layout spacing).
const HOME_SHELF_PITCH: f32 = 366.0;
/// Continue-watching band height on Home (header + PosterRow + spacing).
const HOME_CONTINUE_HEIGHT: f32 = 364.0;
/// Poster grid row pitch (`TileMetrics.row-step` in `ui/poster.slint`).
const GRID_ROW_PITCH: f32 = 286.0;
/// Live guide channel row pitch (`channel-step` in `ui/live_guide.slint`).
const CHANNEL_ROW_PITCH: f32 = 60.0;
/// Extensions list row pitches (card height + 6px spacing).
const REPO_ROW_PITCH: f32 = 68.0;
const INSTALLED_ROW_PITCH: f32 = 66.0;
const CATALOG_ROW_PITCH: f32 = 72.0;
/// Hysteresis margin for top Home bands (Hero / Continue watching).
const HOME_TOP_MARGIN: f32 = 240.0;

/// Latest scroll offset and viewport height reported by one Slint scroll container.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub(crate) struct SurfaceViewport {
    pub(crate) scroll_y: f32,
    pub(crate) viewport_height: f32,
}

/// UI-thread viewport state across every scrollable surface.
#[derive(Debug, Default)]
pub(crate) struct ViewportState {
    pub(crate) home: SurfaceViewport,
    pub(crate) browse: SurfaceViewport,
    pub(crate) search: SurfaceViewport,
    pub(crate) library: SurfaceViewport,
    pub(crate) live_guide: SurfaceViewport,
    pub(crate) settings: SurfaceViewport,
    pub(crate) details: DetailsViewportState,
    poster_bounds: HashMap<PosterKind, WindowBounds>,
    icon_bounds: HashMap<IconList, WindowBounds>,
    pub(crate) home_hero_hydrated: bool,
}

impl ViewportState {
    /// Clears cached window bounds so the next hydration pass re-applies images from disk/store.
    pub(crate) fn reset_bounds(&mut self) {
        self.poster_bounds.clear();
        self.icon_bounds.clear();
        self.home_hero_hydrated = false;
        self.details.invalidate_bounds();
    }

    pub(crate) fn clear_poster_bound(&mut self, kind: PosterKind) {
        self.poster_bounds.remove(&kind);
    }

    pub(crate) fn clear_icon_bound(&mut self, list: IconList) {
        self.icon_bounds.remove(&list);
    }

    pub(crate) fn update_poster_bound(&mut self, kind: PosterKind, bounds: WindowBounds) -> bool {
        let changed = self.poster_bounds.get(&kind).copied() != Some(bounds);
        self.poster_bounds.insert(kind, bounds);
        changed
    }

    pub(crate) fn update_icon_bound(&mut self, list: IconList, bounds: WindowBounds) -> bool {
        let changed = self.icon_bounds.get(&list).copied() != Some(bounds);
        self.icon_bounds.insert(list, bounds);
        changed
    }
}

/// Connects `ViewportEvents` callbacks to scroll hydration and sub-tab transitions.
pub(crate) fn wire_viewport_events(ctx: &BridgeContext, ui: &CloudStream) {
    let events = ui.global::<ViewportEvents>();
    let c = ctx.clone();
    events.on_home(move |y, h| {
        on_home_viewport(
            &c,
            SurfaceViewport {
                scroll_y: y,
                viewport_height: h,
            },
        )
    });
    let c = ctx.clone();
    events.on_browse(move |y, h| on_poster_viewport(&c, PosterKind::Browse, y, h));
    let c = ctx.clone();
    events.on_search(move |y, h| on_poster_viewport(&c, PosterKind::Search, y, h));
    let c = ctx.clone();
    events.on_library(move |y, h| on_poster_viewport(&c, PosterKind::Library, y, h));
    let c = ctx.clone();
    events.on_live_guide(move |y, h| on_poster_viewport(&c, PosterKind::Channel, y, h));
    let c = ctx.clone();
    events.on_settings(move |y, h| on_settings_viewport(&c, y, h));
    let c = ctx.clone();
    events.on_extensions_tab_changed(move |tab| {
        if let Some(ui) = c.window() {
            on_extensions_tab_changed(&c, &ui, tab);
        }
    });
    wire_details_viewport_events(ctx, ui);
}

/// True when `kind` belongs to the screen currently visible to the user.
pub(crate) fn is_poster_kind_visible(ui: &CloudStream, kind: PosterKind) -> bool {
    if ui.get_player_open() || !ui.get_details_title().is_empty() {
        return false;
    }
    let live_home = ui.get_home_layout() == HomeLayout::LiveGuide;
    match (ui.get_tab(), live_home, kind) {
        (0, true, PosterKind::Channel) => true,
        (0, false, PosterKind::Continue | PosterKind::Shelf) => true,
        (0, false, PosterKind::HomeExpanded) => ui.global::<HomeExpanded>().get_shelf_index() >= 0,
        (1, _, PosterKind::Browse) => true,
        (2, _, PosterKind::Search) => true,
        (3, _, PosterKind::Library) => true,
        _ => false,
    }
}

/// True when `list` belongs to the currently visible Settings > Extensions sub-tab.
pub(crate) fn is_icon_list_visible(ui: &CloudStream, list: IconList) -> bool {
    if ui.get_player_open()
        || !ui.get_details_title().is_empty()
        || ui.get_tab() != 4
        || ui.get_settings_page_index() != 2
    {
        return false;
    }
    let repo_open = !ui.global::<RepoDetail>().get_open_url().is_empty();
    matches!(
        (ui.get_extensions_tab(), repo_open, list),
        (0, false, IconList::Repositories)
            | (0, true, IconList::RepositoryDetail)
            | (1, _, IconList::Installed | IconList::Catalog)
    )
}

/// True when the Home hero banner is active and within the viewport retention band.
pub(crate) fn is_home_hero_in_view(ui: &CloudStream, state: &ViewportState) -> bool {
    if ui.get_player_open()
        || !ui.get_details_title().is_empty()
        || ui.get_tab() != 0
        || ui.get_home_layout() == HomeLayout::LiveGuide
    {
        return false;
    }
    let hero_h = home_hero_height(ui, state.home.viewport_height);
    is_top_band_visible(
        state.home.scroll_y,
        state.home.viewport_height,
        hero_h,
        HOME_TOP_MARGIN,
    )
}

/// Computes the hydrate/keep window for `kind` (shelf indices for `Shelf`, item indices otherwise).
pub(crate) fn poster_window(
    ui: &CloudStream,
    state: &ViewportState,
    kind: PosterKind,
) -> WindowBounds {
    match kind {
        PosterKind::Continue => continue_window(ui, state),
        PosterKind::Shelf => home_shelf_window(ui, state),
        PosterKind::HomeExpanded => home_expanded_window(ui, state),
        PosterKind::Browse => {
            grid_window(state.browse, 200.0, ui.get_browse_items().row_count(), ui)
        }
        PosterKind::Search => {
            grid_window(state.search, 10.0, ui.get_search_items().row_count(), ui)
        }
        PosterKind::Library => {
            grid_window(state.library, 10.0, ui.get_library_items().row_count(), ui)
        }
        PosterKind::Channel => compute_window(&ViewportMetrics {
            scroll_y: state.live_guide.scroll_y,
            viewport_height: state.live_guide.viewport_height,
            header_offset: 0.0,
            item_pitch: CHANNEL_ROW_PITCH,
            total_items: ui.global::<LiveGuide>().get_channels().row_count(),
            overscan: 10,
            keep_margin: 30,
            fallback_visible: 15,
        }),
    }
}

/// Computes the hydrate/keep row window for an Extensions icon list.
pub(crate) fn icon_window(ui: &CloudStream, state: &ViewportState, list: IconList) -> WindowBounds {
    let (header_offset, item_pitch, total_items) = match list {
        IconList::Repositories => (340.0, REPO_ROW_PITCH, ui.get_repositories().row_count()),
        IconList::RepositoryDetail => (
            380.0,
            CATALOG_ROW_PITCH,
            ui.global::<RepoDetail>().get_plugins().row_count(),
        ),
        IconList::Installed => (180.0, INSTALLED_ROW_PITCH, ui.get_plugins().row_count()),
        IconList::Catalog => {
            #[allow(clippy::cast_precision_loss)]
            let installed_h = (ui.get_plugins().row_count() as f32) * INSTALLED_ROW_PITCH;
            (
                400.0 + installed_h,
                CATALOG_ROW_PITCH,
                ui.get_available_plugins().row_count(),
            )
        }
    };
    compute_window(&ViewportMetrics {
        scroll_y: state.settings.scroll_y,
        viewport_height: state.settings.viewport_height,
        header_offset,
        item_pitch,
        total_items,
        overscan: 10,
        keep_margin: 30,
        fallback_visible: 20,
    })
}

/// Hydrates or evicts the Home hero backdrop/logo based on whether Home is scrolled near the top.
pub(crate) fn sync_home_hero_visibility(ctx: &BridgeContext, ui: &CloudStream) {
    let in_view = is_home_hero_in_view(ui, &ctx.session.borrow().viewports);
    if in_view {
        let needs_hydrate = {
            let mut session = ctx.session.borrow_mut();
            let already = session.viewports.home_hero_hydrated;
            session.viewports.home_hero_hydrated = true;
            !already
        };
        if needs_hydrate {
            rehydrate_current_slide_artwork(ctx, ui);
        }
    } else {
        cancel_home_preview_artwork(ctx);
        ctx.session.borrow_mut().viewports.home_hero_hydrated = false;
        let preview = ui.global::<HomePreview>();
        if preview.get_backdrop().size().width > 0 {
            preview.set_backdrop(Image::default());
        }
        if preview.get_logo().size().width > 0 {
            preview.set_logo(Image::default());
        }
    }
}

/// Releases decoded artwork and pins of a tab that is no longer visible, and immediately evicts
/// all unpinned pixel buffers from `ImageStore` so inactive tabs retain 0 decoded pixels in RAM.
pub(crate) fn release_tab_artwork(ctx: &BridgeContext, ui: &CloudStream, tab: i32) {
    match tab {
        0 => release_home_artwork(ctx, ui),
        1 => release_poster_surface(ctx, PosterKind::Browse, &ui.get_browse_items()),
        2 => release_poster_surface(ctx, PosterKind::Search, &ui.get_search_items()),
        3 => release_poster_surface(ctx, PosterKind::Library, &ui.get_library_items()),
        4 => release_all_extension_icons(ctx, ui),
        _ => {}
    }
    let _ = ctx.images.with(|store| store.evict_unpinned());
}

/// Clears a single Extensions icon list's decoded images and unpins its URLs.
pub(crate) fn release_icon_list(ctx: &BridgeContext, ui: &CloudStream, list: IconList) {
    match list {
        IconList::Repositories => clear_repo_icons(&ui.get_repositories()),
        IconList::Catalog => clear_available_icons(&ui.get_available_plugins()),
        IconList::Installed => clear_plugin_icons(&ui.get_plugins()),
        IconList::RepositoryDetail => {
            let detail = ui.global::<RepoDetail>();
            clear_available_icons(&detail.get_plugins());
            if detail.get_has_icon() {
                detail.set_icon(Image::default());
                detail.set_has_icon(false);
            }
        }
    }
    release_icons(ctx, list);
    ctx.session.borrow_mut().viewports.clear_icon_bound(list);
}

/// Called after `ui.set_tab(to_tab)` when switching tabs or leaving Details via a tab click.
pub(crate) fn on_tab_changed(
    ctx: &BridgeContext,
    ui: &CloudStream,
    from_tab: i32,
    was_details: bool,
) {
    let to_tab = ui.get_tab();
    if !was_details && from_tab != to_tab {
        release_tab_artwork(ctx, ui, from_tab);
    }
    if was_details || from_tab != to_tab {
        resume_active_screen_artwork(ctx, ui);
    }
}

/// Called when switching Settings side-nav pages (`2` = Extensions).
pub(crate) fn on_settings_page_changed(ctx: &BridgeContext, ui: &CloudStream, page: i32) {
    if page == 2 {
        resume_extensions(ctx, ui);
    } else {
        release_all_extension_icons(ctx, ui);
    }
}

/// Called when switching Extensions sub-tabs (`0` = Repositories, `1` = Plugins).
pub(crate) fn on_extensions_tab_changed(ctx: &BridgeContext, ui: &CloudStream, ext_tab: i32) {
    if ext_tab == 1 {
        release_icon_list(ctx, ui, IconList::Repositories);
        release_icon_list(ctx, ui, IconList::RepositoryDetail);
    } else {
        release_icon_list(ctx, ui, IconList::Installed);
        release_icon_list(ctx, ui, IconList::Catalog);
    }
    resume_extensions(ctx, ui);
}

/// Releases the hidden background tab's images when the Details overlay opens over it.
pub(crate) fn on_details_opened(ctx: &BridgeContext, ui: &CloudStream) {
    release_tab_artwork(ctx, ui, ui.get_tab());
}

/// Restores only the visible viewport of the underlying tab when Details closes.
pub(crate) fn on_details_closed(ctx: &BridgeContext, ui: &CloudStream) {
    resume_active_screen_artwork(ctx, ui);
}

fn on_home_viewport(ctx: &BridgeContext, viewport: SurfaceViewport) {
    let Some(ui) = ctx.window() else {
        return;
    };
    ctx.session.borrow_mut().viewports.home = viewport;
    if !is_poster_kind_visible(&ui, PosterKind::Shelf) {
        return;
    }
    sync_home_hero_visibility(ctx, &ui);
    refresh_poster_if_window_changed(ctx, &ui, PosterKind::Continue);
    refresh_poster_if_window_changed(ctx, &ui, PosterKind::Shelf);
    if ui.global::<HomeExpanded>().get_shelf_index() >= 0 {
        refresh_poster_if_window_changed(ctx, &ui, PosterKind::HomeExpanded);
    }
}

fn on_poster_viewport(ctx: &BridgeContext, kind: PosterKind, scroll_y: f32, viewport_height: f32) {
    let Some(ui) = ctx.window() else {
        return;
    };
    let viewport = SurfaceViewport {
        scroll_y,
        viewport_height,
    };
    {
        let mut session = ctx.session.borrow_mut();
        match kind {
            PosterKind::Browse => session.viewports.browse = viewport,
            PosterKind::Search => session.viewports.search = viewport,
            PosterKind::Library => session.viewports.library = viewport,
            PosterKind::Channel => session.viewports.live_guide = viewport,
            _ => return,
        }
    }
    refresh_poster_if_window_changed(ctx, &ui, kind);
}

fn on_settings_viewport(ctx: &BridgeContext, scroll_y: f32, viewport_height: f32) {
    let Some(ui) = ctx.window() else {
        return;
    };
    ctx.session.borrow_mut().viewports.settings = SurfaceViewport {
        scroll_y,
        viewport_height,
    };
    for list in [
        IconList::Repositories,
        IconList::RepositoryDetail,
        IconList::Installed,
        IconList::Catalog,
    ] {
        if is_icon_list_visible(&ui, list) {
            let next = icon_window(&ui, &ctx.session.borrow().viewports, list);
            if ctx.session.borrow().icon_bounds_changed(list, next) {
                hydrate_icons(ctx, list);
            }
        }
    }
}

fn refresh_poster_if_window_changed(ctx: &BridgeContext, ui: &CloudStream, kind: PosterKind) {
    if !is_poster_kind_visible(ui, kind) {
        return;
    }
    let next = poster_window(ui, &ctx.session.borrow().viewports, kind);
    if ctx.session.borrow().poster_bounds_changed(kind, next) {
        hydrate_poster_images(ctx, kind);
    }
}

impl super::session::Session {
    fn poster_bounds_changed(&self, kind: PosterKind, next: WindowBounds) -> bool {
        self.viewports.poster_bounds.get(&kind).copied() != Some(next)
    }

    fn icon_bounds_changed(&self, list: IconList, next: WindowBounds) -> bool {
        self.viewports.icon_bounds.get(&list).copied() != Some(next)
    }
}

fn release_home_artwork(ctx: &BridgeContext, ui: &CloudStream) {
    release_poster_surface(ctx, PosterKind::Continue, &ui.get_continue_items());
    for shelf in ui.get_home_shelves().iter() {
        clear_poster_model(&shelf.items);
    }
    release_poster_images(ctx, PosterKind::Shelf);
    ctx.session
        .borrow_mut()
        .viewports
        .clear_poster_bound(PosterKind::Shelf);
    release_poster_surface(
        ctx,
        PosterKind::HomeExpanded,
        &ui.global::<HomeExpanded>().get_items(),
    );
    release_poster_surface(
        ctx,
        PosterKind::Channel,
        &ui.global::<LiveGuide>().get_channels(),
    );
    cancel_home_preview_artwork(ctx);
    let preview = ui.global::<HomePreview>();
    preview.set_backdrop(Image::default());
    preview.set_logo(Image::default());
    ctx.session.borrow_mut().viewports.home_hero_hydrated = false;
}

fn release_poster_surface(
    ctx: &BridgeContext,
    kind: PosterKind,
    model: &slint::ModelRc<crate::PosterItem>,
) {
    clear_poster_model(model);
    release_poster_images(ctx, kind);
    ctx.session.borrow_mut().viewports.clear_poster_bound(kind);
}

fn release_all_extension_icons(ctx: &BridgeContext, ui: &CloudStream) {
    for list in [
        IconList::Repositories,
        IconList::RepositoryDetail,
        IconList::Installed,
        IconList::Catalog,
    ] {
        release_icon_list(ctx, ui, list);
    }
}

fn home_hero_height(ui: &CloudStream, viewport_height: f32) -> f32 {
    let preview = ui.global::<HomePreview>();
    if !(preview.get_has_item() || preview.get_loading()) {
        return 0.0;
    }
    if viewport_height > 0.0 {
        (viewport_height * 0.72).clamp(480.0, 680.0)
    } else {
        540.0
    }
}

fn home_header_before_shelves(ui: &CloudStream, viewport_height: f32) -> f32 {
    let hero_h = home_hero_height(ui, viewport_height);
    let top_pad = if hero_h > 0.0 { 4.0 } else { 76.0 };
    let continue_h = if ui.get_continue_items().row_count() > 0 {
        HOME_CONTINUE_HEIGHT
    } else {
        0.0
    };
    hero_h + top_pad + continue_h
}

fn continue_window(ui: &CloudStream, state: &ViewportState) -> WindowBounds {
    let count = ui.get_continue_items().row_count();
    if count == 0 {
        return WindowBounds::default();
    }
    let band_height = home_header_before_shelves(ui, state.home.viewport_height);
    if is_top_band_visible(
        state.home.scroll_y,
        state.home.viewport_height,
        band_height,
        HOME_TOP_MARGIN,
    ) {
        WindowBounds {
            hydrate_start: 0,
            hydrate_end: count,
            keep_start: 0,
            keep_end: count,
        }
    } else {
        WindowBounds::default()
    }
}

fn home_shelf_window(ui: &CloudStream, state: &ViewportState) -> WindowBounds {
    let header_offset = home_header_before_shelves(ui, state.home.viewport_height);
    compute_window(&ViewportMetrics {
        scroll_y: state.home.scroll_y,
        viewport_height: state.home.viewport_height,
        header_offset,
        item_pitch: HOME_SHELF_PITCH,
        total_items: ui.get_home_shelves().row_count(),
        overscan: 1,
        keep_margin: 2,
        fallback_visible: 3,
    })
}

fn home_expanded_window(ui: &CloudStream, state: &ViewportState) -> WindowBounds {
    let expanded = ui.global::<HomeExpanded>();
    let shelf_index = usize::try_from(expanded.get_shelf_index()).unwrap_or(0);
    #[allow(clippy::cast_precision_loss)]
    let shelf_offset = (shelf_index as f32) * HOME_SHELF_PITCH;
    let header_offset =
        home_header_before_shelves(ui, state.home.viewport_height) + shelf_offset + 44.0;
    grid_window(
        state.home,
        header_offset,
        expanded.get_items().row_count(),
        ui,
    )
}

fn grid_window(
    viewport: SurfaceViewport,
    header_offset: f32,
    total_items: usize,
    ui: &CloudStream,
) -> WindowBounds {
    if total_items == 0 {
        return WindowBounds::default();
    }
    let columns = usize::try_from(ui.get_grid_columns()).unwrap_or(4).max(1);
    let total_rows = total_items.div_ceil(columns);
    let rows = compute_window(&ViewportMetrics {
        scroll_y: viewport.scroll_y,
        viewport_height: viewport.viewport_height,
        header_offset,
        item_pitch: GRID_ROW_PITCH,
        total_items: total_rows,
        overscan: 1,
        keep_margin: 3,
        fallback_visible: 4,
    });
    row_window_to_items(rows, columns, total_items)
}

#[cfg(test)]
#[path = "viewport_hydration_tests.rs"]
mod tests;

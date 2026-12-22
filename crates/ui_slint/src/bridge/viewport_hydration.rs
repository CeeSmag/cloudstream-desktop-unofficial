//! Viewport-aware image hydration, scroll eviction, and inactive-tab release.
//!
//! Keeps decoded `slint::Image` handles and `ImageStore` pins strictly bounded to the visible
//! window (plus overscan/keep hysteresis) of the single active screen.

use std::collections::HashMap;

use slint::{ComponentHandle, Model};

use crate::ui_events::{IconList, PosterKind};
use crate::{
    CloudStream, HomeExpanded, HomeLayout, HomePreview, HomeScroll, LiveGuide, RepoDetail,
    ViewportEvents,
};
use asset_residency::{
    compute_window, is_top_band_visible, row_window_to_items, ViewportMetrics, WindowBounds,
};

use super::bridge_context::BridgeContext;
use super::details_viewport_hydration::{wire_details_viewport_events, DetailsViewportState};
use super::home_hero_surface::{hide_hero_pictures, show_hero_pictures};
use super::icon_hydrate::hydrate_icons;
use super::poster_hydrate::hydrate_poster_images;
use super::surface_registry::reconcile_all_surfaces;
use super::viewport_pitches::{
    Pitches, BROWSE_GRID_TOP, CATALOG_TOP, EXPANDED_GRID_TOP, INSTALLED_TOP, REPOSITORIES_TOP,
    REPOSITORY_DETAIL_TOP, RESULTS_GRID_TOP,
};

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
        PosterKind::Browse => grid_window(
            state.browse,
            BROWSE_GRID_TOP,
            ui.get_browse_items().row_count(),
            ui,
        ),
        PosterKind::Search => grid_window(
            state.search,
            RESULTS_GRID_TOP,
            ui.get_search_items().row_count(),
            ui,
        ),
        PosterKind::Library => grid_window(
            state.library,
            RESULTS_GRID_TOP,
            ui.get_library_items().row_count(),
            ui,
        ),
        PosterKind::Channel => compute_window(&ViewportMetrics {
            scroll_y: state.live_guide.scroll_y,
            viewport_height: state.live_guide.viewport_height,
            header_offset: 0.0,
            item_pitch: Pitches::of(ui).channel_row,
            total_items: ui.global::<LiveGuide>().get_channels().row_count(),
            overscan: 10,
            keep_margin: 30,
            fallback_visible: 15,
        }),
    }
}

/// Computes the hydrate/keep row window for an Extensions icon list.
pub(crate) fn icon_window(ui: &CloudStream, state: &ViewportState, list: IconList) -> WindowBounds {
    let pitches = Pitches::of(ui);
    let (header_offset, item_pitch, total_items) = match list {
        IconList::Repositories => (
            REPOSITORIES_TOP,
            pitches.repository_row,
            ui.get_repositories().row_count(),
        ),
        IconList::RepositoryDetail => (
            REPOSITORY_DETAIL_TOP,
            pitches.catalog_row,
            ui.global::<RepoDetail>().get_plugins().row_count(),
        ),
        IconList::Installed => (
            INSTALLED_TOP,
            pitches.installed_row,
            ui.get_plugins().row_count(),
        ),
        IconList::Catalog => {
            #[allow(clippy::cast_precision_loss)]
            let installed_h = (ui.get_plugins().row_count() as f32) * pitches.installed_row;
            (
                CATALOG_TOP + installed_h,
                pitches.catalog_row,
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
            show_hero_pictures(ctx);
        }
    } else {
        hide_hero_pictures(ctx);
    }
}

/// Called when switching Settings side-nav pages (`2` = Extensions): the icon lists follow.
pub(crate) fn on_settings_page_changed(ctx: &BridgeContext, _ui: &CloudStream, _page: i32) {
    reconcile_all_surfaces(ctx);
}

/// Called when switching Extensions sub-tabs (`0` = Repositories, `1` = Plugins).
pub(crate) fn on_extensions_tab_changed(ctx: &BridgeContext, _ui: &CloudStream, _ext_tab: i32) {
    reconcile_all_surfaces(ctx);
}

/// Notifies the layer lifecycle when Details (`Layer 3`) opens over the current Layer 2 tab
/// (keeping Layer 2 warm as `N-1`).
pub(crate) fn on_details_opened(ctx: &BridgeContext, ui: &CloudStream) {
    super::layer_lifecycle::on_layer3_enter(ctx, ui);
}

/// Restores or resumes the underlying Layer 2 tab when Details (`Layer 3`) closes.
pub(crate) fn on_details_closed(ctx: &BridgeContext, ui: &CloudStream) {
    super::layer_lifecycle::on_layer3_exit_to_main(ctx, ui);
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

fn home_hero_height(ui: &CloudStream, viewport_height: f32) -> f32 {
    let preview = ui.global::<HomePreview>();
    let show_skeleton = ui.get_home_loading()
        && ui.get_home_shelves().row_count() == 0
        && ui.get_providers().row_count() > 0;
    if !(preview.get_has_item() || preview.get_loading() || show_skeleton) {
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
        Pitches::of(ui).home_continue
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
        item_pitch: Pitches::of(ui).home_shelf,
        total_items: ui.get_home_shelves().row_count(),
        overscan: 1,
        keep_margin: 2,
        fallback_visible: 3,
    })
}

/// Gives tiles to the shelves of `window` whose pictures are kept, and only to them.
pub(crate) fn build_shelves_in(ui: &CloudStream, window: WindowBounds) {
    let scroll = ui.global::<HomeScroll>();
    scroll.set_first_built(i32::try_from(window.keep_start).unwrap_or(0));
    scroll.set_end_built(i32::try_from(window.keep_end).unwrap_or(i32::MAX));
}

/// The shelf at the top edge of what the viewer sees; `None` while that is still above the shelves.
pub(crate) fn top_home_shelf(ui: &CloudStream, state: &ViewportState) -> Option<usize> {
    let above = home_header_before_shelves(ui, state.home.viewport_height);
    let into_shelves = -state.home.scroll_y - above;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // Not negative; floored.
    (into_shelves >= 0.0).then(|| (into_shelves / Pitches::of(ui).home_shelf) as usize)
}

fn home_expanded_window(ui: &CloudStream, state: &ViewportState) -> WindowBounds {
    let expanded = ui.global::<HomeExpanded>();
    let shelf_index = usize::try_from(expanded.get_shelf_index()).unwrap_or(0);
    #[allow(clippy::cast_precision_loss)]
    let shelf_offset = (shelf_index as f32) * Pitches::of(ui).home_shelf;
    let header_offset = home_header_before_shelves(ui, state.home.viewport_height)
        + shelf_offset
        + EXPANDED_GRID_TOP;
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
        item_pitch: Pitches::of(ui).grid_row,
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

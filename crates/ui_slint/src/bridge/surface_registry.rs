//! The single visibility rule. Every surface answers for itself whether it is on screen
//! (`ViewSurface::window`: the tab, Home layout, Settings page, Extensions sub-tab, Details and the
//! player decide), so any change of screen is one call, `reconcile_all_surfaces`: what is on
//! screen is shown, everything else is cleared and let go to the picture pool. While the player is
//! open nothing is on screen and the pool is empty; afterwards it is back at the PC tier's size.

use slint::{Image, Model, ModelRc};

use crate::ui_events::{IconList, PosterKind};
use crate::{CloudStream, PosterItem};

use super::bridge_context::BridgeContext;
use super::details_artwork::reconcile_details_surfaces;
use super::focus_screens::follow_window_width;
use super::home_hero_surface::HeroSurface;
use super::icon_hydrate::IconSurface;
use super::poster_hydrate::PosterSurface;
use super::surface_reconcile::{hide_surface, reconcile_surface};
use super::view_surface::ViewSurface;

/// Poster models from the least to the most prominent: the loader serves the newest request
/// first, so the last ones asked for come first.
const POSTER_KINDS: [PosterKind; 7] = [
    PosterKind::Library,
    PosterKind::Search,
    PosterKind::Browse,
    PosterKind::Channel,
    PosterKind::HomeExpanded,
    PosterKind::Shelf,
    PosterKind::Continue,
];

const ICON_LISTS: [IconList; 4] = [
    IconList::Catalog,
    IconList::Installed,
    IconList::RepositoryDetail,
    IconList::Repositories,
];

/// Shows what is on screen and lets go of everything else, for every surface of the app.
pub(crate) fn reconcile_all_surfaces(ctx: &BridgeContext) {
    let Some(ui) = ctx.window() else {
        return;
    };
    let pool = if ui.get_player_open() {
        0
    } else {
        ctx.picture_pool_bytes
    };
    ctx.images.with(|store| store.set_pool_budget(pool));
    for list in ICON_LISTS {
        reconcile_surface(ctx, &IconSurface(list));
    }
    for kind in POSTER_KINDS {
        reconcile_surface(ctx, &PosterSurface(kind));
    }
    reconcile_details_surfaces(ctx, &ui);
    reconcile_surface(ctx, &HeroSurface);
}

/// Follows the window's width. Another number of columns puts other titles on screen without any
/// scrolling, and no scroll area tells of it (its height is the same), so the pictures are looked
/// at anew.
pub(crate) fn follow_columns(ctx: &BridgeContext, ui: &CloudStream) {
    if follow_window_width(ui) {
        reconcile_all_surfaces(ctx);
    }
}

/// Hides every surface of main tab `tab` (its data is leaving memory), whichever tab is shown.
pub(crate) fn hide_tab_surfaces(ctx: &BridgeContext, tab: i32) {
    for surface in tab_surfaces(tab) {
        let _ = hide_surface(ctx, surface.as_ref());
    }
}

fn tab_surfaces(tab: i32) -> Vec<Box<dyn ViewSurface>> {
    let posters = |kinds: &[PosterKind]| -> Vec<Box<dyn ViewSurface>> {
        kinds
            .iter()
            .map(|kind| Box::new(PosterSurface(*kind)) as Box<dyn ViewSurface>)
            .collect()
    };
    match tab {
        0 => {
            let mut home = posters(&[
                PosterKind::Continue,
                PosterKind::Shelf,
                PosterKind::HomeExpanded,
                PosterKind::Channel,
            ]);
            home.push(Box::new(HeroSurface));
            home
        }
        1 => posters(&[PosterKind::Browse]),
        2 => posters(&[PosterKind::Search]),
        3 => posters(&[PosterKind::Library]),
        4 => ICON_LISTS
            .iter()
            .map(|list| Box::new(IconSurface(*list)) as Box<dyn ViewSurface>)
            .collect(),
        _ => Vec::new(),
    }
}

/// The player opened: every picture leaves the screen and memory (disk files stay for a quick
/// return), including what the artwork loader still had queued or kept.
pub(crate) fn enter_player_artwork(ctx: &BridgeContext) {
    reconcile_all_surfaces(ctx);
    ctx.picture_batch.clear();
    let preview_bytes = ctx.placeholders.bytes();
    ctx.placeholders.clear();
    ctx.session.borrow_mut().viewports.reset_bounds();
    let cancelled = ctx.services.artwork.cancel_pending();
    ctx.services.artwork.clear_memory();
    tracing::debug!(
        cancelled,
        preview_bytes,
        "player opened: every picture let go"
    );
}

/// Takes the pictures off every row of `model`.
pub(crate) fn clear_poster_model(model: &ModelRc<PosterItem>) {
    for index in 0..model.row_count() {
        if let Some(mut item) = model.row_data(index) {
            if item.image.size().width > 0 {
                item.image = Image::default();
                model.set_row_data(index, item);
            }
        }
    }
}

#[cfg(test)]
#[path = "surface_registry_tests.rs"]
mod tests;

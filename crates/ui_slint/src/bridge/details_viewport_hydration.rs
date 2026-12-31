//! Viewport-aware hydration and eviction for Details sections (Episodes, Cast, Recommendations).

use slint::{ComponentHandle, Model};

use crate::details_viewport::{
    compute_details_visibility, DetailsLayoutMetrics, DetailsVisibility,
};
use crate::{CloudStream, TitlePageExtras, ViewportEvents};

use super::bridge_context::BridgeContext;
use super::details_artwork::{show_details_rows, show_episode_stills};
use super::viewport_pitches::Pitches;

/// Scroll state and last applied visibility window for the open Details page.
#[derive(Debug, Default)]
pub(crate) struct DetailsViewportState {
    pub(crate) scroll_y: f32,
    pub(crate) viewport_height: f32,
    pub(crate) rec_scroll_x: f32,
    pub(crate) rec_viewport_width: f32,
    last_visibility: Option<DetailsVisibility>,
}

impl DetailsViewportState {
    /// Back to the start of the page with nothing shown yet, when Details closes or switches
    /// titles. The sizes stay: the page tells them once and then only when they change, and it is
    /// already on screen while a title loads and from one title to the next.
    pub(crate) fn go_to_start(&mut self) {
        *self = Self {
            viewport_height: self.viewport_height,
            rec_viewport_width: self.rec_viewport_width,
            ..Self::default()
        };
    }

    /// Clears only the cached visibility window so the next sync re-hydrates from disk
    /// (used after playback artwork suspension or episode chunk rebuilds).
    pub(crate) fn invalidate_bounds(&mut self) {
        self.last_visibility = None;
    }
}

/// Connects Details vertical and Recommendations horizontal scroll callbacks on `ViewportEvents`.
pub(crate) fn wire_details_viewport_events(ctx: &BridgeContext, ui: &CloudStream) {
    let events = ui.global::<ViewportEvents>();
    let c = ctx.clone();
    events.on_details(move |y, h| on_details_scroll(&c, y, h));
    let c = ctx.clone();
    events.on_details_recommendations(move |x, w| on_recommendations_scroll(&c, x, w));
}

/// Computes the current Details visibility window and hydrates/evicts Episodes, Cast, and
/// Recommendations unconditionally (used on Details load, episode chunk change, and playback exit).
pub(crate) fn sync_details_viewport(ctx: &BridgeContext, ui: &CloudStream) {
    if !is_details_hydratable(ui) {
        return;
    }
    let vis = current_visibility(ctx, ui);
    ctx.session.borrow_mut().viewports.details.last_visibility = Some(vis);
    apply_details_visibility(ctx, ui, vis);
}

/// Hydrates/evicts only the episode grid for the current viewport (used after switching season,
/// sort order, or 20-episode chunk without re-running Cast/Recommendation work unnecessarily).
pub(crate) fn sync_details_episodes(ctx: &BridgeContext, ui: &CloudStream) {
    if !is_details_hydratable(ui) {
        return;
    }
    let vis = current_visibility(ctx, ui);
    ctx.session.borrow_mut().viewports.details.last_visibility = Some(vis);
    show_episode_stills(ctx, vis);
}

fn on_details_scroll(ctx: &BridgeContext, scroll_y: f32, viewport_height: f32) {
    let Some(ui) = ctx.window() else {
        return;
    };
    {
        let mut session = ctx.session.borrow_mut();
        session.viewports.details.scroll_y = scroll_y;
        session.viewports.details.viewport_height = viewport_height;
    }
    sync_if_visibility_changed(ctx, &ui);
}

fn on_recommendations_scroll(ctx: &BridgeContext, scroll_x: f32, viewport_width: f32) {
    let Some(ui) = ctx.window() else {
        return;
    };
    {
        let mut session = ctx.session.borrow_mut();
        session.viewports.details.rec_scroll_x = scroll_x;
        session.viewports.details.rec_viewport_width = viewport_width;
    }
    sync_if_visibility_changed(ctx, &ui);
}

fn sync_if_visibility_changed(ctx: &BridgeContext, ui: &CloudStream) {
    if !is_details_hydratable(ui) {
        return;
    }
    let next = current_visibility(ctx, ui);
    let changed = {
        let mut session = ctx.session.borrow_mut();
        let prev = session.viewports.details.last_visibility;
        session.viewports.details.last_visibility = Some(next);
        prev != Some(next)
    };
    if changed {
        apply_details_visibility(ctx, ui, next);
    }
}

fn is_details_hydratable(ui: &CloudStream) -> bool {
    !ui.get_player_open() && !ui.get_details_title().is_empty() && !ui.get_details_loading()
}

fn current_visibility(ctx: &BridgeContext, ui: &CloudStream) -> DetailsVisibility {
    let extras = ui.global::<TitlePageExtras>();
    let coming_soon = extras.get_coming_soon();
    let episode_count = if coming_soon {
        0
    } else {
        ui.get_episodes().row_count()
    };
    let episode_columns = usize::try_from(ui.get_episode_columns())
        .unwrap_or(3)
        .max(1);
    let cast_count = ui.get_details_cast_items().row_count();
    let recommendation_count = extras.get_recommendations().row_count();
    let pitches = Pitches::of(ui);
    let metrics = {
        let session = ctx.session.borrow();
        let state = &session.viewports.details;
        DetailsLayoutMetrics {
            scroll_y: state.scroll_y,
            viewport_height: state.viewport_height,
            episode_count,
            episode_columns,
            cast_count,
            recommendation_count,
            rec_scroll_x: state.rec_scroll_x,
            rec_viewport_width: state.rec_viewport_width,
            episode_row_pitch: pitches.episode_row,
            tile_step: pitches.tile,
        }
    };
    compute_details_visibility(&metrics)
}

fn apply_details_visibility(ctx: &BridgeContext, ui: &CloudStream, vis: DetailsVisibility) {
    show_details_rows(ctx, ui, vis);
}

#[cfg(test)]
#[path = "details_viewport_hydration_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "pictures_in_view_window_tests.rs"]
mod pictures_in_view_tests;

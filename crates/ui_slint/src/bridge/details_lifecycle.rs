//! Canonical Details page lifecycle: hiding its pictures, full Session/UI teardown,
//! and clean transitions between titles or load failures.

use std::sync::Arc;

use slint::{ComponentHandle, Image, ModelRc};

use crate::background_work::spawn_work;
use crate::request_tickets::RequestKind;
use crate::{CloudStream, DetailsMeta, DubChoice, TitlePageExtras};

use super::bridge_context::BridgeContext;
use super::details_artwork::hide_details_pictures;
use super::focus_screens::FocusScreen;
use super::session::DetailsTarget;

/// Counts of Details heap collections released during teardown (for debug logs).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct ClearedDetailsCounts {
    pub(crate) episodes: usize,
    pub(crate) all_episodes: usize,
    pub(crate) recommendations: usize,
}

/// Drops any previous title's session vectors and cancels its artwork/trailer lookups before
/// starting a new Details load (including recommendation-to-recommendation navigation).
pub(crate) fn prepare_details_load(ctx: &BridgeContext, target: DetailsTarget) {
    let cancelled_artwork = hide_details_pictures(ctx);
    ctx.services.artwork.begin_ephemeral_session();
    purge_ephemeral_details_artwork(ctx);
    let cleared = {
        let mut session = ctx.session.borrow_mut();
        session.tickets.cancel(RequestKind::Trailers);
        session.tickets.cancel(RequestKind::WatchedState);
        let cleared = session.clear_details_state();
        session.details = target;
        cleared
    };
    tracing::debug!(
        cancelled_artwork,
        dropped_episodes = cleared.episodes,
        dropped_all_episodes = cleared.all_episodes,
        dropped_recommendations = cleared.recommendations,
        "prepared Details session for new title load"
    );
}

/// Tears down the Details page completely across `Session`, `ArtworkLoader`, request tickets,
/// Slint root/global properties, wipes the Layer 3 ephemeral disk cache, and schedules a redraw so
/// FemtoVG drains GPU textures.
pub(crate) fn teardown_details(ctx: &BridgeContext, ui: &CloudStream) {
    let open_busy = ui.get_open_busy();
    let cleared = {
        let mut session = ctx.session.borrow_mut();
        session.tickets.cancel(RequestKind::Details);
        session.tickets.cancel(RequestKind::Trailers);
        session.tickets.cancel(RequestKind::WatchedState);
        if open_busy {
            session.abandon_open();
        }
        session.focus.remove(&FocusScreen::Details);
        session.clear_details_state()
    };
    if open_busy {
        super::player_exit::release_unused_player(ctx, ui);
    }
    let cancelled_artwork = hide_details_pictures(ctx);
    ctx.services.artwork.begin_ephemeral_clear();
    purge_ephemeral_details_artwork(ctx);
    reset_details_ui(ui);
    ui.window().request_redraw();
    tracing::debug!(
        cancelled_artwork,
        dropped_episodes = cleared.episodes,
        dropped_all_episodes = cleared.all_episodes,
        dropped_recommendations = cleared.recommendations,
        "details page torn down and allocations released"
    );
}

fn purge_ephemeral_details_artwork(ctx: &BridgeContext) {
    let artwork = Arc::clone(&ctx.services.artwork);
    spawn_work("purge-details-artwork", move || {
        let removed = artwork.finish_ephemeral_clear();
        if removed > 0 {
            tracing::debug!(removed, "purged Layer 3 ephemeral details artwork cache");
        }
    });
}

/// Resets every Details property on `CloudStream`, `TitlePageExtras`, and `DubChoice` to empty
/// defaults using zero-allocation `ModelRc::default()`.
pub(crate) fn reset_details_ui(ui: &CloudStream) {
    reset_details_header_ui(ui);
    reset_details_episodes_and_extras_ui(ui);
}

fn reset_details_header_ui(ui: &CloudStream) {
    ui.set_details_loading(false);
    ui.set_open_busy(false);
    ui.set_open_status("".into());
    ui.set_open_title("Finding sources…".into());
    ui.set_open_fraction(0.0);
    ui.set_can_skip_checks(false);
    ui.set_sources_loading(false);
    ui.set_sources_status("".into());
    ui.set_subtitles_loading(false);
    ui.set_subtitles_status("".into());
    ui.set_details_title("".into());
    ui.set_details_plot("".into());
    ui.set_details_bookmarked(false);
    ui.set_details_scroll_y(0.0);
    ui.set_details_meta_info(DetailsMeta::default());
    ui.set_details_tags(ModelRc::default());
    ui.set_details_poster(Image::default());
    ui.set_details_backdrop(Image::default());
    ui.set_details_cast_items(ModelRc::default());
    ui.set_details_resume_key("".into());
    ui.set_play_label("Play".into());
    ui.set_resume_label("".into());
    ui.set_show_secondary_play(false);
}

fn reset_details_episodes_and_extras_ui(ui: &CloudStream) {
    ui.set_season_filter(-1);
    ui.set_season_labels(ModelRc::default());
    ui.set_active_season_label("".into());
    ui.set_episodes_ascending(true);
    ui.set_episode_total_count(0);
    ui.set_episodes(ModelRc::default());
    ui.set_episode_macro_labels(ModelRc::default());
    ui.set_episode_active_macro(0);
    ui.set_episode_range_labels(ModelRc::default());
    ui.set_episode_active_range(0);
    let dub = ui.global::<DubChoice>();
    dub.set_labels(ModelRc::default());
    dub.set_active(0);
    let extras = ui.global::<TitlePageExtras>();
    extras.set_next_airing_what("".into());
    extras.set_next_airing_when("".into());
    extras.set_coming_soon(false);
    extras.set_has_trailer(false);
    extras.set_logo(Image::default());
    extras.set_recommendations(ModelRc::default());
    extras.set_recommendations_x(0.0);
}

#[cfg(test)]
#[path = "details_lifecycle_tests.rs"]
mod tests;

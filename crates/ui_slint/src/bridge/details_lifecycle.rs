//! Canonical Details page lifecycle: scoped artwork cancellation, full Session/UI teardown,
//! and clean transitions between titles or load failures.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use poster_artwork::{ArtworkLoader, ArtworkScope};
use slint::{ComponentHandle, Image, ModelRc};

use crate::background_work::spawn_work;
use crate::request_tickets::RequestKind;
use crate::{CloudStream, DetailsMeta, DubChoice, TitlePageExtras};

use super::bridge_context::BridgeContext;
use super::focus_screens::FocusScreen;
use super::session::DetailsTarget;

/// Lock-free generation guard paired with an [`ArtworkScope`] so late worker completions skip
/// pixel copying and UI updates the moment a screen closes or switches titles.
#[derive(Clone)]
pub(crate) struct ScopedArtworkGuard {
    pub(crate) scope: ArtworkScope,
    counter: Arc<AtomicU64>,
    expected: u64,
}

impl ScopedArtworkGuard {
    pub(crate) fn new(scope: ArtworkScope, counter: Arc<AtomicU64>, expected: u64) -> Self {
        Self {
            scope,
            counter,
            expected,
        }
    }

    /// True while the owning screen generation is still active.
    pub(crate) fn is_current(&self) -> bool {
        self.counter.load(Ordering::Acquire) == self.expected
    }
}

/// Tracks an active [`ArtworkScope`] and monotonic atomic generation for one UI surface.
#[derive(Debug)]
pub(crate) struct ArtworkScopeSlot {
    scope: Option<ArtworkScope>,
    counter: Arc<AtomicU64>,
    generation: u64,
}

impl Default for ArtworkScopeSlot {
    fn default() -> Self {
        Self {
            scope: None,
            counter: Arc::new(AtomicU64::new(0)),
            generation: 0,
        }
    }
}

impl ArtworkScopeSlot {
    /// Returns a guard for the current generation, allocating a scope on first use.
    pub(crate) fn guard(&mut self, loader: &ArtworkLoader) -> ScopedArtworkGuard {
        let scope = *self.scope.get_or_insert_with(|| loader.next_scope());
        ScopedArtworkGuard::new(scope, Arc::clone(&self.counter), self.generation)
    }

    /// Advances the generation immediately and returns the previous scope for cancellation outside
    /// any `Session` borrow.
    pub(crate) fn rotate(&mut self) -> Option<ArtworkScope> {
        self.generation += 1;
        self.counter.store(self.generation, Ordering::Release);
        self.scope.take()
    }
}

/// Counts of Details heap collections released during teardown (for debug logs).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct ClearedDetailsCounts {
    pub(crate) episodes: usize,
    pub(crate) all_episodes: usize,
    pub(crate) recommendations: usize,
}

/// Guard for the currently open Details page's artwork (poster, backdrop, logo, cast, recs).
pub(crate) fn details_artwork_guard(ctx: &BridgeContext) -> ScopedArtworkGuard {
    ctx.session
        .borrow_mut()
        .details_artwork
        .guard(&ctx.services.artwork)
}

/// Guard for the currently displayed 20-episode chunk's thumbnails.
pub(crate) fn episode_chunk_artwork_guard(ctx: &BridgeContext) -> ScopedArtworkGuard {
    ctx.session
        .borrow_mut()
        .episode_chunk_artwork
        .guard(&ctx.services.artwork)
}

/// Cancels all queued/in-flight artwork for the Details page and active episode chunk.
pub(crate) fn cancel_details_artwork(ctx: &BridgeContext) -> usize {
    let (page_scope, chunk_scope) = {
        let mut session = ctx.session.borrow_mut();
        (
            session.details_artwork.rotate(),
            session.episode_chunk_artwork.rotate(),
        )
    };
    let mut cancelled = 0;
    if let Some(scope) = page_scope {
        cancelled += ctx.services.artwork.cancel_scope(scope);
    }
    if let Some(scope) = chunk_scope {
        cancelled += ctx.services.artwork.cancel_scope(scope);
    }
    cancelled
}

/// Cancels queued/in-flight thumbnails for the previous episode chunk when switching season/range.
pub(crate) fn cancel_episode_chunk_artwork(ctx: &BridgeContext) -> usize {
    let old_scope = ctx.session.borrow_mut().episode_chunk_artwork.rotate();
    old_scope.map_or(0, |scope| ctx.services.artwork.cancel_scope(scope))
}

/// Drops any previous title's session vectors and cancels its artwork/trailer lookups before
/// starting a new Details load (including recommendation-to-recommendation navigation).
pub(crate) fn prepare_details_load(ctx: &BridgeContext, target: DetailsTarget) {
    let cancelled_artwork = cancel_details_artwork(ctx);
    ctx.services.artwork.begin_ephemeral_session();
    purge_ephemeral_details_artwork(ctx);
    let cleared = {
        let mut session = ctx.session.borrow_mut();
        session.tickets.cancel(RequestKind::Trailers);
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
        if open_busy {
            session.abandon_open();
        }
        session.focus.remove(&FocusScreen::Details);
        session.clear_details_state()
    };
    let cancelled_artwork = cancel_details_artwork(ctx);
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
}

#[cfg(test)]
#[path = "details_lifecycle_tests.rs"]
mod tests;

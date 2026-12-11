//! The one path every surface's pictures take (`view_surface::ViewSurface`): work out the window,
//! clear the spots that left it, tell the shared asset store what the surface holds now, show
//! what the store already has and ask the artwork loader for the rest, centre first. A surface off
//! screen holds nothing and its queued downloads are cancelled (each surface loads in its own
//! `ArtworkScope`); answers that arrive after it moved on are dropped before any pixel is copied.
//!
//! Locks: the store is locked only for one call at a time, never across a loader call or a Slint
//! call; the delivery queue is never locked while the store is (`asset_delivery`).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use asset_residency::nearest_centre_last_by;
use poster_artwork::{ArtworkCallback, ArtworkLoader, ArtworkRequest, ArtworkScope, DiskCacheTier};
use slint::Weak;

use crate::CloudStream;

use super::asset_delivery::{PictureDeliveryBatch, ReadyPicture};
use super::asset_store::{AssetHolder, SharedAssetStore, StoredPixels};
use super::bridge_context::BridgeContext;
use super::view_surface::{ViewSurface, Wanted, WantedPicture};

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

/// The loading scope of each surface that asked for pictures.
#[derive(Debug, Default)]
pub(crate) struct SurfaceScopes(HashMap<AssetHolder, ArtworkScopeSlot>);

impl SurfaceScopes {
    fn guard(&mut self, holder: AssetHolder, loader: &ArtworkLoader) -> ScopedArtworkGuard {
        self.0.entry(holder).or_default().guard(loader)
    }

    /// Makes every answer still on its way to `holder` stale; returns its scope to cancel.
    fn end(&mut self, holder: AssetHolder) -> Option<ArtworkScope> {
        self.0.get_mut(&holder).and_then(ArtworkScopeSlot::rotate)
    }
}

/// Brings `surface`'s pictures in line with what it shows now.
pub(crate) fn reconcile_surface(ctx: &BridgeContext, surface: &dyn ViewSurface) {
    let Some(ui) = ctx.window() else {
        return;
    };
    let holder = surface.holder();
    let Some(bounds) = surface.window(ctx, &ui) else {
        surface.clear_all(ctx, &ui);
        let _ = release_surface(ctx, holder);
        return;
    };
    surface.clear_outside(&ui, bounds);
    let Wanted { keep, missing } = surface.wanted(ctx, &ui, bounds);
    ctx.images.with(|store| store.reconcile(holder, keep));
    let missing =
        nearest_centre_last_by(missing, |picture| picture.position, bounds.hydrate_range());
    let mut guard = None;
    let mut requested = 0_usize;
    for mut picture in missing {
        if let Some(pixels) = ctx.images.with(|store| store.get(&picture.key)) {
            (picture.apply)(&ui, &pixels);
            continue;
        }
        let previewed = show_preview(ctx, &ui, &mut picture);
        let guard = guard.get_or_insert_with(|| {
            ctx.session
                .borrow_mut()
                .surface_scopes
                .guard(holder, &ctx.services.artwork)
        });
        let load = Load {
            guard: guard.clone(),
            holder,
            tier: surface.disk_tier(),
            previewed,
        };
        request_picture(ctx, load, picture);
        requested += 1;
    }
    if requested > 0 {
        tracing::debug!(?holder, requested, "pictures requested");
    }
}

/// Lets go of every picture `holder` showed and cancels its queued downloads; the pictures stay
/// in the pool only as the budget allows, for a quick return.
/// Returns how many queued downloads were cancelled.
pub(crate) fn release_surface(ctx: &BridgeContext, holder: AssetHolder) -> usize {
    ctx.images.with(|store| store.release_holder(&holder));
    cancel_surface_loads(ctx, holder)
}

/// Takes `surface`'s pictures off screen and lets go of them, whether or not it is on screen.
pub(crate) fn hide_surface(ctx: &BridgeContext, surface: &dyn ViewSurface) -> usize {
    if let Some(ui) = ctx.window() {
        surface.clear_all(ctx, &ui);
    }
    release_surface(ctx, surface.holder())
}

/// Cancels `holder`'s queued downloads and drops the answers still on their way, keeping what it
/// holds (the hero moved to another slide).
pub(crate) fn cancel_surface_loads(ctx: &BridgeContext, holder: AssetHolder) -> usize {
    let scope = ctx.session.borrow_mut().surface_scopes.end(holder);
    let Some(scope) = scope else {
        return 0;
    };
    let cancelled = ctx.services.artwork.cancel_scope(scope);
    if cancelled > 0 {
        tracing::debug!(?holder, cancelled, "queued pictures cancelled");
    }
    cancelled
}

/// The guard `holder`'s next downloads would carry (tests check it goes stale).
#[cfg(test)]
pub(crate) fn surface_guard(ctx: &BridgeContext, holder: AssetHolder) -> ScopedArtworkGuard {
    ctx.session
        .borrow_mut()
        .surface_scopes
        .guard(holder, &ctx.services.artwork)
}

/// Shows the preview kept for `picture`, if its surface uses previews and one was kept. Returns
/// whether the surface uses previews (then the loaded picture leaves one for next time).
fn show_preview(ctx: &BridgeContext, ui: &CloudStream, picture: &mut WantedPicture) -> bool {
    let Some(show) = picture.preview.take() else {
        return false;
    };
    if let Some(small) = ctx.placeholders.get(&picture.key) {
        show(ui, &small);
    }
    true
}

/// How one picture of a surface is loaded.
struct Load {
    guard: ScopedArtworkGuard,
    holder: AssetHolder,
    tier: DiskCacheTier,
    /// Keep a preview of the loaded picture (`asset_placeholders`).
    previewed: bool,
}

fn request_picture(ctx: &BridgeContext, load: Load, picture: WantedPicture) {
    let Load {
        guard,
        holder,
        tier,
        previewed,
    } = load;
    let WantedPicture {
        key,
        headers,
        apply,
        ..
    } = picture;
    let asked = key.clone();
    let request = ArtworkRequest {
        raw_url: asked.address(),
        size: asked.size(),
        headers,
    };
    let scope = guard.scope;
    let weak = ctx.ui.clone();
    let images = ctx.images.clone();
    let batch = ctx.picture_batch.clone();
    let placeholders = previewed.then(|| ctx.placeholders.clone());
    let callback: ArtworkCallback = Box::new(move |result| {
        let Ok(artwork) = result else {
            return; // the loader logged why; the spot keeps its placeholder
        };
        if !guard.is_current() {
            return; // the surface left the screen while this was loading
        }
        // Copied into a Slint pixel buffer here, off the UI thread.
        let pixels = StoredPixels::from_artwork(&artwork);
        if let Some(placeholders) = &placeholders {
            placeholders.remember(&key, &pixels);
        }
        let ready = ReadyPicture {
            holder,
            key,
            pixels,
            apply,
        };
        if batch.push(ready) {
            wake_ui(&weak, images, batch);
        }
    });
    let loader = &ctx.services.artwork;
    match tier {
        DiskCacheTier::Ephemeral => loader.request_scoped_ephemeral_disk(request, scope, callback),
        _ => loader.request_scoped_without_memory_cache(request, scope, callback),
    }
}

/// Schedules one UI-thread drain of the delivery queue.
fn wake_ui(weak: &Weak<CloudStream>, images: SharedAssetStore, batch: PictureDeliveryBatch) {
    let for_ui = batch.clone();
    let woken = weak.upgrade_in_event_loop(move |ui| {
        drain_ready_pictures(&ui, &images, &for_ui);
    });
    if let Err(error) = woken {
        batch.cancel_wake();
        tracing::debug!(%error, "window closed before a picture arrived");
    }
}

/// Files and shows every delivered picture its surface still holds; drops the others (their spot
/// scrolled away or the surface closed while they loaded). Runs on the UI thread.
pub(crate) fn drain_ready_pictures(
    ui: &CloudStream,
    images: &SharedAssetStore,
    batch: &PictureDeliveryBatch,
) {
    for ready in batch.drain() {
        let ReadyPicture {
            holder,
            key,
            pixels,
            apply,
        } = ready;
        let stored = images.with(|store| {
            if store.is_held_by(&holder, &key) {
                store.insert(key, pixels)
            } else {
                None
            }
        });
        if let Some(pixels) = stored {
            apply(ui, &pixels);
        }
    }
}

#[cfg(test)]
#[path = "surface_reconcile_tests.rs"]
mod tests;

//! What a surface is: one place on screen that shows pictures from the shared asset store (a
//! poster grid, a shelf, an icon list, the Home hero, a Details band). Every surface answers the
//! same questions and `surface_reconcile` does the rest, so a new screen needs no memory code of
//! its own: off screen it reports no window and everything it held is let go.

use asset_residency::WindowBounds;
use poster_artwork::DiskCacheTier;

use crate::CloudStream;

use super::asset_store::{AssetHolder, AssetKey, StoredPixels};
use super::bridge_context::BridgeContext;

/// Shows a picture where a surface wanted it, unless that spot now shows something else. Runs on
/// the UI thread.
pub(crate) type ApplyPicture = Box<dyn FnOnce(&CloudStream, &StoredPixels) + Send>;

/// One picture a surface wants shown and does not show yet.
pub(crate) struct WantedPicture {
    pub(crate) key: AssetKey,
    /// Where it sits in the surface's window (a row, or a shelf), for the loading order.
    pub(crate) position: usize,
    /// Request headers (the provider's poster headers and site).
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) apply: ApplyPicture,
    /// Shows a tiny preview (`asset_placeholders`) while the picture loads; `None` for surfaces
    /// without previews. Must leave a spot that already shows a picture alone.
    pub(crate) preview: Option<ApplyPicture>,
}

/// What a surface wants for its current window.
#[derive(Default)]
pub(crate) struct Wanted {
    /// Every picture the keep band holds (shown or not); the rest are let go.
    pub(crate) keep: Vec<AssetKey>,
    /// The pictures of the load band whose spot shows none yet.
    pub(crate) missing: Vec<WantedPicture>,
}

/// A place on screen that shows pictures.
pub(crate) trait ViewSurface {
    /// Who holds this surface's pictures in the store.
    fn holder(&self) -> AssetHolder;
    /// The items on screen (plus overscan and keep band); `None` when the surface is not on
    /// screen, which lets go of all it holds.
    fn window(&self, ctx: &BridgeContext, ui: &CloudStream) -> Option<WindowBounds>;
    /// Takes the pictures off the spots outside the keep band.
    fn clear_outside(&self, ui: &CloudStream, bounds: WindowBounds);
    /// Takes the pictures off every spot and forgets the window (the surface left the screen).
    fn clear_all(&self, ctx: &BridgeContext, ui: &CloudStream);
    /// What the window keeps and still needs.
    fn wanted(&self, ctx: &BridgeContext, ui: &CloudStream, bounds: WindowBounds) -> Wanted;
    /// Where downloads are kept on disk: the long-lived artwork cache unless the surface's
    /// pictures belong to one visit (Details).
    fn disk_tier(&self) -> DiskCacheTier {
        DiskCacheTier::Persistent
    }
}

/// The window of a surface that is one fixed spot (the hero, a poster): its single item.
pub(crate) const SINGLE_ITEM: WindowBounds = WindowBounds {
    hydrate_start: 0,
    hydrate_end: 1,
    keep_start: 0,
    keep_end: 1,
};

//! The Details page's pictures as four surfaces: the head (poster, wide backdrop, title logo), the
//! stills of the shown episode chunk, the cast portraits and the recommended titles. Each keeps its
//! decoded pictures in the shared asset store while on screen and downloads into the Details disk
//! cache (`DiskCacheTier::Ephemeral`, wiped when the page closes); closing or switching titles
//! hides all four, which cancels their queued downloads.

use asset_residency::WindowBounds;
use poster_artwork::{ArtworkSize, DiskCacheTier};
use slint::{ComponentHandle, Image, Model, ModelRc};

use crate::details_viewport::DetailsVisibility;
use crate::{CastItem, CloudStream, EpisodeItem, PosterItem, TitlePageExtras};

use super::asset_store::{AssetHolder, AssetKey, StoredPixels};
use super::bridge_context::BridgeContext;
use super::details_viewport_hydration::sync_details_viewport;
use super::poster_hydrate::{artwork_headers, provider_referer};
use super::surface_reconcile::{cancel_surface_loads, hide_surface, reconcile_surface};
use super::view_surface::{ViewSurface, Wanted, WantedPicture, SINGLE_ITEM};

/// The poster, backdrop and title logo of the open title page.
pub(crate) struct DetailsHeadSurface;

impl ViewSurface for DetailsHeadSurface {
    fn holder(&self) -> AssetHolder {
        AssetHolder::DetailsHead
    }

    fn window(&self, _ctx: &BridgeContext, ui: &CloudStream) -> Option<WindowBounds> {
        is_details_on_screen(ui).then_some(SINGLE_ITEM)
    }

    fn clear_outside(&self, _ui: &CloudStream, _bounds: WindowBounds) {}

    fn clear_all(&self, _ctx: &BridgeContext, ui: &CloudStream) {
        for spot in [HeadSpot::Poster, HeadSpot::Backdrop, HeadSpot::Logo] {
            if spot.shows(ui) {
                spot.set(ui, Image::default());
            }
        }
    }

    fn wanted(&self, ctx: &BridgeContext, ui: &CloudStream, _bounds: WindowBounds) -> Wanted {
        let mut wanted = Wanted::default();
        let (pictures, headers) = head_pictures(ctx);
        for (spot, url) in pictures {
            let Some(url) = url.filter(|url| !url.is_empty()) else {
                continue;
            };
            let key = AssetKey::new(&url, spot.size());
            wanted.keep.push(key.clone());
            if !spot.shows(ui) {
                wanted.missing.push(WantedPicture {
                    preview: None,
                    key,
                    position: 0,
                    headers: headers.clone(),
                    apply: Box::new(move |ui, pixels| spot.set(ui, pixels.to_image())),
                });
            }
        }
        wanted
    }

    fn disk_tier(&self) -> DiskCacheTier {
        DiskCacheTier::Ephemeral
    }
}

/// One of the head's three pictures.
#[derive(Debug, Clone, Copy)]
enum HeadSpot {
    Poster,
    Backdrop,
    Logo,
}

impl HeadSpot {
    fn size(self) -> ArtworkSize {
        match self {
            Self::Poster => ArtworkSize::Full,
            Self::Backdrop => ArtworkSize::Hero,
            Self::Logo => ArtworkSize::Logo,
        }
    }

    fn shows(self, ui: &CloudStream) -> bool {
        let image = match self {
            Self::Poster => ui.get_details_poster(),
            Self::Backdrop => ui.get_details_backdrop(),
            Self::Logo => ui.global::<TitlePageExtras>().get_logo(),
        };
        image.size().width > 0
    }

    fn set(self, ui: &CloudStream, image: Image) {
        match self {
            Self::Poster => ui.set_details_poster(image),
            Self::Backdrop => ui.set_details_backdrop(image),
            Self::Logo => ui.global::<TitlePageExtras>().set_logo(image),
        }
    }
}

/// The head's addresses (the backdrop only when it differs from the poster) and their headers:
/// the provider's `posterHeaders` apply to all three.
/// The head's three spots with their addresses, and the request headers they share.
type HeadPictures = ([(HeadSpot, Option<String>); 3], Vec<(String, String)>);

fn head_pictures(ctx: &BridgeContext) -> HeadPictures {
    let (provider, poster, background, logo, own_headers) = {
        let session = ctx.session.borrow();
        let details = &session.details;
        (
            details.provider.clone(),
            details.poster_url.clone(),
            details.background_url.clone(),
            details.extras.logo_url.clone(),
            details.extras.poster_headers.clone(),
        )
    };
    let background = background.filter(|url| Some(url) != poster.as_ref());
    let referer = provider_referer(ctx, &provider);
    let pictures = [
        (HeadSpot::Poster, poster),
        (HeadSpot::Backdrop, background),
        (HeadSpot::Logo, logo),
    ];
    (pictures, artwork_headers(&own_headers, referer.as_deref()))
}

/// A Details row that shows one picture.
trait PictureRow: Clone + 'static {
    fn picture_url(&self) -> &str;
    fn has_picture(&self) -> bool;
    fn set_picture(&mut self, image: Image);
    /// The row's own request headers (recommended titles carry their provider's).
    fn own_headers(&self) -> Vec<(String, String)> {
        Vec::new()
    }
}

macro_rules! picture_row {
    ($row:ty, $url:ident) => {
        impl PictureRow for $row {
            fn picture_url(&self) -> &str {
                self.$url.as_str()
            }
            fn has_picture(&self) -> bool {
                self.image.size().width > 0
            }
            fn set_picture(&mut self, image: Image) {
                self.image = image;
            }
        }
    };
}

picture_row!(EpisodeItem, poster);
picture_row!(CastItem, photo_url);

impl PictureRow for PosterItem {
    fn picture_url(&self) -> &str {
        self.poster.as_str()
    }
    fn has_picture(&self) -> bool {
        self.image.size().width > 0
    }
    fn set_picture(&mut self, image: Image) {
        self.image = image;
    }
    fn own_headers(&self) -> Vec<(String, String)> {
        crate::posters::decode_poster_headers(&self.poster_headers)
    }
}

/// A list of Details rows with pictures: which model, which holder, which size.
struct RowList<T: PictureRow> {
    holder: AssetHolder,
    size: ArtworkSize,
    model: fn(&CloudStream) -> ModelRc<T>,
}

/// One list of Details rows within its current window (`None` = off screen).
struct DetailsRowSurface<T: PictureRow> {
    list: RowList<T>,
    window: Option<WindowBounds>,
}

impl<T: PictureRow> ViewSurface for DetailsRowSurface<T> {
    fn holder(&self) -> AssetHolder {
        self.list.holder
    }

    fn window(&self, _ctx: &BridgeContext, ui: &CloudStream) -> Option<WindowBounds> {
        self.window
            .filter(|bounds| is_details_on_screen(ui) && !bounds.keep_range().is_empty())
    }

    fn clear_outside(&self, ui: &CloudStream, bounds: WindowBounds) {
        clear_rows_outside(&(self.list.model)(ui), bounds);
    }

    fn clear_all(&self, _ctx: &BridgeContext, ui: &CloudStream) {
        clear_rows_outside(&(self.list.model)(ui), WindowBounds::default());
    }

    fn wanted(&self, ctx: &BridgeContext, ui: &CloudStream, bounds: WindowBounds) -> Wanted {
        let model = (self.list.model)(ui);
        let provider = ctx.session.borrow().details.provider.clone();
        let referer = provider_referer(ctx, &provider);
        let mut wanted = Wanted::default();
        for index in bounds.keep_range() {
            let Some(row) = model
                .row_data(index)
                .filter(|row| !row.picture_url().is_empty())
            else {
                continue;
            };
            let key = AssetKey::new(row.picture_url(), self.list.size);
            wanted.keep.push(key.clone());
            if bounds.contains_hydrate(index) && !row.has_picture() {
                let headers = artwork_headers(&row.own_headers(), referer.as_deref());
                wanted
                    .missing
                    .push(wanted_row(self.list.model, index, key, headers));
            }
        }
        wanted
    }

    fn disk_tier(&self) -> DiskCacheTier {
        DiskCacheTier::Ephemeral
    }
}

fn wanted_row<T: PictureRow>(
    model: fn(&CloudStream) -> ModelRc<T>,
    index: usize,
    key: AssetKey,
    headers: Vec<(String, String)>,
) -> WantedPicture {
    let expected = key.address().to_owned();
    WantedPicture {
        preview: None,
        key,
        position: index,
        headers,
        apply: Box::new(move |ui, pixels| show_in_row(&model(ui), index, &expected, pixels)),
    }
}

/// Shows `pixels` in row `index` if it still carries `expected` (the chunk may have changed).
fn show_in_row<T: PictureRow>(
    model: &ModelRc<T>,
    index: usize,
    expected: &str,
    pixels: &StoredPixels,
) {
    let Some(mut row) = model.row_data(index) else {
        return;
    };
    if row.picture_url() == expected {
        row.set_picture(pixels.to_image());
        model.set_row_data(index, row);
    }
}

fn clear_rows_outside<T: PictureRow>(model: &ModelRc<T>, bounds: WindowBounds) {
    for index in 0..model.row_count() {
        if bounds.contains_keep(index) {
            continue;
        }
        if let Some(mut row) = model.row_data(index) {
            if row.has_picture() {
                row.set_picture(Image::default());
                model.set_row_data(index, row);
            }
        }
    }
}

fn episodes_surface(window: Option<WindowBounds>) -> DetailsRowSurface<EpisodeItem> {
    DetailsRowSurface {
        list: RowList {
            holder: AssetHolder::Episodes,
            size: ArtworkSize::EpisodeThumb,
            model: |ui| ui.get_episodes(),
        },
        window,
    }
}

fn cast_surface(window: Option<WindowBounds>) -> DetailsRowSurface<CastItem> {
    DetailsRowSurface {
        list: RowList {
            holder: AssetHolder::Cast,
            size: ArtworkSize::Avatar,
            model: |ui| ui.get_details_cast_items(),
        },
        window,
    }
}

fn recommendations_surface(window: Option<WindowBounds>) -> DetailsRowSurface<PosterItem> {
    DetailsRowSurface {
        list: RowList {
            holder: AssetHolder::Recommendations,
            size: ArtworkSize::Tile,
            model: |ui| ui.global::<TitlePageExtras>().get_recommendations(),
        },
        window,
    }
}

/// The cast strip is one band: kept whole while near view, loaded while nearer still.
fn cast_window(vis: DetailsVisibility, cast_count: usize) -> Option<WindowBounds> {
    vis.keep_cast.then_some(WindowBounds {
        hydrate_start: 0,
        hydrate_end: if vis.hydrate_cast { cast_count } else { 0 },
        keep_start: 0,
        keep_end: cast_count,
    })
}

/// Shows the head's pictures (title opened, or back from the player).
pub(crate) fn show_details_head(ctx: &BridgeContext) {
    reconcile_surface(ctx, &DetailsHeadSurface);
}

/// Brings the episode stills in line with `vis`.
pub(crate) fn show_episode_stills(ctx: &BridgeContext, vis: DetailsVisibility) {
    reconcile_surface(ctx, &episodes_surface(Some(vis.episodes)));
}

/// Brings the episode stills, cast portraits and recommended titles in line with `vis`.
pub(crate) fn show_details_rows(ctx: &BridgeContext, ui: &CloudStream, vis: DetailsVisibility) {
    show_episode_stills(ctx, vis);
    let cast_count = ui.get_details_cast_items().row_count();
    reconcile_surface(ctx, &cast_surface(cast_window(vis, cast_count)));
    reconcile_surface(ctx, &recommendations_surface(Some(vis.recommendations)));
}

/// Cancels the stills still loading for the episode chunk that is being replaced.
pub(crate) fn cancel_episode_stills(ctx: &BridgeContext) -> usize {
    cancel_surface_loads(ctx, AssetHolder::Episodes)
}

/// Takes every Details picture off screen, lets go of them and cancels their downloads; returns
/// how many queued downloads were cancelled.
pub(crate) fn hide_details_pictures(ctx: &BridgeContext) -> usize {
    hide_surface(ctx, &DetailsHeadSurface)
        + hide_surface(ctx, &episodes_surface(None))
        + hide_surface(ctx, &cast_surface(None))
        + hide_surface(ctx, &recommendations_surface(None))
}

/// Shows the Details pictures when the page is on screen, hides them all otherwise.
pub(crate) fn reconcile_details_surfaces(ctx: &BridgeContext, ui: &CloudStream) {
    if is_details_on_screen(ui) {
        sync_details_viewport(ctx, ui);
        show_details_head(ctx);
    } else {
        let _ = hide_details_pictures(ctx);
    }
}

fn is_details_on_screen(ui: &CloudStream) -> bool {
    !ui.get_player_open() && !ui.get_details_title().is_empty() && !ui.get_details_loading()
}

#[cfg(test)]
#[path = "details_artwork_tests.rs"]
mod tests;

//! The Home hero (the featured slide's backdrop and title logo) as a surface: held while Home is
//! scrolled near the top, let go (to the picture pool) when it scrolls away or Home closes.

use asset_residency::WindowBounds;
use poster_artwork::ArtworkSize;
use slint::{ComponentHandle, Image, SharedString};

use crate::{CloudStream, HomePreview};

use super::asset_store::{AssetHolder, AssetKey, StoredPixels};
use super::bridge_context::BridgeContext;
use super::home_preview::HomePreviewItem;
use super::poster_hydrate::{artwork_headers, provider_referer};
use super::surface_reconcile::{cancel_surface_loads, hide_surface, reconcile_surface};
use super::view_surface::{ViewSurface, Wanted, WantedPicture, SINGLE_ITEM};
use super::viewport_hydration::is_home_hero_in_view;

/// The Home hero.
pub(crate) struct HeroSurface;

impl ViewSurface for HeroSurface {
    fn holder(&self) -> AssetHolder {
        AssetHolder::HomeHero
    }

    fn window(&self, ctx: &BridgeContext, ui: &CloudStream) -> Option<WindowBounds> {
        let in_view = is_home_hero_in_view(ui, &ctx.session.borrow().viewports);
        ctx.session.borrow_mut().viewports.home_hero_hydrated = in_view;
        in_view.then_some(SINGLE_ITEM)
    }

    fn clear_outside(&self, _ui: &CloudStream, _bounds: WindowBounds) {}

    fn clear_all(&self, ctx: &BridgeContext, ui: &CloudStream) {
        ctx.session.borrow_mut().viewports.home_hero_hydrated = false;
        let preview = ui.global::<HomePreview>();
        if preview.get_backdrop().size().width > 0 {
            preview.set_backdrop(Image::default());
        }
        if preview.get_logo().size().width > 0 {
            preview.set_logo(Image::default());
        }
    }

    fn wanted(&self, ctx: &BridgeContext, ui: &CloudStream, _bounds: WindowBounds) -> Wanted {
        let Some((item, index)) = current_slide(ctx) else {
            return Wanted::default();
        };
        let preview = ui.global::<HomePreview>();
        let spot = HeroSpot {
            slide_index: i32::try_from(index).unwrap_or(0),
            title: preview.get_title(),
            size: ArtworkSize::Hero,
        };
        let headers = slide_artwork_headers(ctx, &item);
        let pictures = [
            (
                slide_backdrop_url(&item),
                spot.clone(),
                preview.get_backdrop(),
            ),
            (slide_logo_url(&item), spot.logo(), preview.get_logo()),
        ];
        let mut wanted = Wanted::default();
        for (url, spot, shown) in pictures {
            let Some(url) = url else {
                continue;
            };
            let key = AssetKey::new(url, spot.size);
            wanted.keep.push(key.clone());
            if shown.size().width == 0 {
                wanted.missing.push(WantedPicture {
                    preview: None,
                    key,
                    position: 0,
                    headers: headers.clone(),
                    apply: Box::new(move |ui, pixels| spot.show(ui, pixels)),
                });
            }
        }
        wanted
    }
}

/// Shows the current slide's backdrop and logo when the hero is in view; a new slide cancels the
/// previous slide's downloads.
pub(crate) fn show_hero_pictures(ctx: &BridgeContext) {
    cancel_surface_loads(ctx, AssetHolder::HomeHero);
    reconcile_surface(ctx, &HeroSurface);
}

/// Takes the hero's pictures off screen and lets go of them.
pub(crate) fn hide_hero_pictures(ctx: &BridgeContext) {
    let _ = hide_surface(ctx, &HeroSurface);
}

/// Where a hero picture goes: the slide it was asked for (the carousel may have moved on).
#[derive(Clone)]
struct HeroSpot {
    slide_index: i32,
    title: SharedString,
    size: ArtworkSize,
}

impl HeroSpot {
    fn logo(&self) -> Self {
        Self {
            size: ArtworkSize::Logo,
            ..self.clone()
        }
    }

    fn show(&self, ui: &CloudStream, pixels: &StoredPixels) {
        let preview = ui.global::<HomePreview>();
        if preview.get_slide_index() != self.slide_index || preview.get_title() != self.title {
            return;
        }
        if self.size == ArtworkSize::Logo {
            preview.set_logo(pixels.to_image());
        } else {
            preview.set_backdrop(pixels.to_image());
        }
    }
}

fn current_slide(ctx: &BridgeContext) -> Option<(HomePreviewItem, usize)> {
    let session = ctx.session.borrow();
    let state = &session.home_preview;
    state
        .slides
        .get(state.current)
        .cloned()
        .map(|item| (item, state.current))
}

fn slide_backdrop_url(item: &HomePreviewItem) -> Option<&str> {
    item.details
        .background_poster_url
        .as_deref()
        .filter(|u| !u.is_empty())
        .or_else(|| item.details.poster_url.as_deref().filter(|u| !u.is_empty()))
        .or_else(|| (!item.fallback_poster.is_empty()).then_some(item.fallback_poster.as_str()))
}

fn slide_logo_url(item: &HomePreviewItem) -> Option<&str> {
    item.details.logo_url.as_deref().filter(|u| !u.is_empty())
}

fn slide_artwork_headers(ctx: &BridgeContext, item: &HomePreviewItem) -> Vec<(String, String)> {
    let own: Vec<(String, String)> = item
        .details
        .poster_headers
        .iter()
        .flatten()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let referer = provider_referer(ctx, &item.provider);
    artwork_headers(&own, referer.as_deref())
}

#[cfg(test)]
mod tests {
    use core_model::LoadDetails;
    use slint::{Rgb8Pixel, SharedPixelBuffer};

    use super::*;
    use crate::bridge::asset_store::seed_pooled;
    use crate::bridge::test_bridge::TestBridge;

    const BACKDROP: &str = "https://img.test/backdrop.jpg";

    fn pixels() -> StoredPixels {
        StoredPixels::Rgb8(SharedPixelBuffer::<Rgb8Pixel>::clone_from_slice(
            &[1, 2, 3],
            1,
            1,
        ))
    }

    fn open_slide(bridge: &TestBridge) {
        let item = HomePreviewItem {
            provider: "SampleCine".into(),
            url: "https://site.test/title".into(),
            fallback_title: "Title".into(),
            fallback_poster: String::new(),
            details: LoadDetails {
                background_poster_url: Some(BACKDROP.into()),
                ..LoadDetails::default()
            },
        };
        bridge.ctx.session.borrow_mut().home_preview.slides = vec![item];
        let preview = bridge.ui.global::<HomePreview>();
        preview.set_slide_index(0);
        preview.set_title("Title".into());
    }

    #[test]
    fn a_stored_backdrop_shows_at_once_and_hiding_the_hero_lets_go_of_it() {
        let bridge = TestBridge::new("hero_surface_show_hide");
        let key = AssetKey::new(BACKDROP, ArtworkSize::Hero);
        seed_pooled(&bridge.ctx.images, key.clone(), pixels());
        open_slide(&bridge);

        show_hero_pictures(&bridge.ctx);
        let preview = bridge.ui.global::<HomePreview>();
        assert!(preview.get_backdrop().size().width > 0);
        assert!(bridge
            .ctx
            .images
            .with(|store| store.is_held_by(&AssetHolder::HomeHero, &key)));

        hide_hero_pictures(&bridge.ctx);
        assert_eq!(preview.get_backdrop().size().width, 0);
        assert!(!bridge.ctx.images.with(|store| store.is_held(&key)));
    }

    #[test]
    fn the_hero_off_screen_holds_nothing() {
        let bridge = TestBridge::new("hero_surface_off_screen");
        seed_pooled(
            &bridge.ctx.images,
            AssetKey::new(BACKDROP, ArtworkSize::Hero),
            pixels(),
        );
        open_slide(&bridge);
        bridge.ui.set_tab(1);

        show_hero_pictures(&bridge.ctx);

        assert_eq!(
            bridge
                .ui
                .global::<HomePreview>()
                .get_backdrop()
                .size()
                .width,
            0
        );
        assert!(!bridge.ctx.session.borrow().viewports.home_hero_hydrated);
    }

    #[test]
    fn a_picture_asked_for_an_earlier_slide_is_not_shown() {
        let bridge = TestBridge::new("hero_surface_stale_slide");
        open_slide(&bridge);
        let earlier = HeroSpot {
            slide_index: 3,
            title: "Title".into(),
            size: ArtworkSize::Hero,
        };
        earlier.show(&bridge.ui, &pixels());
        assert_eq!(
            bridge
                .ui
                .global::<HomePreview>()
                .get_backdrop()
                .size()
                .width,
            0
        );
    }
}

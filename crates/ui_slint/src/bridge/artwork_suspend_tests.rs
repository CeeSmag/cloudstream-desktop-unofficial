use slint::{Model, ModelRc, Rgb8Pixel, SharedPixelBuffer, VecModel};

use super::*;
use crate::bridge::asset_store::{tile_key, StoredPixels};
use crate::bridge::test_bridge::TestBridge;

fn solid_image() -> Image {
    let buffer = SharedPixelBuffer::<Rgb8Pixel>::clone_from_slice(&[10, 20, 30], 1, 1);
    Image::from_rgb8(buffer)
}

fn stored_rgb() -> StoredPixels {
    StoredPixels::Rgb8(SharedPixelBuffer::<Rgb8Pixel>::clone_from_slice(
        &[10, 20, 30],
        1,
        1,
    ))
}

fn sample_poster(url: &str) -> PosterItem {
    PosterItem {
        title: "Sample".into(),
        poster: url.into(),
        image: solid_image(),
        ..PosterItem::default()
    }
}

#[test]
fn active_screen_of_prioritizes_details_over_tab_and_distinguishes_live_home() {
    assert_eq!(active_screen_of(true, 0, false), ActiveScreen::Details);
    assert_eq!(active_screen_of(true, 2, true), ActiveScreen::Details);
    assert_eq!(active_screen_of(false, 0, true), ActiveScreen::HomeLive);
    assert_eq!(active_screen_of(false, 0, false), ActiveScreen::HomeShelves);
    assert_eq!(active_screen_of(false, 1, false), ActiveScreen::Browse);
    assert_eq!(active_screen_of(false, 2, false), ActiveScreen::Search);
    assert_eq!(active_screen_of(false, 3, false), ActiveScreen::Library);
    assert_eq!(active_screen_of(false, 4, false), ActiveScreen::Settings);
}

#[test]
fn suspend_background_artwork_clears_ui_images_and_empties_the_asset_store() {
    let bridge = TestBridge::new("suspend_artwork");
    let ui = &bridge.ui;
    ui.set_browse_items(ModelRc::new(VecModel::from(vec![sample_poster(
        "https://img.test/a.jpg",
    )])));
    ui.set_details_poster(solid_image());
    ui.set_details_backdrop(solid_image());
    ui.global::<HomePreview>().set_backdrop(solid_image());
    bridge.ctx.images.with(|store| {
        store.reconcile(
            PosterKind::Browse.into(),
            [tile_key("https://img.test/a.jpg")],
        );
        store.insert(tile_key("https://img.test/a.jpg"), stored_rgb());
    });

    suspend_background_artwork(&bridge.ctx, ui);

    assert_eq!(bridge.ctx.images.with(|store| store.len()), 0);
    assert_eq!(bridge.ctx.images.with(|store| store.stored_bytes()), 0);
    assert_eq!(ui.get_details_poster().size().width, 0);
    assert_eq!(ui.get_details_backdrop().size().width, 0);
    assert_eq!(ui.global::<HomePreview>().get_backdrop().size().width, 0);
    let row = ui.get_browse_items().row_data(0).expect("row");
    assert_eq!(row.image.size().width, 0);
    assert_eq!(
        row.poster.as_str(),
        "https://img.test/a.jpg",
        "metadata kept"
    );
}

#[test]
fn hydrate_poster_images_is_skipped_while_player_is_open() {
    let bridge = TestBridge::new("skip_hydrate_while_playing");
    let ui = &bridge.ui;
    ui.set_player_open(true);
    ui.set_browse_items(ModelRc::new(VecModel::from(vec![PosterItem {
        title: "Sample".into(),
        poster: "https://img.test/hidden.jpg".into(),
        ..PosterItem::default()
    }])));
    hydrate_poster_images(&bridge.ctx, PosterKind::Browse);
    assert!(
        !bridge
            .ctx
            .images
            .with(|store| store.is_held(&tile_key("https://img.test/hidden.jpg"))),
        "no pins or loads while fullscreen playback is active"
    );
}

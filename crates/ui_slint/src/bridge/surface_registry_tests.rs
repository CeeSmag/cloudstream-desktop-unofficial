//! The single visibility rule on a real (headless) window: only the shown screen holds pictures,
//! the player empties the screen and the pool, and leaving it brings the pool back.

use slint::{ComponentHandle, Model, ModelRc, Rgb8Pixel, SharedPixelBuffer, VecModel};

use super::*;
use crate::bridge::asset_store::{tile_key, AssetHolder, StoredPixels};
use crate::bridge::poster_hydrate::hydrate_poster_images;
use crate::bridge::test_bridge::TestBridge;
use crate::HomePreview;

const BROWSE: &str = "https://img.test/browse.jpg";
const LIBRARY: &str = "https://img.test/library.jpg";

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

fn poster(url: &str, image: Image) -> PosterItem {
    PosterItem {
        title: "Sample".into(),
        poster: url.into(),
        image,
        ..PosterItem::default()
    }
}

fn one_poster(url: &str, image: Image) -> ModelRc<PosterItem> {
    ModelRc::new(VecModel::from(vec![poster(url, image)]))
}

/// Files `url` in the store as a picture `kind` is showing.
fn shown_by(bridge: &TestBridge, kind: PosterKind, url: &str) {
    bridge.ctx.images.with(|store| {
        store.reconcile(kind.into(), [tile_key(url)]);
        store.insert(tile_key(url), stored_rgb());
    });
}

#[test]
fn only_the_shown_tab_holds_its_pictures_and_the_others_are_cleared() {
    let bridge = TestBridge::new("registry_shown_tab");
    let ui = &bridge.ui;
    ui.set_browse_items(one_poster(BROWSE, Image::default()));
    ui.set_library_items(one_poster(LIBRARY, solid_image()));
    shown_by(&bridge, PosterKind::Library, LIBRARY);
    bridge.ctx.images.with(|store| {
        store.reconcile(AssetHolder::TestSeed, [tile_key(BROWSE)]);
        store.insert(tile_key(BROWSE), stored_rgb());
    });
    ui.set_tab(1);

    reconcile_all_surfaces(&bridge.ctx);

    let browse = ui.get_browse_items().row_data(0).expect("browse row");
    assert!(browse.image.size().width > 0, "stored Browse poster shown");
    let images = &bridge.ctx.images;
    assert!(images.with(|store| store.is_held_by(&PosterKind::Browse.into(), &tile_key(BROWSE))));
    let library = ui.get_library_items().row_data(0).expect("library row");
    assert_eq!(library.image.size().width, 0, "hidden Library cleared");
    assert!(!images.with(|store| store.is_held(&tile_key(LIBRARY))));
    assert!(
        images.with(|store| store.get(&tile_key(LIBRARY)).is_some()),
        "within the pool budget, the Library poster stays for a quick return"
    );
}

#[test]
fn opening_the_player_clears_every_picture_and_empties_the_store() {
    let bridge = TestBridge::new("registry_player_open");
    let ui = &bridge.ui;
    ui.set_tab(1);
    ui.set_browse_items(one_poster(BROWSE, solid_image()));
    ui.set_details_poster(solid_image());
    ui.set_details_backdrop(solid_image());
    ui.global::<HomePreview>().set_backdrop(solid_image());
    shown_by(&bridge, PosterKind::Browse, BROWSE);
    ui.set_player_open(true);

    enter_player_artwork(&bridge.ctx);

    assert_eq!(bridge.ctx.images.with(|store| store.len()), 0);
    assert_eq!(bridge.ctx.images.with(|store| store.stored_bytes()), 0);
    assert_eq!(bridge.ctx.images.with(|store| store.pool_budget_bytes()), 0);
    assert_eq!(ui.get_details_poster().size().width, 0);
    assert_eq!(ui.get_details_backdrop().size().width, 0);
    assert_eq!(ui.global::<HomePreview>().get_backdrop().size().width, 0);
    let row = ui.get_browse_items().row_data(0).expect("row");
    assert_eq!(row.image.size().width, 0);
    assert_eq!(row.poster.as_str(), BROWSE, "metadata kept");
}

#[test]
fn leaving_the_player_brings_the_pool_back_and_shows_the_screen_again() {
    let bridge = TestBridge::new("registry_player_exit");
    let ui = &bridge.ui;
    ui.set_tab(1);
    ui.set_browse_items(one_poster(BROWSE, Image::default()));
    ui.set_player_open(true);
    enter_player_artwork(&bridge.ctx);
    ui.set_player_open(false);
    bridge.ctx.images.with(|store| {
        store.reconcile(AssetHolder::TestSeed, [tile_key(BROWSE)]);
        store.insert(tile_key(BROWSE), stored_rgb());
    });

    reconcile_all_surfaces(&bridge.ctx);

    let images = &bridge.ctx.images;
    assert_eq!(
        images.with(|store| store.pool_budget_bytes()),
        bridge.ctx.picture_pool_bytes
    );
    let row = ui.get_browse_items().row_data(0).expect("row");
    assert!(row.image.size().width > 0);
}

#[test]
fn hiding_a_tab_lets_go_of_its_pictures_whichever_tab_is_shown() {
    let bridge = TestBridge::new("registry_hide_tab");
    let ui = &bridge.ui;
    ui.set_tab(1);
    ui.set_browse_items(one_poster(BROWSE, solid_image()));
    shown_by(&bridge, PosterKind::Browse, BROWSE);

    hide_tab_surfaces(&bridge.ctx, 1);

    let row = ui.get_browse_items().row_data(0).expect("row");
    assert_eq!(row.image.size().width, 0);
    assert!(!bridge
        .ctx
        .images
        .with(|store| store.is_held(&tile_key(BROWSE))));
}

#[test]
fn nothing_is_held_or_loaded_while_the_player_is_open() {
    let bridge = TestBridge::new("registry_skip_while_playing");
    let ui = &bridge.ui;
    ui.set_tab(1);
    ui.set_player_open(true);
    ui.set_browse_items(one_poster("https://img.test/hidden.jpg", Image::default()));
    hydrate_poster_images(&bridge.ctx, PosterKind::Browse);
    assert!(
        !bridge
            .ctx
            .images
            .with(|store| store.is_held(&tile_key("https://img.test/hidden.jpg"))),
        "no holds or loads while fullscreen playback is active"
    );
}

#[test]
fn a_poster_shown_again_gets_its_preview_until_the_full_picture_is_back() {
    let bridge = TestBridge::new("registry_preview");
    let ui = &bridge.ui;
    ui.set_tab(1);
    ui.set_browse_items(one_poster(BROWSE, Image::default()));
    let full = StoredPixels::Rgb8(SharedPixelBuffer::<Rgb8Pixel>::clone_from_slice(
        &[10, 20, 30].repeat(240 * 360),
        240,
        360,
    ));
    bridge.ctx.placeholders.remember(&tile_key(BROWSE), &full);

    reconcile_all_surfaces(&bridge.ctx);
    let row = ui.get_browse_items().row_data(0).expect("row");
    assert_eq!(row.image.size().width, 16, "the preview stands in");

    bridge.ctx.images.with(|store| {
        store.insert(tile_key(BROWSE), full.clone());
    });
    reconcile_all_surfaces(&bridge.ctx);
    let row = ui.get_browse_items().row_data(0).expect("row");
    assert_eq!(
        row.image.size().width,
        240,
        "a preview never hides that the picture is missing"
    );

    ui.set_player_open(true);
    enter_player_artwork(&bridge.ctx);
    assert_eq!(
        bridge.ctx.placeholders.bytes(),
        0,
        "the player frees the previews too"
    );
}

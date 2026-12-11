//! The Details surfaces on a real (headless) window: the head shows stored pictures at once and
//! lets go when hidden, the cast band follows its two margins, and a picture for a row that now
//! shows something else is not shown.

use slint::{Rgb8Pixel, SharedPixelBuffer, VecModel};

use super::*;
use crate::bridge::asset_store::seed_pooled;
use crate::bridge::test_bridge::TestBridge;

const POSTER: &str = "https://img.test/poster.jpg";

fn pixels() -> StoredPixels {
    StoredPixels::Rgb8(SharedPixelBuffer::<Rgb8Pixel>::clone_from_slice(
        &[1, 2, 3],
        1,
        1,
    ))
}

fn open_page(bridge: &TestBridge) {
    bridge.ui.set_details_title("Title".into());
    bridge.ui.set_details_loading(false);
    bridge.ctx.session.borrow_mut().details.poster_url = Some(POSTER.into());
}

fn cast_rows(bridge: &TestBridge, count: usize) {
    let rows: Vec<CastItem> = (0..count)
        .map(|index| CastItem {
            photo_url: format!("https://img.test/cast-{index}.jpg").into(),
            ..CastItem::default()
        })
        .collect();
    bridge
        .ui
        .set_details_cast_items(ModelRc::new(VecModel::from(rows)));
}

fn visibility(keep_cast: bool, hydrate_cast: bool) -> DetailsVisibility {
    DetailsVisibility {
        keep_cast,
        hydrate_cast,
        ..DetailsVisibility::default()
    }
}

#[test]
fn a_stored_poster_shows_at_once_and_hiding_the_page_lets_go_of_it() {
    let bridge = TestBridge::new("details_head_surface");
    let key = AssetKey::new(POSTER, ArtworkSize::Full);
    seed_pooled(&bridge.ctx.images, key.clone(), pixels());
    open_page(&bridge);

    show_details_head(&bridge.ctx);
    assert!(bridge.ui.get_details_poster().size().width > 0);
    assert!(bridge
        .ctx
        .images
        .with(|store| store.is_held_by(&AssetHolder::DetailsHead, &key)));

    let _ = hide_details_pictures(&bridge.ctx);
    assert_eq!(bridge.ui.get_details_poster().size().width, 0);
    assert!(!bridge.ctx.images.with(|store| store.is_held(&key)));
}

#[test]
fn the_head_while_the_page_loads_holds_nothing() {
    let bridge = TestBridge::new("details_head_loading");
    seed_pooled(
        &bridge.ctx.images,
        AssetKey::new(POSTER, ArtworkSize::Full),
        pixels(),
    );
    open_page(&bridge);
    bridge.ui.set_details_loading(true);

    show_details_head(&bridge.ctx);

    assert_eq!(bridge.ui.get_details_poster().size().width, 0);
}

#[test]
fn the_cast_band_is_kept_near_view_and_let_go_further_away() {
    let bridge = TestBridge::new("details_cast_band");
    open_page(&bridge);
    cast_rows(&bridge, 3);
    let first = AssetKey::new("https://img.test/cast-0.jpg", ArtworkSize::Avatar);
    seed_pooled(&bridge.ctx.images, first.clone(), pixels());

    show_details_rows(&bridge.ctx, &bridge.ui, visibility(true, true));
    let cast = bridge.ui.get_details_cast_items();
    assert!(cast.row_data(0).expect("row 0").image.size().width > 0);

    // Kept but no longer loading: the shown portrait stays.
    show_details_rows(&bridge.ctx, &bridge.ui, visibility(true, false));
    assert!(cast.row_data(0).expect("row 0").image.size().width > 0);
    assert!(bridge.ctx.images.with(|store| store.is_held(&first)));

    show_details_rows(&bridge.ctx, &bridge.ui, visibility(false, false));
    assert_eq!(cast.row_data(0).expect("row 0").image.size().width, 0);
    assert!(!bridge.ctx.images.with(|store| store.is_held(&first)));
}

#[test]
fn the_cast_window_covers_the_whole_band_and_loads_only_when_near() {
    assert_eq!(cast_window(visibility(false, false), 5), None);
    let kept = cast_window(visibility(true, false), 5).expect("kept");
    assert_eq!((kept.keep_range(), kept.hydrate_range()), (0..5, 0..0));
    let near = cast_window(visibility(true, true), 5).expect("near");
    assert_eq!(near.hydrate_range(), 0..5);
}

#[test]
fn a_picture_for_a_row_that_now_shows_another_title_is_not_shown() {
    let bridge = TestBridge::new("details_row_replaced");
    cast_rows(&bridge, 1);
    let model = bridge.ui.get_details_cast_items();

    show_in_row(&model, 0, "https://img.test/someone-else.jpg", &pixels());
    assert_eq!(model.row_data(0).expect("row 0").image.size().width, 0);

    show_in_row(&model, 0, "https://img.test/cast-0.jpg", &pixels());
    assert!(model.row_data(0).expect("row 0").image.size().width > 0);
}

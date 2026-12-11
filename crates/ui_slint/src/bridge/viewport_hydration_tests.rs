use slint::{ComponentHandle, Model, ModelRc, Rgb8Pixel, SharedPixelBuffer, VecModel};

use super::*;
use crate::bridge::asset_store::{icon_key, seed_pooled, tile_key, StoredPixels};
use crate::bridge::details_callbacks::close_details;
use crate::bridge::details_loading::show_details_pending;
use crate::bridge::home_callbacks::select_tab;
use crate::bridge::test_bridge::TestBridge;
use crate::{AvailablePlugin, PluginItem, PosterItem, RepositoryItem, ShelfSection};

fn stored_rgb() -> StoredPixels {
    StoredPixels::Rgb8(SharedPixelBuffer::<Rgb8Pixel>::clone_from_slice(
        &[20, 40, 60],
        1,
        1,
    ))
}

fn poster(url: &str) -> PosterItem {
    PosterItem {
        title: "Sample".into(),
        poster: url.into(),
        ..PosterItem::default()
    }
}

/// Plants a picture per key in the pool: `icon|<address>` for a logo, else a poster tile.
fn seed_images(bridge: &TestBridge, keys: impl IntoIterator<Item = String>) {
    for key in keys {
        let asset = match key.strip_prefix("icon|") {
            Some(address) => icon_key(address),
            None => tile_key(&key),
        };
        seed_pooled(&bridge.ctx.images, asset, stored_rgb());
    }
}

fn make_shelves(count: usize) -> ModelRc<ShelfSection> {
    let shelves: Vec<ShelfSection> = (0..count)
        .map(|s| {
            let items: Vec<PosterItem> = (0..2)
                .map(|i| poster(&format!("https://img.test/shelf-{s}-{i}.jpg")))
                .collect();
            ShelfSection {
                title: format!("Shelf {s}").into(),
                items: ModelRc::new(VecModel::from(items)),
            }
        })
        .collect();
    ModelRc::new(VecModel::from(shelves))
}

#[test]
fn startup_on_home_never_pins_library_or_extension_icons() {
    let bridge = TestBridge::new("viewport_startup_home");
    let ui = &bridge.ui;
    ui.set_tab(0);
    ui.set_library_items(ModelRc::new(VecModel::from(vec![poster(
        "https://img.test/lib-0.jpg",
    )])));
    ui.set_plugins(ModelRc::new(VecModel::from(vec![PluginItem {
        icon_url: "https://img.test/inst-0.png".into(),
        ..PluginItem::default()
    }])));
    ui.set_repositories(ModelRc::new(VecModel::from(vec![RepositoryItem {
        icon_url: "https://img.test/repo-0.png".into(),
        ..RepositoryItem::default()
    }])));
    ui.set_available_plugins(ModelRc::new(VecModel::from(vec![AvailablePlugin {
        icon_url: "https://img.test/cat-0.png".into(),
        ..AvailablePlugin::default()
    }])));

    hydrate_poster_images(&bridge.ctx, PosterKind::Library);
    for list in [
        IconList::Repositories,
        IconList::Installed,
        IconList::Catalog,
        IconList::RepositoryDetail,
    ] {
        hydrate_icons(&bridge.ctx, list);
    }

    bridge.ctx.images.with(|store| {
        assert!(!store.is_held(&tile_key("https://img.test/lib-0.jpg")));
        assert!(!store.is_held(&icon_key("https://img.test/inst-0.png")));
        assert!(!store.is_held(&icon_key("https://img.test/repo-0.png")));
        assert!(!store.is_held(&icon_key("https://img.test/cat-0.png")));
    });
}

fn channel_has_image(ui: &CloudStream, row: usize) -> bool {
    ui.global::<LiveGuide>()
        .get_channels()
        .row_data(row)
        .is_some_and(|r| r.image.size().width > 0)
}

#[test]
fn live_guide_with_500_channels_hydrates_only_viewport_and_evicts_on_scroll() {
    let bridge = TestBridge::new("viewport_live_500");
    let ui = &bridge.ui;
    ui.set_tab(0);
    ui.set_home_layout(HomeLayout::LiveGuide);
    let rows: Vec<PosterItem> = (0..500)
        .map(|i| poster(&format!("https://img.test/ch-{i}.png")))
        .collect();
    seed_images(
        &bridge,
        (0..500).map(|i| format!("icon|https://img.test/ch-{i}.png")),
    );
    ui.global::<LiveGuide>()
        .set_channels(ModelRc::new(VecModel::from(rows)));

    on_poster_viewport(&bridge.ctx, PosterKind::Channel, 0.0, 600.0);
    assert!(channel_has_image(ui, 0) && channel_has_image(ui, 19));
    assert!(!channel_has_image(ui, 25) && !channel_has_image(ui, 400));
    assert!(!bridge
        .ctx
        .images
        .with(|s| s.is_held(&icon_key("https://img.test/ch-100.png"))));

    on_poster_viewport(&bridge.ctx, PosterKind::Channel, -6000.0, 600.0);
    assert!(!channel_has_image(ui, 0) && channel_has_image(ui, 100));
    assert!(bridge
        .ctx
        .images
        .with(|s| s.is_held(&icon_key("https://img.test/ch-100.png"))));
    assert!(!bridge
        .ctx
        .images
        .with(|s| s.is_held(&icon_key("https://img.test/ch-0.png"))));
}

#[test]
fn home_with_12_shelves_hydrates_only_visible_shelves_and_evicts_far_ones() {
    let bridge = TestBridge::new("viewport_home_12_shelves");
    let ui = &bridge.ui;
    ui.set_tab(0);
    ui.set_home_layout(HomeLayout::Shelves);
    seed_images(
        &bridge,
        (0..12).flat_map(|s| (0..2).map(move |i| format!("https://img.test/shelf-{s}-{i}.jpg"))),
    );
    ui.set_home_shelves(make_shelves(12));

    on_home_viewport(
        &bridge.ctx,
        SurfaceViewport {
            scroll_y: 0.0,
            viewport_height: 800.0,
        },
    );
    let shelves = ui.get_home_shelves();
    assert!(shelf_has_image(&shelves, 0));
    assert!(!shelf_has_image(&shelves, 10));
    assert!(!bridge
        .ctx
        .images
        .with(|s| s.is_held(&tile_key("https://img.test/shelf-10-0.jpg"))));

    on_home_viewport(
        &bridge.ctx,
        SurfaceViewport {
            scroll_y: -3400.0,
            viewport_height: 800.0,
        },
    );
    assert!(!shelf_has_image(&shelves, 0));
    assert!(shelf_has_image(&shelves, 10));
    assert!(!bridge
        .ctx
        .images
        .with(|s| s.is_held(&tile_key("https://img.test/shelf-0-0.jpg"))));
}

#[test]
fn switching_tabs_clears_departing_tab_and_hydrates_active_tab() {
    let bridge = TestBridge::new("viewport_tab_switch");
    let ui = &bridge.ui;
    ui.set_tab(0);
    ui.set_grid_columns(4);
    seed_images(
        &bridge,
        (0..2).map(|i| format!("https://img.test/shelf-0-{i}.jpg")),
    );
    ui.set_home_shelves(make_shelves(2));
    ui.set_browse_items(ModelRc::new(VecModel::from(
        (0..40)
            .map(|i| poster(&format!("https://img.test/browse-{i}.jpg")))
            .collect::<Vec<_>>(),
    )));
    bridge.ctx.session.borrow_mut().viewports.browse = SurfaceViewport {
        scroll_y: 0.0,
        viewport_height: 600.0,
    };

    hydrate_poster_images(&bridge.ctx, PosterKind::Shelf);
    assert!(shelf_has_image(&ui.get_home_shelves(), 0));
    assert!(bridge.ctx.images.with(|s| s.stored_bytes()) > 0);

    select_tab(&bridge.ctx, 1);
    assert!(!shelf_has_image(&ui.get_home_shelves(), 0));
    assert!(!bridge
        .ctx
        .images
        .with(|s| s.is_held(&tile_key("https://img.test/shelf-0-0.jpg"))));
    assert_eq!(
        bridge.ctx.images.with(|s| s.held_bytes()),
        0,
        "the departing tab holds nothing"
    );
    assert!(
        bridge
            .ctx
            .images
            .with(|s| s.pooled_bytes() <= s.pool_budget_bytes()),
        "what it showed stays only within the tier's pool"
    );
    assert!(bridge
        .ctx
        .images
        .with(|s| s.is_held(&tile_key("https://img.test/browse-0.jpg"))));
    assert!(!bridge
        .ctx
        .images
        .with(|s| s.is_held(&tile_key("https://img.test/browse-39.jpg"))));
}

#[test]
fn opening_details_keeps_parent_tab_warm_and_entering_player_drops_all_pixels() {
    let bridge = TestBridge::new("viewport_details_toggle");
    let ui = &bridge.ui;
    ui.set_tab(0);
    seed_images(&bridge, ["https://img.test/shelf-0-0.jpg".to_owned()]);
    ui.set_home_shelves(make_shelves(1));
    hydrate_poster_images(&bridge.ctx, PosterKind::Shelf);
    assert!(shelf_has_image(&ui.get_home_shelves(), 0));

    // Layer 2 -> Layer 3: parent Home (`N-1`) stays warm in RAM for instant Back.
    show_details_pending(&bridge.ctx, "Sample Film", "");
    assert!(shelf_has_image(&ui.get_home_shelves(), 0));
    assert!(bridge
        .ctx
        .images
        .with(|s| s.is_held(&tile_key("https://img.test/shelf-0-0.jpg"))));

    // Layer 3 -> Layer 4: Layer 2 (`N-2`) suspends and all decoded pixels drop to 0 for libmpv.
    ui.set_player_open(true);
    crate::bridge::layer_lifecycle::on_layer4_enter(&bridge.ctx, ui);
    assert_eq!(bridge.ctx.images.with(|s| s.stored_bytes()), 0);

    // Exiting Layer 4 -> Layer 3 -> Layer 2 restores viewport pins cleanly.
    ui.set_player_open(false);
    close_details(&bridge.ctx);
    assert!(bridge
        .ctx
        .images
        .with(|s| s.is_held(&tile_key("https://img.test/shelf-0-0.jpg"))));
}

fn shelf_has_image(shelves: &ModelRc<ShelfSection>, shelf_index: usize) -> bool {
    shelves
        .row_data(shelf_index)
        .and_then(|section| section.items.row_data(0))
        .is_some_and(|item| item.image.size().width > 0)
}

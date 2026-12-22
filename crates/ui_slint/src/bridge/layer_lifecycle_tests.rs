//! End-to-end T2 tests proving the 4-layer sliding-window (`N + N-1`) RAM and disk-cache
//! residency invariants across Main-pages (`Home`, `Browse`, `Search`, `Library`, `Settings`),
//! `Details`, `Video-player`, Live TV, and concurrent async `PagePreload` cancellation.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use app_services::{BrowseItem, BrowsePage, PlaybackItem, PlaybackKind, PluginHit};
use core_model::{LoadDetails, MainPageEntry, PluginListing, RepositoryEntry, SearchResult};
use page_cache::PageId;
use slint::{ComponentHandle, Model, Rgb8Pixel, SharedPixelBuffer};

use crate::layer_stack::{Layer2Residency, MainTab};
use crate::{HomeLayout, LiveGuide};

use super::on_layer4_enter;
use crate::bridge::asset_store::{seed_pooled, tile_key, StoredPixels};
use crate::bridge::catalog_events::{show_browse, show_home, show_search};
use crate::bridge::details_callbacks::close_details;
use crate::bridge::details_loading::show_details_pending;
use crate::bridge::event_dispatch::drain_events;
use crate::bridge::extension_catalog::{show_catalog, CatalogLoad, ExtensionsCatalog};
use crate::bridge::home_callbacks::select_tab;
use crate::bridge::home_expanded::open_expanded_shelf;
use crate::bridge::home_loading::{HomeContent, HomeShelf};
use crate::bridge::home_preview::HomePreviewItem;
use crate::bridge::layer_snapshots::HomePageSnapshot;
use crate::bridge::player_exit::exit_player;
use crate::bridge::test_bridge::TestBridge;
use crate::bridge::title_search::SearchSummary;

fn sample_home_content(provider: &str, layout: HomeLayout) -> HomeContent {
    let items = (0..6)
        .map(|i| SearchResult {
            name: format!("Title {i}"),
            url: format!("https://samplecine.test/t/{i}"),
            poster_url: Some(format!("https://img.test/h{i}.jpg")),
            api_name: provider.to_owned(),
            ..SearchResult::default()
        })
        .collect();
    HomeContent {
        provider: provider.to_owned(),
        layout,
        shelves: vec![HomeShelf {
            title: "Popular".into(),
            items,
            provider: provider.to_owned(),
            entry: MainPageEntry {
                name: "Popular".into(),
                data: "popular".into(),
                horizontal_images: false,
            },
            section_index: 0,
            has_next: false,
        }],
        failed: Vec::new(),
    }
}

fn sample_browse_page() -> BrowsePage {
    let items = (0..5)
        .map(|i| BrowseItem {
            id: format!("{}", i + 1),
            name: format!("Browse {i}"),
            poster_url: Some(format!("https://img.test/b{i}.jpg")),
            media_type: "movie".into(),
            year: Some(2025),
            rating: Some(8.0),
        })
        .collect();
    BrowsePage {
        items,
        page: 1,
        total_pages: 3,
    }
}

fn sample_search_summary() -> SearchSummary {
    SearchSummary {
        query: "nebula".into(),
        items: vec![SearchResult {
            name: "Nebula Rising".into(),
            url: "https://samplecine.test/nebula".into(),
            poster_url: Some("https://img.test/s0.jpg".into()),
            api_name: "SampleCine".into(),
            ..SearchResult::default()
        }],
        failed: Vec::new(),
        asked: 1,
    }
}

fn sample_extensions_catalog() -> ExtensionsCatalog {
    ExtensionsCatalog {
        reason: CatalogLoad::Launch,
        elapsed_ms: 12,
        repositories: vec![RepositoryEntry {
            url: "https://example.invalid/repo.json".into(),
            name: "Sample Repo".into(),
            added_at_ms: 1_000,
            icon_url: None,
        }],
        plugins: vec![PluginHit {
            repository_url: "https://example.invalid/repo.json".into(),
            repository_name: "Sample Repo".into(),
            repository_icon_url: None,
            plugin: PluginListing {
                name: "SampleCine".into(),
                internal_name: "SampleCine".into(),
                version: 2,
                authors: vec!["Author".into()],
                description: None,
                url: "https://example.invalid/samplecine.cs3".into(),
                icon_url: None,
                file_size: None,
                file_hash: None,
                status: Some(1),
                language: Some("en".into()),
                tv_types: vec!["Movie".into()],
            },
        }],
        installed_times: HashMap::new(),
        not_video: 0,
        error: None,
    }
}

fn seed_home_image(bridge: &TestBridge, key: &str) {
    let pixel = StoredPixels::Rgb8(SharedPixelBuffer::<Rgb8Pixel>::clone_from_slice(
        &[10, 20, 30],
        1,
        1,
    ));
    seed_pooled(&bridge.ctx.images, tile_key(key), pixel);
}

fn wait_until_residency(bridge: &TestBridge, expected: Layer2Residency) {
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        drain_events(&bridge.ctx, &bridge.ui);
        if bridge.ctx.session.borrow().layer2_residency == expected {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(bridge.ctx.session.borrow().layer2_residency, expected);
}

fn assert_home_ram_empty(bridge: &TestBridge) {
    let session = bridge.ctx.session.borrow();
    assert!(session.home_shelves.is_empty());
    assert!(session.live_guide.groups.is_empty());
    assert_eq!(bridge.ui.get_home_shelves().row_count(), 0);
    assert_eq!(bridge.ui.get_continue_items().row_count(), 0);
}

fn assert_browse_ram_empty(bridge: &TestBridge) {
    assert!(bridge.ctx.session.borrow().browse_items.is_empty());
    assert_eq!(bridge.ui.get_browse_items().row_count(), 0);
}

#[test]
fn home_and_browse_suspend_to_disk_and_restore_cleanly_across_cycles() {
    let bridge = TestBridge::new("layer2_home_browse");
    bridge.ui.set_selected_provider("SampleCine".into());
    bridge.ui.set_tab(0);
    show_home(
        &bridge.ctx,
        &bridge.ui,
        &sample_home_content("SampleCine", HomeLayout::Shelves),
    );
    assert_eq!(bridge.ui.get_home_shelves().row_count(), 1);

    select_tab(&bridge.ctx, 1);
    assert_home_ram_empty(&bridge);
    show_browse(&bridge.ctx, &bridge.ui, Ok(sample_browse_page()));
    assert_eq!(bridge.ui.get_browse_items().row_count(), 5);

    for _ in 0..10 {
        select_tab(&bridge.ctx, 0);
        assert_browse_ram_empty(&bridge);
        assert_eq!(bridge.ui.get_home_shelves().row_count(), 1);
        assert_eq!(bridge.ctx.session.borrow().home_shelves.len(), 1);

        select_tab(&bridge.ctx, 1);
        assert_home_ram_empty(&bridge);
        assert_eq!(bridge.ui.get_browse_items().row_count(), 5);
        assert_eq!(bridge.ctx.session.borrow().browse_items.len(), 5);
    }
}

#[test]
fn opening_details_keeps_home_warm_and_closing_purges_details_without_disk_read() {
    let bridge = TestBridge::new("layer3_home_warm");
    bridge.ui.set_selected_provider("SampleCine".into());
    bridge.ui.set_tab(0);
    seed_home_image(&bridge, "https://img.test/h0.jpg");
    show_home(
        &bridge.ctx,
        &bridge.ui,
        &sample_home_content("SampleCine", HomeLayout::Shelves),
    );
    open_expanded_shelf(&bridge.ctx, 0);
    assert!(bridge.ctx.session.borrow().home_expanded.is_some());

    // 2 -> 3: Home stays Full in RAM (shelves, expanded state, and visible pins preserved).
    show_details_pending(&bridge.ctx, "Sample Title", "");
    assert_eq!(
        bridge.ctx.session.borrow().layer2_residency,
        Layer2Residency::Full(MainTab::Home)
    );
    assert_eq!(bridge.ctx.session.borrow().home_shelves.len(), 1);
    assert!(bridge.ctx.session.borrow().home_expanded.is_some());
    assert!(bridge
        .ctx
        .images
        .with(|s| s.is_held(&tile_key("https://img.test/h0.jpg"))));

    // 3 -> 2: Details is purged; Home resumes immediately from RAM without touching page_cache.
    close_details(&bridge.ctx);
    assert!(bridge.ui.get_details_title().is_empty());
    assert_eq!(bridge.ui.get_home_shelves().row_count(), 1);
    assert!(bridge.ctx.session.borrow().home_expanded.is_some());
    assert!(bridge
        .ctx
        .images
        .with(|s| s.is_held(&tile_key("https://img.test/h0.jpg"))));
}

#[test]
fn entering_player_suspends_layer2_and_exit_to_details_warms_layer2_data_only() {
    let bridge = TestBridge::new("layer4_sliding_window");
    bridge.ctx.session.borrow_mut().plugin_check_started = true;
    bridge.ui.set_selected_provider("SampleCine".into());
    bridge.ui.set_tab(0);
    seed_home_image(&bridge, "https://img.test/h0.jpg");
    show_home(
        &bridge.ctx,
        &bridge.ui,
        &sample_home_content("SampleCine", HomeLayout::Shelves),
    );
    show_details_pending(&bridge.ctx, "Sample Title", "");

    // 3 -> 4: Home (N-2) suspends to page_cache (0 RAM, 0 pixels); Details (N-1) stays open.
    bridge.ui.set_player_open(true);
    on_layer4_enter(&bridge.ctx, &bridge.ui);
    assert_home_ram_empty(&bridge);
    assert_eq!(
        bridge.ctx.session.borrow().layer2_residency,
        Layer2Residency::Suspended
    );
    assert_eq!(bridge.ctx.images.with(|s| s.stored_bytes()), 0);
    assert!(!bridge.ui.get_details_title().is_empty());

    // 4 -> 3: Layer 4 purges; background worker warms Home DataOnly (0 Home pixels in ImageStore).
    exit_player(&bridge.ctx, &bridge.ui, None);
    assert!(!bridge.ui.get_player_open());
    wait_until_residency(&bridge, Layer2Residency::DataOnly(MainTab::Home));
    assert_eq!(bridge.ctx.session.borrow().home_shelves.len(), 1);
    assert_eq!(bridge.ui.get_home_shelves().row_count(), 1);
    assert_eq!(bridge.ctx.images.with(|s| s.stored_bytes()), 0);

    // 3 -> 2: Details purges; Home promotes DataOnly -> Full without disk read.
    bridge.ctx.services.page_cache.invalidate(PageId::Home);
    close_details(&bridge.ctx);
    assert_eq!(
        bridge.ctx.session.borrow().layer2_residency,
        Layer2Residency::Full(MainTab::Home)
    );
    assert_eq!(bridge.ui.get_home_shelves().row_count(), 1);
}

#[test]
fn binge_loop_reentering_player_discards_late_layer2_preload() {
    let bridge = TestBridge::new("layer4_binge_cancel");
    bridge.ui.set_selected_provider("SampleCine".into());
    bridge.ui.set_tab(0);
    show_home(
        &bridge.ctx,
        &bridge.ui,
        &sample_home_content("SampleCine", HomeLayout::Shelves),
    );
    show_details_pending(&bridge.ctx, "Episode 1", "");

    bridge.ui.set_player_open(true);
    on_layer4_enter(&bridge.ctx, &bridge.ui);
    exit_player(&bridge.ctx, &bridge.ui, None);

    // Immediately re-enter Layer 4 (Episode 2) before preload applies.
    bridge.ui.set_player_open(true);
    on_layer4_enter(&bridge.ctx, &bridge.ui);
    std::thread::sleep(Duration::from_millis(40));
    drain_events(&bridge.ctx, &bridge.ui);

    assert_home_ram_empty(&bridge);
    assert_eq!(
        bridge.ctx.session.borrow().layer2_residency,
        Layer2Residency::Suspended
    );
}

#[test]
fn fast_back_before_async_preload_falls_back_synchronously_to_page_cache() {
    let bridge = TestBridge::new("layer4_fast_back");
    bridge.ui.set_selected_provider("SampleCine".into());
    bridge.ui.set_tab(0);
    show_home(
        &bridge.ctx,
        &bridge.ui,
        &sample_home_content("SampleCine", HomeLayout::Shelves),
    );
    show_details_pending(&bridge.ctx, "Sample Film", "");

    bridge.ui.set_player_open(true);
    on_layer4_enter(&bridge.ctx, &bridge.ui);
    exit_player(&bridge.ctx, &bridge.ui, None);
    // Do NOT drain async preload first: press Back immediately.
    close_details(&bridge.ctx);

    assert_eq!(
        bridge.ctx.session.borrow().layer2_residency,
        Layer2Residency::Full(MainTab::Home)
    );
    assert_eq!(bridge.ui.get_home_shelves().row_count(), 1);
    std::thread::sleep(Duration::from_millis(30));
    drain_events(&bridge.ctx, &bridge.ui);
    assert_eq!(bridge.ui.get_home_shelves().row_count(), 1);
}

#[test]
fn switching_tabs_directly_from_details_suspends_warm_parent_to_disk() {
    let bridge = TestBridge::new("layer3_tab_switch");
    bridge.ui.set_selected_provider("SampleCine".into());
    bridge.ui.set_tab(0);
    show_home(
        &bridge.ctx,
        &bridge.ui,
        &sample_home_content("SampleCine", HomeLayout::Shelves),
    );
    show_details_pending(&bridge.ctx, "Sample Film", "");
    assert_eq!(bridge.ctx.session.borrow().home_shelves.len(), 1);

    // Click Browse tab directly while Details is open over warm Home.
    select_tab(&bridge.ctx, 1);
    assert!(bridge.ui.get_details_title().is_empty());
    assert_home_ram_empty(&bridge);
    assert_eq!(
        bridge.ctx.session.borrow().layer2_residency,
        Layer2Residency::Full(MainTab::Browse)
    );

    // Returning to Home restores cleanly from page_cache.
    select_tab(&bridge.ctx, 0);
    assert_eq!(bridge.ui.get_home_shelves().row_count(), 1);
}

#[test]
fn live_tv_direct_layer2_to_layer4_keeps_guide_metadata_and_drops_pixels() {
    let bridge = TestBridge::new("layer4_live_guide");
    bridge.ui.set_selected_provider("SampleLive".into());
    bridge.ui.set_tab(0);
    seed_home_image(&bridge, "icon|https://img.test/h0.jpg");
    show_home(
        &bridge.ctx,
        &bridge.ui,
        &sample_home_content("SampleLive", HomeLayout::LiveGuide),
    );
    assert!(bridge.ui.global::<LiveGuide>().get_channels().row_count() > 0);
    assert!(bridge.ctx.images.with(|s| s.stored_bytes()) > 0);

    // 2 -> 4 (Live TV): LiveGuide metadata (N-1) stays warm DataOnly; pixels drop to 0.
    bridge.ui.set_player_open(true);
    on_layer4_enter(&bridge.ctx, &bridge.ui);
    assert_eq!(
        bridge.ctx.session.borrow().layer2_residency,
        Layer2Residency::DataOnly(MainTab::Home)
    );
    assert_eq!(bridge.ctx.session.borrow().home_shelves.len(), 1);
    assert!(bridge.ui.global::<LiveGuide>().get_channels().row_count() > 0);
    assert_eq!(bridge.ctx.images.with(|s| s.stored_bytes()), 0);

    // 4 -> 2: promotes DataOnly -> Full without disk read and re-pins channel logos.
    exit_player(&bridge.ctx, &bridge.ui, None);
    assert!(!bridge.ui.get_player_open());
    assert_eq!(
        bridge.ctx.session.borrow().layer2_residency,
        Layer2Residency::Full(MainTab::Home)
    );
    assert!(bridge.ui.global::<LiveGuide>().get_channels().row_count() > 0);
}

#[test]
fn inactive_tab_async_arrivals_cache_to_disk_without_allocating_ram() {
    let bridge = TestBridge::new("layer2_bg_cache");
    bridge.ui.set_selected_provider("SampleCine".into());
    bridge.ui.set_tab(0);
    show_home(
        &bridge.ctx,
        &bridge.ui,
        &sample_home_content("SampleCine", HomeLayout::Shelves),
    );

    show_catalog(&bridge.ctx, &bridge.ui, sample_extensions_catalog());
    show_browse(&bridge.ctx, &bridge.ui, Ok(sample_browse_page()));
    show_search(&bridge.ctx, &bridge.ui, &sample_search_summary());

    assert_browse_ram_empty(&bridge);
    assert!(bridge.ctx.session.borrow().last_search.is_none());
    assert_eq!(bridge.ui.get_search_items().row_count(), 0);
    assert!(bridge.ctx.session.borrow().repositories.is_empty());
    assert!(bridge.ctx.session.borrow().available.is_empty());
    assert_eq!(bridge.ui.get_repositories().row_count(), 0);

    select_tab(&bridge.ctx, 2);
    assert_eq!(bridge.ui.get_search_items().row_count(), 1);
    select_tab(&bridge.ctx, 4);
    assert_eq!(bridge.ui.get_repositories().row_count(), 1);
    assert!(bridge.ctx.session.borrow().last_search.is_none());
    assert_eq!(bridge.ui.get_search_items().row_count(), 0);

    bridge.ctx.services.page_cache.invalidate(PageId::Home);
}

#[test]
fn rapid_concurrent_preload_and_invalidation_burst_leaves_consistent_residency() {
    let bridge = TestBridge::new("layer4_preload_race");
    bridge.ctx.session.borrow_mut().plugin_check_started = true;
    bridge.ui.set_selected_provider("SampleCine".into());
    bridge.ui.set_tab(0);
    show_home(
        &bridge.ctx,
        &bridge.ui,
        &sample_home_content("SampleCine", HomeLayout::Shelves),
    );
    show_details_pending(&bridge.ctx, "Stress Title", "");

    for round in 0..12 {
        bridge.ui.set_player_open(true);
        on_layer4_enter(&bridge.ctx, &bridge.ui);
        exit_player(&bridge.ctx, &bridge.ui, None);
        if round % 3 == 0 {
            super::invalidate_page(&bridge.ctx, PageId::Home);
            drain_events(&bridge.ctx, &bridge.ui);
            assert_eq!(
                bridge.ctx.session.borrow().layer2_residency,
                Layer2Residency::Suspended
            );
            // Re-seed cache for next iteration.
            let snap = crate::bridge::layer_snapshots::HomePageSnapshot {
                provider: "SampleCine".into(),
                shelves: sample_home_content("SampleCine", HomeLayout::Shelves).shelves,
                ..Default::default()
            };
            let _ = bridge.ctx.services.page_cache.save(PageId::Home, &snap);
        }
    }
    wait_until_residency(&bridge, Layer2Residency::DataOnly(MainTab::Home));
    assert_eq!(bridge.ctx.session.borrow().home_shelves.len(), 1);
}

#[test]
fn exiting_player_preloads_continue_watching_data_only_before_home_mounts() {
    let bridge = TestBridge::new("layer4_preload_continue");
    bridge.ctx.session.borrow_mut().plugin_check_started = true;
    bridge.ui.set_selected_provider("SampleCine".into());
    bridge.ui.set_tab(0);
    storage::ResumeStore::new(std::sync::Arc::clone(&bridge.database))
        .save(&core_model::ResumePointer {
            provider: "SampleCine".into(),
            detail_url: "https://samplecine.test/t/0".into(),
            media_key: "https://samplecine.test/ep1".into(),
            title: "Sample Film".into(),
            poster_url: Some("https://img.test/c0.jpg".into()),
            season: Some(1),
            episode: Some(1),
            updated_at_ms: 10,
        })
        .expect("resume saved");
    storage::WatchProgressStore::new(std::sync::Arc::clone(&bridge.database))
        .save(&core_model::WatchProgress {
            provider: "SampleCine".into(),
            media_key: "https://samplecine.test/ep1".into(),
            title: "Sample Film".into(),
            detail_url: "https://samplecine.test/t/0".into(),
            poster_url: Some("https://img.test/c0.jpg".into()),
            season: Some(1),
            episode: Some(1),
            position_ms: 120_000,
            duration_ms: 600_000,
            updated_at_ms: 10,
        })
        .expect("progress saved");

    show_home(
        &bridge.ctx,
        &bridge.ui,
        &sample_home_content("SampleCine", HomeLayout::Shelves),
    );
    show_details_pending(&bridge.ctx, "Sample Film", "");

    // 3 -> 4: Home suspends (continue_items cleared, 0 pixels).
    bridge.ui.set_player_open(true);
    on_layer4_enter(&bridge.ctx, &bridge.ui);
    assert_eq!(bridge.ui.get_continue_items().row_count(), 0);
    assert_eq!(bridge.ctx.images.with(|s| s.stored_bytes()), 0);

    // 4 -> 3: Background warm-up populates both home_shelves and continue_items data-only (0 px).
    exit_player(&bridge.ctx, &bridge.ui, None);
    wait_until_residency(&bridge, Layer2Residency::DataOnly(MainTab::Home));
    assert_eq!(bridge.ui.get_home_shelves().row_count(), 1);
    assert_eq!(bridge.ui.get_continue_items().row_count(), 1);
    assert_eq!(bridge.ctx.images.with(|s| s.stored_bytes()), 0);

    // 3 -> 2: Details closes with continue_items already attached (no post-mount reflow).
    close_details(&bridge.ctx);
    assert_eq!(
        bridge.ctx.session.borrow().layer2_residency,
        Layer2Residency::Full(MainTab::Home)
    );
    assert_eq!(bridge.ui.get_continue_items().row_count(), 1);
    assert_eq!(bridge.ui.get_home_shelves().row_count(), 1);
}

fn playback_item(kind: PlaybackKind) -> PlaybackItem {
    PlaybackItem {
        provider: "SampleCine".into(),
        media_key: "sample-item".into(),
        title: "Sample Title".into(),
        detail_url: "https://samplecine.test/t/0".into(),
        poster_url: None,
        season: None,
        episode: None,
        next_episode: None,
        kind,
    }
}

fn seed_warm_home_with_preview_and_expanded(bridge: &TestBridge) {
    bridge.ctx.session.borrow_mut().plugin_check_started = true;
    bridge.ui.set_selected_provider("SampleCine".into());
    bridge.ui.set_tab(0);
    seed_home_image(bridge, "https://img.test/h0.jpg");
    show_home(
        &bridge.ctx,
        &bridge.ui,
        &sample_home_content("SampleCine", HomeLayout::Shelves),
    );
    open_expanded_shelf(&bridge.ctx, 0);
    bridge
        .ctx
        .session
        .borrow_mut()
        .home_preview
        .slides
        .push(HomePreviewItem {
            provider: "SampleCine".into(),
            url: "https://samplecine.test/t/0".into(),
            fallback_title: "Title 0".into(),
            fallback_poster: "https://img.test/h0.jpg".into(),
            details: LoadDetails::default(),
        });
}

fn assert_home_kept_warm_in_ram(bridge: &TestBridge) {
    let session = bridge.ctx.session.borrow();
    assert_eq!(session.home_shelves.len(), 1);
    assert!(session.home_expanded.is_some());
    assert_eq!(session.home_preview.slides.len(), 1);
    assert_eq!(bridge.ui.get_home_shelves().row_count(), 1);
}

#[test]
fn playing_trailer_from_details_keeps_home_in_memory_without_caching_to_disk() {
    let bridge = TestBridge::new("layer4_trailer_keeps_home");
    seed_warm_home_with_preview_and_expanded(&bridge);
    // Home is saved when it arrives; what counts here is that the trailer does not write it again.
    bridge.ctx.services.page_cache.invalidate(PageId::Home);
    show_details_pending(&bridge.ctx, "Sample Title", "");

    bridge.ctx.session.borrow_mut().target = Some(playback_item(PlaybackKind::Trailer));
    bridge.ui.set_player_open(true);
    on_layer4_enter(&bridge.ctx, &bridge.ui);

    assert_home_kept_warm_in_ram(&bridge);
    assert_eq!(
        bridge.ctx.session.borrow().layer2_residency,
        Layer2Residency::DataOnly(MainTab::Home)
    );
    assert!(
        bridge
            .ctx
            .services
            .page_cache
            .load::<HomePageSnapshot>(PageId::Home)
            .is_none(),
        "trailer must not serialize Home to page_cache"
    );
    assert_eq!(bridge.ctx.images.with(|s| s.stored_bytes()), 0);

    // 4 -> 3 -> 2: Home stays warm without any page_cache disk read.
    exit_player(&bridge.ctx, &bridge.ui, None);
    assert_eq!(
        bridge.ctx.session.borrow().layer2_residency,
        Layer2Residency::DataOnly(MainTab::Home)
    );
    close_details(&bridge.ctx);
    assert_eq!(
        bridge.ctx.session.borrow().layer2_residency,
        Layer2Residency::Full(MainTab::Home)
    );
    assert_home_kept_warm_in_ram(&bridge);
}

#[test]
fn playing_normal_title_after_trailer_still_suspends_home_to_page_cache() {
    let bridge = TestBridge::new("layer4_title_after_trailer");
    seed_warm_home_with_preview_and_expanded(&bridge);
    show_details_pending(&bridge.ctx, "Sample Title", "");

    // First watch a trailer: Home stays warm in RAM.
    bridge.ctx.session.borrow_mut().target = Some(playback_item(PlaybackKind::Trailer));
    bridge.ui.set_player_open(true);
    on_layer4_enter(&bridge.ctx, &bridge.ui);
    exit_player(&bridge.ctx, &bridge.ui, None);
    assert_home_kept_warm_in_ram(&bridge);

    // Then play the full title: normal Layer 4 suspension must still run.
    bridge.ctx.session.borrow_mut().target = Some(playback_item(PlaybackKind::Title));
    bridge.ui.set_player_open(true);
    on_layer4_enter(&bridge.ctx, &bridge.ui);
    assert_home_ram_empty(&bridge);
    assert_eq!(
        bridge.ctx.session.borrow().layer2_residency,
        Layer2Residency::Suspended
    );
    assert!(bridge
        .ctx
        .services
        .page_cache
        .load::<HomePageSnapshot>(PageId::Home)
        .is_some());
}

#[test]
fn playing_trailer_while_home_already_suspended_stays_suspended_and_preloads_on_exit() {
    let bridge = TestBridge::new("layer4_trailer_when_suspended");
    seed_warm_home_with_preview_and_expanded(&bridge);
    show_details_pending(&bridge.ctx, "Sample Title", "");

    // Play a full title first so Home suspends to page_cache; exit without draining preload.
    bridge.ctx.session.borrow_mut().target = Some(playback_item(PlaybackKind::Title));
    bridge.ui.set_player_open(true);
    on_layer4_enter(&bridge.ctx, &bridge.ui);
    exit_player(&bridge.ctx, &bridge.ui, None);
    assert_eq!(
        bridge.ctx.session.borrow().layer2_residency,
        Layer2Residency::Suspended
    );

    // Open a trailer while Home is still Suspended: never falsely mark empty RAM DataOnly.
    bridge.ctx.session.borrow_mut().target = Some(playback_item(PlaybackKind::Trailer));
    bridge.ui.set_player_open(true);
    on_layer4_enter(&bridge.ctx, &bridge.ui);
    assert_eq!(
        bridge.ctx.session.borrow().layer2_residency,
        Layer2Residency::Suspended
    );

    // Exiting the trailer warms Home DataOnly asynchronously from page_cache.
    exit_player(&bridge.ctx, &bridge.ui, None);
    wait_until_residency(&bridge, Layer2Residency::DataOnly(MainTab::Home));
    assert_eq!(bridge.ctx.session.borrow().home_shelves.len(), 1);
}

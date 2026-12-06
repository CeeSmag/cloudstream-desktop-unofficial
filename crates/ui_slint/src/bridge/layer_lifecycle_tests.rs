//! End-to-end T2 tests proving the 4-layer RAM and disk-cache residency invariants across
//! Main-pages (`Home`, `Browse`, `Search`, `Library`, `Settings`), `Details`, and `Video-player`.

use std::collections::HashMap;

use app_services::{BrowseItem, BrowsePage, PluginHit};
use core_model::{MainPageEntry, PluginListing, RepositoryEntry, SearchResult};
use page_cache::PageId;
use slint::{ComponentHandle, Model};

use crate::{HomeLayout, LiveGuide};

use super::on_layer4_enter;
use crate::bridge::catalog_events::{show_browse, show_home, show_search};
use crate::bridge::details_callbacks::close_details;
use crate::bridge::details_loading::show_details_pending;
use crate::bridge::extension_catalog::{show_catalog, CatalogLoad, ExtensionsCatalog};
use crate::bridge::home_callbacks::select_tab;
use crate::bridge::home_loading::{HomeContent, HomeShelf};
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

    // Home -> Browse: Home drops RAM and persists to page_cache.
    select_tab(&bridge.ctx, 1);
    assert_home_ram_empty(&bridge);
    show_browse(&bridge.ctx, &bridge.ui, Ok(sample_browse_page()));
    assert_eq!(bridge.ui.get_browse_items().row_count(), 5);

    // 10 round-trips keep only the single active tab resident in RAM.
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
fn opening_details_suspends_home_to_disk_and_closing_restores_home() {
    let bridge = TestBridge::new("layer3_home_suspend");
    bridge.ui.set_selected_provider("SampleCine".into());
    bridge.ui.set_tab(0);
    show_home(
        &bridge.ctx,
        &bridge.ui,
        &sample_home_content("SampleCine", HomeLayout::Shelves),
    );
    assert_eq!(bridge.ui.get_home_shelves().row_count(), 1);

    show_details_pending(&bridge.ctx, "Sample Title", "");
    assert_home_ram_empty(&bridge);

    close_details(&bridge.ctx);
    assert!(bridge.ui.get_details_title().is_empty());
    assert_eq!(bridge.ui.get_home_shelves().row_count(), 1);
    assert_eq!(bridge.ctx.session.borrow().home_shelves.len(), 1);
}

#[test]
fn live_tv_direct_layer2_to_layer4_suspends_home_and_restores_on_exit() {
    let bridge = TestBridge::new("layer4_live_guide");
    bridge.ui.set_selected_provider("SampleLive".into());
    bridge.ui.set_tab(0);
    show_home(
        &bridge.ctx,
        &bridge.ui,
        &sample_home_content("SampleLive", HomeLayout::LiveGuide),
    );
    assert!(bridge.ui.global::<LiveGuide>().get_channels().row_count() > 0);

    bridge.ui.set_player_open(true);
    on_layer4_enter(&bridge.ctx, &bridge.ui);
    assert_home_ram_empty(&bridge);
    assert_eq!(
        bridge.ui.global::<LiveGuide>().get_channels().row_count(),
        0
    );

    exit_player(&bridge.ctx, &bridge.ui, None);
    assert!(!bridge.ui.get_player_open());
    assert_eq!(bridge.ctx.session.borrow().home_shelves.len(), 1);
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

    // Settings, Browse, and Search answers arrive while user stays on Home.
    show_catalog(&bridge.ctx, &bridge.ui, sample_extensions_catalog());
    show_browse(&bridge.ctx, &bridge.ui, Ok(sample_browse_page()));
    show_search(&bridge.ctx, &bridge.ui, &sample_search_summary());

    assert_browse_ram_empty(&bridge);
    assert!(bridge.ctx.session.borrow().last_search.is_none());
    assert_eq!(bridge.ui.get_search_items().row_count(), 0);
    assert!(bridge.ctx.session.borrow().repositories.is_empty());
    assert!(bridge.ctx.session.borrow().available.is_empty());
    assert_eq!(bridge.ui.get_repositories().row_count(), 0);

    // Switching to each tab restores directly from page_cache.
    select_tab(&bridge.ctx, 2);
    assert_eq!(bridge.ui.get_search_items().row_count(), 1);
    select_tab(&bridge.ctx, 4);
    assert_eq!(bridge.ui.get_repositories().row_count(), 1);
    assert!(bridge.ctx.session.borrow().last_search.is_none());
    assert_eq!(bridge.ui.get_search_items().row_count(), 0);

    bridge.ctx.services.page_cache.invalidate(PageId::Home);
}

//! Headless window tests proving Details teardown drops every Session vector, Slint root/global
//! model, pending artwork scope, and leaves zero cumulative growth across repeated title cycles.

use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use core_model::{CastMember, DubStatus, EpisodeInfo, LoadDetails, SearchResult, Trailer};
use poster_artwork::{
    ArtworkError, ArtworkFetcher, ArtworkLoader, ArtworkLoaderConfig, ArtworkSize,
};
use slint::{ComponentHandle, Model, ModelRc, Rgb8Pixel, SharedPixelBuffer, VecModel};

use super::*;
use crate::bridge::asset_store::{seed_pooled, tile_key, AssetHolder, StoredPixels};
use crate::bridge::catalog_events::show_details;
use crate::bridge::details_callbacks::close_details;
use crate::bridge::details_loading::{load_details, show_details_failed};
use crate::bridge::details_page::details_page;
use crate::bridge::poster_hydrate::hydrate_poster_images;
use crate::bridge::surface_reconcile::surface_guard;
use crate::bridge::test_bridge::TestBridge;
use crate::ui_events::PosterKind;
use crate::{PosterItem, ShelfSection};

/// Tiny valid 1x1 PNG (68 bytes) so scripted fetches decode cleanly without network.
const ONE_PIXEL_PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90, 0x77, 0x53,
    0xDE, 0x00, 0x00, 0x00, 0x0C, 0x49, 0x44, 0x41, 0x54, 0x08, 0xD7, 0x63, 0xF8, 0xCF, 0xC0, 0x00,
    0x00, 0x03, 0x01, 0x01, 0x00, 0x18, 0xDD, 0x8D, 0xB0, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E,
    0x44, 0xAE, 0x42, 0x60, 0x82,
];

/// Scripted artwork fetcher that can hold responses behind a gate or answer immediately.
struct ControlledFetcher {
    held: Mutex<bool>,
    entered: Mutex<usize>,
    cv: Condvar,
}

impl ControlledFetcher {
    fn instant() -> Arc<Self> {
        Arc::new(Self {
            held: Mutex::new(false),
            entered: Mutex::new(0),
            cv: Condvar::new(),
        })
    }

    fn holding() -> Arc<Self> {
        Arc::new(Self {
            held: Mutex::new(true),
            entered: Mutex::new(0),
            cv: Condvar::new(),
        })
    }

    fn wait_entered(&self, min: usize) {
        let mut count = self.entered.lock().expect("entered");
        let deadline = Instant::now() + Duration::from_secs(2);
        while *count < min {
            let left = deadline.saturating_duration_since(Instant::now());
            assert!(!left.is_zero(), "worker never entered controlled fetcher");
            let (guard, _) = self.cv.wait_timeout(count, left).expect("wait");
            count = guard;
        }
    }

    fn release(&self) {
        *self.held.lock().expect("held") = false;
        self.cv.notify_all();
    }
}

impl ArtworkFetcher for ControlledFetcher {
    fn fetch(&self, _url: &str, _headers: &[(String, String)]) -> Result<Vec<u8>, ArtworkError> {
        {
            let mut entered = self.entered.lock().expect("entered");
            *entered += 1;
            self.cv.notify_all();
        }
        let mut held = self.held.lock().expect("held");
        while *held {
            held = self.cv.wait(held).expect("wait");
        }
        Ok(ONE_PIXEL_PNG.to_vec())
    }
}

fn bridge_with_fetcher(label: &str, fetcher: Arc<ControlledFetcher>) -> TestBridge {
    let loader = Arc::new(ArtworkLoader::new(
        fetcher as Arc<dyn ArtworkFetcher>,
        ArtworkLoaderConfig {
            workers: 2,
            memory_budget_bytes: 0,
            disk: None,
            ephemeral_disk: None,
        },
    ));
    TestBridge::with_artwork(label, loader)
}

fn heavy_episodes(id: usize, episodes_per_group: usize) -> Vec<EpisodeInfo> {
    let mut episodes = Vec::with_capacity(episodes_per_group * 2);
    for dub in [DubStatus::Subbed, DubStatus::Dubbed] {
        for num in 1..=episodes_per_group {
            episodes.push(EpisodeInfo {
                data: format!("ep-{id}-{dub:?}-{num}"),
                name: Some(format!("Episode {num} of Title {id}")),
                season: Some(1),
                episode: Some(i32::try_from(num).unwrap_or(1)),
                poster_url: Some(format!("https://img.test/t{id}/ep-{num}.jpg")),
                description: Some("Detailed episode plot summary text.".to_owned()),
                dub,
                ..EpisodeInfo::default()
            });
        }
    }
    episodes
}

fn heavy_cast(id: usize) -> Vec<CastMember> {
    (0..10)
        .map(|a| CastMember {
            name: format!("Actor {a}"),
            image: Some(format!("https://img.test/t{id}/cast-{a}.jpg")),
            role: Some("Role".to_owned()),
        })
        .collect()
}

fn heavy_recommendations(id: usize, recs: usize) -> Vec<SearchResult> {
    (0..recs)
        .map(|r| SearchResult {
            name: format!("Rec {id}-{r}"),
            url: format!("https://p.test/rec/{id}/{r}"),
            poster_url: Some(format!("https://img.test/t{id}/rec-{r}.jpg")),
            api_name: "SampleCine".to_owned(),
            ..SearchResult::default()
        })
        .collect()
}

fn heavy_details(id: usize, episodes_per_group: usize, recs: usize) -> LoadDetails {
    LoadDetails {
        name: format!("Sample Series {id}"),
        url: format!("https://p.test/title/{id}"),
        api_name: "SampleCine".to_owned(),
        media_type: Some("TvSeries".to_owned()),
        poster_url: Some(format!("https://img.test/t{id}/poster.jpg")),
        background_poster_url: Some(format!("https://img.test/t{id}/backdrop.jpg")),
        logo_url: Some(format!("https://img.test/t{id}/logo.png")),
        plot: Some(format!("Synopsis paragraph for sample series {id}.")),
        year: Some(2025),
        rating: Some(8500),
        duration: Some(45),
        tags: Some(vec!["Drama".into(), "Sci-Fi".into(), "Mystery".into()]),
        episodes: heavy_episodes(id, episodes_per_group),
        actors: heavy_cast(id),
        recommendations: heavy_recommendations(id, recs),
        trailers: vec![Trailer {
            extractor_url: format!("https://video.test/t{id}"),
            ..Trailer::default()
        }],
        ..LoadDetails::default()
    }
}

fn open_heavy(bridge: &TestBridge, id: usize, episodes: usize, recs: usize) {
    let details = heavy_details(id, episodes, recs);
    let target = DetailsTarget {
        provider: "SampleCine".to_owned(),
        url: details.url.clone(),
        ..DetailsTarget::default()
    };
    let page = details_page(&bridge.ctx.services, target, details, format!("Title {id}"));
    show_details(&bridge.ctx, &bridge.ui, page);
}

fn assert_details_header_empty(ui: &CloudStream) {
    assert_eq!(
        (
            ui.get_details_title().as_str(),
            ui.get_details_plot().as_str(),
            ui.get_details_resume_key().as_str(),
            ui.get_resume_label().as_str(),
        ),
        ("", "", "", "")
    );
    assert_eq!(
        (ui.get_details_loading(), ui.get_details_bookmarked()),
        (false, false)
    );
    assert_eq!(
        (
            ui.get_details_tags().row_count(),
            ui.get_details_cast_items().row_count(),
            ui.get_details_poster().size().width,
            ui.get_details_backdrop().size().width,
        ),
        (0, 0, 0, 0)
    );
}

fn assert_details_lists_and_extras_empty(ui: &CloudStream) {
    assert_eq!(
        (
            ui.get_episodes().row_count(),
            ui.get_episode_total_count(),
            ui.get_season_labels().row_count(),
            ui.get_episode_macro_labels().row_count(),
            ui.get_episode_range_labels().row_count(),
            ui.global::<DubChoice>().get_labels().row_count(),
        ),
        (0, 0, 0, 0, 0, 0)
    );
    let extras = ui.global::<TitlePageExtras>();
    assert_eq!(
        (
            extras.get_recommendations().row_count(),
            extras.get_logo().size().width,
            extras.get_has_trailer(),
            extras.get_coming_soon(),
        ),
        (0, 0, false, false)
    );
}

fn assert_details_session_empty(bridge: &TestBridge) {
    let session = bridge.ctx.session.borrow();
    assert_eq!(
        (
            session.episodes.capacity(),
            session.all_episodes.capacity(),
            session.details.extras.recommendations.capacity(),
            session.details.trailer_streams.capacity(),
        ),
        (0, 0, 0, 0)
    );
    assert!(session.details.url.is_empty());
    assert!(!session.focus.contains_key(&FocusScreen::Details));
}

fn assert_details_completely_empty(bridge: &TestBridge) {
    assert_details_header_empty(&bridge.ui);
    assert_details_lists_and_extras_empty(&bridge.ui);
    assert_details_session_empty(bridge);
}

#[test]
fn close_details_drops_all_session_vectors_and_resets_every_slint_property() {
    let bridge = bridge_with_fetcher("details_full_drop", ControlledFetcher::instant());
    open_heavy(&bridge, 1, 60, 20);
    assert_eq!(bridge.ctx.session.borrow().episodes.len(), 60);
    assert_eq!(bridge.ctx.session.borrow().all_episodes.len(), 120);
    assert_eq!(bridge.ui.get_details_tags().row_count(), 3);
    assert_eq!(bridge.ui.get_details_cast_items().row_count(), 10);

    close_details(&bridge.ctx);
    assert_details_completely_empty(&bridge);
    assert!(bridge
        .ctx
        .services
        .artwork
        .cached_sized("https://img.test/t1/backdrop.jpg", ArtworkSize::Hero)
        .is_none());
}

#[test]
fn details_load_failure_after_open_title_drops_previous_state_completely() {
    let bridge = bridge_with_fetcher("details_fail_drop", ControlledFetcher::instant());
    open_heavy(&bridge, 2, 30, 10);
    assert_eq!(bridge.ctx.session.borrow().all_episodes.len(), 60);

    show_details_failed(&bridge.ctx, "The title could not be loaded");
    assert_details_completely_empty(&bridge);
    assert_eq!(
        bridge.ui.get_notice().as_str(),
        "The title could not be loaded"
    );
}

#[test]
fn switching_recommendations_drops_previous_episodes_and_cancels_previous_scope() {
    let fetcher = ControlledFetcher::holding();
    let bridge = bridge_with_fetcher("details_rec_switch", Arc::clone(&fetcher));
    open_heavy(&bridge, 10, 40, 15);
    fetcher.wait_entered(1);
    let old_guard = surface_guard(&bridge.ctx, AssetHolder::DetailsHead);
    assert!(old_guard.is_current());

    let next_item = PosterItem {
        title: "Next Title".into(),
        provider: "SampleCine".into(),
        url: "https://p.test/title/11".into(),
        media_key: "https://p.test/title/11".into(),
        ..PosterItem::default()
    };
    load_details(&bridge.ctx, &next_item);

    assert!(!old_guard.is_current(), "previous page guard invalidated");
    assert_eq!(bridge.ctx.session.borrow().episodes.capacity(), 0);
    assert_eq!(bridge.ctx.session.borrow().all_episodes.capacity(), 0);
    assert_eq!(bridge.ui.get_episodes().row_count(), 0);
    assert_eq!(
        bridge
            .ui
            .global::<TitlePageExtras>()
            .get_recommendations()
            .row_count(),
        0
    );
    fetcher.release();
}

fn seed_home_shelf(bridge: &TestBridge, home_url: &str) -> usize {
    bridge.ui.set_tab(0);
    let pixels = StoredPixels::Rgb8(SharedPixelBuffer::<Rgb8Pixel>::clone_from_slice(
        &[1, 2, 3],
        1,
        1,
    ));
    seed_pooled(&bridge.ctx.images, tile_key(home_url), pixels);
    let shelf = ShelfSection {
        title: "Trending".into(),
        items: ModelRc::new(VecModel::from(vec![PosterItem {
            title: "Home Show".into(),
            poster: home_url.into(),
            ..PosterItem::default()
        }])),
    };
    bridge
        .ui
        .set_home_shelves(ModelRc::new(VecModel::from(vec![shelf])));
    hydrate_poster_images(&bridge.ctx, PosterKind::Shelf);
    bridge.ctx.images.with(|store| store.stored_bytes())
}

#[test]
fn fifty_open_close_title_cycles_leave_zero_details_allocations_and_a_flat_asset_store() {
    let bridge = bridge_with_fetcher("details_50_cycles", ControlledFetcher::instant());
    let baseline_store_bytes = seed_home_shelf(&bridge, "https://img.test/home-shelf-0.jpg");

    for id in 0..50 {
        open_heavy(&bridge, id, 40, 25);
        close_details(&bridge.ctx);
    }

    assert_details_completely_empty(&bridge);
    assert_eq!(
        bridge.ctx.images.with(|store| store.stored_bytes()),
        baseline_store_bytes,
        "ImageStore did not grow across 50 Details open/close cycles"
    );
    assert!(bridge
        .ctx
        .services
        .artwork
        .cached_sized("https://img.test/t49/backdrop.jpg", ArtworkSize::Hero)
        .is_none());
}

#[test]
fn stale_details_artwork_guard_rejects_callbacks_after_close() {
    let fetcher = ControlledFetcher::holding();
    let bridge = bridge_with_fetcher("details_stale_cb", Arc::clone(&fetcher));
    open_heavy(&bridge, 99, 5, 2);
    fetcher.wait_entered(1);
    let page_guard = surface_guard(&bridge.ctx, AssetHolder::DetailsHead);
    let chunk_guard = surface_guard(&bridge.ctx, AssetHolder::Episodes);

    close_details(&bridge.ctx);
    assert!(!page_guard.is_current());
    assert!(!chunk_guard.is_current());

    fetcher.release();
    assert_details_completely_empty(&bridge);
}

#[test]
fn details_uses_ephemeral_disk_only_and_wipes_it_on_close() {
    let dir = std::env::temp_dir().join(format!("cs_details_tier_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let persistent = dir.join("artwork");
    let ephemeral = dir.join("details_artwork");
    let fetcher = ControlledFetcher::instant();
    let loader = Arc::new(ArtworkLoader::new(
        fetcher as Arc<dyn ArtworkFetcher>,
        ArtworkLoaderConfig {
            workers: 2,
            memory_budget_bytes: 0,
            disk: Some(poster_artwork::DiskCache::new(&persistent)),
            ephemeral_disk: Some(poster_artwork::DiskCache::new(&ephemeral)),
        },
    ));
    let bridge = TestBridge::with_artwork("details_tier", loader);
    open_heavy(&bridge, 7, 4, 2);
    let files_in = |p: &std::path::Path| {
        std::fs::read_dir(p).map_or(0, |e| e.flatten().filter(|f| f.path().is_file()).count())
    };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while files_in(&ephemeral) == 0 && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(files_in(&ephemeral) > 0, "Details writes ephemeral cache");
    assert_eq!(files_in(&persistent), 0, "persistent cache stays clean");

    close_details(&bridge.ctx);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while files_in(&ephemeral) > 0 && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(files_in(&ephemeral), 0, "ephemeral cache wiped on exit");
    let _ = std::fs::remove_dir_all(&dir);
}

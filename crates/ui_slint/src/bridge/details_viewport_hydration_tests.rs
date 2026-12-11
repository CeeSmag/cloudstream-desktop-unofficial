//! Headless window tests for viewport-gated Details hydration and eviction across Episodes,
//! Cast, and Recommendations.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use core_model::{CastMember, EpisodeInfo, LoadDetails, SearchResult};
use poster_artwork::{ArtworkError, ArtworkFetcher, ArtworkLoader, ArtworkLoaderConfig};
use slint::{ComponentHandle, Image, Model, Rgb8Pixel, SharedPixelBuffer};

use super::*;
use crate::bridge::asset_store::AssetHolder;
use crate::bridge::catalog_events::show_details;
use crate::bridge::details_page::details_page;
use crate::bridge::details_view::show_episode_list;
use crate::bridge::session::DetailsTarget;
use crate::bridge::surface_reconcile::surface_guard;
use crate::bridge::test_bridge::TestBridge;

struct RecordingFetcher(Mutex<Vec<String>>);

impl RecordingFetcher {
    fn new() -> Arc<Self> {
        Arc::new(Self(Mutex::new(Vec::new())))
    }

    fn urls(&self) -> Vec<String> {
        self.0.lock().expect("urls").clone()
    }

    fn clear(&self) {
        self.0.lock().expect("urls").clear();
    }

    fn has_containing(&self, needle: &str) -> bool {
        self.0
            .lock()
            .expect("urls")
            .iter()
            .any(|u| u.contains(needle))
    }
}

impl ArtworkFetcher for RecordingFetcher {
    fn fetch(&self, url: &str, _headers: &[(String, String)]) -> Result<Vec<u8>, ArtworkError> {
        self.0.lock().expect("urls").push(url.to_owned());
        Err(ArtworkError::Status(404))
    }
}

fn solid_image() -> Image {
    Image::from_rgb8(SharedPixelBuffer::<Rgb8Pixel>::clone_from_slice(
        &[10, 20, 30],
        1,
        1,
    ))
}

fn wait_until(condition: impl Fn() -> bool) -> bool {
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        if condition() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    condition()
}

fn bridge_with_recorder(label: &str) -> (TestBridge, Arc<RecordingFetcher>) {
    let fetcher = RecordingFetcher::new();
    let loader = Arc::new(ArtworkLoader::new(
        Arc::clone(&fetcher) as Arc<dyn ArtworkFetcher>,
        ArtworkLoaderConfig {
            workers: 2,
            memory_budget_bytes: 0,
            disk: None,
            ephemeral_disk: None,
        },
    ));
    (TestBridge::with_artwork(label, loader), fetcher)
}

fn series_with_many_sections() -> LoadDetails {
    let episodes = (1..=40)
        .map(|n| EpisodeInfo {
            data: format!("ep-{n}"),
            name: Some(format!("Episode {n}")),
            season: Some(1),
            episode: Some(n),
            poster_url: Some(format!("https://img.test/ep-{n}.jpg")),
            ..EpisodeInfo::default()
        })
        .collect();
    let actors = (0..15)
        .map(|a| CastMember {
            name: format!("Cast {a}"),
            image: Some(format!("https://img.test/cast-{a}.jpg")),
            role: None,
        })
        .collect();
    let recommendations = (0..50)
        .map(|r| SearchResult {
            name: format!("Rec {r}"),
            url: format!("https://p.test/rec/{r}"),
            poster_url: Some(format!("https://img.test/rec-{r}.jpg")),
            api_name: "SampleCine".to_owned(),
            ..SearchResult::default()
        })
        .collect();
    LoadDetails {
        name: "Big Series".to_owned(),
        url: "https://p.test/big-series".to_owned(),
        api_name: "SampleCine".to_owned(),
        poster_url: Some("https://img.test/poster.jpg".to_owned()),
        background_poster_url: Some("https://img.test/backdrop.jpg".to_owned()),
        episodes,
        actors,
        recommendations,
        ..LoadDetails::default()
    }
}

fn open_big_series(bridge: &TestBridge) {
    let details = series_with_many_sections();
    let target = DetailsTarget {
        provider: "SampleCine".to_owned(),
        url: details.url.clone(),
        ..DetailsTarget::default()
    };
    let page = details_page(&bridge.ctx.services, target, details, "Big Series".into());
    bridge.ui.set_episode_columns(3);
    show_details(&bridge.ctx, &bridge.ui, page);
}

#[test]
fn opening_heavy_series_at_top_defers_below_fold_cast_and_recommendations() {
    let (bridge, fetcher) = bridge_with_recorder("details_vp_top");
    open_big_series(&bridge);
    assert!(wait_until(|| fetcher.has_containing("/ep-1.jpg")));
    // Give workers a brief moment to drain the small initial batch.
    assert!(wait_until(|| fetcher.has_containing("/poster.jpg")));
    let requested = fetcher.urls();
    assert!(
        !requested.iter().any(|u| u.contains("/cast-")),
        "below-fold cast must stay unhydrated at top: {requested:?}"
    );
    assert!(
        !requested.iter().any(|u| u.contains("/rec-")),
        "below-fold recommendations must stay unhydrated at top: {requested:?}"
    );
    assert!(
        !requested.iter().any(|u| u.contains("/ep-20.jpg")),
        "bottom episode rows must stay deferred at top"
    );
}

#[test]
fn scrolling_details_hydrates_cast_and_bounded_recommendations_and_evicts_episodes() {
    let (bridge, fetcher) = bridge_with_recorder("details_vp_scroll");
    open_big_series(&bridge);
    assert!(wait_until(|| fetcher.has_containing("/ep-1.jpg")));

    let episodes = bridge.ui.get_episodes();
    let mut first = episodes.row_data(0).expect("ep 0");
    first.image = solid_image();
    episodes.set_row_data(0, first);

    fetcher.clear();
    on_details_scroll(&bridge.ctx, -1350.0, 800.0);

    assert_eq!(
        episodes.row_data(0).expect("ep 0").image.size().width,
        0,
        "top episode thumbnail evicted once scrolled far above viewport"
    );
    assert!(wait_until(|| fetcher.has_containing("/cast-0.jpg")));
    assert!(wait_until(|| fetcher.has_containing("/rec-0.jpg")));
    assert!(
        !fetcher.has_containing("/rec-40.jpg"),
        "off-screen horizontal recommendations must stay deferred"
    );
}

#[test]
fn scrolling_recommendations_horizontally_hydrates_right_tiles_and_evicts_left_tiles() {
    let (bridge, fetcher) = bridge_with_recorder("details_vp_recs_x");
    open_big_series(&bridge);
    on_details_scroll(&bridge.ctx, -1350.0, 800.0);
    assert!(wait_until(|| fetcher.has_containing("/rec-0.jpg")));

    let recs = bridge.ui.global::<TitlePageExtras>().get_recommendations();
    let mut rec0 = recs.row_data(0).expect("rec 0");
    rec0.image = solid_image();
    recs.set_row_data(0, rec0);

    fetcher.clear();
    on_recommendations_scroll(&bridge.ctx, -3440.0, 1100.0);

    assert_eq!(
        recs.row_data(0).expect("rec 0").image.size().width,
        0,
        "far-left recommendation tile evicted after scrolling right"
    );
    assert!(wait_until(|| fetcher.has_containing("/rec-20.jpg")));
    assert!(!fetcher.has_containing("/rec-48.jpg"));
}

#[test]
fn switching_episode_chunk_invalidates_previous_chunk_artwork_guard() {
    let (bridge, _fetcher) = bridge_with_recorder("details_chunk_cancel");
    open_big_series(&bridge);
    let old_guard = surface_guard(&bridge.ctx, AssetHolder::Episodes);
    assert!(old_guard.is_current());

    bridge.ctx.session.borrow_mut().details.episode_chunk = 1;
    show_episode_list(&bridge.ctx, &bridge.ui);

    assert!(
        !old_guard.is_current(),
        "switching episode chunks cancels prior chunk's thumbnail guard"
    );
}

//! Headless bridge tests for the reworked Home Featured Hero Carousel, Refresh Home,
//! active-provider Settings button, and provider-scoped Home Search.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use core_model::{
    CastMember, HomePage, HomePageSection, InstalledExtension, LoadDetails, MainPageEntry,
    PlayableLinks, PluginSetting, ProviderInfo, SearchPage, SearchResult,
};
use extension_api::{GatewayError, ProviderGateway};
use slint::ComponentHandle;
use storage::InstalledExtensionStore;

use crate::bridge::catalog_callbacks::search_titles;
use crate::bridge::event_dispatch::drain_events;
use crate::bridge::home_callbacks::{
    open_active_provider_settings, refresh_home, search_active_provider,
};
use crate::bridge::home_preview::{advance_preview, select_preview_slide, step_preview};
use crate::bridge::plugin_startup::show_startup_done;
use crate::bridge::test_bridge::TestBridge;
use crate::bridge::viewport_hydration::SurfaceViewport;
use crate::{HomeActions, HomePreview, PluginSettingsDialog, SearchScope};

struct PreviewGateway {
    by_file: HashMap<String, Vec<ProviderInfo>>,
    main_page_calls: Mutex<Vec<String>>,
    search_calls: Mutex<Vec<String>>,
}

impl PreviewGateway {
    fn new(entries: Vec<(&str, Vec<ProviderInfo>)>) -> Self {
        Self {
            by_file: entries
                .into_iter()
                .map(|(file, providers)| (file.to_owned(), providers))
                .collect(),
            main_page_calls: Mutex::new(Vec::new()),
            search_calls: Mutex::new(Vec::new()),
        }
    }

    fn main_pages(&self) -> Vec<String> {
        self.main_page_calls.lock().expect("lock").clone()
    }

    fn searches(&self) -> Vec<String> {
        self.search_calls.lock().expect("lock").clone()
    }
}

impl ProviderGateway for PreviewGateway {
    fn load_extension(&self, path: &Path, _: bool) -> Result<Vec<ProviderInfo>, GatewayError> {
        let file = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        Ok(self.by_file.get(file).cloned().unwrap_or_default())
    }

    fn plugin_settings(&self, _: &Path) -> Result<Vec<PluginSetting>, GatewayError> {
        Ok(Vec::new())
    }

    fn search(&self, provider: &str, query: &str, _: u32) -> Result<SearchPage, GatewayError> {
        self.search_calls
            .lock()
            .expect("lock")
            .push(provider.to_owned());
        Ok(SearchPage {
            items: vec![SearchResult {
                name: format!("{query} ({provider})"),
                url: format!("https://example.test/{provider}/{query}"),
                api_name: provider.to_owned(),
                ..SearchResult::default()
            }],
            has_next: false,
        })
    }

    fn main_page(
        &self,
        provider: &str,
        _: u32,
        entry: &MainPageEntry,
    ) -> Result<Option<HomePage>, GatewayError> {
        self.main_page_calls
            .lock()
            .expect("lock")
            .push(provider.to_owned());
        let list = (1..=5)
            .map(|n| SearchResult {
                name: format!("Featured Title {n}"),
                url: format!("https://example.test/{provider}/title-{n}"),
                api_name: provider.to_owned(),
                poster_url: Some(format!("https://img.test/poster-{n}.jpg")),
                ..SearchResult::default()
            })
            .collect();
        Ok(Some(HomePage {
            items: vec![HomePageSection {
                name: entry.name.clone(),
                list,
                is_horizontal_images: false,
            }],
            has_next: false,
        }))
    }

    fn load(&self, provider: &str, url: &str) -> Result<Option<LoadDetails>, GatewayError> {
        let slug = url.rsplit('/').next().unwrap_or("item");
        Ok(Some(LoadDetails {
            name: format!("Details {slug}"),
            url: url.to_owned(),
            api_name: provider.to_owned(),
            poster_url: Some(format!("https://img.test/{slug}-poster.jpg")),
            background_poster_url: Some(format!("https://img.test/{slug}-backdrop.jpg")),
            logo_url: Some(format!("https://img.test/{slug}-logo.png")),
            year: Some(2024),
            content_rating: Some("TV-14".into()),
            duration: Some(125),
            rating: Some(8500),
            plot: Some("A thrilling sample plot for the hero banner.".to_owned()),
            tags: Some(vec!["Sci-Fi".into(), "Mystery".into()]),
            actors: vec![
                CastMember {
                    name: "Sample Lead".into(),
                    image: None,
                    role: None,
                },
                CastMember {
                    name: "Sample Co-Star".into(),
                    image: None,
                    role: None,
                },
            ],
            ..LoadDetails::default()
        }))
    }

    fn load_links(&self, _: &str, _: &str) -> Result<PlayableLinks, GatewayError> {
        Ok(PlayableLinks::default())
    }

    fn extract(&self, _: &str, _: Option<&str>) -> Result<PlayableLinks, GatewayError> {
        Ok(PlayableLinks::default())
    }
}

fn provider_info(name: &str, has_settings: bool) -> ProviderInfo {
    ProviderInfo {
        name: name.to_owned(),
        types: vec!["Movie".to_owned()],
        has_main_page: true,
        has_settings,
        main_page: vec![MainPageEntry {
            name: "Trending".to_owned(),
            data: "trending".to_owned(),
            horizontal_images: false,
        }],
        ..ProviderInfo::default()
    }
}

fn plant_extension(bridge: &TestBridge, file_name: &str, internal_name: &str) {
    let dir = bridge.extensions_dir();
    std::fs::create_dir_all(&dir).expect("extensions dir");
    std::fs::write(dir.join(file_name), b"stub").expect("plugin file");
    InstalledExtensionStore::new(Arc::clone(&bridge.database))
        .upsert(&InstalledExtension {
            file_name: file_name.to_owned(),
            internal_name: internal_name.to_owned(),
            repository_url: Some("https://repo.test/plugins.json".to_owned()),
            version: 1,
            trusted: false,
            icon_url: None,
            installed_at_ms: 1,
            declared_types: Some(vec!["Movie".to_owned()]),
            file_sha256: None,
        })
        .expect("record extension");
}

fn setup_bridge(label: &str) -> (TestBridge, Arc<PreviewGateway>) {
    let gateway = Arc::new(PreviewGateway::new(vec![
        ("sample_cine.cs3", vec![provider_info("SampleCine", true)]),
        (
            "example_second.cs3",
            vec![provider_info("ExampleSecond", false)],
        ),
    ]));
    let bridge = TestBridge::with_gateway(label, gateway.clone());
    plant_extension(&bridge, "sample_cine.cs3", "SampleCine");
    plant_extension(&bridge, "example_second.cs3", "ExampleSecond");
    bridge
        .ctx
        .services
        .extensions
        .load_installed()
        .expect("load");
    bridge
        .ctx
        .services
        .settings
        .set_home_provider("SampleCine")
        .expect("prefer SampleCine");
    (bridge, gateway)
}

fn wait_until(bridge: &TestBridge, done: impl Fn(&TestBridge) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        drain_events(&bridge.ctx, &bridge.ui);
        if done(bridge) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out waiting for expected UI state");
}

fn assert_initial_preview_metadata(bridge: &TestBridge) {
    let preview = bridge.ui.global::<HomePreview>();
    assert_eq!(preview.get_slide_count(), 3);
    assert_eq!(
        (
            preview.get_rating_text().as_str(),
            preview.get_rating_score().as_str(),
            preview.get_rating_tone().as_str(),
            preview.get_year_text().as_str(),
            preview.get_content_rating().as_str(),
            preview.get_duration_text().as_str(),
            preview.get_genres_text().as_str(),
            preview.get_cast_text().as_str(),
        ),
        (
            "Rating: 8.5",
            "8.5",
            "high",
            "2024",
            "TV-14",
            "125m",
            "Sci-Fi • Mystery",
            "Cast: Sample Lead, Sample Co-Star",
        )
    );
    assert!(bridge.ui.global::<HomeActions>().get_has_settings());
}

#[test]
fn home_load_populates_featured_preview_cycles_slides_and_lazy_loads_more() {
    let (bridge, _gateway) = setup_bridge("home_preview_carousel");
    show_startup_done(&bridge.ctx, &bridge.ui, None);
    // The first title shows by itself; the other two follow.
    wait_until(&bridge, |b| {
        b.ui.global::<HomePreview>().get_slide_count() == 3
    });
    assert_initial_preview_metadata(&bridge);

    let preview = bridge.ui.global::<HomePreview>();
    step_preview(&bridge.ctx, 1);
    assert_eq!(preview.get_slide_index(), 1);
    step_preview(&bridge.ctx, 1);
    assert_eq!(preview.get_slide_index(), 2);
    wait_until(&bridge, |b| {
        b.ui.global::<HomePreview>().get_slide_count() >= 4
    });
    step_preview(&bridge.ctx, -1);
    assert_eq!(preview.get_slide_index(), 1);
    select_preview_slide(&bridge.ctx, 0);
    assert_eq!(preview.get_slide_index(), 0);
    let total = preview.get_slide_count();
    step_preview(&bridge.ctx, -1);
    assert_eq!(
        preview.get_slide_index(),
        total - 1,
        "stepping backward from slide 0 wraps to the last loaded slide"
    );
}

#[test]
fn refresh_home_reloads_shelves_and_preview() {
    let (bridge, gateway) = setup_bridge("home_refresh_action");
    show_startup_done(&bridge.ctx, &bridge.ui, None);
    wait_until(&bridge, |b| b.ui.global::<HomePreview>().get_has_item());
    assert_eq!(gateway.main_pages(), vec!["SampleCine"]);

    refresh_home(&bridge.ctx);
    wait_until(&bridge, |b| {
        !b.ui.get_home_loading() && b.ui.global::<HomePreview>().get_has_item()
    });
    assert_eq!(gateway.main_pages(), vec!["SampleCine", "SampleCine"]);
    assert!(!bridge.ui.global::<HomeActions>().get_refreshing());
}

#[test]
fn home_settings_button_opens_plugin_settings_dialog_for_active_provider() {
    let (bridge, _gateway) = setup_bridge("home_settings_action");
    show_startup_done(&bridge.ctx, &bridge.ui, None);
    wait_until(&bridge, |b| !b.ui.get_home_loading());

    open_active_provider_settings(&bridge.ctx);
    assert!(bridge
        .ui
        .global::<crate::PluginSettingsSurface>()
        .get_open());
    wait_until(&bridge, |b| {
        let dialog = b.ui.global::<PluginSettingsDialog>();
        dialog.get_open() && !dialog.get_loading()
    });
    let dialog = bridge.ui.global::<PluginSettingsDialog>();
    assert_eq!(dialog.get_plugin_name().as_str(), "SampleCine");
}

#[test]
fn home_search_scopes_search_to_active_provider_and_clearing_widens_it() {
    let (bridge, gateway) = setup_bridge("home_search_scope");
    show_startup_done(&bridge.ctx, &bridge.ui, None);
    wait_until(&bridge, |b| !b.ui.get_home_loading());

    search_active_provider(&bridge.ctx);
    assert_eq!(bridge.ui.get_tab(), 2);
    assert_eq!(
        bridge.ui.global::<SearchScope>().get_provider().as_str(),
        "SampleCine"
    );

    search_titles(&bridge.ctx, "Starfarer".into());
    wait_until(&bridge, |b| !b.ui.get_search_loading());
    assert_eq!(gateway.searches(), vec!["SampleCine"]);

    bridge.ui.global::<SearchScope>().set_provider("".into());
    search_titles(&bridge.ctx, "Starfarer".into());
    wait_until(&bridge, |b| !b.ui.get_search_loading());
    let calls = gateway.searches();
    assert_eq!(calls.len(), 3);
    assert!(calls.contains(&"ExampleSecond".to_owned()));
}

#[test]
fn slides_turn_on_their_own_only_among_loaded_ones_and_while_seen() {
    let (bridge, _gateway) = setup_bridge("home_preview_advance");
    show_startup_done(&bridge.ctx, &bridge.ui, None);
    wait_until(&bridge, |b| {
        b.ui.global::<HomePreview>().get_slide_count() == 3
    });
    let preview = bridge.ui.global::<HomePreview>();
    let next_candidate = bridge.ctx.session.borrow().home_preview.next_candidate;
    let turned: Vec<i32> = (0..4)
        .map(|_| {
            advance_preview(&bridge.ctx);
            preview.get_slide_index()
        })
        .collect();
    assert_eq!(turned, [1, 2, 0, 1]);
    let state = bridge.ctx.session.borrow().home_preview.next_candidate;
    assert_eq!(state, next_candidate, "no further title was asked for");

    bridge.ctx.session.borrow_mut().viewports.home = SurfaceViewport {
        scroll_y: -5_000.0,
        viewport_height: 800.0,
    };
    advance_preview(&bridge.ctx);
    assert_eq!(preview.get_slide_index(), 1, "scrolled away");
}

//! A real `BridgeContext` over a headless window, for tests that drive bridge code the way the
//! UI thread does (and so meet its `RefCell` borrows: a borrow held across a call that borrows
//! mutably is a panic that ends the app, and only running the code finds it).
//!
//! Services are real, over an in-memory database and a scratch folder; the plugin runtime is a
//! gateway that answers nothing. Addresses in tests use `.test` hosts, so the artwork loader's
//! background downloads fail at once without leaving the machine.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use app_services::{
    CatalogService, ExtensionService, LibraryService, PlaybackService, RepositoryService,
    SettingsService, StreamResolver, SystemClock, TrailerService, UiServices,
};
use core_model::{HomePage, LoadDetails, MainPageEntry, PlayableLinks, ProviderInfo, SearchPage};
use extension_api::{GatewayError, ProviderGateway};
use extension_repo::{ExtensionInstaller, HttpFetcher, UreqFetcher};
use player_api::VideoPlayer;
use poster_artwork::{ArtworkLoader, ArtworkLoaderConfig, UreqArtworkFetcher};
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter};
use slint::{ComponentHandle, PhysicalSize, PlatformError, Rgb8Pixel};
use storage::{
    BookmarkStore, Database, DubChoiceStore, InstalledExtensionStore, RepositoryStore, ResumeStore,
    SettingsStore, WatchProgressStore,
};
use subtitle_store::{LoadOptions, SubtitleCache, SubtitleLoader, UreqSubtitleFetcher};
use title_cache::TitleCache;

use crate::background_work::EventPump;
use crate::cloudflare_prompts::PromptQueue;
use crate::CloudStream;

use super::app_extras::AppExtras;
use super::asset_delivery::PictureDeliveryBatch;
use super::asset_placeholders::PlaceholderStore;
use super::asset_store::SharedAssetStore;
use super::bridge_context::BridgeContext;
use super::gl_video::GlVideoState;
use super::session::Session;
use super::surface_registry::follow_columns;

/// Picture pool for tests: far above what they show.
const TEST_POOL_BYTES: usize = 1 << 20;

struct HeadlessPlatform(Rc<MinimalSoftwareWindow>);

impl Platform for HeadlessPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(self.0.clone())
    }
}

/// A plugin runtime with no plugins: every call is refused.
struct NoPlugins;

fn refused<T>() -> Result<T, GatewayError> {
    Err(GatewayError::Unavailable(
        "no plugins in this test".to_owned(),
    ))
}

impl ProviderGateway for NoPlugins {
    fn load_extension(&self, _: &Path, _: bool) -> Result<Vec<ProviderInfo>, GatewayError> {
        refused()
    }
    fn search(&self, _: &str, _: &str, _: u32) -> Result<SearchPage, GatewayError> {
        refused()
    }
    fn main_page(
        &self,
        _: &str,
        _: u32,
        _: &MainPageEntry,
    ) -> Result<Option<HomePage>, GatewayError> {
        refused()
    }
    fn load(&self, _: &str, _: &str) -> Result<Option<LoadDetails>, GatewayError> {
        refused()
    }
    fn load_links(&self, _: &str, _: &str) -> Result<PlayableLinks, GatewayError> {
        refused()
    }
    fn extract(&self, _: &str, _: Option<&str>) -> Result<PlayableLinks, GatewayError> {
        refused()
    }
}

/// A headless window and a bridge context over it, as `app_start` builds them.
pub(crate) struct TestBridge {
    pub(crate) ui: CloudStream,
    pub(crate) ctx: BridgeContext,
    /// The in-memory database behind the services (to plant saved progress).
    pub(crate) database: Arc<Database>,
    window: Rc<MinimalSoftwareWindow>,
    folder: PathBuf,
}

impl TestBridge {
    /// Builds everything; `label` names the scratch folder (one per test).
    pub(crate) fn new(label: &str) -> Self {
        Self::build(label, None, Arc::new(NoPlugins), artwork_loader())
    }

    /// Like [`TestBridge::new`], with `player` behind the playback service.
    pub(crate) fn with_player(label: &str, player: Arc<dyn VideoPlayer>) -> Self {
        Self::build(label, Some(player), Arc::new(NoPlugins), artwork_loader())
    }

    /// Like [`TestBridge::with_player`], with `site` as the only place online subtitles come from
    /// and every subtitle download answered by `files`.
    pub(crate) fn with_online_subtitles(
        label: &str,
        player: Arc<dyn VideoPlayer>,
        site: Arc<dyn online_subtitles::SubtitleSite>,
        files: Arc<dyn subtitle_store::SubtitleFetcher>,
    ) -> Self {
        let mut bridge = Self::with_player(label, player);
        let services = Rc::get_mut(&mut bridge.ctx.services).expect("nobody else has them yet");
        services.online_subtitles = Arc::new(online_subtitles::OnlineSubtitles::new(site));
        services.subtitle_loader = Arc::new(SubtitleLoader::new(
            Arc::clone(&services.subtitles),
            files,
            LoadOptions {
                attempts: 1,
                ..LoadOptions::default()
            },
        ));
        bridge
    }

    /// Like [`TestBridge::new`], with a custom plugin gateway (for provider/Home tests).
    pub(crate) fn with_gateway(label: &str, gateway: Arc<dyn ProviderGateway>) -> Self {
        Self::build(label, None, gateway, artwork_loader())
    }

    /// Like [`TestBridge::new`], with a scripted artwork loader (no network).
    pub(crate) fn with_artwork(label: &str, artwork: Arc<ArtworkLoader>) -> Self {
        Self::build(label, None, Arc::new(NoPlugins), artwork)
    }

    /// The extensions folder behind `services.extensions`.
    pub(crate) fn extensions_dir(&self) -> PathBuf {
        self.folder.join("extensions")
    }

    /// Gives the window another size, in logical pixels (its scale factor is 1).
    pub(crate) fn resize(&self, width: u32, height: u32) {
        self.window.set_size(PhysicalSize::new(width, height));
        follow_columns(&self.ctx, &self.ui);
    }

    /// Lays the window out and paints it, as a frame of the running app does: this is what makes
    /// the `if` and `for` parts of a page, runs their `init` and tells of changed sizes.
    pub(crate) fn draw(&self) -> Vec<Rgb8Pixel> {
        slint::platform::update_timers_and_animations();
        self.window.request_redraw();
        let size = self.window.size();
        let mut frame = vec![Rgb8Pixel::default(); (size.width * size.height) as usize];
        self.window.draw_if_needed(|renderer| {
            renderer.render(&mut frame, size.width as usize);
        });
        frame
    }

    fn build(
        label: &str,
        player: Option<Arc<dyn VideoPlayer>>,
        gateway: Arc<dyn ProviderGateway>,
        artwork: Arc<ArtworkLoader>,
    ) -> Self {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        window.set_size(PhysicalSize::new(1280, 800));
        // Slint's platform is per thread, and each test runs on its own thread.
        slint::platform::set_platform(Box::new(HeadlessPlatform(window.clone())))
            .expect("headless");
        let ui = CloudStream::new().expect("app window");
        let folder =
            std::env::temp_dir().join(format!("cs_ui_bridge_{label}_{}", std::process::id()));
        let database = Arc::new(Database::open_in_memory().expect("database"));
        let mut services = services_in(&folder, &database, gateway, artwork);
        services.playback = player.map(|player| {
            Arc::new(PlaybackService::new(
                player,
                WatchProgressStore::new(Arc::clone(&database)),
                ResumeStore::new(Arc::clone(&database)),
                Arc::new(SystemClock),
            ))
        });
        let ctx = BridgeContext {
            ui: ui.as_weak(),
            services: Rc::new(services),
            session: Rc::new(RefCell::new(Session::default())),
            pump: Rc::new(EventPump::new(|| false)),
            extras: Rc::new(RefCell::new(AppExtras::default())),
            prompts: Rc::new(RefCell::new(PromptQueue::default())),
            images: SharedAssetStore::new(TEST_POOL_BYTES),
            picture_batch: PictureDeliveryBatch::default(),
            placeholders: PlaceholderStore::default(),
            picture_pool_bytes: TEST_POOL_BYTES,
            gl: Rc::new(GlVideoState::default()),
            direct: Rc::default(),
        };
        Self {
            ui,
            ctx,
            database,
            window,
            folder,
        }
    }
}

impl Drop for TestBridge {
    fn drop(&mut self) {
        // Best effort: the folder is in the system's temp folder either way.
        drop(std::fs::remove_dir_all(&self.folder));
    }
}

fn services_in(
    folder: &Path,
    database: &Arc<Database>,
    gateway: Arc<dyn ProviderGateway>,
    artwork: Arc<ArtworkLoader>,
) -> UiServices {
    let database = Arc::clone(database);
    let fetcher: Arc<dyn HttpFetcher> = Arc::new(UreqFetcher::default());
    let clock = Arc::new(SystemClock);
    let subtitles = Arc::new(SubtitleCache::new(
        folder.join("subtitles"),
        Duration::from_secs(60),
    ));
    UiServices {
        repositories: RepositoryService::new(
            Arc::clone(&fetcher),
            RepositoryStore::new(Arc::clone(&database)),
            clock.clone(),
        ),
        extensions: ExtensionService::new(
            Arc::clone(&gateway),
            ExtensionInstaller::new(fetcher, folder.join("extensions")),
            InstalledExtensionStore::new(Arc::clone(&database)),
            clock.clone(),
        ),
        catalog: CatalogService::new(Arc::clone(&gateway)),
        trailers: TrailerService::new(Arc::clone(&gateway)),
        streams: Arc::new(StreamResolver::new(gateway)),
        playback: None,
        player_problem: None,
        library: library_over(&database),
        settings: SettingsService::new(SettingsStore::new(database)),
        clock,
        title_cache: Arc::new(TitleCache::new(folder.join("sources"), Default::default())),
        subtitle_loader: subtitle_loader(&subtitles),
        subtitles,
        artwork,
        page_cache: Arc::new(page_cache::PageCache::new(folder.join("cache/pages"))),
        skips: Arc::new(skip_times::SkipLookup::new(Arc::new(
            skip_times::UreqSkipFetcher::default(),
        ))),
        online_subtitles: Arc::new(online_subtitles::OnlineSubtitles::new(Arc::new(
            NoSubtitleSite,
        ))),
        gl_video: Arc::default(),
        direct_video: Arc::default(),
    }
}

/// No test reaches the internet: this site knows nothing. Tests that need one bring their own.
struct NoSubtitleSite;

impl online_subtitles::SubtitleSite for NoSubtitleSite {
    fn name(&self) -> &'static str {
        "none"
    }

    fn find_titles(
        &self,
        _name: &str,
        _kind: online_subtitles::TitleKind,
        _years: Option<(i32, i32)>,
    ) -> Result<Vec<online_subtitles::SiteTitle>, online_subtitles::SiteError> {
        Ok(Vec::new())
    }

    fn find_files(
        &self,
        _request: &online_subtitles::FileRequest,
    ) -> Result<online_subtitles::FileAnswer, online_subtitles::SiteError> {
        Ok(online_subtitles::FileAnswer::default())
    }

    fn owns(&self, _address: &str) -> bool {
        false
    }

    fn download(&self, _address: &str) -> Result<Vec<u8>, online_subtitles::SiteError> {
        Err(online_subtitles::SiteError::Status { status: 404 })
    }
}

fn library_over(database: &Arc<Database>) -> LibraryService {
    LibraryService::new(
        BookmarkStore::new(Arc::clone(database)),
        WatchProgressStore::new(Arc::clone(database)),
        ResumeStore::new(Arc::clone(database)),
        DubChoiceStore::new(Arc::clone(database)),
    )
}

fn subtitle_loader(subtitles: &Arc<SubtitleCache>) -> Arc<SubtitleLoader> {
    Arc::new(SubtitleLoader::new(
        Arc::clone(subtitles),
        Arc::new(UreqSubtitleFetcher::default()),
        LoadOptions::default(),
    ))
}

fn artwork_loader() -> Arc<ArtworkLoader> {
    Arc::new(ArtworkLoader::new(
        Arc::new(UreqArtworkFetcher::default()),
        ArtworkLoaderConfig::default(),
    ))
}

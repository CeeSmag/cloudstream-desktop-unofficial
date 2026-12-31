use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use anyhow::{Context, Result};
use app_services::{
    CatalogService, Clock, DeferredPlayer, ExtensionService, GatewayPlaybackLinkHooks,
    LibraryService, PlaybackService, PlayerFactory, RepositoryService, RoutedPlayer,
    SettingsService, StreamResolver, SystemClock, TrailerService, UiServices,
};
use extension_api::ProviderGateway;
use extension_repo::{ExtensionInstaller, HttpFetcher, UreqFetcher};
use extension_runtime::{JvmProfile, PluginFolders, PluginLaunches, PluginWorkerPool};
use memory_budget::SystemProbe;
use online_subtitles::{OnlineSubtitles, Tsdb, UreqSiteFetcher};
use player_api::VideoPlayer;
use player_mpv::{MpvPlayer, PlayerOptions};
use poster_artwork::{ArtworkLoader, ArtworkLoaderConfig, DiskCache, UreqArtworkFetcher};
use skip_times::{SkipLookup, UreqSkipFetcher};
use storage::{
    BookmarkStore, Database, DubChoiceStore, InstalledExtensionStore, RepositoryStore, ResumeStore,
    SettingsStore, WatchProgressStore,
};
use subtitle_store::{LoadOptions, SubtitleCache, SubtitleLoader, UreqSubtitleFetcher};
use title_cache::TitleCache;

use crate::app_paths::AppPaths;
use crate::online_subtitle_files::SubtitleFileRouter;
use crate::sidecar_discovery;
use crate::stream_proxy_router::StreamProxyRouter;
use crate::system_probe::SysinfoProbe;
use crate::unavailable_gateway::UnavailableGateway;

/// Choices that differ between the app and tests.
#[derive(Debug, Clone, Default)]
pub struct ServiceOptions {
    /// Play without opening a window or producing sound (tests, CI).
    pub headless_player: bool,
    /// Window ID to attach hardware-accelerated mpv video to directly.
    pub player_wid: Option<i64>,
}

/// Builds every service from the real implementations.
pub fn build_services(paths: &AppPaths, options: &ServiceOptions) -> Result<UiServices> {
    let database =
        Arc::new(Database::open(&paths.database_file()).context("cannot open the database")?);
    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    let fetcher: Arc<dyn HttpFetcher> = Arc::new(UreqFetcher::default());
    let gateway = build_gateway(PluginFolders::new(paths.data_dir()));
    let installer = ExtensionInstaller::new(Arc::clone(&fetcher), paths.extensions_dir());
    let settings = build_settings(&database);
    let asked_for = std::env::var("CS_VIDEO_RENDERER").ok();
    let gl_video = Arc::new(AtomicBool::new(wants_gpu_video(asked_for.as_deref())));
    // Set by the window once it turns out to let the video through (`ui_slint::direct_video`).
    let direct_video = Arc::new(AtomicBool::new(false));
    let wiring = PlaybackWiring {
        database: &database,
        clock: &clock,
        gateway: &gateway,
        options,
        gl_video: &gl_video,
        direct_video: &direct_video,
        program_cache: paths.data_dir().join("cache").join("player_programs"),
    };
    let (playback, player_problem) = build_playback(&wiring);
    apply_worker_limit(&settings, gateway.as_ref());
    let extensions = ExtensionService::new(
        Arc::clone(&gateway),
        installer,
        InstalledExtensionStore::new(Arc::clone(&database)),
        Arc::clone(&clock),
    );
    Ok(assemble_services(AssembleParts {
        paths,
        database,
        clock,
        fetcher,
        gateway,
        extensions,
        settings,
        playback,
        player_problem,
        gl_video,
        direct_video,
    }))
}

fn build_settings(database: &Arc<Database>) -> SettingsService {
    let system = SysinfoProbe.facts();
    tracing::info!(
        total_mib = system.total_mib,
        cores = system.cpu_cores,
        "this PC"
    );
    SettingsService::new(SettingsStore::new(Arc::clone(database))).with_system(system)
}

struct AssembleParts<'a> {
    paths: &'a AppPaths,
    database: Arc<Database>,
    clock: Arc<dyn Clock>,
    fetcher: Arc<dyn HttpFetcher>,
    gateway: Arc<dyn ProviderGateway>,
    extensions: ExtensionService,
    settings: SettingsService,
    playback: Option<Arc<PlaybackService>>,
    player_problem: Option<String>,
    gl_video: Arc<AtomicBool>,
    direct_video: Arc<AtomicBool>,
}

/// The library over its stores in the shared database.
fn build_library(database: &Arc<Database>) -> LibraryService {
    LibraryService::new(
        BookmarkStore::new(Arc::clone(database)),
        WatchProgressStore::new(Arc::clone(database)),
        ResumeStore::new(Arc::clone(database)),
        DubChoiceStore::new(Arc::clone(database)),
    )
}

fn assemble_services(parts: AssembleParts<'_>) -> UiServices {
    let data = parts.paths.data_dir();
    let subtitles = Arc::new(SubtitleCache::new(
        data.join("subtitles"),
        std::time::Duration::from_secs(7 * 24 * 60 * 60),
    ));
    let online_subtitles = Arc::new(OnlineSubtitles::new(Arc::new(Tsdb::new(Arc::new(
        UreqSiteFetcher::default(),
    )))));
    let subtitle_loader = Arc::new(SubtitleLoader::new(
        Arc::clone(&subtitles),
        Arc::new(SubtitleFileRouter::new(
            Arc::clone(&online_subtitles),
            Arc::new(UreqSubtitleFetcher::default()),
        )),
        LoadOptions::default(),
    ));
    let title_cache = TitleCache::new(data.join("sources"), title_cache::CacheLimits::default());
    if let Ok(valid_from) = parts.settings.sources_valid_from() {
        title_cache.set_valid_from(valid_from);
    }
    UiServices {
        repositories: RepositoryService::new(
            Arc::clone(&parts.fetcher),
            RepositoryStore::new(Arc::clone(&parts.database)),
            Arc::clone(&parts.clock),
        ),
        extensions: parts.extensions,
        catalog: CatalogService::new(Arc::clone(&parts.gateway)),
        trailers: TrailerService::new(Arc::clone(&parts.gateway)),
        streams: Arc::new(
            StreamResolver::new(parts.gateway).with_decoders(video_layer::pc_decoders()),
        ),
        playback: parts.playback,
        player_problem: parts.player_problem,
        library: build_library(&parts.database),
        settings: parts.settings,
        clock: parts.clock,
        title_cache: Arc::new(title_cache),
        subtitles,
        subtitle_loader,
        artwork: build_artwork(data),
        page_cache: Arc::new(page_cache::PageCache::new(data.join("cache").join("pages"))),
        skips: Arc::new(SkipLookup::new(Arc::new(UreqSkipFetcher::default()))),
        online_subtitles,
        gl_video: parts.gl_video,
        direct_video: parts.direct_video,
    }
}

/// Decoded posters retained inside `ArtworkLoader` RAM: 0 bytes in production.
/// Tiles and icons live solely in the UI's `ImageStore`, ephemeral Details/HomePreview images are
/// owned directly by Slint while mounted and dropped on exit, and `DiskCache` serves fast reloads
/// without network refetches or double-buffering.
const ARTWORK_LOADER_MEMORY_BYTES: usize = 0;

/// The poster loader, with Layer 2 persistent artwork in `artwork/` and Layer 3 ephemeral Details
/// artwork in `cache/details_artwork/`.
fn build_artwork(data_dir: &Path) -> Arc<ArtworkLoader> {
    let config = ArtworkLoaderConfig {
        disk: Some(DiskCache::new(data_dir.join("artwork"))),
        ephemeral_disk: Some(DiskCache::new(
            data_dir.join("cache").join("details_artwork"),
        )),
        memory_budget_bytes: ARTWORK_LOADER_MEMORY_BYTES,
        ..ArtworkLoaderConfig::default()
    };
    Arc::new(ArtworkLoader::new(
        Arc::new(UreqArtworkFetcher::default()),
        config,
    ))
}

/// Applies the plugin process limit in force: the viewer's choice, else the profile's. The first
/// start with profiles drops the limits the old app wrote itself (see `migrate_performance_settings`).
fn apply_worker_limit(settings: &SettingsService, gateway: &dyn ProviderGateway) {
    if let Err(error) = settings.migrate_performance_settings() {
        tracing::warn!(%error, "performance settings were not migrated");
    }
    match settings.plugin_worker_limit() {
        Ok(limit) => gateway.set_resident_worker_limit(limit),
        Err(error) => tracing::warn!(%error, "plugin process limit not read; keeping the default"),
    }
}

/// The plugin JVM profile: lean unless `CS_JVM_PROFILE=legacy` asks for the JVM's own defaults
/// (the way back if a plugin does not run lean).
fn jvm_profile(setting: Option<&str>) -> JvmProfile {
    let Some(text) = setting else {
        return JvmProfile::default();
    };
    JvmProfile::parse(text).unwrap_or_else(|| {
        tracing::warn!(
            setting = text,
            "unknown CS_JVM_PROFILE; using the lean profile"
        );
        JvmProfile::default()
    })
}

/// Every start of the app tries the graphics card; where that does not work the video falls back by
/// itself, for this run only (nothing is stored). `CS_VIDEO_RENDERER=cpu` leaves the card out, for a
/// PC that shows a wrong picture without noticing (`texture`: see `video_wiring`).
fn wants_gpu_video(environment: Option<&str>) -> bool {
    !environment.is_some_and(|text| text.trim().eq_ignore_ascii_case("cpu"))
}

fn build_gateway(folders: PluginFolders) -> Arc<dyn ProviderGateway> {
    match sidecar_discovery::discover() {
        Ok(config) => {
            let config = config
                .with_system_trust_store()
                .with_jvm_profile(jvm_profile(std::env::var("CS_JVM_PROFILE").ok().as_deref()));
            tracing::info!(
                program = %config.program.display(),
                "using JVM sidecar (one process per plugin)"
            );
            let launches = PluginLaunches::in_folders(config, &folders);
            clear_old_runtime_copy(folders);
            Arc::new(PluginWorkerPool::new(launches))
        }
        Err(error) => {
            tracing::warn!(%error, "extension runtime not available");
            Arc::new(UnavailableGateway::new(error.to_string()))
        }
    }
}

/// Beside the start, which must not wait for some hundred files to be deleted.
fn clear_old_runtime_copy(folders: PluginFolders) {
    let started = std::thread::Builder::new()
        .name("old-runtime-copy".to_owned())
        .spawn(move || folders.remove_old_runtime_copy());
    if let Err(error) = started {
        tracing::warn!(%error, "an old copy of Java and the sidecar stays until the next start");
    }
}

/// Wraps the player so that HLS streams go through the local stream proxy while the viewer's
/// setting allows it, and intercepted / multi-header-audio streams always go through it.
fn route_through_proxy(
    player: Arc<dyn VideoPlayer>,
    database: &Arc<Database>,
    gateway: &Arc<dyn ProviderGateway>,
) -> Arc<dyn VideoPlayer> {
    let settings = SettingsService::new(SettingsStore::new(Arc::clone(database)));
    let router = StreamProxyRouter::new(move || settings.stream_proxy().unwrap_or(true))
        .with_gateway(Arc::clone(gateway));
    Arc::new(RoutedPlayer::new(player, Arc::new(router)))
}

/// A player that is built when the first video plays, with the outputs the window offers by then:
/// a surface behind the window, its OpenGL context, else pictures in memory.
fn deferred_player(
    player_options: PlayerOptions,
    wiring: &PlaybackWiring<'_>,
) -> Arc<dyn VideoPlayer> {
    let embedded = player_options.embedded;
    let gl_video = Arc::clone(wiring.gl_video);
    let factory: PlayerFactory = Box::new(move || {
        let options = PlayerOptions {
            gl_output: gl_video.load(Ordering::SeqCst),
            ..player_options.clone()
        };
        let player: Arc<dyn VideoPlayer> = Arc::new(MpvPlayer::auto_detect(&options)?);
        Ok(player)
    });
    Arc::new(DeferredPlayer::new(embedded, factory))
}

struct PlaybackWiring<'a> {
    database: &'a Arc<Database>,
    clock: &'a Arc<dyn Clock>,
    gateway: &'a Arc<dyn ProviderGateway>,
    options: &'a ServiceOptions,
    gl_video: &'a Arc<AtomicBool>,
    direct_video: &'a Arc<AtomicBool>,
    /// Where the player keeps its compiled graphics programs.
    program_cache: PathBuf,
}

fn build_playback(wiring: &PlaybackWiring<'_>) -> (Option<Arc<PlaybackService>>, Option<String>) {
    let player_options = PlayerOptions {
        headless: wiring.options.headless_player,
        embedded: !wiring.options.headless_player && wiring.options.player_wid.is_none(),
        wid: wiring.options.player_wid,
        // Set per player from what the window offers, in `deferred_player`.
        gl_output: false,
        direct_output: Arc::clone(wiring.direct_video),
        program_cache: Some(wiring.program_cache.clone()),
    };
    // libmpv is loaded and initialized when the first video plays (about 40 MiB saved while the
    // viewer browses); the probe keeps a missing library a start-up message, as before.
    let player: Result<Arc<dyn VideoPlayer>, String> = player_mpv::probe_libmpv()
        .map(|()| deferred_player(player_options, wiring))
        .map_err(|error| error.to_string());
    match player {
        Ok(player) => {
            let player = route_through_proxy(player, wiring.database, wiring.gateway);
            let progress = WatchProgressStore::new(Arc::clone(wiring.database));
            let resume = ResumeStore::new(Arc::clone(wiring.database));
            let hooks = Arc::new(GatewayPlaybackLinkHooks::new(Arc::clone(wiring.gateway)));
            let service = PlaybackService::new(player, progress, resume, Arc::clone(wiring.clock))
                .with_hooks(hooks);
            (Some(Arc::new(service)), None)
        }
        Err(problem) => {
            tracing::warn!(%problem, "playback unavailable");
            (None, Some(problem))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_start_tries_the_graphics_card_unless_the_environment_leaves_it_out() {
        for environment in [None, Some("gpu"), Some("texture"), Some("turbo")] {
            assert!(wants_gpu_video(environment), "{environment:?}");
        }
        assert!(!wants_gpu_video(Some(" CPU ")));
    }

    #[test]
    fn the_jvm_profile_is_lean_unless_legacy_is_asked_for() {
        assert_eq!(jvm_profile(None), JvmProfile::Lean);
        assert_eq!(jvm_profile(Some("legacy")), JvmProfile::Legacy);
        assert_eq!(jvm_profile(Some("LEAN")), JvmProfile::Lean);
        assert_eq!(
            jvm_profile(Some("turbo")),
            JvmProfile::Lean,
            "unknown falls back"
        );
    }
}

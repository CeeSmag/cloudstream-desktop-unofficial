//! Use-case services the UI calls: extensions, catalog, playback, library, settings.
#![forbid(unsafe_code)]

mod browse_fetcher;
mod browse_genres;
mod browse_match;
mod browse_query;
mod browse_service;
mod catalog_service;
mod clear_key;
mod clock;
mod cloudflare_setting;
mod content_support;
mod deferred_player;
mod dub_setting;
mod extension_content;
mod extension_load_report;
mod extension_on_demand;
mod extension_resident;
mod extension_service;
mod extension_startup;
mod extension_update;
mod home_provider_setting;
mod home_providers;
mod home_rows;
mod intercepted_probe;
mod language_settings;
mod library_service;
mod link_search;
mod live_content;
mod matroska_head;
mod mp4_head;
mod online_subtitle_setting;
mod performance_settings;
mod playback_hooks_state;
mod playback_resume;
mod playback_service;
mod playback_types;
mod playlist_head;
mod plugin_catalog;
mod plugin_change;
mod plugin_change_claims;
mod plugin_change_run;
mod plugin_index;
mod plugin_recovery;
mod plugin_setting_hints;
mod plugin_settings;
mod plugin_settings_service;
mod plugin_update_outcome;
mod plugin_updates;
mod plugin_worker_setting;
mod preferred_resolution_setting;
mod progress_writer;
mod regenerable_cleanup;
mod repository_service;
mod request_router;
mod routed_player;
mod security_block;
mod seek_source_setting;
mod seek_support;
mod service_error;
mod settings_service;
mod source_flaw;
mod storage_cap_setting;
mod storage_cleanup;
mod storage_usage;
mod stream_checker;
mod stream_label;
mod stream_proxy_setting;
mod stream_resolver;
mod subtitle_scan;
mod subtitle_timing;
#[cfg(test)]
mod test_support;
mod title_length;
mod trailer_service;
mod trailer_setting;
mod ui_services;
mod video_cache_setting;
mod video_format;
mod video_interception;

pub use browse_fetcher::{BrowseFetcher, UreqBrowseFetcher};
pub use browse_genres::{BrowseFilterRequest, BrowseItem, BrowsePage, TMDB_BASE_URL};
pub use browse_match::pick_best_search_match;
pub use browse_service::BrowseClient;

/// Alias for [`BrowseClient`] (TMDB catalog discovery).
pub type BrowseService = BrowseClient;

pub use catalog_service::{CatalogService, ProviderSearchOutcome};
pub use clear_key::{decode_key_to_hex, normalize_clear_key, normalize_pipe_link};
pub use clock::{Clock, SystemClock};
pub use content_support::{InstalledStatus, Support};
pub use deferred_player::{DeferredPlayer, PlayerFactory};
pub use dub_setting::matches_dub_filter;
pub use extension_load_report::{ExtensionLoadReport, LoadProgress};
pub use extension_on_demand::KnownPlugins;
pub use extension_service::ExtensionService;
pub use home_providers::{home_providers, pick_preview_candidates, select_home_provider};
pub use home_rows::HomeRowAnswer;
pub use language_settings::MAX_PREFERRED_SUBTITLES;
pub use library_service::LibraryService;
pub use link_search::{LinkBatch, LinkSearch};
pub use live_content::{is_live_media, is_live_provider};
pub use performance_settings::PerformanceSummary;
pub use playback_resume::{
    has_ended_early, is_over_watch_threshold, NEXT_WATCH_EPISODE_PERCENTAGE,
};
pub use playback_service::PlaybackService;
pub use playback_types::{NextEpisode, PlaybackItem, PlaybackKind, StreamSelection};
pub use player_api::Decoding;
pub use plugin_change_run::{InstallAttempt, PluginChangeRun, StaleListing};
pub use plugin_index::{IndexedRepository, PluginHit, PluginIndex};
pub use plugin_recovery::{RecoveredChange, RecoveryNotice};
pub use plugin_settings::{
    form_changes, is_hidden_key, is_secret_key, label_from_key, settings_form, FieldError,
    FieldInput, SettingField, SettingsForm,
};
pub use plugin_update_outcome::{
    format_update_failure, format_update_row_note, format_version_tag, validate_updated_providers,
    RollbackOutcome, UpdateRollback,
};
pub use plugin_updates::{
    outdated_plugins, plugin_update, PluginUpdate, ALWAYS_UPDATE_VERSION, STATUS_DOWN,
};
pub use plugin_worker_setting::PLUGIN_WORKER_LIMIT_CHOICES;
pub use preferred_resolution_setting::{PreferredResolution, HD_MAX_QUALITY};
pub use regenerable_cleanup::{clean_regenerable, CleanupReport, REGENERABLE_FOLDERS};
pub use repository_service::RepositoryService;
pub use request_router::RequestRouter;
pub use routed_player::RoutedPlayer;
pub use security_block::{classify_violations, SecurityBlock, SecurityConcern, SecurityRefusal};
pub use seek_support::SeekSupport;
pub use service_error::ServiceError;
pub use settings_service::SettingsService;
pub use source_flaw::SourceFlaw;
pub use storage_cleanup::{
    clean_browser_caches, clean_debug_logs, clean_stale_cloudflare, enforce_storage_cap,
    plan_evictions, remove_old_runtimes, trim_main_log, CapScanOptions, CleanupDependencies,
    CleanupHandle, CleanupMode, CleanupSchedule, CleanupScheduler, CleanupTask, EvictionKind,
    RemovableItem, StorageCleanupRunner, BROWSER_CACHE_THRESHOLD_BYTES, MAIN_LOG_KEEP_BYTES,
    MAIN_LOG_MAX_BYTES,
};
pub use storage_usage::{measure_storage, FolderUsage, StorageUsage, MEASURED_FOLDERS};
pub use stream_checker::{check_worker_count, LinkHealth, StreamChecker};
pub use stream_label::{describe_link, full_label, source_label, stream_kind};
pub use stream_resolver::{
    is_audio_only_url, link_rank, playable_links_best_first, StreamResolver,
};
pub use title_length::{ExpectedLength, WrongLength};
pub use trailer_service::TrailerService;
pub use ui_services::UiServices;
pub use video_cache_setting::{VideoCache, VIDEO_CACHE_AHEAD_PERCENTS, VIDEO_CACHE_SIZES_MB};
pub use video_interception::{
    GatewayPlaybackLinkHooks, InterceptedFetcher, InterceptedStreamResponse, NoOpPlaybackLinkHooks,
    PlaybackLinkHooks, MAX_INTERCEPTED_CHUNK_BYTES,
};

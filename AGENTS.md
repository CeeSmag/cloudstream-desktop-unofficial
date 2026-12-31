# AGENTS.md — Developer & AI Agent Codebase Guide

> **Owner's rule (RULES.md §14): never mention a real plugin or plugin-repository name in code or commits.** Use made-up names (`ExampleTube`, `SampleCine`, `example-owner/example-videos`), fingerprints, or environment variables.

This document is the architectural index for **`cloudstream-desktop-unofficial`** (native Slint UI CloudStream Rust rewrite). Product builds ship `cloudstream` from `app_shell` + `ui_slint` — **no WebView / Tauri chrome**. `crates/ui_app` (egui) remains in-tree as a reference shell only. When this file and the code differ, the code wins.

---

## Table of Contents

1. [Architecture & Workspace Overview](#1-architecture--workspace-overview)
2. [Crate & Package Map](#2-crate--package-map)
   - [Chunk 1: Foundational Models & Trait Contracts](#chunk-1-foundational-models--trait-contracts)
   - [Chunk 2: Persistence & Cache Infrastructure](#chunk-2-persistence--cache-infrastructure)
   - [Chunk 3: Extension Subsystem & Sidecar Protocol](#chunk-3-extension-subsystem--sidecar-protocol)
   - [Chunk 4: Video Player Engine (libmpv)](#chunk-4-video-player-engine-libmpv)
   - [Chunk 5: Application Services Layer](#chunk-5-application-services-layer)
   - [Chunk 6: Shells & UI Frontends](#chunk-6-shells--ui-frontends)
   - [Chunk 7: Scripts, Tooling & External Repositories](#chunk-7-scripts-tooling--external-repositories)
3. [Subsystem Lifecycles & Data Flow Diagrams](#3-subsystem-lifecycles--data-flow-diagrams)
   - [Extension Execution & Crash Recovery](#extension-execution--crash-recovery)
   - [Video Stream Resolution, Open Gate & Fallback](#video-stream-resolution-open-gate--fallback)
   - [Subtitle Ingestion & Local Normalization](#subtitle-ingestion--local-normalization)
4. [Code Navigation Guide ("Where is X?")](#4-code-navigation-guide-where-is-x)
5. [Step-by-Step Modification Recipes ("How do I do X?")](#5-step-by-step-modification-recipes-how-do-i-do-x)
   - [Recipe 1: Adding a Slint UI callback / bridge hook](#recipe-1-adding-a-slint-ui-callback--bridge-hook)
   - [Recipe 2: Changing a Slint layout or screen](#recipe-2-changing-a-slint-layout-or-screen)
   - [Recipe 3: Adding or updating an Application Service](#recipe-3-adding-or-updating-an-application-service)
   - [Recipe 4: Adding a database migration and store method](#recipe-4-adding-a-database-migration-and-store-method)
   - [Recipe 5: Modifying stream checking or playback fallback](#recipe-5-modifying-stream-checking-or-playback-fallback)
   - [Recipe 6: Writing concurrent code and mandatory race tests](#recipe-6-writing-concurrent-code-and-mandatory-race-tests)
6. [Invariants, Quality Gates & Project Rules (RULES.md)](#6-invariants-quality-gates--project-rules-rulesmd)
7. [Developer Commands & Environment Variables](#7-developer-commands--environment-variables)

---

## 1. Architecture & Workspace Overview

`cloudstream-rs` is a high-performance desktop rewrite of **CloudStream** (the Android streaming application).

### Core Pillars
- **Extension Parity**: Runs real CloudStream `.cs3` plugins via out-of-process JVM sidecars (`sidecar/cs-sidecar`, one process per plugin) executing converted DEX bytecode against Android stubs behind the `ProviderGateway` trait.
- **Player Backend**: `libmpv` is the sole video player engine, loaded dynamically at runtime (`libmpv-2.dll` on Windows, `.so.2` on Linux, `.dylib` on macOS).
- **Decoupled One-Way Flow**: `ui -> services -> traits <- implementations`. Concrete implementations are only wired in `app_shell`.
- **Fault-Tolerant Resilience**: No unhandled panics (`unwrap`, `expect`, `panic!`, `indexing_slicing` denied). Fallible paths have explicit fallbacks or structured errors.
- **Application Frontend (this fork)**: `app_shell` / `ui_slint` — native desktop shell with a retained-mode Slint GUI and embedded mpv textures. Product builds (AppImage / Windows installer / portable) ship the `cloudstream` binary from `app_shell`.
- **Shell-agnostic playback open**: `playback_session` searches and HTTP-checks streams (`open_with` / `run_open`), waits for a full search+check (or skip / 60s total cap; 30s empty fail), then plays the **best** working stream (one without a known flaw first, then one that can skip ahead, resolution, size and `link_rank`); fresh `title_cache` seeds that can skip ahead can start at once; wired from `ui_slint`. Sources whose host ignores HTTP ranges ("can't skip ahead") catch up within 5 min, else start over, with feedback (`ui_slint::from_start_plan`).
- **Live TV**: a provider of live channels only (`app_services::is_live_provider`) gets the Guide list Home instead of the shelves; channels play in live mode (first working source, no saved progress, LIVE pill, PageUp/PageDown zapping). See `docs/LIVE_TV.md`.
- **Cloudflare without WebView**: `cloudflare_bridge` watches the `cloudflare` folder of both kinds of plugins (`<data>/sidecar`, `<data>/sidecar_trusted`; `ExchangeFolders`: a trusted plugin's request has `trusted-` before its id, and its answer goes to its folder only), and after allow-host runs `cloudstream-verify` (`cloudflare_window`) which writes the cookie/result files; a new public site's check starts at once, out of sight; only when it needs the viewer does it come onto a card in the corner of the app (`ui/check_card.slint` draws the frame, the helper's browser sits inside it), and the viewer ticks its box; no script of the app ever runs in its page. Settings > Site checks > "Ask me before checking a new site" (off by default) asks first through the banner (`ui/cloudflare_banner.slint`).

---

## 2. Crate & Package Map

### Chunk 1: Foundational Models & Trait Contracts

#### `crates/core_model`
- **Location**: `crates/core_model/`
- **Dependencies**: `serde`
- **Responsibility**: Pure domain types shared across the workspace. Zero I/O, zero network, fast compilation.
- **Public Types**:
  - `Bookmark`: `provider`, `url`, `name`, `poster_url`, `media_type`, `added_at_ms: i64`.
  - `DiscoveredRepository`: `name`, `url`, `icon_url: Option<String>`.
  - `HomePage`: `items: Vec<HomePageSection>`, `has_next: bool`.
  - `HomePageSection`: `name: String`, `list: Vec<SearchResult>`, `is_horizontal_images: bool`.
  - `InstalledExtension`: `file_name`, `internal_name`, `repository_url: Option<String>`, `version: i64`, `trusted: bool`, `icon_url: Option<String>`, `installed_at_ms: i64` (0 when unknown / pre-migration), `declared_types: Option<Vec<String>>` (the listing's `tvTypes`; `None` = unknown, pre-migration), `file_sha256: Option<FileDigest>` (SHA-256 of the installed file, `file_digest.rs`: a validated 32-byte newtype stored as hex; `None` = a row from before migration 7, recorded once at the next launch).
  - `LinkSearchCursor`: `links: usize`, `subtitles: usize`.
  - `LinkSearchUpdate`: `links: Vec<PlayableLink>`, `subtitles: Vec<SubtitleTrack>`, `done: bool`, `success: bool`, `failure: Option<String>`, `next_link: usize`, `next_subtitle: usize`, `cursor() -> LinkSearchCursor`.
  - `LoadDetails`: Title `name`, `url`, `api_name`, `media_type: Option<String>`, `data_url`, `poster_url`, `year`, `plot`, `tags: Option<Vec<String>>`, `episodes: Vec<EpisodeInfo>`, `background_poster_url`, `rating: Option<i32>`, `duration: Option<i32>`, `actors: Vec<CastMember>`, `sync_data: BTreeMap<String, String>`, `unique_url: Option<String>`, and the title-page extras `trailers: Vec<Trailer>`, `recommendations: Vec<SearchResult>`, `show_status: Option<ShowStatus>`, `next_airing: Option<NextAiring>`, `season_names: Vec<SeasonName>`, `coming_soon`, `content_rating`, `logo_url`, `poster_headers` (read leniently, `lenient.rs`: an odd extra is left out, the title still reads).
  - `EpisodeInfo`: `data: String` (provider payload), `name: Option<String>`, `season: Option<i32>`, `episode: Option<i32>`, `poster_url: Option<String>`, `description: Option<String>`, `dub: DubStatus`, `date_ms: Option<i64>`, `score: Option<Score>`, `run_time_minutes: Option<i32>`. An anime's episodes arrive grouped by language (`{"Subbed": [...], "Dubbed": [...]}`): every group is kept in the provider's order (`episode_list.rs`; the workspace's `serde_json` has `preserve_order` so the order survives the transport's `Value`) and each episode is tagged with its `DubStatus` (`None`/`Subbed`/`Dubbed`). `Score` is the library's 0..10^9 `{"data": n}` (`out_of_ten()`).
  - Contract files: `sidecar/cs-sidecar/src/test/resources/contract/*.json` are written by the sidecar's own mapper in Kotlin tests (`LoadReplyContractTest`) and decoded by `extension_runtime`'s `t2_recorded_sidecar_replies.rs`, so either side changing a reply shape fails a test.
  - `CastMember`: `name: String`, `image: Option<String>`, `role: Option<String>`.
  - `PlayableLink`: `source`, `name`, `url`, `referer: String`, `quality: i32`, `headers: HashMap<String, String>`, `link_type` (`VIDEO`/`M3U8`/`DASH`/`TORRENT`/`MAGNET`), optional ClearKey `kid`/`key`.
  - `PlayableLinks`: `success: bool`, `links: Vec<PlayableLink>`, `subtitles: Vec<SubtitleTrack>`.
  - `SubtitleTrack`: Provider subtitle item (`lang: String`, `url: String`, `headers: Option<HashMap<String, String>>`).
  - `PluginListing`: `name`, `internal_name`, `version: i64`, `authors: Vec<String>`, `description: Option<String>`, `url: String`, `icon_url: Option<String>`, `file_size: Option<u64>` (a hint only), `file_hash: Option<String>` (`fileHash`, checked on download), `status: Option<i32>`, `language: Option<String>`, `tv_types: Vec<String>` (`null` lists read as empty; before, one `"tvTypes": null` made the whole plugin list unreadable).
  - `PluginSetting`: `file` (stored prefix, e.g. `HomeMedia_`), `key`, `kind: PluginSettingKind` (`Text`/`Bool`/`Int`/`Long`/`Float`/`TextSet`), `value`/`default: Option<String>` (as text; sets one entry per line), `seen: bool` (read at run time, not only found in its code). `PluginSettingChange`: `file`, `key`, `value: Option<String>` (`None` = back to the plugin's default). Live settings UI types (`plugin_settings_ui.rs`): `SettingsUiMode`, `SettingsUiOpenSpec`, `SettingsUiKeyModifiers`, `SettingsUiInput`, `SettingsUiFrame`, `SettingsUiUpdate`. See `docs/PLUGIN_SETTINGS.md`.
  - `ProviderInfo`: `name: String`, `main_url: String`, `lang: String`, `types: Vec<String>`, `has_main_page: bool`, `main_page: Vec<MainPageEntry>`, `has_settings: bool` (`Plugin.openSettings != null`), `sequential_main_page: bool` and `sequential_main_page_delay: i64` (ms): the provider wants its Home rows one after the other.
  - `MainPageEntry`: `name: String`, `data: String`, `horizontal_images: bool`.
  - `RepositoryEntry`: `url: String`, `name: String`, `added_at_ms: i64`, `icon_url: Option<String>`.
  - `SearchResult`: `name`, `url`, `poster_url`, `poster_headers: Option<HashMap<String, String>>`, `api_name`, `media_type`, `year: Option<i32>`.
  - `SearchPage`: `items: Vec<SearchResult>`, `has_next: bool`.
  - `WatchProgress`: `provider`, `media_key`, `title`, `detail_url`, `poster_url`, `position_ms: i64`, `duration_ms: i64`, `updated_at_ms: i64`, `season: Option<i32>`, `episode: Option<i32>`, `fraction_watched() -> f32`.
  - `ResumePointer`: `provider: String`, `detail_url: String`, `media_key: String`, `title: String`, `poster_url: Option<String>`, `season: Option<i32>`, `episode: Option<i32>`, `updated_at_ms: i64`.
  - `stable_key(text: &str) -> String`: Deterministic 32-character hex hash (128-bit FNV) for safe file/cache keys.
  - `redact_url(url: &str) -> String`: `host#fingerprint` of a stream address for logs (no path, query, credentials or port). Used by `player_mpv` (and the archived Tauri shell) wherever an address is logged. Also see `DEFAULT_STREAM_USER_AGENT` (Chrome desktop string shared with stream checks / stream proxy).

#### `crates/extension_api`
- **Location**: `crates/extension_api/`
- **Dependencies**: `core_model`, `thiserror`
- **Responsibility**: Trait definitions and error types between the app core and extension runtimes.
- **Trait `ProviderGateway: Send + Sync`**:
  - `load_extension(path: &Path, trusted: bool) -> Result<Vec<ProviderInfo>, GatewayError>`
  - `register_parked(path, trusted, names)` / `start_provider(provider)`: offers a plugin's known providers without running it, and starts it when its live provider list is needed; `load_extension_aside(path, trusted)` / `release_aside(path)`: run a plugin beside Home's without parking that one; `plugins_with_reports()` / `take_reported_providers(path)`: what a plugin started on demand registered now (default implementations load normally)
  - `unload_extension(path: &Path) -> Result<(), GatewayError>`: drops a loaded plugin so uninstall+reinstall registers providers again without restarting
  - `plugin_settings(path: &Path) -> Result<Vec<PluginSetting>, GatewayError>` / `save_plugin_settings(path, &[PluginSettingChange])`: a plugin's settings (default `Unavailable`; sidecar + pool implement them)
  - `open_settings_ui(path, &SettingsUiOpenSpec)` / `input_settings_ui(session_id, &SettingsUiInput)` / `poll_settings_ui(session_id)` / `close_settings_ui(session_id)`: live offscreen `Plugin.openSettings(context)` UI session (default `Unavailable`; sidecar + pool implement them)
  - `search(provider: &str, query: &str, page: u32) -> Result<SearchPage, GatewayError>`
  - `main_page(provider: &str, page: u32, entry: &MainPageEntry) -> Result<Option<HomePage>, GatewayError>`
  - `load(provider: &str, url: &str) -> Result<Option<LoadDetails>, GatewayError>`
  - `load_links(provider: &str, data: &str) -> Result<PlayableLinks, GatewayError>`
  - `start_link_search(provider: &str, data: &str) -> Result<String, GatewayError>`
  - `poll_link_search(id: &str, cursor: LinkSearchCursor, wait: Duration) -> Result<LinkSearchUpdate, GatewayError>`
  - `cancel_link_search(id: &str) -> Result<(), GatewayError>`
  - `extract(url: &str, referer: Option<&str>) -> Result<PlayableLinks, GatewayError>`
  - `take_added_repositories() -> Result<Vec<DiscoveredRepository>, GatewayError>`
  - `extend_call_deadline(extra: Duration)`
  - `shutdown()`
  - `set_debug_logging(enabled: bool) -> Result<(), GatewayError>`
  - `set_resident_worker_limit(limit: Option<usize>)`
- **Error `GatewayError`**:
  - `Unavailable(String)`: Runtime not started or missing.
  - `Timeout { method: String, seconds: u64 }`: Call deadline exceeded.
  - `Transport(String)`: Process crash, closed pipe, or I/O failure.
  - `Remote { kind: String, message: String }`: Extension or runtime exception.
  - `SecurityBlocked { bypassable: bool, violations: Vec<String>, message: String }`: Plugin refused by `PluginSecurityVerifier` (`PluginSecurityBlockedException` / `RequiresPermissionException`, `bypassable = true`) or `SafePluginClassLoader` (`PluginSecurityDeniedException`, `bypassable = false`). Plain `SecurityException` (such as `ExtensionPathJail`) stays `Remote`.
  - `Decode { method: String, reason: String }`: Reply schema mismatch.

#### `crates/player_api`
- **Location**: `crates/player_api/`
- **Dependencies**: `thiserror`
- **Responsibility**: Decoupled player contract between application services and video player engines.
- **Trait `VideoPlayer: Send + Sync`**:
  - `play(request: &PlaybackRequest) -> Result<(), PlayerError>`
  - `set_paused(paused: bool) -> Result<(), PlayerError>`
  - `seek_to(position_ms: i64) -> Result<(), PlayerError>`
  - `stop() -> Result<(), PlayerError>`
  - `set_volume(percent: u8) -> Result<(), PlayerError>`
  - `set_cache_limits(limits: CacheLimits) -> Result<(), PlayerError>` (bytes kept ahead of / behind the playing position)
  - `set_subtitle_delay(delay: SubtitleDelay) -> Result<(), PlayerError>` (above zero later; at most an hour either way), `shown_subtitle_file() -> Option<SubtitleSource>`
  - `status() -> PlaybackStatus`
  - `tracks() -> Vec<MediaTrack>`
  - `select_track(kind: TrackKind, id: Option<i64>) -> Result<(), PlayerError>`
  - `add_subtitles(subtitles: &[SubtitleSource])`
  - `pending_subtitles() -> usize`
  - `set_preferred_audio(language: Option<Language>)`
  - `set_preferred_subtitles(languages: &[Language])`
  - `set_verbose_log(enabled: bool)`
  - `chapters() -> Vec<Chapter>`
  - `is_embedded() -> bool`
  - `set_surface_size(width: u32, height: u32)`
  - `latest_frame(last_seen_serial: u64) -> Option<Arc<VideoFrame>>`
  - `take_notices() -> Vec<PlayerNotice>`: what the viewer should be told about the stream, each once (default none; `PlayerNotice::AudioFilesLeftOut { count }`, `NoSound`, `CannotKeepUp`)
  - `direct_target() -> Option<Arc<dyn DirectVideoTarget>>`: the player's own picture surface, when it presents on one (`direct_video.rs`; `DirectVideoHost` is what shows it behind the window)
- **Types**:
  - `TrackKind`: Enum with `Audio`, `Subtitle`. `MediaTrack`: `id: i64`, `kind: TrackKind`, `language: Option<String>`, `title: Option<String>`, `selected: bool`.
  - `SubtitleSource`: Local file path/URL (`url: String`) and language label (`language: String`) for external subtitle attachment.
  - `PlaybackRequest`: Title, URL, `kind` (`StreamKind`: `Unknown`, `Video`, `Hls`, `Dash`, from the provider's link type by `build_request`), referer, custom HTTP headers, start position in ms, initial subtitles, optional ClearKey DRM (`clear_key: Option<String>`), and `seeking` (`Seeking::Anywhere` default, or `WithinDownloaded` for a host that sends the stream only from its start: mpv `force-seekable=no`). `is_reopened`: the stream that just broke off, opened once more with the viewer's tracks and pause.
  - `PlaybackStatus`: State (`PlaybackState`: `Idle`, `Loading`, `Playing`, `Paused`, `Ended`, `Failed(String)`), `position_ms: i64`, `duration_ms: i64`, `is_length_known: bool` (`whole_length_ms()`), `has_video: bool`, `buffered_ms: i64`, `is_buffering: bool`, `buffer_percent: Option<u32>`, `downloaded: Vec<TimeRange>` (mpv's `demuxer-cache-state` seekable ranges).
  - `CacheLimits`: `ahead_bytes: u64`, `behind_bytes: u64`.
  - `Chapter`: `title: String`, `start_ms: i64`.
  - `Language`: ISO 639-1 / 639-2 codes, with helpers `all_languages()`, `find_language()`, `describe_languages()`, and `ENGLISH`.
  - `VideoFrame`: Width, height, monotonically increasing `serial: u64`, and RGBA byte buffer.
  - `PlayerError`: `Unavailable(String)`, `Command { command: String, reason: String }`.

---

### Chunk 2: Persistence & Cache Infrastructure

#### `crates/storage`
- **Location**: `crates/storage/`
- **Dependencies**: `core_model`, `rusqlite = "0.41"`, `thiserror`, `tracing`
- **Database Path**: `<data_dir>/cloudstream.db` (`synchronous=FULL`, tested: one committed statement survives a power cut; plugin changes rely on it as their point of no return).
- **Schema Migrations (`schema_migrations.rs`)**:
  - *Version 1*:
    - `settings`: `(key TEXT PRIMARY KEY, value TEXT NOT NULL)`
    - `repositories`: `(url TEXT PRIMARY KEY, name TEXT NOT NULL, added_at INTEGER NOT NULL)`
    - `installed_extensions`: `(file_name TEXT PRIMARY KEY, internal_name TEXT NOT NULL, repository_url TEXT, version INTEGER NOT NULL, trusted INTEGER NOT NULL)`
    - `bookmarks`: `(provider TEXT NOT NULL, url TEXT NOT NULL, name TEXT NOT NULL, poster_url TEXT, media_type TEXT, added_at INTEGER NOT NULL, PRIMARY KEY (provider, url))`
    - `watch_progress`: `(provider TEXT NOT NULL, media_key TEXT NOT NULL, title TEXT NOT NULL, detail_url TEXT NOT NULL, poster_url TEXT, position_ms INTEGER NOT NULL, duration_ms INTEGER NOT NULL, updated_at INTEGER NOT NULL, PRIMARY KEY (provider, media_key))`
  - *Version 2*:
    - `ALTER TABLE repositories ADD COLUMN icon_url TEXT;`
    - `ALTER TABLE installed_extensions ADD COLUMN icon_url TEXT;`
  - *Version 3*:
    - `CREATE TABLE resume_pointers (provider TEXT NOT NULL, detail_url TEXT NOT NULL, media_key TEXT NOT NULL, title TEXT NOT NULL, poster_url TEXT, season INTEGER, episode INTEGER, updated_at INTEGER NOT NULL, PRIMARY KEY (provider, detail_url));`
    - Migrates latest watched episode per show from `watch_progress` into `resume_pointers`.
  - *Version 4*:
    - `ALTER TABLE installed_extensions ADD COLUMN installed_at INTEGER NOT NULL DEFAULT 0;`
  - *Version 5*:
    - `ALTER TABLE installed_extensions ADD COLUMN declared_types TEXT;` (JSON array of the listing's `tvTypes`; NULL = unknown).
  - *Version 6*:
    - `CREATE TABLE title_dub_choice (provider, detail_url, dub, PRIMARY KEY (provider, detail_url))`: the language group the viewer last chose per title.
  - *Version 7*:
    - `ALTER TABLE installed_extensions ADD COLUMN file_sha256 TEXT;` (SHA-256 of the installed plugin file; NULL = not recorded yet).
  - *Version 8*:
    - `CREATE TABLE plugin_providers (file_name, file_sha256, app_version, providers_json)`: what a plugin registered the last time it ran; valid only for that exact file and app version.
- **Stores**:
  - `SettingsStore`: `get(key)`, `set(key, value)`.
  - `RepositoryStore`: `add(entry)`, `list()`, `set_icon(url, icon)`, `remove(url)`.
  - `InstalledExtensionStore`: `upsert(ext)` (keeps known `declared_types` when the update has none), `list()`, `set_icon_if_missing(internal_name, icon)`, `set_declared_types_if_missing(file_name, types)`, `remove(file_name)`.
  - `BookmarkStore`: `add(bookmark)`, `remove(provider, url)`, `contains(provider, url)`, `list()`.
  - `WatchProgressStore`: `save(progress)`, `get(provider, media_key)`, `recent(limit)`, `for_show(provider, detail_url)`, `remove(provider, media_key)`, `episodes_for_show(provider, detail_url)`, `remove_for_show(provider, detail_url)`, `all_media_keys()`, `clear()`.
  - `PluginProviderStore`: `save(file_name, digest, app_version, providers)`, `get(...)`, `remove(file_name)` (at most `MAX_PROVIDERS_JSON_BYTES` per plugin).
  - `DubChoiceStore`: `save(provider, detail_url, dub)`, `get(provider, detail_url)`.
  - `ResumeStore`: `save(pointer)`, `get(provider, detail_url)`, `remove(provider, detail_url)`, `recent(limit)`, `all()`, `clear()`.
  - All stores wrap queries over `Arc<Database>`.
- **Error**: `StorageError` (`Io { path, source }`, `Sql { operation, source }`).
- **Clock Rule**: Callers pass timestamps explicitly; stores do not query the system clock directly.

#### `crates/subtitle_store`
- **Location**: `crates/subtitle_store/`
- **Dependencies**: `core_model`, `flate2 = "1"`, `serde`, `serde_json`, `thiserror`, `tracing`, `ureq = "3"`
- **Storage Location**: `<data_dir>/subtitles/files/<stable_key>.<ext>` and per-title lists in `<data_dir>/subtitles/titles/<stable_key>.jsonl` (default retention: 7 days).
- **Modules & Types**:
  - `normalize_subtitle.rs`: `normalize_subtitle(bytes, language) -> Result<NormalizedSubtitle, NormalizeError>`. Unpacks `.zip` archives, decompresses `.gz` streams, strips UTF-8 BOM, decodes UTF-16 LE/BE, the old Arabic code pages (Windows-1256, ISO-8859-6: `arabic_code_pages.rs`) and Windows-1252 to UTF-8 (`text_encoding.rs`), rejects HTML error/challenge responses, parses SRT/VTT/ASS.
  - `hls_subtitles.rs`: `flatten_playlist(text, base_url, fetcher)` flattens segmented M3U8 subtitle playlists into a unified WebVTT stream.
  - `subtitle_cache.rs` & `subtitle_cache_keep.rs`: `SubtitleCache::new(dir, ttl)` manages on-disk storage with TTL pruning (`prune() -> usize`) and single-title retention (`keep_only_title`, `remember_for_title`, `cached_for_title`, `discard_unclaimed`). Stores files as `<dir>/files/<stable_key>.<ext>` using `core_model::stable_key` (16-char FNV hex).
  - `subtitle_fetcher.rs`: Trait `SubtitleFetcher` and `UreqSubtitleFetcher` enforcing size limits and provider request headers. It returns a refusal or network failure to the caller without logging it as an error (the loader retries, the prefetch warns once and opens the host circuit). Every subtitle log line names the address only as `core_model::redact_url` (host + fingerprint): subtitle addresses can carry tokens.
  - `subtitle_loader.rs`: `SubtitleLoader` coordinates cache lookup -> HTTP fetch -> normalize -> disk save. `LoadOptions` (default 3 attempts, 400ms exponential backoff).
  - `subtitle_prefetch.rs`: `SubtitlePrefetch` multi-threaded background fetcher prioritizing tracks matching the user's preferred language rankings (`LanguageRank`), stoppable via `KeepGoing`. Ranks of `SKIP_DOWNLOAD_RANK` are not queued, and nothing is queued after `stop`. In `ui_slint::bridge::subtitle_delivery`, only preferred languages are downloaded (rank `0..preferred.len()`; other languages rank `SKIP_DOWNLOAD_RANK`): `playback_session::QueueBudget` allows `MAX_SUBTITLE_DOWNLOADS = 40` files split evenly (`language_shares`: 40 / 20+20 / 14+13+13 / 10 each), holds each language to its share until discovery ends (`finish_discovery` on `OpenFinished` calls `open_leftovers`; providers often list one language first and another last), then lends unused slots to the language with the fewest files; the reserve is capped per language (`MAX_RESERVE_PER_LANGUAGE = 40`). No preferred language = no delivery at all (downloads off; `Session::is_preferred_subtitles_satisfied` is then true so stream checks never wait). A language change restarts the open video's delivery under `Session::open_ticket` (`bridge/subtitle_language_change.rs`).

#### `crates/online_subtitles`
- **Location**: `crates/online_subtitles/` (README lists every part)
- **Dependencies**: `serde`, `serde_json`, `thiserror`, `tracing`, `ureq = "3"` (nothing internal; no player, no disk)
- **Responsibility**: Finds subtitles online for a film or episode whose provider has none in the viewer's languages. `OnlineSubtitles::find(query, language, video, keep_going) -> Found::{Files, UnsureTitle}` over one `SubtitleSite` (`Tsdb`, TheSubtitleDB, no key); cleaning names (`title_name`), telling titles apart (`title_match`), reading release names (`release_title`) and ranking (`file_ranking`) are pure. A file whose name says it is of another title or episode goes last and is never loaded by itself. Only `/v1` and `/get` of `api.thesubtitledb.org`, HTTPS and public computers on redirects, a second between requests, left alone after 429 or three failures. The site's credit line stands in Settings and `docs/third_party_notices.md`.
- **Wiring**: `app_shell::service_wiring` as `UiServices::online_subtitles`; `app_shell/src/online_subtitle_files.rs` sends the site's addresses of `SubtitleLoader` through it, so its files are cleaned and kept like a provider's. `SettingsService::find_subtitles_online` (option `online_subtitles`, on by default) governs only the automatic way.

#### `crates/poster_artwork`
- **Location**: `crates/poster_artwork/` (README lists every part)
- **Dependencies**: `core_model`, `image` (JPEG/PNG/WebP/GIF), `thiserror`, `tracing`, `ureq = "3"`
- **Responsibility**: Poster images for the UI, never on the UI thread. `poster_address_for` rewrites TMDB `original` / oversized URLs according to `ArtworkSize` (`Hero` → `w1280`, `Logo` → `w500`, `Tile`/`Full`/`Icon` → `w342`), adds `https:` to `//host` addresses and percent-encodes; `UreqArtworkFetcher` (10 s, browser UA, Referer = the provider's site, 12 MB cap); `decode_artwork_to` shrinks to 1280 px wide (`ArtworkSize::Hero`, Home featured hero & Details wide backdrops), 500 px (`ArtworkSize::Logo`, title logos), 360 px (`ArtworkSize::Full`, details poster and episode thumbs), 240 px (`ArtworkSize::Tile`, row and grid tiles) or 96 px (`ArtworkSize::Icon`, repository and plugin icons; `request_sized` / `request_ephemeral_sized` with an `ArtworkRequest`); `DiskCache` keeps downloads in `<data>/artwork/` (14 days, 256 MB); `ArtworkLoader` (6 workers, newest first, one download per address+size, 24 MiB LRU memory budget set in `app_shell`, exactly one answer per request; a request that failed in a way another try would repeat (4xx except 408/429, unreadable, too large) is answered from memory for 30 min, at most 512 kept: `artwork_failures.rs`). The UI keeps the pictures itself: every place that shows them is a surface (`ui_slint::bridge::view_surface`: poster models, Extensions lists, the Home hero, the Details bands) reconciled by one rule (`surface_reconcile`, `surface_registry::reconcile_all_surfaces`) into `ui_slint::bridge::asset_store` (one buffer per address and decode size, `AssetKey`; held per surface (`AssetHolder`) through `asset_residency::SharedResidency`; pictures no surface holds go to a pool sized by the PC tier, `MemoryBudget::image_pool_mib`: Low-end 0, Balanced 32 MiB, High-end 64 MiB, 0 while the player is open; poster tiles leave a 16x24 preview, `asset_placeholders`, 4 MiB cap). See `docs/MEMORY.md` M10. Built in `app_shell::service_wiring::build_artwork`, handed to the UI as `UiServices::artwork`.

#### `crates/title_cache`
- **Location**: `crates/title_cache/`
- **Dependencies**: `core_model`, `serde`, `serde_json`, `thiserror`, `tracing`
- **Storage Location**: `<data_dir>/sources/<hash of provider+media_key>.json`
- **Limits (`cache_limits.rs`)**:
  - `fresh_for`: 20 minutes (links tried immediately without re-searching).
  - `keep_for`: 24 hours (best 3 links tested with 3s probe timeout).
  - `max_titles`: 50 entries (LRU eviction).
  - `max_links`: 200 links.
  - `max_file_bytes`: 1 MB.
- **Provider switch**: `TitleCache::invalidate_now()` / `set_valid_from(secs)` make every save from before that time unusable (`Miss::Invalidated`, file removed by the next `prune`, counted in `PruneReport::invalidated`). In the Slint product, `ui_slint::bridge::catalog_callbacks` calls `TitleCache::invalidate_now()` and `SettingsService::set_sources_valid_from` when the viewer picks a different provider, and `app_shell::service_wiring` restores `sources_valid_from` into `TitleCache::set_valid_from` at startup.
- **Only the open video keeps its sources**: `TitleCache::keep_only(key)` removes every other title's file and hands out a `KeptTitle`; `save_kept` refuses once a newer `keep_only` was called (same write lock), so the background checks of a replaced video cannot bring its file back. In the Slint product, `ui_slint::bridge::stream_opening` calls `TitleCache::keep_only` and `SubtitleCache::keep_only_title` when a video is opened; `playback_session` persists through the kept title. (Archived Tauri used `SourceManager` / `LinkLedger`.)
- **Atomic File Operations**: Writes to temporary `.tmp` files and renames into place, preventing corruption on app crash.
- **Types & Methods**:
  - `TitleCache`: `load(key) -> Lookup`, `save(key, title) -> Result<SaveReport, TitleCacheError>`, `keep_only(key) -> KeptTitle`, `save_kept(kept, title) -> Result<KeptSave, TitleCacheError>`, `begin_clear() -> u64`, `finish_clear(ticket) -> usize`, `clear_all() -> usize`, `invalidate_now()`, `set_valid_from(secs)`, `forget(key)`, `prune() -> PruneReport`.
  - `Lookup`: `Hit(CacheHit)` or `Miss(Miss)`. `CacheHit` carries `CachedTitle`, `Freshness` (`Fresh`, `Stale`), and `age`.
  - `CachedTitle`: `complete: bool`, `links: Vec<CachedLink>`, `last_good: Option<String>`. `playing_order() -> Vec<&CachedLink>`.
  - `CachedLink`: `link: PlayableLink`, `health: LinkHealth` (`Working`, `Flawed`, `Broken`, `Unchecked`).

#### `crates/page_cache`
- **Location**: `crates/page_cache/` (`README.md` documents its modules and invariants)
- **Dependencies**: `serde`, `serde_json`, `thiserror`, `tracing`
- **Storage Location**: `<data_dir>/cache/pages/{home,browse,search,settings}.json` (cleared on startup by `app_shell::purge_ephemeral_caches_on_startup`, except `home.json`: the last session's Home is shown until the fresh one arrives).
- **Responsibility**: Non-blocking, ordered atomic disk cache for suspended Layer 2 Main-pages (`PageId::{Home, Browse, Search, Settings}`; `Library` persists in SQLite `BookmarkStore`). `save` and `invalidate` enqueue generation-tagged ops for a single background writer thread (zero UI-thread disk I/O), and `load` checks the pending slot first before reading disk so rapid `Home <-> Browse` tab switches are race-free and never stall the UI thread. Enforces `DEFAULT_MAX_SNAPSHOT_BYTES` (8 MiB), schema versioning, and self-cleaning recovery on corrupt files.

#### `crates/skip_times`
- **Location**: `crates/skip_times/`
- **Dependencies**: `serde`, `serde_json`, `thiserror`, `tracing`, `ureq = "3"`
- **Responsibility**: Finds the intro, recap and credits of an episode or film. Providers do not carry these times; like the reference app it asks community databases by the title's ids: AniSkip (anime, MyAnimeList id), TheIntroDB (TMDb or IMDb id), IntroDB (IMDb id). First database that knows wins.
- **Types**: `SkipLookup::find(&SkipQuery) -> Result<Vec<SkipSegment>, SkipError>` (answers remembered per run, at most 64; errors are not remembered), `ExternalIds::from_sync(sync_data, unique_url)` (validates ids so they are safe in a URL), `SkipFetcher` trait with `UreqSkipFetcher`.
- **Plumbing**: `core_model::LoadDetails.sync_data` / `unique_url` come from the sidecar's `load` reply; Slint `ui_slint::bridge::details_page` builds `skip_times::ExternalIds::from_sync(...)`. Product: `app_shell::service_wiring` as `UiServices::skips`; `ui_slint::bridge::skip_lookup_start` asks when a stream's length is known (request kind `Skips`); chapter-named segments win for those kinds. (Archived Tauri used `catalog_commands` / `get_skip_segments`.)

---

### Chunk 3: Extension Subsystem & Sidecar Protocol

#### `crates/extension_runtime`
- **Location**: `crates/extension_runtime/`
- **Dependencies**: `core_model`, `extension_api`, `serde`, `serde_json`, `tracing` (plus `libc = "0.2"` on Linux)
- **Binary**: `fake_sidecar` (`src/bin/fake_sidecar.rs`, enabled via `test-support` feature).
- **Modules & Constants**:
  - `call_timeouts.rs`: `PROVIDER_CALL_TIMEOUT` (60s), `LINK_RESOLVE_TIMEOUT` (150s), `EXTENSION_LOAD_TIMEOUT` (180s for DEX bytecode conversion).
  - `sidecar_launch_config.rs`: `SidecarLaunchConfig` configures `CS_SIDECAR_HOME`, `CS_SIDECAR_JAVA_HOME`, data dir (`-Dcloudstream.data.dir=...`, `-Dskiko.data.path=<data>/skiko`), UTF-8 I/O encoding, and Windows root certificates (`-Djavax.net.ssl.trustStoreType=Windows-ROOT`).
  - `sidecar_process_transport.rs`: `SidecarProcessTransport` manages child process over stdin/stdout JSON-lines RPC (`CREATE_NO_WINDOW` on Windows). **Several calls at once per sidecar**: the lock is held only to start the child, register the call with `reply_router::ReplyRouter` (reply lines routed by id; when the output ends every waiting call gets `Transport`) and write the request. On a timeout the call is cancelled in the sidecar (`cancel_call {id}`) and the sidecar must answer `ping` within `ALIVE_CHECK_TIMEOUT` (10 s) or it is discarded; a `Busy` refusal gets the same check; a sidecar is discarded only by failures of its own generation. A dead sidecar restarts on the next call, replaying `startup_calls` (`remember_for_restart`). Sidecar side: `CallRunner.kt` (16 call threads, 64 waiting, else `Busy`; `load_extension`/`unload_extension`/`plugin_settings`/`save_plugin_settings` run alone; `ping` never waits). Race tests: `reply_router_tests.rs`, `tests/sidecar_concurrent_calls.rs`, `CallRunnerTest`.
  - `rpc_transport.rs`: Trait `RpcTransport` (`call`, `remember_for_restart`, `remember_setting_for_restart`).
  - `rpc_provider_gateway.rs`: `RpcProviderGateway<T>` implements `ProviderGateway`. A load tells the sidecar `mayStartAfresh`: when converting the plugin has grown its heap (`ProviderService.convertsAtACost`, 96 MiB), it answers `null` before any plugin code has run, and the gateway loads the plugin in a new process (a JVM never gives that memory back: 500 -> 140 MiB for a plugin of 2.6 MiB). Flags slow calls (>10s) and filters repetitive background polls (`main_page`, `take_added_repositories`, `poll_link_search`) to debug logs.
  - `sidecar_replies.rs`: the Rust type each method's reply decodes into (aliases the gateway names in every `call_typed`, so they cannot drift) and `check_reply(method, value)`, which reads a reply with it and sums it up (for a title, `playData`: what the details page would play). Used by `tools/plugin_reply_check`.
  - `plugin_setting_reply.rs` & `rpc_settings_ui.rs`: the `plugin_settings` reply turned into `core_model::PluginSetting`, plus live settings UI RPC encoding/decoding with bounded zlib frame inflation (16 MiB / `1920x1920` cap). In the pool settings methods route **by path** (`live_worker_for_path`, `WorkerMaps::lease_path`) and active live UI sessions pin their worker (`plugin_worker_settings_ui.rs`, `settings_ui_to_path` inside `has_open_hook`; race tests in `plugin_worker_lease_tests.rs` and `plugin_worker_settings_ui_tests.rs`). Protocol tests: `tests/t2_settings_ui_protocol.rs`. Live test: `tests/t4_plugin_settings.rs` (`CS_TEST_HOMEMEDIA_CS3`).
  - `plugin_worker_starts.rs` (`PluginStarts`): starts on first use, entered per plugin (one start per plugin, at most the resident limit together, no lock held while a JVM starts); uninstall, update and shutdown cancel a start under way and wait for its end. Race tests: `plugin_worker_starts_tests.rs`.
  - `WorkerLease` (`plugin_worker_resident.rs`): every provider call holds one; a plugin with a call in progress or an open link search is never parked, the oldest idle plugin stops before a new one starts (`make_room`), and choosing + parking is one locked step (`WorkerMaps::park_oldest_idle`). Race tests: `plugin_worker_lease_tests.rs`.
  - `plugin_worker_pool.rs` / `plugin_worker_maps.rs` / `plugin_worker_resident.rs`: `PluginWorkerPool` — one sidecar JVM per loaded `.cs3`, with an optional resident cap (Settings `plugin_worker_limit`, the viewer's choice; until chosen it follows the performance profile: 1 on a low-end PC, 2 balanced, 4 high-end; see `memory_budget`). Parked workers keep provider routes and revive on first call; routes by provider / link-search id; `extract` fans out across live workers; wired from `app_shell` instead of a single shared transport.
  - `jvm_crash_report.rs`: a crashing plugin JVM. HotSpot prints its fatal-error header on **stdout** (the reply channel; no JVM option moves it), so `sidecar_output::forward_stdout` sorts each line (`StdoutLine`: reply / crash header / stray), logs the header once as `the plugin's JVM crashed` (problem, faulting frame, report path) and never hands it to a waiting call; `-XX:ErrorFile` (set in `with_data_dir`) writes the full `hs_err_pid<pid>.log` into the plugin's data folder instead of the AppContainer profile's temp folder. Live test: `--ignored` `a_real_jvm_crash_is_read_from_stdout_and_its_report_is_in_the_data_dir`.
  - `jvm_profile.rs`: `JvmProfile` (`Lean` default, `Legacy` = the JVM's own defaults; `CS_JVM_PROFILE=legacy` in `app_shell` is the way back): serial collector, `-Xms16m`, C1 only, metaspace 128 MB, direct memory 64 MB, no perf data, exit on OOM, `MALLOC_ARENA_MAX=2` on Linux. Measured: two plugin JVMs 448 -> 136 MiB.
  - `sidecar_spawn_thread.rs`: `SidecarSpawner`, one long-lived thread that forks every sidecar of a `PluginWorkerPool` (`SidecarLaunchConfig::with_spawner`). Linux sends the sidecar's `PR_SET_PDEATHSIG(SIGKILL)` when the *thread* that forked it ends, so forking from short-lived UI worker threads killed the JVM after nearly every call (`exited on its own … unix_wait_status(9)` in the log).
  - **Two data folders** (`docs/PLUGIN_SETTINGS.md`): `PluginFolders` names them, `PluginLaunches` starts untrusted plugins with `<data>/sidecar` in the sandbox and trusted ones with `<data>/sidecar_trusted` outside it. `PluginHomes::settle` runs before every plugin process: it reads on which side the plugin's data counts (`<data>/sidecar_trusted/plugin_homes/<file>.json`), brings them over when the trust changed (`plugin_data_move.rs`, copy, one atomic note, delete; two short-lived processes with each side's rights, `plugin_data_process.rs`), and hands the process a lease so they stay. Only data moves, never code. `forget_extension` (uninstall) deletes converted code from both. Tests: `trusted_folder_tests.rs` (what the real sandbox reaches of a trusted plugin; `--ignored`: planted code), `plugin_data_move_tests.rs` (the app ends at every step), race test in `plugin_homes_tests.rs`.
  - `delete_sidecar_app_container()`: Removes the Windows AppContainer profile created for the plugin sidecar on data wipe (no-op on non-Windows).
  - `fake_link_search.rs` & `fake_search_runtime.rs`: Deterministic doubles for streaming link search protocol testing.

#### `crates/extension_repo`
- **Location**: `crates/extension_repo/`
- **Dependencies**: `core_model`, `serde`, `serde_json`, `thiserror`, `tracing`, `ureq = "3"`
- **Modules & Types**:
  - `repository_client.rs` & `repository_manifest.rs`: `RepositoryClient<F: HttpFetcher>` fetches manifests (`repo.json` -> `RepositoryManifest`) and plugin listings (`plugins.json`).
  - Crash-safe plugin changes (the parts `app_services::plugin_change` drives; `docs/PLUGIN_UPDATES.md`): `plugin_disk.rs` (`PluginDisk` / `RealDisk`: durable write, rename, copy, remove, `digest_of`; folder sync on Unix only), `faulty_disk.rs` (`FaultyDisk` + `DiskFault::{Never, FailAt(n), DieAt(n)}`, feature `test-support`), `change_journal.rs` (intent journal `extensions/.journal/<file>.json`, `MAX_JOURNAL_BYTES`; unreadable = quarantine), `recovery_plan.rs` (pure `plan_recovery`: roll forward / roll back / undo install / quarantine, decided by SHA-256), `recovery_steps.rs` (reads `DiskFacts`, runs idempotent steps, journal last), `plugin_replacement.rs` (`ExtensionInstaller::download_staged` → `StagedPlugin` at `<file>.cs3.part`, removed on drop unless `put_in_place` / `hand_over`), `rollback_store.rs` (`.rollback/` copy for Revert: metadata first, digests checked; `stage_copy`).
  - `extension_installer.rs` & `plugin_download_guard.rs`: `ExtensionInstaller<F: HttpFetcher>` downloads `.cs3` plugins to `<data_dir>/extensions/` using atomic `.cs3.part` writes, host/HTTPS/ZIP/size checks, and deterministic safe filename mapping (`safe_file_name.rs`: `plugin_file_name` keeps clean `[A-Za-z0-9_-]` names as `<name>.cs3` and maps names with punctuation/spaces like `18+` or `Sample Verse` to `<slug>_<12hex>.cs3` while refusing path traversal/separators/control chars and Windows reserved names; `plugin_path_in` strictly enforces `^[A-Za-z0-9_-]+\.cs3$`).
  - `http_fetcher.rs`: Trait `HttpFetcher` and `UreqFetcher`.
  - `http_probe.rs`: Trait `HttpProbe` and `UreqProbe` (8s timeout, probes the first 32 KB with libmpv's own `Range: bytes=0-` to verify video/playlist streams (a bounded range would pass hosts the player cannot open)). Returns `ProbeResponse` (`status`, `content_type`, `head`, `total_bytes`).
  - `repo_error.rs`: `RepoError` (`Download { url, reason }`, `Invalid { url, reason }`, `Rejected { url, reason }`, `NotTheListedFile { url, listed, downloaded }` (the download's SHA-256 is not the listed one: the only error after which the list is read again), `Disk { path, source }`, `UnsafeName(String)`).

#### `sidecar/cs-sidecar`
- **Location**: `sidecar/cs-sidecar/`
- **Build System**: Gradle 8.x + Kotlin 2.1 (JVM Target 21).
- **Compatibility Bridge**: Converts Android DEX bytecode to JVM bytecode via `dex2jar` / `plugin-runtime` and provides fake Android environment classes (`android-stubs`).
- **Kotlin Modules (`src/main/kotlin/`)**:
  - `plugin-runtime` overlay `stubs/CloudflareSolver.kt` (+ `CloudflareSolverRequests.kt`, pure: what goes along to another site) + `stubs/BrowserFetch.kt` + `stubs/PageResolve.kt` + `library` overlay `WebViewResolver.jvm.kt`, installed by `sidecar/CloudflareSetup.kt`: Cloudflare challenge detection, browser-window fallback, and `WebViewResolver` file exchange (`resolve-`/`resolveopen-`/`resolveevent-`/`resolvereply-`/`resolveresult-`; a page's own time starts at `resolveopen-`, before that it waits up to 30 s for a free window). An answer that is there but cannot be opened yet is read at the next poll (`readAnswer`). Tests: `CloudflareSolverTest.kt`, `PageResolveTest.kt`.
  - `sidecar/VideoInterception.kt`: runs `MainAPI.getVideoInterceptor(extractorLink)` (chunked streaming RPC + idle/unload sweep) and `MainAPI.extractorVerifierJob(extractorData)` (`start`/`cancel`, silencing `NotImplementedError`). Tests: `VideoInterceptionTest.kt`, `VideoInterceptionContractTest.kt`.
  - `sidecar/NewPipeSetup.kt` + `com/lagradost/cloudstream3/DownloaderTestImpl.kt`: like the official `CommonActivity.init`, startup (`installRuntime` in `SidecarMain.kt`) gives NewPipe its downloader, which the library's YouTube extractor reads through (without it every YouTube address, title trailers above all, failed with "downloader is null"). The downloader is an adapted copy of the official one built by `URLStub.buildSafeOkHttpClient` (SSRF guard, Cloudflare interceptors), reads at most 16 MiB per answer, and treats HTTP 429 as a reCaptcha like upstream. Tests: `NewPipeSetupTest` (incl. race test of its first creation).
  - `sidecar/SidecarMain.kt`: `main` keeps stdin to itself (plugins find an empty `System.in`) and reads JSON lines and hands each to `sidecar/CallRunner.kt`, which runs calls side by side and writes each reply once, whole, in the order calls finish. Exits when stdin closes (plugin threads would otherwise keep the JVM alive, holding plugin files open); on Windows the Rust transport also ends the whole `cs-sidecar.bat` -> `java.exe` process tree when it discards the sidecar.
  - `sidecar/plugindata/`: the process that hands one plugin's stored data over (`-Dcloudstream.plugin.data.only=true`; `export_plugin_data` / `import_plugin_data` / `delete_plugin_data`, loads no plugin): `OpenedSettings` (which settings files each plugin opens, noted while it runs), `SettingOwners` (whose a setting is), `SettingsTable`, `PluginFiles` (no links, no code, no caches), `DataPages` (reads a page field by field: `replyMapper` writes Kotlin classes but cannot make them). Tests: `PluginDataTest` (incl. race test), `SettingOwnersTest`.
  - `sidecar/ProviderService.kt`: Executes extension calls (`search`, `main_page`, `load`, `load_links`, `extract`).
  - Plugin assets (overlay `android-stubs` `AssetManager` / `DesktopAssetSource` / `Resources.getAssets()`, `plugin-runtime` `assets/PluginArchiveAssets.kt`): like CloudStream's PluginManager for `requiresResources`, `plugin.resources.assets` reads the `assets/` folder of the plugin's own `.cs3` (AssetSite's scraper list and scripts). Names are checked in `AssetManager` (relative, no `.`/`..`/empty parts, no `\`); the reader lives in `com.lagradost.runtime.*` (plugins cannot reference or reflect on it), opens the archive per read (no handle kept, so uninstall works on Windows) and caps each asset at 32 MiB while inflating. Wired by `scripts/patch_extension_loader.py`. Tests: `PluginArchiveAssetsTest` (`CS_TEST_ASSETSITE_CS3=<AssetSite.cs3>` adds the real plugin).
  - `android.view.Window` (overlay `android-stubs`, replaces the pinned stub and keeps its members): adds Android's `setAttributes(WindowManager.LayoutParams)` and `getAttributes()`, which plugins compiled against Android link to (ArabicSiteB). Test: `WindowStubsTest`.
  - Members example-owner-a plugins link to (overlay `android-stubs`; `android.net.Uri`, `android.os.Message`, `android.graphics.Canvas`, `android.app.Dialog` and `android.webkit.WebViewClient` are overlay copies that keep every pinned member): `Uri.getAuthority`, `Message.sendToTarget` (to its `Handler`), `PackageManager.hasSystemFeature` (always false), `WebSettings.setGeolocationEnabled`, `WebView.setDownloadListener` + `DownloadListener` (kept, never called), `WebViewClient.doUpdateVisitedHistory`, `Canvas(Bitmap)` + `Canvas.save()I` + `Canvas.drawPath`, `Dialog(Context, int)`, `Path`, `UiModeManager` (`Context.UI_MODE_SERVICE`), `LayerDrawable`, `SystemClock` (`ShadowUiTransform.VERSION = "13"`). Test: `PluginMemberStubsTest`.
  - WebView & BottomSheet stubs (overlay `android-stubs`: `android.view.MotionEvent`, `android.view.View`, `android.widget.AbsoluteLayout`, `android.webkit.{WebView,WebSettings,WebChromeClient,WebStorage}`, `androidx.fragment.app.{Fragment,DialogFragment}`, `com.google.android.material.bottomsheet.{BottomSheetBehavior,BottomSheetDialog,BottomSheetDialogFragment}`): follow the real Android/Material inheritance and lifecycle contracts (`WebView -> AbsoluteLayout -> ViewGroup -> View`, persistent `WebSettings`, `getDefaultUserAgent`, `loadUrl(String, Map)`, `getProgress`, `removeJavascriptInterface`, `WebStorage` singleton, `View.dispatchTouchEvent`/`getHandler`/`scrollBy`/`layout`/`onWindowVisibilityChanged`, `Fragment.isAdded`/`startActivity`, `DialogFragment.onDismiss`, `BottomSheetDialog` container `R.id.design_bottom_sheet` bound to `BottomSheetBehavior.from(View)`, `BottomSheetDialogFragment.onCreateDialog` returning `BottomSheetDialog`). `WebView.getWebViewClassLoader()` stays intentionally omitted because `java.lang.ClassLoader` is in `PluginSecurityPolicy.EXPLICIT_DENY`. Tests: `WebViewStubsTest`, `BottomSheetStubsTest` (incl. multi-threaded race tests), and `api-scanner` `ClassifierTest`.
  - `sidecar/ExtensionPathJail.kt`, `sidecar/NoOpPreferencesFactory.kt`, `sidecar/SidecarLog.kt`: Enforces `<data>/extensions` path jail, provides no-op `java.util.prefs` for AppContainer compatibility, and gates sidecar stderr diagnostics behind the debug-logging switch.
  - `sidecar/LinkSearches.kt`: Coordinates asynchronous streaming link searches and channel buffers.
  - Plugin settings (`docs/PLUGIN_SETTINGS.md`):
    - A plugin's own settings screens (`open_plugin_settings_ui` / `input_plugin_settings_ui` / `poll_plugin_settings_ui` / `close_plugin_settings_ui`), looking and working as in the official app: the overlay `android-stubs` holds the views with AOSP's layout rules, drawables, dialogs, and the reader of the plugin's own compiled resources (`android/content/res`: `DesktopResourceTable`, `BinaryXmlParser`, `LayoutInflater`), all on one thread (`android.os.DesktopMainThread`); `cs-sidecar` bundles Compose Multiplatform Desktop 1.11.1 + Skiko with bridges for Android-only Compose members (`ComposeView`, `LocalContext`, `AndroidView`, `BackHandler`, key events through `ComposeKeyCalls`; `Focusability.desktop.kt` replaces Compose's own, so `cs-sidecar.jar` must stay first on the class path). `sidecar/settingsui/`: `PluginSettingsUiSession` (one visit), `SettingsScreen` + `AndroidWindows` + `AndroidViewTree` (drawing through `SkiaCanvas` / `SkiaText`), `FrameEncoder` (only the part with windows, only when changed), `SettingsKeys`, `PrefChanges` (written before the visit ends), `DrawingLibrary` (unpacks Skiko's files, which Skiko cannot do in the AppContainer). Links to web pages and clipboard text need the viewer's yes; pages in a plugin's `WebView` are shown by another program (`PluginPages`, `PluginCookies`, `PageCalls`; crate `plugin_pages`). Tests: `ViewLayoutTest`, `PluginResourcesTest`, `DesktopMainThreadTest`, `PluginSettingsUiSessionTest`, `PluginSettingsUiRaceTest`, `PluginPagesTest`, `PluginCookiesTest` (race test), `DrawingLibraryTest`, `ComposeBridgeLinkageTest`.
    - Preference fallback (`plugin_settings` / `save_plugin_settings`): `PluginSettingsScan.kt` (ASM scan), `PluginSettings.kt` (runtime `PluginSettingsSchemaRegistry` + synchronous SQLite save), `PluginSettingsHost.kt`. Tests: `PluginSettingsTest` (`CS_TEST_HOMEMEDIA_JAR=<HomeMedia_10-jvm.jar>` adds the real plugin).
  - `sidecar/AddedRepositories.kt`, `plugins/Repository.kt`, `plugins/RepositoryManager.kt`, `ui/settings/extensions/RepositoryData.kt`: Buffers repositories discovered/added dynamically by extensions.
  - `CloudStreamApp.kt`, `AcraApplication.kt`, `utils/DataStore.kt`, `utils/DataStoreHelper.kt`: Official `app/` persistence surface copied & adapted into `cs-sidecar` (replacing vendored `desktop-app` stubs and no-op `AcraApplication`), unified onto `DesktopSharedPreferences` / `DesktopDataStore` with folder/path isolation, `PreferenceDelegate`, `UserPreferenceDelegate`, `Editor`, `DataStoreHelper` models (`PosDur`, `LibrarySearchResponse`, `SubscribedData`, `BookmarkedData`, `FavoritesData`, `ResumeWatchingResult`), and safe no-op `openBrowser`. Test: `DataStoreCompatTest`.
  - `utils/{SyncUtil, SnackbarHelper, UIHelper, AppContextUtils}.kt` and `sidecar/overlay/android-stubs/.../{CommonActivity, MainActivity, ui/settings/Globals, utils/TextUtil}.kt`: Official `app/` UI/context helper APIs copied & adapted for headless desktop execution. `CommonActivity` adds all 6 `showToast` overloads (a message over the open settings, and `Log`; never stdout), screen metrics, `FocusDirection`, and events; `MainActivity` adds `lastError` and `deleteFileOnExit`; `TextUtil` adds recursive `UiText` formatting and `TextView.setText`/`setTextHtml`; `SyncUtil` routes lookups through guarded `app.get`; `UIHelper` and `SnackbarHelper` disable clipboard/intent side effects. Test: `AppUtilsAndUiHelpersCompatTest`.
  - `ui/settings/extensions/RepositoryData.kt`, `plugins/{Repository, RepositoryManager, PluginManager}.kt`, and `sidecar/overlay/plugin-runtime/.../{actions/{VideoClickAction, VideoClickActionHolder}, ui/result/ResultEpisode, ui/player/SubtitleOrigin}.kt`: Official `app/` repository, plugin-metadata, and video-action APIs copied & adapted for desktop. `RepositoryData` adds the 4th `description` field + `REPOSITORIES_KEY`; `Repository.kt` adds `SitePlugin` and `PluginWrapper`; `RepositoryManager` keeps read-only manifest queries (`parseRepoUrl`, `parseRepository`, `getRepoPlugins`) and `AddedRepositories` handoff while disabling direct plugin downloads/deletions; `PluginManager` moves from `android-stubs` into `cs-sidecar` with `ConcurrentHashMap` plugin maps and safe in-memory `unloadPlugin` (no `PathClassLoader` or filesystem deletion); `VideoClickAction`/`VideoClickActionHolder` align `name: UiText`, `sourceTypes`, `shouldShow`, `runAction`, thread-safe `atomicListOf`, and safe no-op `launch`/`launchResult`. Test: `RepositoryAndActionsCompatTest`.
  - `syncproviders/` (`AuthAPI.kt`, `SyncAPI.kt`, `AuthRepo.kt`, `SyncRepo.kt`, `SubtitleAPI.kt`, `SubtitleRepo.kt`, `AccountManager.kt`, and `providers/{AniListApi, MALApi, SimklApi, KitsuApi, OpenSubtitlesApi, Subdl, SubSource, Addic7ed, LocalList}.kt`) plus `subtitles/{AbstractSubtitleEntities, AbstractSubProvider}.kt`, `ui/library/ListSorting.kt`, `ui/player/SubtitleOrigin.kt`, and `sidecar/overlay/android-stubs/.../ui/WatchType.kt`: Official `app/` sync, account, and subtitle provider surfaces copied & adapted into `cs-sidecar` (replacing the earlier `SyncStubs.kt` and mismatched `MalApi.kt`). `AuthRepo.openOAuth2Page()` always returns `false` (no desktop browser launch); `SubtitleResource` enforces a 32 MiB size cap, 64-entry cap, cache-dir containment, and zip-slip rejection; `AccountManager`, `Kitsu.cache`, `MALApi`, `SimklApi`, and `OpenSubtitlesApi` use thread-safe collections / `@Volatile`. Test: `SyncProvidersCompatTest`.
  - `network/CloudflareKiller.kt`, `network/DdosGuardKiller.kt`, `network/RequestsHelper.kt`: Official `app/` network helpers copied & adapted into `cs-sidecar`. `CloudflareKiller` exposes `TAG`, `$stable`, thread-safe `savedCookies` (`ConcurrentHashMap`), `parseCookieMap`, and `getCookieHeaders(url)` backed by `CloudflareSolver`. `DdosGuardKiller` routes bypasses through the guarded `app` client with `URLStub` validation, bypass-path sanitization, response closing before retry, and thread-safe `savedCookiesMap`. `RequestsHelper` exposes `Requests.initClient`, `buildDefaultClient`, and `getHeaders`, always routing through `URLStub.buildSafeOkHttpClient` (never disabling TLS verification or DoH-bypassing `GuardedResolver`). Tests: `CloudflareKillerTest`, `DdosGuardKillerTest`, `RequestsHelperTest`.
  - `syncproviders/`: Stubs for CloudStream account and sync providers (`AccountManager`, `SyncStubs`, `SimklApi`, `providers/AniListApi` (no account; keeps the official nested data classes `Title`, `CoverImage`, `MediaTitle`, `MediaCoverImage`, `Recommendation*`, `RecommendedMedia`, `SeasonNextAiringEpisode`, `LikePageInfo`, with the Compose `$stable` field where the official build has it, which MultiSource, TorrentSite and AnimeSiteA parse AniList answers into), `providers/MalApi`, `providers/OpenSubtitlesApi` (the official companion's constants and `headers` only, which plugins such as ArabicSiteC send)).
- **Tests (`src/test/kotlin/`)**:
  - `sidecar/LinkSearchesTest.kt`, `sidecar/ExtensionCompatibilityTest.kt`, `stubs/CloudflareSolverTest.kt`.
  - Plugin runtime (`sidecar/overlay/plugin-runtime/src/test/`, run with the pinned reference tests it does not replace): sandbox member policy (`GuardedMemberPolicyTest`, `GuardedMemberVerifierTest`, `GuardedCallRewriteTest`, `KotlinReflectionPolicyTest`, `KotlinReflectionSandboxTest` (made-up plugins in `testsupport/reflection`: every way that must be refused, and the ordinary uses that must work), `ReflectionBytecodeTest`, method handles (`HandleBridgesTest`), the guards inside libraries (`library/ScriptGuardTest`, `JsonGuardTest`, `ConnectionGuardTest`, `LibraryPackerTest` with the proof at start; the real program: `sidecar/GuardedSidecarTest`), files and objects made by name (`security/FileRulesTest`, `JdkSurfaceTest`, both held against the running JDK), `SerializationStreamSandboxTest`, `stubs/IpLiteralTest`, `stubs/InetAddressStubTest` incl. `GuardedResolverTest`, `stubs/SafeHttpURLConnectionTest`), Android stub contracts (`stubs/WebViewStubsTest`, `stubs/BottomSheetStubsTest`), `ShadowUiTransformTest`, and `SafePluginClassLoaderTest` (overlay copy: `Executors` is allowed and routed to `ExecutorsStub`). `CS_TEST_ASSETSITE_JAR=<AssetSite-jvm.jar>` adds a check on the real plugin.
- **Build Script**: `scripts/setup_sidecar.ps1` clones the pinned reference client into `C:\cs3d\repo`, compiles the distribution and packs it (`scripts/sidecar_runtime.py pack`; an unpacked one takes trusted plugins only).

#### `sidecar/api-scanner` (development tool, not shipped)
- **Location**: `sidecar/api-scanner/` (Gradle module installed next to `cs-sidecar` by `scripts/prepare_sidecar_repo.sh` / `setup_sidecar.ps1`; tests run in `test_sidecar.ps1`).
- **Responsibility**: Static scan of `.cs3` files for Android / CloudStream API members the desktop runtime does not provide, before a viewer hits them. Each plugin is converted with the runtime's own `DexConverter`; every reference to `android/`, `androidx/`, `com/google/android/`, `dalvik/` or `com/lagradost/` classes (members named on a plugin class are followed up its superclasses) is classified against the whole sidecar classpath through `ApiResolver` (plugin-runtime overlay): `RESOLVED`, `MISSING_MEMBER` (exact JVM linkage fails: `NoSuchMethodError`/`NoSuchFieldError`, e.g. a stub method with the wrong return type), `GHOST_CLASS` (class absent, plugins get an empty ghost), `NEUTRALISED` (unresolved UI call the transformer silently replaces), `BROKEN_STUB` (members cannot be listed); plus `PluginSecurityVerifier.collectFindings` refusals after the transformer. Output `api_gaps.json` (schema `version: 1`) and `api_gaps.md`, gaps ranked by how many plugins need them. Proven on real data: with the pre-assets stubs it reports AssetSite's `Resources.getAssets()` as a missing member.
- **Run**: `api-scanner --out <dir> [--workers N] [--identities ids.json] <files or folders>` (normally through `tools/extension_recorder --mode scan`).

#### `crates/stream_proxy`
- **Location**: `crates/stream_proxy/`
- **Dependencies**: `quick-xml = "=0.41.0"`, `thiserror`, `tracing`, `ureq = "3"` (nothing internal; std sockets and threads for the server).
- **Responsibility**: A local HTTP proxy (`http://127.0.0.1:<port>/s/<token>/<id>.<ext>` and `/s/<token>/t/<id>/<path>` for DASH templates) that the player opens for HLS streams, header-bearing progressive/audio groups, and intercepted streams (including intercepted DASH manifests via `ManifestHint::Dash` + per-session `StreamSpec::upstream`). It fetches every manifest, segment and key with the provider's headers and referer (or custom `Upstream` such as `app_shell::InterceptedUpstream`), follows redirects, asks again without `Range` where a host refuses it (400/403/405/416), resolves relative addresses like the player would (RFC 3986, `resolve_reference.rs`), and rewrites HLS (`hls_rewrite.rs`) and DASH MPD (`dash_rewrite.rs`, `dash_template.rs`) manifests so every address points back at itself without leaking origin URLs.
- **Why it exists (verified with the real libmpv)**: libmpv sends `Range: bytes=0-` on **every** request, playlists included. A host that refuses ranges cannot be played directly; through the proxy it plays (`app_shell/src/stream_proxy_live_tests.rs`). It is *not* needed for headers on every piece (mpv already sends them) or for disguised segment names (libmpv accepts them): measure before assuming a benefit.
- **API**: `StreamProxy::start(ProxyConfig)`, `open(&StreamSpec) -> proxied address`, `close()`, `shutdown()`, `port()`.
- **Behaviour worth knowing**: a playlist is always read whole from its host and the player's range is answered over the *rewritten* text (`playlist_response.rs`, `byte_range.rs`); an address labelled HLS that is a plain file is passed on as it is, ranges included; at most two stream groups are served (the newest and the one it replaced, `session_registry.rs`, so a source switch never cuts the stream the player is still reading; a group is a video and the separate audio files opened with it by `open_group`, each fetched with only its own headers, replaced and revoked together); `http`/`https` upstream only, other schemes in a playlist fail it; cookies and credentials go only to the host the stream started on (`header_policy.rs`); loopback only, random per-stream token, `Host` check, at most 64 connections (`connection_gate.rs`). A lost connection is waited out (`patience.rs`): once a stream has played, a request that got no answer is asked again after 0.25, 0.5, 1, 2, 2... s for 30 s from the loss, and an answer that broke off is completed from where it stopped (`resumed_body.rs`); before each new try the host is asked for a byte of something it gave before, and a piece that fails for 3 s while the host answers that is given up alone, so the player skips it; an answer of the host, an error too, is passed on at once, and closing or replacing the stream ends every wait.
- **Not here**: DASH to HLS and CENC decryption (HLS AES-128 needs nothing: the player decrypts, the proxy only carries the key request).
- **Verified with real providers** (Nov 15, dev build): two HLS hosts, `i-cdn-0.geffe448mik.com` (1080p) and `img1.fcxmb.com` ("Castle Auto"), played through it with hardware decoding; 47-60 requests each, hosts answered 200/206, no proxy warnings or errors, short seeks (+-5 s, served from the player's own cache). **Not verified**: a long seek outside the buffer, a host that refuses `Range` (only the fake origin and the real libmpv test with a local origin did), live HLS (a stream registering more than 20 000 addresses, about 11 hours, would fail), DASH. On `img1.fcxmb.com` mpv logged "Could not find codec parameters for stream 5/6 (Audio: aac)... unspecified sample rate" at load; whether that also happens with the proxy switched off was not compared.
- **Tests**: `cargo test -p stream_proxy` (T1 rules, T2 with a fake origin on real sockets, race tests for sessions, the gate and shutdown). Real libmpv: `CS_LIBMPV_PATH=... CS_TEST_TS_SEGMENT=<any .ts> cargo test -p app_shell --lib -- --ignored hls`.

#### `spikes/wasmtime_host`
- **Location**: `spikes/wasmtime_host/`
- **Status**: Feasibility spike testing Kotlin/Wasm GC compilation running in Wasmtime 50.0.1. Retained as reference for future pure-native WASM extension runtime.

---

#### `crates/cloudflare_bridge` and `crates/cloudflare_window`
- **Principle**: state is keyed by owner — clearance, permission, declines, active check, and browser document belong to an **origin** (scheme, host, port); a request id is only a waiter.
- **Sidecar** (`CloudflareSolver.kt`, `CloudflareExchangeFormat.kt`): origin-keyed clearances/locks/declines; `clearanceScope` attaches cookies only to the matching origin; `transport=browser` marks browser-only; refused *saved* passes send `rejected=<id>` once per origin without marking the origin browser-only. A challenge counts for the origin that **answered**: OkHttp follows redirects by itself, so a site that moved can answer the retried request with the check of its new address; the old pass is then left alone and the check goes on for the new origin, without the credentials the plugin set for the old one, at most `MAX_REDIRECTS` sites further (`CloudflareAfterRedirectTest`). A plugin's own request time limit (OkHttp call timeout; a common plugin helper uses 10 s) is paused while the solver waits for a check (`outsideCallLimit` around `solve`) and restarts in full for the retry: the check may wait for the viewer and the plugin never asked for it, so a slow check no longer cancels the request; an already timed-out request is not revived (no check asked) and a cancel still fails it, at once: a cancelled request stops waiting for the viewer and withdraws its check file, so the app takes the prompt down instead of asking to verify a site for a stopped link search (`CloudflareCallTimeoutTest`). A retry that fails because its call was cancelled is logged at info, not as a warning.
- **Saved passes** (`saved_pass`, `pass_scope`, `pass_book`, `disk_pass_book`, `pass_file`, `pass_policy`, `reask_guard`, `watch_passes`): passes persist in `<data>/cloudflare_passes` (beside `<data>/sidecar`, outside plugin Landlock/AppContainer sandboxes) as versioned JSON per cookie scope, atomic temp+rename, coordinated via `.lock` (`ensure_lock_file`, exclusive lock on writes and writable reads to prevent Windows NTFS `DELETE_PENDING` read errors and writer starvation, shared lock fallback on read-only lock files; books of one process first queue per folder in `folder_gate::FolderGate`, first come first served, because polling the file lock is unfair and starved readers into its 2 s timeout). `CookieValue` redacts values in `Debug`; malformed status lines log only the verb.
- **Bridge & tests** (`cloudflare_bridge`, no GUI): file exchange (`request-`/`result-`, `fetch-`/`fetchresult-`, `resolve-`/`resolveevent-`/`resolvereply-`/`resolveresult-`), `AllowedHosts`, `PromptOwners`, `helper_idle`, `playback_gate` / `watch_playback` (Layer 4 Playback Quiet Mode: saved passes still answer in 0 s, hidden background checks defer with non-remembered `Waiting`, hidden resolves finish empty without `ResolveRuntimeMissing`, visible interactive checks are preserved, and `park_helper_if_idle` stops `cloudstream-verify` 5 s after entering playback — even on `HelperIdle::Never` — while Refresh Sources / Next Episode / player exit immediately restore full WebView access), `VerifyHelper`, `watch_resolves`, and `spawn_watcher` (started by `app_shell::start_cloudflare_watch`). Cross-platform `fake_verify_helper` (`test-support` feature) drives `t2_saved_passes`, `t2_watch`, and `t2_resolve` on both Windows and Linux; `t4_windows_saved_passes` and `t4_windows_webview_resolver` (`#[ignore]`) exercise live Windows WebView2 end-to-end.
- **Window** (`cloudstream-verify`, tao + direct WebKitGTK 4.1 on Linux / WebView2 on Windows): one window per origin (`waiters.rs`, `verification.rs`; a non-challenge 403/429/503 counts as the site's answer only with a data body such as JSON, since Cloudflare's own block pages are HTML: `MainResponse::site_answered`). Cookie readers: `webkit_cookies.rs` (Linux), `webview2_cookies.rs` (Windows), shared validation in `browser_cookies.rs`. `context_reaper.rs` releases idle/excess passed windows (`--max-windows`); `context_slimming.rs` shrinks quiet windows after 3 s, or 10 s where the sidecar fetches through them (Linux replaces the heavy view with a tiny same-origin stub pooled in one shared `WebKitWebProcess` via `related_view`; Windows navigates to `/robots.txt`, runs an empty page in its place and sets WebView2's low memory level). Both platforms share **one** browser context across verification and hidden `WebViewResolver` windows (`webview2_environment.rs` on Windows with private named profiles; `webkit_environment.rs` on Linux with `is_ephemeral(true)` views, `CacheModel::DocumentViewer`, BFCache off, per-use `webview_memory::webkit_page_settings`, and zero disk folders under `--resolve-profiles`) and run with GPU off by default (`CS_VERIFY_GPU=on` or `CS_WEBVIEW2_GPU=on` turns it back on; Windows `GPU_OFF_SWITCHES`, Linux `HardwareAccelerationPolicy::Never` + `WEBKIT_DISABLE_DMABUF_RENDERER=1` + `GDK_GL=disable`). Measured with `scripts/measure_verify_window.py` (Windows Win32 perf counters / Linux `/proc` via `memwatch.py`, see `docs/MEMORY.md` H5–H14; `CS_WEBVIEW2_EXTRA_ARGS` adds Windows switches to measure). Native check script: `scripts/check_verify_window.py`.
- **UI**: `ui_slint::cloudflare_prompts::PromptQueue` shows one check at a time ("+N more"): the one on the card, then permission prompts, checks that wait for the viewer, failures. A check that runs out of sight is not announced. The banner is for the pages: in the player it is never drawn (its button counts what waits, key V), and failures from before or during a video are dropped (`forget_failures`).
- **The check card** (`cloudflare_bridge::CardPlacement`, `cloudflare_window::card_desk`, `ui_slint::{check_card_layout, bridge::check_card}`): **a check's page is left alone**: no script of ours, no listener, no scrolling and no loading again unless the viewer asks (sites refused every check whose page had our script and took the others, on the card and out of sight; `cloudflare_window/tests/check_pages_are_left_alone.rs` and `check_verify_card.py` fail when one is back). On Windows the check's borderless window (owned by the app's window, never taking the keyboard) is open outside every screen for its first pages, which go on by themselves for about 10 s as a rule, two checks at once (`check_course`: `CheckCourse`, `MAX_UNSEEN`), also while the card is closed for a video or a dialog. It is for the viewer, and its pages lie inside the frame Slint draws (`check_stage`, `window_place`), from the first of these on: the site asks once more after a pass that came during the check, a page stays for 8 s, the check has run for 30 s, or the viewer asks to see it. A page starts only in its place and visible: the response is held until then (`webview2_protocol.rs`, `SiteWindow::let_in`), WebView2 is told of every move (`BrowserView::moved`), and a page for the viewer that nobody sees (card closed, app minimised) is told so and paused (`SiteWindow::rest_or_wake`). Presses, new documents and passes are known from outside the page (`viewer_need`; passes through DevTools, partitioned ones too: `webview2_cookies`). After a press the card stays with its site until that has answered, at most 10 s (`ANSWER_TIME`, `ui_slint::prompt_phase`); after 20 s without a press or a new page the card offers "Load again" (`stands-still` / `load-again`), and nothing loads a page again by itself. Linux: a small ordinary window, shown at once. Statuses: `checking` (out of sight, or the site works on an answer), `needs-input`, `shown`, `stands-still`. A skipped or failed site is left alone 5 min, one that refused three answers (pages with a press in them; two pages come before the box) 30 min (`CHECK_REFUSED`, no Try again), at most 10 sites wait. A check that is under way outlives its search, but asks the viewer only while something still waits for the site; its late pass (`Passed { too_late }`) fetches the playing video's sources again (at most twice per video), repeats a search that missed a provider (once), or reloads an empty Home. Quiet Mode starts only once every source was looked for; until then the player shows "2 sources need a check". Pages are asked for in dark (`prefer_dark`). One "site check finished" log line per check, with the reason of a failure; the detailed log tells each check by its id (`check_story`, `page_notes`: no address, cookie or answer in it; nothing is listened to while it is off). Regression scripts (Windows): `scripts/check_verify_card.py <helper>`, `scripts/check_verify_log.py <helper>`.
- **WebView2 on Windows**: `cloudstream-verify.exe` imports `WebView2Loader.dll` dynamically (the `windows-webview` bindings link it even on MSVC); the release ships it beside the exe (`scripts/build_release.ps1`, pinned NuGet `Microsoft.Web.WebView2`). The Microsoft Edge WebView2 **Runtime** is not shipped: `crates/webview_runtime` finds it and installs it (below). When it is missing, the helper's failure reason says so (`cloudflare_window::runtime_errors::missing_runtime_reason`, HRESULT `0x80070002`).

#### `crates/plugin_pages`
- **Location**: `crates/plugin_pages/` (leaf crate, `#![forbid(unsafe_code)]`)
- **Dependencies**: `core_model`, `serde`, `serde_json`, `tracing`
- **Responsibility**: web pages in a plugin's own settings, mostly to sign in to a site. `PageBrowser` starts `cloudstream-verify --pages` (WebView2 inside the app's window, Windows only) when the plugin needs it, brings it `PageOrder`s (the plugin's `core_model::PageCommand`s, and where the app shows a page: `PagePlace`) and hands back `PageEvent`s; letting go of it closes every page. `PageProgram` gives every plugin a browser profile of its own under `<data>/plugin_browser` (`forget` deletes it when the plugin is removed). Race test: `page_browser_tests.rs`.
- **Way of a page**: overlay `android/webkit/*` -> `sidecar/settingsui/{PluginPages,PluginCookies,PageCalls,PlacedTrees}.kt` -> `SettingsUiUpdate.pages` / `page_view` -> `ui_slint::settings_ui_worker` (`browse`, `page_events`) -> this crate -> `cloudflare_window/src/pages/`. The app draws the bar with the browser's address above the page (`bridge/plugin_settings_pages.rs`, `settings_ui_place::page_parts`). Contracts between the two languages: `contract/plugin_page_{orders,events}.json`. See `docs/PLUGIN_SETTINGS.md`.

#### `crates/webview_runtime`
- **Location**: `crates/webview_runtime/` (leaf crate, `#![forbid(unsafe_code)]`)
- **Dependencies**: `thiserror`, `tracing`, `ureq = "3"`; Windows: `windows-registry = "=0.6.1"` (Microsoft's safe registry API; winsafe 0.0.19 cannot read `pv`, which EdgeUpdate writes without a terminating NUL)
- **Responsibility**: whether the WebView2 runtime is installed, and installing it with Microsoft's own Evergreen bootstrapper. Pure rules: `judge(&RuntimeFacts) -> RuntimeStatus { NotNeeded, Unsupported, Missing, Installed { version } }` (registry `pv` under `EdgeUpdate\Clients\{F3017226-…}` machine 32/64-bit and per-user, `0.0.0.0` = absent; `CurrentMajorVersionNumber` < 10 or absent and no runtime = `Unsupported`); `is_allowed_setup_address` (HTTPS, port 443, `microsoft.com` or a subdomain, checked on every redirect hop by `UreqSetupFetcher`, which also caps the size at 16 MiB and checks the cancel flag per chunk); `judge_signature` (Authenticode `Valid` and `O=Microsoft Corporation` as a whole field); `outcome` (the registry after the setup decides success, not its exit code); `InstallPhase` + `ProgressThrottle` for the dialog.
- **Seams**: `RuntimeProbe`, `SetupFetcher`, `SignatureVerifier`, `SetupRunner`; Windows glue in `src/windows/` (`RegistryProbe`, `PowerShellSignature` = System32 Windows PowerShell `Get-AuthenticodeSignature` with the path in an environment variable, `BootstrapperRunner` = `/silent /install` per-user, 15 min cap), excluded from cargo-mutants and covered by `#[ignore]` T4 tests. `platform_probe()` / `platform_installer()` pick them (none off Windows).
- **Concurrency**: `StatusBoard` (generation tickets under one lock: a slow launch probe cannot overwrite the probe after an install), `InstallGate` (single flight), `CancelFlag` (honoured until the setup runs). `RuntimeInstaller::install` downloads into `<data>/webview2-setup/<pid>-<nanos>/` (`AttemptFolder`, removed on every path). Race tests: `status_board_tests.rs`, `install_gate_tests.rs`, `runtime_installer_tests.rs`.
- **Product wiring**: `app_shell::build_webview` (`webview_wiring.rs`) → `ui_slint::AppExtras::webview` (`WebViewParts`). `CS_WEBVIEW2_PROBE=missing|unsupported|installed` pretends a status. Logs go to the Cloudflare debug file.
- **UI** (`ui_slint`): the registry is read in the background on **every launch** (`bridge/webview_dialog.rs::start_webview_probe`); once Home is up (`mark_home_arrived`) and the runtime is `Missing`/`Unsupported`, the `WebViewDialog` modal (`ui/webview_dialog.slint`) opens: Install / Not now (Windows 8/8.1: explanation and Close only). Closing it is not remembered: the next launch asks again. Install shows download %, signature check and the running setup (Close is off while Microsoft's setup runs); afterwards the registry is read again and no restart is needed. By itself it never opens over a video. The same dialog opens once per run when a Cloudflare check fails on a page while the runtime is missing, and from Settings > Site checks ("Microsoft Edge WebView2" row). Texts and the "open by itself" rule are pure: `src/webview_prompt.rs`. The install worker opens the gate before the UI hears the end (race test `bridge/webview_dialog_tests.rs`).

#### `crates/video_layer`
- **Location**: `crates/video_layer/` (concrete OS leaf crate, Windows only; wired only in `app_shell`; README)
- **Dependencies**: `player_api`, `tracing`; Windows: `glutin` (the changed copy in `vendor/`), `windows = "0.62"` (the version Slint uses)
- **Responsibility**: *direct video*: the window is drawn by ANGLE (`libEGL.dll` + `libGLESv2.dll` next to the program) with an alpha channel, and Windows composes it over a surface mpv presents on itself, so a picture goes from the decoder to the screen without a copy, without redrawing the window, and without waiting for a busy interface. `draw_window_with_angle(folder, programs)` (before the window is made), `direct_video_host()` (`windows_layer.rs`, DirectComposition), `pc_decoders()` (what the graphics card decodes, asked once from Direct3D 11; `None` off Windows).
- **Fallbacks**, each tried in the running app: ANGLE files missing or not starting → the driver's OpenGL draws the window; no surface → the video is a texture in the window (`mpv_gl_output.rs`); no OpenGL → pictures in memory. Giving up works in the middle of a video.
- **Kept programs** (`program_cache.rs`, `windows_program_store.rs`): ANGLE's compiled programs live in `<data>/cache/window_programs.bin` (checksummed, at most 8 MiB, unused ones leave it, written by one thread 2 s after the last new one); without them every start is 350 ms slower. mpv's own are in `<data>/cache/player_programs` (`PlayerOptions::program_cache`).
- **UI**: `ui_slint::bridge::{app_window, direct_video}`, global `DirectVideo.shown` (`ui/direct_video.slint`: the window's background is see-through only while a video is shown behind it).
- **`vendor/`** holds changed copies of outside crates (`vendor/README.md`); not covered by the file-length check.

#### `crates/display_awake`
- **Location**: `crates/display_awake/` (concrete OS leaf crate; wired only in `app_shell`)
- **Dependencies**: `tracing`; Windows: `windows-sys = "=0.61.2"` (`Win32_System_Power`); Linux: `zbus = "=5.19.2"` (`async-io`, `blocking-api`), `x11rb = "=0.13.2"` (`screensaver`)
- **Responsibility**: Prevents OS display dimming, blanking, screensaver activation, and idle sleep while embedded video playback is active (`vo=libmpv` has no native window). Runs all OS calls on a single dedicated coalescing background worker thread (`worker.rs`) so D-Bus/X11 IPC never blocks the Slint UI thread and Win32 `SetThreadExecutionState` keeps strict thread affinity.
- **Backends**: Windows calls `SetThreadExecutionState(ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED)` (localized `#[allow(unsafe_code)]` in `windows_backend.rs`); Linux uses 100% safe D-Bus (`org.freedesktop.ScreenSaver` -> `org.gnome.SessionManager` -> `org.freedesktop.portal.Inhibit`, plus `org.freedesktop.PowerManagement.Inhibit` -> `org.freedesktop.login1`) with an `x11rb` MIT-SCREEN-SAVER fallback when no D-Bus display inhibitor is available.
- **UI & Wiring**: Pure policy in `ui_slint::keep_awake_policy` (active while `player_open` and `Playing`/`Loading`; released immediately on `Paused`/`Ended`/`Failed`/`Idle`, `exit_player`, closed-player ticks, and app exit), driven by `ui_slint::bridge::keep_awake_sync` through `AppExtras::keep_awake` injected in `app_shell/src/main.rs`. Logs route to `player-logs.jsonl`.

### Chunk 4: Video Player Engine (libmpv)

#### `crates/player_mpv`
- **Location**: `crates/player_mpv/`
- **Dependencies**: `core_model` (`redact_url` for the log), `player_api`, `libloading = "0.8"`, `tracing`
- **Unsafe Scope**: Confined strictly to the libmpv FFI modules (`src/mpv_api.rs`, `src/mpv_api/properties.rs`, `src/mpv_log.rs`, `src/mpv_render_api.rs`, `src/mpv_render_api/gl.rs`, `src/mpv_gl_output.rs`, `src/com_surface.rs`) with `// SAFETY:` justifications. `gl.rs` and `mpv_gl_output.rs` are the zero-copy video path (mpv draws into a GL texture of the app's context; `player_api::GlVideoTarget`).
- **Dynamic Locator (`libmpv_locator.rs`)**: Candidates in order: `CS_LIBMPV_PATH` (if the file exists), the directory of `current_exe()`, `current_dir()`, then (Linux/macOS) the bare names for the system loader. `MpvPlayer::auto_detect` tries each until one loads; `locate_libmpv()` returns the first. Looks for `libmpv-2.dll` / `mpv-2.dll` on Windows. When nothing is found the error lists every path searched.
- **Player Configuration (`player_configuration.rs`)**:
  - `PlayerOptions`: `headless: bool` (`vo=null, ao=null`), `embedded: bool` (`vo=libmpv`), `wid: Option<i64>` (`vo=gpu, hwdec=auto-safe`).
  - Sets common options: `idle=yes`, `keep-open=no`, `osc=no`, `input-default-bindings=no`, `hwdec=auto-copy-safe` (embedded/canvas overrides to `auto-safe` to avoid a second copy surface), `ytdl=no`, `alang=eng,en`, `force-seekable=yes` (progressive HTTP streams often omit a size; without it seek-bar jumps fail while short arrow seeks still work from cache).
  - Debugging: setting `CS_MPV_LOG` passes `terminal=yes` and `msg-level=all=v` for native mpv console diagnostics and keeps the mpv event-log level forwarded into `player-logs.jsonl` at `"v"`. The Settings debug-logging switch also raises the mpv event-log level (`VideoPlayer::set_verbose_log(true)`) into `player-logs.jsonl` without enabling `terminal=yes`.
- **Rendering Modes**:
  1. *Embedded Software Renderer*: Uses libmpv's render API (`vo=libmpv`) to blit frames into an RGBA memory buffer (`VideoFrame`). Enables frontend canvas/glass overlay.
  2. *Window Attachment (`vo=gpu`)*: Attaches directly to a native window handle (`wid: Option<i64>`).
  3. *Headless*: Plays audio/timing without video output for T4 automated integration testing.
  4. *Texture (`gl_output`)*: mpv draws into a texture of the window's OpenGL context.
  5. *Direct (`direct_output`, Windows, the default there)*: mpv presents on a surface of its own (`d3d11-output-mode=composition`), handed to the window through `player_api::DirectVideoTarget` (`direct_output.rs`; `video_outputs.rs` picks the output, `load_gate.rs` holds a stream back until the surface is ready). `vo=gpu-next`: `gpu` turns strong HDR colours (red to crimson), as the embedded outputs do with the shipped libmpv 0.41. Test: `tests/t4_direct_output.rs`. `CS_VIDEO_RENDERER=texture` uses 4 instead. There is no setting: every start tries the graphics card, and a way that fails is left out until the app closes (`UiServices::{gl_video, direct_video}`, in memory only; the player turns `PlayerOptions::direct_output`, the shared switch, off itself).
- **Track & Subtitle Management**:
  - `preferred_audio.rs`: Automatically activates audio tracks matching ISO language preference (`AudioChoice::Switch { id }`).
  - `preferred_subtitles.rs`: Selects preferred subtitle languages once streams load without overriding manual user track picks, guarded by stream generation counters (`chosen_for`, `changed_by_viewer_for`).
  - Seeking per stream: `PlaybackRequest.seeking` is written as `force-seekable` before each `loadfile` (`mpv_option_format.rs`); `PlaybackStatus.downloaded` comes from `demuxer-cache-state` (`cached_ranges.rs`). Real libmpv with a local host that ignores ranges: `tests/t4_from_start_stream.rs` (`CS_FROM_START_VIDEO`). In the Slint product, `ui_slint::from_start_plan` (catch up within 5 min, else start over; jumps only inside `downloaded`), `bridge/start_over_confirm.rs` (asks before a switch would start over), `bridge/seek_source_preference.rs` (the setting and the title-page notice that opens it).
  - Buffering: `PlaybackStatus.buffered_ms` / `is_buffering` / `buffer_percent` come from mpv's `paused-for-cache`, `cache-buffering-state` and `demuxer-cache-duration`; `StatusTracker` clears them when the stream ends or restarts. In the Slint product, `ui_slint::feedback_text` / `ui/player.slint` show the waiting/buffering pill and `ui_slint::seek_bar` (`bridge/player_timeline.rs`) drives the buffered stretch on the timeline.
  - `cache_limits.rs`: `set_cache_limits` (`player_api::CacheLimits`: bytes ahead / behind, `demuxer-max-bytes` / `demuxer-max-back-bytes`, changeable while a stream is loaded) and per-stream read-ahead time (`apply_read_ahead`: 60/30 s for HLS/DASH against HTTP 429, 10 h for plain files). Real libmpv (`cache_limit_live_tests.rs`, `CS_CACHE_VIDEO`): a lowered behind limit trims at once; a lowered ahead limit keeps what was read; a raised one fills once playback goes on.
  - `pending_subtitles.rs`: Queues subtitle tracks arriving asynchronously while mpv is initializing (generation-tagged `pending_files::PendingFiles`).
  - Separate audio (`ExtractorLink.audioTracks` → `PlaybackRequest.audio_files`): `pending_audio.rs` queues them for the stream generation `play` creates; on that stream's `FileLoaded` `audio_attacher.rs` runs `audio-add <url> select|auto "Audio N"` on a background thread (the first file is selected only when the stream has no audio track of its own, read at `FileLoaded`; otherwise every file is `auto` and the stream keeps its audio, as the official player), stopping when another stream starts. Each file needs only its own headers, so `app_shell::stream_proxy_router` sends the video and its audio files through `stream_proxy::open_group` when any of them has headers (even with the proxy switch off; DASH excluded); without the proxy, audio files that need headers are left out with a warning and a `PlayerNotice` (the router's `take_notices`, forwarded by `RoutedPlayer` / `DeferredPlayer`; the newest stream's notice replaces one not yet taken, race tests in `app_shell/src/stream_proxy_router_notice_tests.rs`), which the player screen shows once in its feedback pop-up ("2 audio tracks could not be added", `ui_slint::feedback_text::notice_feedback`, polled in `bridge/player_polling.rs`). Real libmpv: `tests/t4_separate_audio.rs`.
  - A stream that broke off: libmpv reports the usual end; `status_tracker.rs` keeps its length known until then and `PlaybackRequest.is_reopened` puts the viewer's tracks and pause back (`kept_tracks.rs`, `track_keeping.rs`, race tests). `log_burst.rs` limits mpv's warnings to 20 per 10 s.
  - Keeping up: `playback_health.rs` (pure) reads mpv's dropped-frame counters once a second. A stream that loses a tenth of its pictures over 10 s of playing, or 15 % in each of 4 seconds in a row, does not keep up: with hardware decoding its pictures are first drawn at 1/1.5 of the window's size and enlarged by the system (`playback_relief.rs` decides, pure; `picture_size.rs` holds the size, race test; `DirectVideoTarget::enlargement` → `DirectVideoHost::enlarge`; the full size is tried again after 5, 10, 20... min). If that does not help, or the processor decodes, `PlayerNotice::CannotKeepUp` is raised once (`stream_notice.rs`), and `ui_slint::smoother_source` + `bridge/smoother_switch.rs` offer "Switch to a smoother source" (key B, `ui/smoother_source.slint`) when one is known; nothing switches by itself. While the processor decodes, `late_pictures.rs` (pure; carried out by `health_watch.rs`) shows slightly late pictures instead of dropping them (mpv `framedrop`), until the sound is 0.15 s ahead. Each stream leaves one `playback health` line in the log (first picture, dropped, late), each visit to the player one `interface pauses` line.
  - Diagnostics: `diagnostics_timer.rs` (fires once per loaded stream after 30 s, injected clock) and `playback_diagnostics.rs` (reads `hwdec-current`, `video-codec`, `container-fps`, `estimated-vf-fps`, `video-params/w|h`, `current-vo`; one `info` line, a `warn` for software decoding) are driven from `event_worker.rs`. `hwdec_problem.rs` classifies mpv log lines about a lost graphics device or failed hardware decoding; `mpv_log::forward` returns it and `wait_event` hands it to the event thread as `MpvEvent::HardwareProblem`, which logs a `warn` (no shared state). Test with real libmpv: `tests/t4_playback_diagnostics.rs`.

---

### Chunk 5: Application Services Layer

#### `crates/app_services`
- **Location**: `crates/app_services/`
- **Dependencies**: `core_model`, `extension_api`, `extension_repo`, `player_api`, `poster_artwork`, `serde`, `serde_json`, `skip_times`, `storage`, `subtitle_store`, `thiserror`, `title_cache`, `tracing`, `ureq = "3"`
- **Public Services & Modules**:
  - `extension_on_demand` (`KnownPlugins`): `register_known()` offers every plugin whose saved providers match its file and app version, without running it; `load_pending(known, beside_home, on_progress)` loads the rest; `running_provider(name)` starts the plugin and returns what it registers now; `remember_started_plugins()` saves changed lists. Trade-off: the extractors of a plugin that has not started yet are not available to other plugins.
  - `home_rows` (`CatalogService::home_rows(provider, stop, on_row)`): the first page of every Home row, at most `ROW_WORKERS` = 4 at once (the official app asks for all at once), one at a time with the provider's delay (capped at 10 s) when `sequential_main_page` is set.
  - `CatalogService`: `search(providers, query) -> Vec<ProviderSearchOutcome>`, `home(provider, entry) -> Result<Option<HomePage>>`, `home_page(provider, page, entry) -> Result<Option<HomePage>>`, `home_for_provider(provider: &ProviderInfo, page, entry) -> Result<Option<HomePage>>` (skips the gateway when `!provider.has_main_page`), `details(provider, url) -> Result<LoadDetails>`.
  - `home_providers` (`home_providers.rs`): `home_providers(providers, disabled)` filters to enabled providers with `has_main_page == true` sorted case-insensitively (matching official `AppContextUtils.filterProviderByPreferredMedia(hasHomePageIsRequired = true)` and `HomeFragment.selectHomepage`), `select_home_provider(eligible, preferred)` picks a valid Home provider or falls back to the first eligible one, `pick_preview_candidates(shelves, seed, limit)` deduplicates and shuffles shelf titles for the Home featured hero preview, and `ExtensionService::home_providers(disabled)` / `extension_for_provider(name)` expose Home-eligible providers and provider-to-extension lookup while `providers()` keeps search-only providers active for Search and Browse. Sidecar `ProviderService` guards `hasMainPage` (emits empty `mainPage` entries and returns `null` from `mainPage(...)` when `!provider.hasMainPage`) and reports `hasSettings` (`Plugin.openSettings != null`).
  - `BrowseService` (`BrowseClient`): Queries TMDB Discover API (`browse_service.rs`, `browse_fetcher.rs`, `browse_genres.rs`, `browse_query.rs`) and matches selected cards against installed providers (`browse_match.rs`: `pick_best_search_match`).
  - **Video plugins only** (`content_support.rs`, `extension_content.rs`, rule in `crates/content_policy`): `RepositoryService` offers only video listings (`all_plugins`, `plugins(url)`) and keeps the rest apart (`refused_plugins`, `PluginIndex::refused`); `ExtensionService::install` refuses a non-video listing before any download (`ServiceError::NotVideo`) and records its `tvTypes`; `load_installed_reporting` never loads a recorded non-video plugin (`ExtensionLoadReport::not_video`, not a failure); a record from before types were kept is judged by its providers' types **before** any provider is offered (race tests in `extension_content_tests.rs`), and its types are recorded; `backfill_declared_types(catalog)` (called when Settings > Plugins or Repositories loads the catalog) fills unknown records from their listing (repository + internal name) and unloads what turns out not to be video; providers that report only non-video types are not offered (`ContentPolicy::shows_provider`); `set_trusted` is refused for a non-video plugin; `installed_with_status()` → `InstalledStatus { extension, support: Support::{Supported, NotVideo(why), Unknown} }`. Both services default to `ContentPolicy::standard()` (`with_content_policy` for tests).
  - Plugin settings (`plugin_settings.rs`, pure; `plugin_setting_hints.rs`; `plugin_settings_service.rs`): `settings_form(internal_name, &[PluginSetting]) -> SettingsForm` (labels from keys, secrets masked, the plugin's own state hidden: cookies, tokens, user agents, device ids, caches, `_v<n>`; then reviewed hints, HomeMedia and AddonHubA today), `form_changes(fields, edited)` (only changed fields; emptied = default; numbers checked). `ExtensionService::plugin_settings(&InstalledExtension) -> SettingsForm` and `save_plugin_settings(&InstalledExtension, &[PluginSettingChange])` (refused for non-video plugins; reloads the plugin after a save; values never logged).
  - `ExtensionService`: `install(listing, repo_url)` (sandboxed; rolls back file + DB record and returns `ServiceError::SecurityBlocked` if refused), `install_trusted(listing, repo_url)` (explicit trusted install after user warning; still enforces `ContentPolicy` and rolls back hard denials), `uninstall(&InstalledExtension)`, `set_trusted(&InstalledExtension, trusted)` (reverts DB trust flag if reload is security-blocked), `load_installed()`, `load_installed_reporting(on_progress)` (summarizes security-blocked failures in one readable sentence), `providers()`, `providers_of(file_name)`, `installed()`, `take_added_repositories()`, `remember_icons(offered)`, `extend_call_deadline(extra)`, `shutdown()`, `set_debug_logging(enabled)`, `set_resident_worker_limit(limit)`.
  - `security_block` (`SecurityBlock`, `SecurityConcern`, `classify_violations`): Translates raw JVM verifier/classloader findings into deduplicated, severity-ordered plain-language risk categories for the Slint `SecurityDialog` modal (`ui/security_dialog.slint`, `bridge/security_dialog.rs`), keeping raw violations behind an expandable technical-details toggle and never marking an already-trusted load `can_trust`.
  - `RepositoryService`: `list()`, `add(url)`, `remove(url)`, `plugins(url)`, `import_discovered(found)`, `prepare_plugin_catalog()`, `all_plugins()`. The lists are read once per run of the app and kept in `PluginCatalog` (`plugin_catalog.rs`), which never lets a slow, older reading replace a newer one (race tests).
  - `PluginChangeRun` (`plugin_change_run.rs`): one press of Install, Update or Update all. When a download is not the listed file, it reads that repository's list again (`RepositoryService::read_again`, at most once per repository and run) and tries once more with the entry there; `StaleListing` says in plain words why not. Install as trusted only refreshes the list and asks again. See `docs/PLUGIN_UPDATES.md`.
  - `PluginIndex`: In-memory searchable index of all plugins across all registered repositories.
  - `StreamResolver` & `LinkSearch`: Initiates streaming link resolution via `ProviderGateway::start_link_search` with automatic retry logic and extractor fallback; sorts candidates using `playable_links_best_first` and `link_rank`.
  - `video_format` + `matroska_head`: codec, bit depth and height of a stream from the bytes the check already read (Matroska, MP4, HLS, DASH, else words in the link's name). With `StreamResolver::with_decoders(video_layer::pc_decoders())` the check says whether this PC's graphics card decodes it (`LinkHealth::Working { decoding }`, `is_heavy()`); unknown counts as decodable.
  - `StreamChecker`: Probes video streams (serially in `playback_session`; `check_worker_count`, clamping `available_parallelism` to 2…12, exists but nothing calls it yet) using HTTP probes that ask exactly what libmpv asks (`Range: bytes=0-`, reading only the first 32 KB, via `extension_repo::UreqProbe`). Request headers mirror the player: link headers + referer + `core_model::DEFAULT_STREAM_USER_AGENT` (Chrome desktop) unless the link already sets User-Agent. `check(&mut link)`: on HTTP 403 for a link with no User-Agent of its own it asks once more with `FALLBACK_STREAM_USER_AGENT` (a media player's; some live-TV hosts refuse every browser agent) and, when that works, writes it into the link's headers so mpv, the stream proxy and the title cache use it (owner-approved deviation: upstream always sends the browser agent). Evaluates `LinkHealth` (`Working { size_bytes, subtitles, seek }`, `Broken(String)`); `seek: SeekSupport` is `FromStartOnly` when the host answered the range with the whole file (`ProbeResponse.range` / `accepts_ranges`), so the stream can only be read from its start. `flaw: Option<SourceFlaw>` (`source_flaw.rs`, `title_length.rs`): the bytes read prove that it has no sound, or that it is another video than the title by its length; such a source is the last choice everywhere (owner-approved deviation). `ask(&mut link)`: the same, with a host that is out of reach as an error.
  - `clear_key` & `stream_label`: ClearKey DRM key normalization (`decode_key_to_hex`, `normalize_clear_key`, `normalize_pipe_link`) and stream labels/kinds (`describe_link`, `full_label`, `source_label`, `stream_kind`).
  - `PlaybackService`: Coordinates `VideoPlayer`, `WatchProgressStore`, and `ResumeStore`. Manages `start()`, `start_at()`, `resume_position_ms()`, `set_paused()`, `seek_to()`, `set_volume()`, `set_cache_limits()`, `add_subtitles()`, `pending_subtitles()`, `set_preferred_audio()`, `set_preferred_subtitles()`, `set_verbose_player_log()`, `stop()`, `tracks()`, `chapters()`, `select_track()`, `is_embedded()`, `set_surface_size()`, `latest_frame()`, `status()`, `tick()`. Progress automatically updates every 5,000 ms (`SAVE_EVERY_MS = 5_000`). Advances resume pointer to `next_episode` when progress reaches ≥ 90% (`NEXT_WATCH_EPISODE_PERCENTAGE = 0.90`), or removes pointer if last episode/movie; that rule is the pure `playback_resume::resume_change`, and which place counts at all (only one of a stream that really played, never of a video far too short for the title) `playback_resume::place_reached`. A stream that ends below 90 % of its known length was interrupted (`has_ended_early`): the place stays, nothing counts as watched.
  - `plugin_updates` (`plugin_update(installed, catalog) -> PluginUpdate::{UpToDate, Outdated { latest, hit }, Unknown}`, `outdated_plugins`): the official newer-version rule (higher version, or `-1`; a down listing never offered). `ExtensionService::update` / `rollback_version` / install (`extension_update.rs`, `extension_service.rs`) all run through one engine, `plugin_change.rs`: a write-ahead journal, typestate steps (journaled → swapped → verified → committed → finished), the SQLite upsert with the file's SHA-256 as the single commit point, and crash-only recovery (`plugin_recovery.rs`: `reconcile` after any failure and `recover_all` at launch in `extension_startup.rs`, before loading). A file matching no recorded version is quarantined: not loaded, row "Needs reinstalling" (`Support::NeedsReinstall`, `held_back_plugins()`), only Remove; an owner-approved deviation. Outcomes: `RollbackOutcome::{Restored, RestoredNotLoaded, RecoveryPending, NeedsReinstall}`; launch notices in `ExtensionLoadReport::recovered`. Locks (`plugin_change_claims.rs`): a claim per plugin file, first within the window (`Mutex<HashSet>` + `Condvar`, held only to claim), then across windows (`File::try_lock` on `extensions/.locks/<file>.lock`), both bounded by `ClaimWaits::STANDARD`, else `ServiceError::Busy`; every install, update, Revert, uninstall, trust change, settings save, backfill unload and launch load holds one. Tests break every kind of change at every disk write, by error and by simulated power cut (`plugin_change_tests.rs`), plus race tests (`plugin_change_claims_tests.rs`, `extension_update_tests.rs`). The viewer presses Update instead of auto-update (`docs/PLUGIN_UPDATES.md`).
  - `live_content` (`is_live_provider(types)`, `is_live_media(media_type)`): live TV from the reported types via `content_policy` (`Live` / `TvChannel`); drives the Guide list Home (`docs/LIVE_TV.md`). `PlaybackItem::kind` (`PlaybackKind::{Title, LiveChannel, Trailer}`): only a `Title` keeps progress, a resume point and a Continue watching card; a channel or a trailer resumes at 0.
  - `LibraryService`: Bookmarks (`add_bookmark`, `remove_bookmark`, `is_bookmarked`, `bookmarks`), continue-watching, and resume pointers. `continue_watching()` returns one card per show, newest first, carrying season/episode and progress from `ResumeStore`. `resume_pointer(provider, detail_url)` finds resume position for details page; `show_progress(provider, detail_url)` returns per-episode progress. `remove_continue_watching(provider, detail_url)` and `clear_continue_watching()` remove resume pointers and episode progress rows. Max 20 items in continue-watching. `dub_choice` / `set_dub_choice(provider, detail_url, dub)`: the language group the viewer last chose for a title.
  - `SettingsService`: Typed getters/setters for disabled providers, audio language, subtitle language list (up to 4: `MAX_PREFERRED_SUBTITLES = 4`; the only languages downloaded, empty = downloads off), auto-subtitles, and debug logging. One `impl SettingsService` per group of settings: `settings_service.rs` (providers, debug logging, autoplay, skip lookup, provider-switch time), `language_settings.rs` (audio, subtitles, auto-subtitles), `storage_cap_setting.rs`, `stream_proxy_setting.rs`, `video_cache_setting.rs` (`VideoCache`: size 128 MB-4 GB, default 256 MB, and ahead share 25/50/75/90 %, default 75; `while_watching()` gives the player's `CacheLimits`), `plugin_worker_setting.rs` (`plugin_worker_limit`: 1/2/unlimited; migrate-default keeps unlimited for existing installs), `cloudflare_setting.rs` (`cloudflare_allowed_hosts`, `allow_cloudflare_host`, `ask_before_check`: off by default), `home_provider_setting.rs` (`home_provider`, `set_home_provider`), `dub_setting.rs` (`preferred_dub`, Subbed unless the viewer picks Dubbed; the official app prefers Dubbed, an owner-approved deviation), `seek_source_setting.rs` (`allow_from_start_sources`, on by default: Settings > Playback > "Sources that can't skip ahead"; off makes the open use `playback_session::SeekPolicy::SeekableOnly` and the Sources menu hide them).
  - `storage_cleanup`, `storage_usage`, `regenerable_cleanup`: Background and manual storage hygiene (`CleanupScheduler`, `CleanupHandle`, `StorageCleanupRunner`, `enforce_storage_cap`, `plan_evictions`, `measure_storage`, `clean_regenerable`).
  - `UiServices`: Composition bundle passed from `app_shell` to `ui_slint`.
  - `Clock` Trait: `SystemClock` for production, mockable clock for deterministic tests.
  - `RequestRouter` / `RoutedPlayer`: `RoutedPlayer` wraps any `VideoPlayer` and lets a `RequestRouter` change the request before every `play` (the stream proxy, wired in `app_shell`); `stop` stops the player first and then lets the router go. It forwards **every** method of `VideoPlayer`, defaults included: add new trait methods there too (`routed_player_tests.rs` lists them).
  - `SettingsService::stream_proxy()` / `set_stream_proxy()` (`stream_proxy_setting.rs`): the "Play HLS streams through a local helper" switch, on by default, option name `stream_proxy`.
  - `ServiceError`: Transparent error envelope wrapping `GatewayError`, `RepoError`, `StorageError`, `PlayerError`, and `NotFound(String)`; also `NeedsReinstall { plugin, reason }` and `Busy(String)` for plugin changes.

#### `crates/memory_budget`
- **Location**: `crates/memory_budget/` (no dependencies; pure, no I/O)
- **Responsibility**: Memory limits for plugins, video, storage and the picture pool (`image_pool_mib`: Low-end 0, Balanced 32, High-end 64 MiB; tier only, no override), resolved as `preset of the tier <- the viewer's overrides` into one immutable `MemoryBudget` that `app_shell` hands to components by constructor (see `docs/MEMORY.md`, plan Phase S). `MemoryTier::detect(&dyn SystemProbe)` picks Low-end / Balanced / High-end from RAM (the real probe is written in `app_shell`; tests use `FixedSystem`); `ProfileChoice` (Auto or a named tier); `BudgetOverrides` (only what the viewer changed; a value that is not an offered choice is ignored); `estimate_worst_case_mib` + `is_heavy` feed the Settings warning. How many posters a row shows is **not** here: it is fixed for every PC (`ui_slint::poster_limits`).
- **Wiring**: `app_shell::system_probe::SysinfoProbe` (the only `sysinfo` user) reads RAM; `SettingsService::with_system` hands it over; `SettingsService::performance_budget()` / `performance_summary()` / `reset_performance()` (`app_services/src/performance_settings.rs`) resolve it. The old keys (`video_cache_mb`, `video_cache_ahead_percent`, `storage_cap_gb`, `plugin_worker_limit`) are the viewer's overrides: a stored value wins, a missing one follows the profile (`perf_profile`, default Auto). `migrate_performance_settings` (once, `perf_migrated`) drops a stored plugin limit of `0` or `1`, which the old app wrote itself.

#### `crates/asset_residency`
- **Location**: `crates/asset_residency/` (no dependencies; pure, generic, no I/O or logging; README lists every part)
- **Responsibility**: Which decoded assets stay in memory. A holder (one view) reconciles the keys it shows (`ResidencyCache::reconcile` returns those still to load); held assets are never evicted; unheld ones go to a pool with a byte budget (least recently used out first; 0 frees at once); `insert` drops a load whose view moved on; at most `MAX_ENTRIES`. `SharedResidency` (the cache behind one lock, shared with the threads that finish loads). Also `viewport_window` (which items of a scroll area to load / keep) and `nearest_centre_last` / `nearest_centre_last_by` (request order for the newest-first artwork loader: the centre first). Race tests: `shared_residency_tests.rs`.
- **Wiring**: `ui_slint::bridge::asset_store` (`SharedAssetStore`, pool from `MemoryBudget::image_pool_mib` at start).

#### `crates/content_policy`
- **Location**: `crates/content_policy/` (pure, no I/O; optional `cli` feature adds `serde`/`serde_json`)
- **Responsibility**: The app supports **video plugins only** (movies, series, anime, cartoons, OVA, documentaries, Asian drama, live, torrent, NSFW, video); games, music, audio, audiobooks, podcasts and tools are not supported. `ContentPolicy::judge(&PluginFacts)` → `Verdict::{Video(Allowed), NotVideo(Refusal)}` from a listing's `tvTypes`: read leniently (`parse_labels`: case, spellings seen in repositories such as `Movies`/`Series`/`TV Series`/`TvChannel`, comma lists), judged strictly (only a video `MediaType` allows). `Others` is shared by video sites and games, so `REVIEWED` (`review_list.rs`) holds the plugins a person checked (video-sharing sites, archives, replays… and the one non-content aggregator plugin kept because it feeds the repositories), each as a `reviewed_key` fingerprint (`fingerprint`: 64-bit FNV-1a) of its `RepositoryId` (one identity for every spelling of a GitHub/GitLab/jsDelivr address) + internal name, never the names (RULES.md §14); each entry needs a reason. `plugin-content-policy --key <repository url> <internal name>` prints a new entry's fingerprint. `shows_provider` filters a supported plugin's providers by their own types.
- **Tool**: `cargo run -p content_policy --features cli --bin plugin-content-policy < listings.json` prints a verdict per listing (used by `tools/extension_recorder`, so the tool and the app share one rule).
- **Tests**: unit tests per module (made-up plugins).

#### `crates/log_capture` (test helper, not shipped)
- **Location**: `crates/log_capture/` (`tracing`, `tracing-subscriber`; taken only as a `dev-dependency`)
- **Responsibility**: `captured(work) -> (T, Captured { text, levels })`: what the calling thread logged while `work` ran, as formatted text and as each event's level (`nothing_above`, `count`). Tests use it to prove a secret never reaches a log and that an expected answer (a 404 "title not known") is not logged as a warning or error. One global subscriber per test binary with per-thread capture (a scoped subscriber would miss events: `tracing` caches per call site whether anyone listens). Used by `cloudflare_bridge`, `skip_times`, `subtitle_store`.

#### `crates/playback_session`
- **Location**: `crates/playback_session/`
- **Dependencies**: `app_services`, `core_model`, `extension_repo`, `thiserror`, `title_cache`, `tracing`
- **Responsibility**: Shell-agnostic stream open: search + `StreamChecker` probes, TitleCache seeds, live source updates, refresh. Product entry points: `open_with` / `run_open` / `refresh_sources`; UI wiring in `ui_slint::bridge::stream_opening`.
- **Gate**: announce ready on full search+all checks, viewer skip, or 60s total; fail empty after 30s with no streams; pick **best** working (not first-checked): one without a known flaw first (`SourceFlaw`), then one that can skip ahead (`SeekSupport`; a deviation from the official app, which ranks by quality only), then preferred resolution, one the graphics card decodes (`LinkHealth::is_heavy`; also our own rule), size, `link_rank`. `SeekPolicy::SeekableOnly` never picks or counts the others.
- **After a stream broke off**: `ask_again` asks the hosts of the video's sources, never another one, whether they answer again.

#### `crates/app_updater`
- **Location**: `crates/app_updater/`
- **Dependencies**: `minisign-verify = "0.3.0"`, `semver = "1"`, `serde`, `serde_json`, `sha2 = "0.10"`, `thiserror`, `tracing`, `ureq = "3"`
- **Responsibility**: GitHub release check, signed `SHA256SUMS` verify (`update_signing_key.pub`), download + install helper for installer / portable / AppImage. Slint calls `check_latest` / `download_and_install` from `bridge/update_callbacks.rs` (not Tauri IPC).

---

### Chunk 6: Shells & UI Frontends

#### `crates/app_shell`
- **Location**: `crates/app_shell/`
- **Binary**: `cloudstream` (`src/main.rs`)
- **Key Modules & Paths**:
  - `app_paths.rs`: Locates data directory: `CS_DATA_DIR` -> `%LOCALAPPDATA%\CloudStreamRs` (Windows) -> `~/.local/share/cloudstream-rs` (Linux). Holds `database_file()`, `extensions_dir()`, `log_file()`.
  - `logging_setup.rs`, `log_category.rs`, `debug_logs.rs`, `log_file.rs`: Initializes `tracing-subscriber` logging to `<data>/logs/cloudstream.log` and reloadable structured JSON Lines debug/problem category layers in `<data>/logs/debug/*.jsonl` (`DebugLogs`, `LogCategory`).
  - `sidecar_discovery.rs`: Locates JVM sidecar via `CS_SIDECAR_HOME`, bundled install, `target/bundle-cache/cs-sidecar-dist`, or default `C:\cs3d\repo\cs-sidecar\build\install\cs-sidecar`. Detects JDK 21 in `C:\Program Files\Java`, `Eclipse Adoptium`, `Microsoft`, `/usr/lib/jvm`, or `target/bundle-cache` (`java-runtime`, the one `build_release.sh` links, first).
  - `wipe_helper.rs` & `data_wipe.rs`: "Delete all saved data" writes `delete_all_data.pending`, removes the Windows AppContainer profile, and spawns a detached `%TEMP%` script (`wipe_helper::spawn_wipe_helper`) that waits for the app to exit, stops sidecar Java processes, and removes the entire `data_dir` (including unpacked portable `runtime-*`). If the helper cannot start, `data_wipe::wipe_if_requested` (called first thing in `app_shell` `main`, before logging) performs the wipe on next launch.
  - `panic_report.rs`: `install_panic_hook()` (called in `main` right after `start_logging`) writes every panic to the main log (target `cloudstream::panic`: thread, `file:line:column`, message, backtrace) before the previous hook runs. The product build has no console, so before it a panic on the UI thread closed the app with nothing in the log. Test: `tests/panic_hook.rs`.
  - `cleanup_wiring.rs` & `cloudflare_wiring.rs`: Starts the background storage cleanup scheduler (`start_storage_cleanup`) and Cloudflare challenge watcher (`start_cloudflare_watch`).
  - `unavailable_gateway.rs`: Graceful fallback gateway when sidecar is not installed so UI runs cleanly without crashing.
  - `service_wiring.rs`: Dependency injection constructor root (`build_services(&paths, &options) -> Result<UiServices>`). Degrades gracefully if sidecar or libmpv are missing. It wraps the mpv player in a `RoutedPlayer` for the Slint product shell and restores `SettingsService::sources_valid_from` into `TitleCache`.
  - `stream_proxy_router.rs`: the `RequestRouter` that sends HLS (provider says `Hls`, or the address ends in `.m3u8`) and progressive/unknown streams that carry custom headers or a referer through `stream_proxy` when the setting is on (never DASH). The proxy starts on the first such stream, the player gets the proxy's address and no headers, and a stream the proxy cannot open plays directly. This replaces plugin-local FlixProxy-style servers for header injection.
  - Plugin sandbox (defense in depth):
    - **Install:** `ExtensionInstaller` requires HTTPS, download host bound to the repository (or GitHub family / subdomain), ZIP magic (`PK`), and a matching published SHA-256 `fileHash` when present (`plugin_download_guard`, `published_digest`); the listed size is only a hint, as in the official app.
    - **Load path jail:** stored `file_name` must be `<safe>.cs3`; Rust `plugin_path_in` and sidecar `ExtensionPathJail` keep load/unload under `<data>/extensions`.
    - **Bytecode (untrusted):** cannot load real `java.net.ServerSocket` / `Socket` / `DatagramSocket`, `javax.net.ssl.SSLSocket*`, or `java.lang.Thread`. Remaps via `RawSocketRemapper` → loopback `ServerSocketStub` (an unbound one binds only to loopback; the wildcard means loopback, any other address is refused), deny-outbound `SocketStub` (`connect` always refused), capped `ThreadStub`, and address-only `InetSocketAddressStub` / `SocketAddressStub` for `InetSocketAddress` / `SocketAddress` (names resolve through the SSRF-guarded `GuardedResolver`, no reverse lookups; the real classes stay denied, reflection on them too). `CompatPluginClassLoader` **fails closed** if patches fail (no raw unpatched bytes). `ProcessBuilder`, NIO `Files`, and `ClassLoader` stay denied even for Trusted. `ObjectInputStream` / `ObjectOutputStream` are denied to untrusted plugins, but the loader says "no such class" instead of raising a security error (`PluginSecurityPolicy.isDeniedAsAbsent`): Kotlin reflection, which Jackson asks about a plugin's `class Results : ArrayList<Item>()`, looks them up for `ArrayList.readObject`, and a security error threw the whole JSON answer away. Trusted skips static verify and widens the classloader — confirm in UI; reload applies immediately. Trusted also skips the OS filesystem jail (AppContainer / Landlock) while keeping Job / rlimit + heap caps (`SidecarLaunchConfig::os_fs_sandbox`); the app says with every load whether the plugin is trusted, and only that counts: no list in the plugin-writable data folder is read.
    - **Member-level policy** (`sidecar/overlay/plugin-runtime/.../security/GuardedMemberPolicy.kt`): JDK types that are only partly safe (`InetAddress`, `Inet4Address`, `Inet6Address`, `Proxy`, `URLConnection`, `HttpURLConnection`, `HttpsURLConnection`) are judged per member: `Allow` (pure address/proxy accessors and safe per-instance HTTP methods on `URLStub`-backed `SafeHttpURLConnection`/`SafeHttpsURLConnection`), `Redirect` (rewritten by `GuardedCallRewriter` in `PluginBytecodeTransformer` and `CompatPluginClassLoader` to `InetAddressStub`: IP literals parsed strictly by `IpLiteral` with no lookup, host names through the SSRF-guarded `GuardedResolver` shared with `URLStub`'s OkHttp `Dns`, `getLocalHost` = loopback, no reverse DNS, `isReachable` refused), anything else denied (including `URLConnection`/`HttpURLConnection` subclassing, global static setters, and custom `SSLSocketFactory`/`HostnameVerifier`). `URL.openConnection`/`openStream`/`getContent` are rewritten in both `PluginBytecodeTransformer` and `CompatPluginClassLoader` to `URLStub`, which returns OkHttp-backed `SafeHttpURLConnection`/`SafeHttpsURLConnection` with `SafeInterceptor` on both application and network (redirect) hops and rejects non-HTTP(S) schemes and non-`NO_PROXY` proxies. Overlaid `ReflectionStub` blocks reflection on all `GuardedMemberPolicy.GUARDED_CLASS_NAMES`, `URLClassLoader`, `SSLSocket*`, and `URL.openConnection`/`openStream`/`getContent`. The verifier (overlay copy of `PluginSecurityVerifier.kt`) reads the same table, refuses a `Redirect` member still called directly or through a method handle (also one inside a dynamic constant), and lists **every** violation of a JAR in one `SecurityException` (a `RequiresPermissionException` only when nothing else is wrong). `GuardedMemberPolicyTest` fails when a JDK upgrade adds an unreviewed member. Changing rewrites means bumping `ShadowUiTransform.VERSION` (now `13`) so cached `*-jvm.jar` files rebuild.
    - **Reflection** (`security/JavaReflectionPolicy.kt`, `security/KotlinReflectionPolicy.kt`, both asked through `GuardedMemberPolicy`): `ReflectionStub.isReflectionAllowed` is the one rule for both kinds. Every member of `java.lang.reflect` that calls, reads, writes or opens something, and `Class.newInstance`, goes to `ReflectionStub`. Kotlin's types are guarded per member: what describes (names, types, flags, class objects) stays direct, what hands out, opens or runs a member (`members`, `constructors`, `call`, `get`, `getter`, `kotlin.reflect.full.*`…) goes to `KotlinReflectionStub`, anything else is denied. A forbidden class is refused, lists leave out forbidden members, and what leaves the stub is judged by the Java members kotlin-reflect resolved (`KotlinCallableJudge`), never by the plugin's own metadata. References (`Foo::bar`, the properties behind `by`) get checked base classes (`CheckedReferenceVisitor` → `CheckedReferences.java`) that judge the member when it is looked up for reflection; calling a reference as a function needs no lookup. kotlin-reflect's inside and the callable cache of Jackson's Kotlin module are closed to untrusted plugins, and so are `SealedObject` / `SignedObject`. `MemberGuardVisitor` applies the table again when an untrusted class loads. Trusted plugins are refused nothing new (`PluginTrust`, asked only before a refusal). `KotlinReflectionPolicyTest` fails when a newer Kotlin adds an unreviewed type or member, or when another library hands out callables. Reflection does not reach a member that has a stand-in for ordinary calls, nor one of the program's that is handed a file.
    - **Replaced calls and method handles** (`security/CallRewrites.kt`): with the tables of `GuardedMemberPolicy` the one place where a one-to-one replacement is written down. `PluginCallRewriter` applies them to calls and `HandleBridges` to method handles (`Executors::newCachedThreadPool`), which it points at a small method with that very call in it, so a new line holds for both; `CallTargets` finds the member behind a subclass's name, and `super.x()` of a replaced member is asked first (`SuperCallStub`). Plugin code may name only those members of the stand-ins' package that the rewrites put there (`security/StandIns.kt`). Settings of the whole process are among them (`ProcessSettingsStub`: security providers, TLS default, language, time zone, standard streams, loggers of others): a change is left out and named once in the log, never refused, and `JdkSurfaceTest` fails on one nobody has reviewed.
    - **Guards inside shared libraries** (`runtime/library/`): Rhino, Jackson, Gson, kotlin-reflect and a few others call, build and fill by reflection for whoever asks. When the sidecar is built, `LibraryPacker` packs all libraries into `lib/main.jar` and `lib/ui.jar` and weaves a question into the classes listed in `GuardedPackages.kt`, at the places where they do that (`LibraryWeaver`, `LibraryCallGuard`): what the plugin itself may not reach (`isReflectionAllowed`), no library reaches for it. OkHttp's connections are judged there as well, whichever client opens them (`ConnectPlan`). A listed class that is not as reviewed stops the build. Before the first untrusted plugin `LibraryGuards.requireInstalled` compares the class path with `lib/library-seals` (`LibrarySeal`: name, size and checksum of each JAR's table of contents): with a library changed, swapped, added or missing only trusted plugins load, and the log says which. `sidecar/GuardedLibrariesTest` looks through every shipped library and fails when one has a reflective call, an address or a file opened by a text that is neither guarded nor reviewed. Trust is that of the nearest plugin on the stack (`PluginTrust`); with none there, a process that ever had an untrusted plugin counts as untrusted. Also asked: a class by name (`checkName`), the bytes the script compiler makes a class of (`checkCompiled`) and private helpers, which reflection reaches. `GuardedLibrariesTest` scans every shipped library for calls that act for whoever asks and holds the review of each. An object of a class in `ClosedClasses` cannot be passed on either: library members with such a type in their signature are refused (`CallTargets.handlesClosedType`), and closed to reflection (`ReflectionStub`).
    - **Files** (`security/FileRules.kt`, `loader/stubs/FileAccessStub.kt`): a `File` is judged where it is used, wherever it came from. The methods of `java.io.File` that touch the disk go to stand-ins, and a file, a path or the text of a constructor that opens it (`Formatter`, `PrintStream`, `ZipFile`…) is checked on its way out of the plugin (`FileCallRewriter`). Outside its own folder a plugin is told that nothing is there; opening something is refused. The loader rewrites what the JAR pass has rewritten; `FreshChecks` keeps a check from being made twice. Its temporary files lie in its own folder. Classes with other ways in are closed by name (`security/ClosedClasses.kt`). Temporary files are made with `java.nio.file.Files`, since `File.createTempFile` fails in the AppContainer.
    - **OS job (Windows):** the sidecar process tree is assigned to a Job Object (1536 MB memory cap, kill-on-job-close, fail-closed if assign fails; at most 16 processes, only the JVM itself for untrusted plugins) in `extension_runtime::sidecar_job_object`.
    - **OS AppContainer (Windows):** each **untrusted** plugin worker JVM is started with `CreateProcess` inside AppContainer `CloudStream.PluginSidecar.v1` (internetClient capability), with ACLs on the JDK, install home, `<data>/sidecar` (modify), and sibling `<data>/extensions` (read+execute) (`sidecar_app_container_*`; ACL grants cached per process in `acl_session_cache`; the profile is asked of Windows once per run, because two such calls at once break it). It is created with strict handle checks **off** (`sidecar_process_mitigation.rs`, read back before resume): Windows enables them for AppContainer processes, and the JDK cancels blocking socket calls by closing their handles, so a cancelled request killed the plugin (`0xc0000008`); the check only detects handle misuse, the jail, Job Object and bytecode sandbox stay. It cannot start another program (`sidecar_child_programs.rs`: the child process policy, read back before resume, plus the job's limit of one process; started with `DETACHED_PROCESS`, because the policy refuses the console host too). Trusted workers use plain spawn + Job Object only. `SECURITY_CAPABILITIES` and the stdio `HANDLE_LIST` stay alive on the heap until CreateProcess returns (`sidecar_app_container_attrs`). When `icacls` cannot change a path (typical for Program Files without admin), that tree is mirrored under `<data>/sidecar_runtime/` (again whenever a file of it changes, with the files' times, which the class archive needs), which the container may read and run but not change, and it runs from the copy (`sidecar_app_container_mirror`; the copy older versions kept inside `<data>/sidecar` is deleted, `old_runtime_copy.rs`). `ExtensionPathJail` resolves host plugins as `<data>/extensions`, beside whichever data folder `cloudstream.data.dir` is. The container has no right to `<data>/sidecar_trusted`, not even to read. `PluginPermissionAPI` is overlaid to file storage under the data dir (Windows `java.util.prefs` registry is denied in AppContainer). Fail-closed if the container cannot be prepared or the process cannot start.
    - **Per-plugin workers:** `PluginWorkerPool` (`extension_runtime`) implements `ProviderGateway` and spawns one sidecar JVM per loaded `.cs3` (untrusted: AppContainer + Job on Windows / Landlock + rlimit + process group on Linux; trusted: Job / rlimit only). After load, workers above `plugin_worker_limit` are parked (JVM stopped; providers stay listed) and revived on demand. Provider calls route by name; link searches by id (workers with an open search are not parked); `extract` fans out across currently live workers; `take_added_repositories` merges. Each live worker keeps `-Xmx512m` (plus the lean flags of `JvmProfile`) and an OS memory cap: a 1536 MB Job Object commit limit on Windows, `RLIMIT_AS` 4096 MiB (virtual, not RSS) on Linux. Wired from `app_shell::service_wiring::build_gateway`; cap applied from `SettingsService::plugin_worker_limit` in `app_shell::service_wiring::build_gateway` / Slint settings callbacks.
    - **Linux:** one out-of-process JVM **per plugin** with the bytecode sandbox. Untrusted + `cloudstream.data.dir`: Landlock FS allow-list (RO: JDK, sidecar home, `<data>/extensions`, `/bin`/`/usr`/`/lib*`/`/etc`/`/proc`; RW: `<data>/sidecar`, `/tmp`, `/dev`), `RLIMIT_AS` 4096 MB (virtual; Windows Job 1536 MB is commit charge — HotSpot needs the headroom for compressed class space), `-XX:CompressedClassSpaceSize=256m`, `-Djava.awt.headless=true` (plugins like MultiSource use Swing dispatchers; no X11 inside Landlock), `DISPLAY` cleared, new process group + `PR_SET_PDEATHSIG`, kill-on-drop of the group (`sidecar_linux_*`). Trusted + `data.dir`: same rlimit/pgid/headless without Landlock, with a folder for temporary files of their own (libraries unpack native code there, and untrusted plugins may write to `/tmp`). Fail-closed if Landlock/rlimit cannot be applied when required. Tests/`fake_sidecar` without `data.dir` stay plain spawn.
    - **Threat model:** plugins are untrusted community code with intentional public HTTPS egress. Isolation aims to block process spawn, host filesystem escape, and raw sockets — not to make arbitrary `.cs3` “perfectly safe.” Plugins no longer share one JVM (a crash or escape in one worker does not take down another plugin’s process).

#### `crates/ui_slint`
- **Location**: `crates/ui_slint/`
- **Dependencies**: `slint = "1.19"` (edition 1.19, no `system-tray`), `app_services`, `app_updater`, `cloudflare_bridge`, `core_model`, `open = "5"`, `playback_session`, `player_api`, `poster_artwork`, `skip_times`, `subtitle_store`, `title_cache`, `tracing`
- **Responsibility**: Product UI (Home / Browse / Search / Library / Settings / Player) with Slint `.slint` layouts and Rust callbacks. Layout of the bridge, request tickets, playback watch and known Slint pitfalls: `crates/ui_slint/README.md`.
- **Bridge tests on a real window**: `bridge/test_bridge.rs` (`TestBridge::new(label)`) builds a headless window and a real `BridgeContext` (real services over an in-memory database, a plugin runtime that answers nothing, `.test` hosts) so tests drive bridge code the way the UI thread does. That is the only way to find a `Session` `RefCell` borrow held across a call that borrows again, which is a panic that closes the app (it did: every title page with a logo or recommended titles). Tests: `catalog_events_window_tests.rs`, `event_dispatch_window_tests.rs`.
- **Ported from the old Tauri UI** (pure rules with tests, named after the TS files they replace): the player's Sources menu (`source_menu.rs`: broken hidden, best first, kind / size / preferred-subtitle tags, 1080p / 2160p filter with size sort, "only with subtitles" filter; the preferred resolution it starts on gives way when no source has it), track menus with preferred languages first and picks by id (`track_menu.rs`), feedback pop-up and buffering text (`feedback_text.rs`), seek bar extras (`seek_bar.rs`), skip prompts from chapters plus online times from `UiServices::skips` (`skip_segments.rs`, `bridge/skip_lookup_start.rs`), spaced-out key seeks (`seek_scheduler.rs`), the opening panel (`check_text.rs`), Browse filters (`browse_filters.rs`), plugin search / filter / sort (`plugin_filter.rs`), the per-provider Home banner (`resume_hero.rs`). A live-channel provider's Home is the Guide list instead (`HomeLayout`, `ui/live_guide.slint`, global `LiveGuide`; `docs/LIVE_TV.md`). Title page extras (`bridge/title_extras_view.rs`, Slint global `TitlePageExtras`): season names (`title_facts::season_title`, port of `seasonToTxt`), status / age-rating chips, the next-airing countdown, "Coming soon…" (no Play / Resume / episodes), the logo (provider `posterHeaders` on poster, background and logo), episode facts lines (`episode_facts.rs`: air date in the viewer's time zone via chrono, runtime, rating), a "Recommended" poster row, and a Trailer button as the official TV page: the trailers are looked for in the background when the page opens (`bridge/trailer_playback.rs`, request kind `Trailers`, `app_services::TrailerService::streams`: the first three extracted at once, the streams of all of them, the raw address only when no extractor knows it; a warning in the log when the title has trailers but none gave a stream), the button shows only when streams were found, and plays them without subtitles through the normal open ticket as `PlaybackKind::Trailer` (no progress, no skip lookup, no source cache); Settings > Home & titles > "Trailers" (`SettingsService::show_trailers`, global `TrailerPreference`, on by default) turns it off. Anime with several language groups: the title page shows one group at a time with Dub / Sub pills before the season pills (`dub_groups.rs`, as the official `ResultViewModel2`: options in provider order; the opening group = the one stored for the title (`LibraryService::dub_choice`, stored every time the page shows a group, so a title keeps its group when the default changes), else Settings > Home & titles > "Open anime in" (`PreferredDub`, Sub by default), else the group with the season nearest the resumed episode's (the official `100000` penalty); switching group keeps the season and the range with the nearest start (`episode_groups::nearest_chunk`); `bridge/dub_picker.rs`, Slint globals `DubChoice` / `PreferredDub` in `ui/dub_choice.slint`; `Session::episodes` holds the shown group by season, the provider's order inside each, so play, next and previous stay in it; `Session::all_episodes` every group; focus row: `episode_pickers.rs`). Recommended titles: those of the provider the first one names (official `setRecommendations`). After the player the page's Resume button and episode marks are read again from the database (`bridge/watched_state.rs`). Launch (`bridge/plugin_startup.rs`): known plugins are offered without running, the last session's Home shows at once, and the provider's answer goes over it in place (`bridge/home_refresh.rs`: scroll, focus, pictures and an expanded shelf stay; a failed row keeps its saved titles; a refresh that got nothing keeps the saved Home with a notice); the other plugins load after that. Without a saved Home, rows show as they arrive (`bridge/arrived_rows.rs`). Only shelves near the viewport build tiles (`build_shelves_in`). Home keeps its place (`home_scroll.rs`, Slint global `HomeScroll`): leaving Home (title page, another tab) and coming back restores its vertical scroll, each row's sideways scroll and an expanded shelf; only the Home tab pressed while Home is on screen, or a Home shown from scratch (`replace_home`: Refresh, another provider), go to the top. Slint globals `PluginList`, `RepoList` and `BrowseFilter` hold those lists' controls. Settings: nine categories in a menu made of the left rail's own items (`ui/settings_menu.slint`; global `SettingsView`: category, "Find a setting" search, row to point out; `bridge/settings_sections.rs::open_settings_at` links to one), rows in groups (`ui/settings_rows.slint`, `settings_watching.slint`, `settings_system.slint`), and plugins and repositories as equal tiles (`ui/extension_tiles.slint`) with search, language and order for the installed plugins (`installed_filter.rs`) as well as those to install. A **Settings** button, only where the plugin has settings (`ExtensionService::plugins_without_settings`), opens the plugin's own screen; it is on the plugin's tile and beside each provider in Home's provider list. "Edit stored values" in the tile's menu opens the plain list (`PluginSettingsDialog`; see `docs/PLUGIN_SETTINGS.md`). The tiles show the repository's / plugin's icon (`bridge/icon_hydrate.rs`, `icon_address.rs`, `ui/extension_icon.slint`; fallback glyph while loading or when it has none or it is SVG/ICO) and plugin languages as "🇬🇧 English" (`language_flag.rs`: port of the official `SubtitleHelper` table and flag rule, English names; the language drop-downs list one choice per language, ordered by name; flags drawn by the bundled `fonts/TwemojiFlags.ttf`, registered by `flag_font.rs`, because Windows' emoji font has none). Installed plugins that are not video plugins show "Not supported" with the reason and only Remove (`plugin_rows::plugin_rows` over `InstalledStatus`); a quarantined plugin (its file matches no recorded version) shows "Needs reinstalling" with the reason and only Remove (`PluginItem.needs-reinstall`); plugin updates are checked once after Home, a top-bar notice (`PluginUpdatePill`, global `PluginUpdates`) opens Settings > Plugins with outdated plugins first, with Update / Update all; trust, revert and Remove are in each tile's "more" menu, and checked current plugins show "Up to date" (`docs/PLUGIN_UPDATES.md`); a line below the list says how many non-video plugins are hidden (`plugin_filter::hidden_text`). Settings: removable subtitle-language chips with what they download (`subtitle_languages::download_note`); the player's Subtitles panel has a **Languages** button opening `ui/subtitle_language_panel.slint` (same callbacks; a change restarts the open video's downloads and confirms on screen), a debug-logging switch (`AppExtras::debug_logs`), storage usage (`app_services::measure_storage`).

#### Legacy / Reference Shell (non-workspace)
- **`crates/ui_app/`**: former egui UI (excluded from workspace due to fontconfig conflict with Slint `fontique`); reference only.

#### `crates/portable_launcher`
- **Location**: `crates/portable_launcher/`
- **Responsibility**: The single-file Windows portable exe. The release script compiles a tar.gz of the whole app into it (`CS_PAYLOAD_ARCHIVE`, see `build.rs`); on start it unpacks to `%LOCALAPPDATA%\CloudStreamRs\runtime-<version>-<payload_id>\` once and launches `cloudstream.exe` (`cloudstream` on non-Windows) from there. `build.rs` embeds `crates/app_shell/icons/icon.ico` as its icon.

---

### Chunk 7: Scripts, Tooling & External Repositories

#### Automation Scripts (`scripts/` & `tools/`)
- `scripts/setup_sidecar.ps1`:
  - Clones `CS3-desktop-client-unofficial` at commit `2d5a86ce2e7466494a9084776dcddd3626f633dd` to `C:\cs3d\repo`, overlays `sidecar/cs-sidecar` and `sidecar/overlay`, runs `scripts/patch_extension_loader.py`, builds with JDK 21, and writes `.sidecar-sources.stamp` via `scripts/sidecar_stamp.py`.
- `scripts/sidecar_stamp.py` (tests: `sidecar_stamp_test.py`):
  - Fingerprints `sidecar/` + build scripts and checks `CloudflareExchangeFormat.class` in `main.jar`; enforced by `scripts/build_release.ps1` so stale sidecars cannot ship on Windows.
- `scripts/sidecar_runtime.py` (tests: `sidecar_runtime_test.py`; with `CS_TEST_PACKED_SIDECAR`, `CS_TEST_SIDECAR_JAVA` and `CS_TEST_OTHER_JAVA` also the real sidecar with archives that do not fit):
  - What a plugin's process starts with: `pack` (two JARs with the guards inside), `java` (a small Java runtime linked from a JDK 21 of the PC; `jdeps` and `RuntimeCheck.java` prove that no part is missing), `archive` (`classes.jsa`, the classes every plugin loads, from `sidecar/cs-sidecar/class-list.txt`; proved with `-Xshare:on`), `record` (writes that list anew). The sidecar's folder has `java.options`, and the app starts Java in that folder with a class path written the same way, else the archive does not fit; then every start is 0.5 s slower and the log has a warning.
- `scripts/check_verify_window.py`:
  - Native `cloudstream-verify` browser/window test harness (WebView2 on Windows, WebKitGTK under X11 on Linux) verifying redirects, `BrowserClear`, multi-origin terminal order, and domain/host-only/expiry/session cookies (`*.localhost`).
- `scripts/check_verify_card.py`:
  - Windows check of site checks on a stand-in app window, with a local page laid out like Cloudflare's: two checks run out of sight at full speed, a check that ends there is never seen, and one that needs the viewer comes onto the card, one site at a time; no page is touched, scrolled or loaded again by the app; the box is in view, the page in dark, no keyboard taken; the card follows, hides and closes with the app and stays with a site after a press; "Load again" is offered after 20 s; presses before the box cost nothing, three refused answers end a check.
- `scripts/check_verify_log.py`:
  - Windows check of the detailed log with local pages full of marked secrets: a check that passes by itself, the usual course with a pass from before, a refused one, one loaded again by the viewer, a skipped one, and nothing of it while the log is off. `--out folder` writes each one's lines to read.
- `scripts/check_lab.py` (Windows; plan and judgement `check_lab_plan.py`, tests: `check_lab_plan_test.py`):
  - A test window apart from the app in which a person meets the same real sites in several versions of `cloudstream-verify` (as shipped, and on the card from the start: a `--features check-lab` build, `cloudflare_window/src/check_lab.rs`), with a table and an answer at the end. `check_lab_try.py` tries it out with the made-up sites of `check_lab_pages.py`.
- `scripts/check_resolve_pages.py`:
  - Checks plugins' hidden pages after a site check with local pages, one window at a time: a group of three gets its videos in time with the site's clearance and nothing else, and a page that meets a check ends early. `--measure 3` (Windows) prints what they cost.
- `scripts/measure_site_checks.py` (tests: `measure_site_checks_test.py`):
  - Windows: processor time, memory and waiting time of site checks with local pages (first and next check, checks out of sight, one on the card with others waiting, after a pass, and with `--app` the whole app with its card).
- `scripts/check_plugin_pages.py`:
  - Windows check of the web pages in plugins' settings (`cloudstream-verify --pages`) with local pages on a stand-in app window: sign-in, cookies, scripts, calls to the plugin, redirects, second windows, place on the app, one profile per plugin, nothing left running, nothing from the home network (about 10 s).
- `scripts/prepare_sidecar_repo.sh <repo>` (Linux): clones/fetches the pinned client, applies `sidecar/overlay`, runs `patch_extension_loader.py` and installs our Gradle modules (`cs-sidecar`, `api-scanner`); used by `build_release.sh` and `tools/extension_recorder`.
- `scripts/patch_extension_loader.py` (tests: `patch_extension_loader_test.py`):
  - Patches the pinned `ExtensionLoader.kt` after the overlay is applied, where the overlay cannot: the cached-jar check follows `ShadowUiTransform.VERSION`, and `initializePlugin` gives each plugin `PluginAssets.resourcesFor(...)` (its own archive's assets), and the extractor clean-up after each load calls `ExtractorDedupe.dropRepeated` (plugin-runtime overlay `loader/ExtractorDedupe.kt`, tests incl. race tests `ExtractorDedupeTest`): upstream kept one extractor per *name*, dropping 121 of the library's 311 (every mirror domain of Voe, DoodStream, MixDrop, StreamSB…, so `loadExtractor` found nothing for voe.sx links); now only a real repeat (same class, name and `mainUrl`) goes, as the official app keeps every registration; and converted / secured jars and failed-conversion markers follow the plugin's bytes (`PluginJarStamp`: `<jar>.sha256` holds the source SHA-256, removed before a rewrite and written after it), not modification times, so a rolled-back or reverted plugin never runs the refused version's jar. It also has `DexConverter.java` use `runtime.dex.LinearRemoveLocal` (dex2jar's own step takes time by the square of a method's size; tests compare both on made-up methods, with `CS_TEST_DEX_FOLDER` on real plugins). Each patch applies to exactly one place, is already applied, or stops the build.
- `scripts/test_sidecar.ps1`:
  - Runs the JUnit suites of the plugin runtime (with the overlay), `cs-sidecar` and `api-scanner` (`:plugin-runtime:test :cs-sidecar:test :api-scanner:test`, `--continue`); CI's `sidecar-check` job.
- `scripts/run_mutants.sh`:
  - Mutation testing for both Rust (`cargo-mutants`: `--core`, `--crate <name>`, `--diff [ref]`, `--in-diff <file>`) and the JVM sidecar (PITest `1.30.2` + `pitest-junit5-plugin:1.2.3` wired as `pitest` `JavaExec` tasks in `:plugin-runtime` incl. `:android-stubs` overlays, `:cs-sidecar` incl. `CloudflareSolver`/`BrowserFetch`, and `:api-scanner`: `--sidecar [targets]`, `--all`; HTML/XML reports land in `target/mutants/sidecar/<module>/`).
- `scripts/record_sidecar_replies.py`:
  - Executes the JVM sidecar with SampleCine extension and saves sanitized golden JSON responses to `crates/extension_runtime/tests/fixtures/sidecar_replies/`.
- `scripts/build_release.ps1` (Windows PC):
  - Builds `CloudStream_<ver>_x64-setup.exe` (NSIS via `scripts/windows_installer.nsi`) and `CloudStream_<ver>_x64_portable.exe` into `dist/` (`-Kind installer|portable`).
  - Compiles `app_shell` (`cloudstream.exe`) and `cloudflare_window` (`cloudstream-verify.exe`); stages `libmpv-2.dll`, `vulkan-1.dll`, `WebView2Loader.dll` (pinned `Microsoft.Web.WebView2` NuGet, SHA-256 checked), ANGLE's `libEGL.dll` + `libGLESv2.dll` (pinned Electron release, SHA-256 checked; `-AngleFolder`), the sidecar (start script repaired for the `cmd.exe` line limit) and a Java 21 runtime; stops if `vulkan-1.dll` or `WebView2Loader.dll` is missing, not x64, or absent from the installer payload or portable payload.
- `scripts/check_file_lengths.py`: fails on a Rust file outside the tests over 600 lines (clippy only counts functions). Files that were already over are in `scripts/file_length_baseline.txt`: they may shrink, not grow, and their line must go once they are split. Tests: `scripts/check_file_lengths_test.py`.
- `scripts/measure_player.py` (Windows; tests: `measure_player_test.py`): plays a local clip in the real app through a made-up plugin, in a data folder of its own, and prints processor, graphics, memory, start time and dropped frames. `--also` offers more sources, `--power` / `--cores` / `--busy` act like a small busy PC, `--picture` saves what the window shows.
- `scripts/memwatch.py` (`just memwatch`, tests: `scripts/memwatch_test.py`, Linux `/proc`, zero external deps, zero app changes): lightweight standalone terminal memory monitor for both humans (live TUI with `q`/`f`/`r`/`s`/`c`) and fast AI/script reads (`--once`, `--json`, `--regions`, `--record FILE --duration S`). Classifies processes by ancestry only, measures `PSS + SwapPss`, deduplicated DRM GPU VRAM/GTT (`fdinfo`), stale AppImage mounts, and top `smaps` regions. See `docs/MEMORY.md`.
- `scripts/sign_release.sh`: writes `SHA256SUMS` for the release files in a folder, signs it with minisign (`MINISIGN_SECRET_KEY`/`_FILE`, `MINISIGN_PASSWORD`) and checks it against `crates/app_updater/update_signing_key.pub`. The in-app updater refuses releases without it. Run by `release.yml` on tags; by hand see `docs/RELEASING.md`.
- `scripts/build_release.sh` (Linux PC): builds `CloudStream-<ver>-<x86_64|aarch64>.AppImage` for the PC's CPU from `app_shell` (`cloudstream`); `--install-deps` installs Slint/GTK/X11/Wayland, libmpv, WebKitGTK 4.1 (Cloudflare helper), and JDK 21 tools on Debian/Ubuntu (no Node).
- `scripts/ci_test_appimage_commit.sh` (Linux PC): runs local CI gates (`fmt`, `clippy`, `deny`, `audit`, file lengths), `cargo test --workspace`, builds the Linux AppImage, and commits.
- `scripts/vendor/vulkan/`: the vendored x64 Vulkan loader (`vulkan-1.dll`), its Apache-2.0 license and rebuild steps. libmpv imports it; PCs without a GPU driver have none.
- `tools/extension_recorder/` (Linux + Windows; README): crawls a seed repository (AggregatorProvider announces the rest in a sidecar), keeps **video plugins only** through `crates/content_policy`'s `plugin-content-policy` command (excluded ones in `replies/excluded_plugins.json`), then `--mode scan` (default) downloads them and runs `sidecar/api-scanner` → `replies/api_gaps.md` / `.json`, or `--mode load` loads each in sidecar workers, or `--mode smoke` uses each like a viewer (untrusted, a fresh sidecar per plugin: home → search → details → link search → the app's stream check on the best 3) and sorts every failure into `app` (ours) / `timeout` / `site` / `cloudflare` / `empty`, with `known_regional.json` and listing `status: 0` as `expected` → `replies/smoke.md` / `.json`, exit 1 when one is ours. Replies and streams are judged by the app's own code through `tools/plugin_reply_check` (`plugin-reply-check`: `extension_runtime::check_reply`, `playable_links_best_first`, `StreamChecker` + `UreqProbe`; a workspace member outside `crates/` because it wires concrete parts next to `app_services`); A Cloudflare challenge opens the app's verify window for the person running it (`cloudflare_answer` → `tools/cloudflare_answer`: `cloudflare_bridge::spawn_watcher` + `cloudstream-verify`, Verify pressed for them, the call waits while the window is open, passes saved in `cache/cloudflare_passes`), or with `--cloudflare decline` is declined at once in the sidecar's exchange format (`cloudflare_watch`). `--only-repo` reads one repository without an aggregator (e.g. arabic-repo), `--plugins A,B` picks plugins. Each sidecar gets a workspace laid out like the app's data folder (plugins are staged into `extensions/`, the only place the sidecar's path jail loads from). Modules: `catalog`, `content_filter`, `api_scan`, `load_test`, `smoke_run`, `smoke_steps`, `smoke_report`, `failure_kind`, `reply_check`, `cloudflare_watch`, `sidecar_process`, `sidecar_env`, `http_fetch`, `tool_log`; tests `*_test.py` (CI `project-rules`; `cloudflare_watch_test.py` has the decliner's race tests).

#### GitHub Actions (`.github/workflows/`)
- `ci.yml`: on every push and pull request to `main`: format, clippy and Rust tests on Windows; clippy and Rust tests on Linux (`rust-linux`, Slint/WebKitGTK deps, Unix-only code); `cargo deny` + `cargo audit` (`supply-chain`, also weekly); the file-length check (`project-rules`); sidecar Kotlin tests (`sidecar-check`: plugin runtime + `cs-sidecar`, `scripts/test_sidecar.ps1`). **No** npm/Tauri frontend CI (archive only). `just gates` covers fmt/clippy/test/deny/audit/lengths (not the sidecar job).
- `release.yml`: builds the three release files on GitHub (Windows x64; AppImage on x86_64 and ARM runners) when a `v*` tag is pushed or when run by hand; a tag also drafts a release. See `docs/RELEASING.md`.

#### Sibling Reference Repositories
- `..\source code/`: Official CloudStream Android Kotlin codebase (`app/`, `library/`, `shared/`).
- `..\refrence code that can be copied from/codebase/`: Pinned `CS3-desktop-client-unofficial` codebase containing `android-stubs` and `plugin-runtime`.

---

## 3. Subsystem Lifecycles & Data Flow Diagrams

### Extension Execution & Crash Recovery

```mermaid
sequenceDiagram
    participant UI as Slint / Service
    participant GW as RpcProviderGateway
    participant TR as SidecarProcessTransport
    participant JV as cs-sidecar (JVM)
    participant EX as Extension (.cs3)

    UI->>GW: search(provider, query, page)
    GW->>TR: call("search", json_params, timeout)
    TR->>JV: JSON-lines over stdin
    JV->>EX: provider.search()
    EX-->>JV: Kotlin SearchResponse
    JV-->>TR: JSON-lines over stdout
    TR-->>GW: raw serde_json::Value
    GW-->>UI: Result<SearchPage, GatewayError>

    Note over TR,JV: Crash Handling & Self-Healing
    JV--xTR: JVM Process Dies
    UI->>GW: next call
    GW->>TR: call(...)
    TR->>TR: Restart JVM Process
    TR->>JV: Replay remembered load_extension calls
    TR->>JV: Send original call
```

---

### Video Stream Resolution, Open Gate & Fallback

Product path: `playback_session` (`open_with` / `run_open`) + `ui_slint` playback watch. Stream probes use `StreamChecker` + `DEFAULT_STREAM_USER_AGENT`; HLS / header-bearing progressive may go through `stream_proxy` (`app_shell::stream_proxy_router`).

```mermaid
flowchart TD
    Start[User selects title / episode] --> CheckCache{TitleCache Lookup}
    
    CheckCache -- Fresh (<20 min) --> PlayCached[May start last-good / fresh seed at once]
    CheckCache -- Stale (20m - 24h) --> ProbeStale[Probe best stale streams short window]
    CheckCache -- Miss --> FullSearch[Start link search]
    
    ProbeStale -- One works --> PlayCached
    ProbeStale -- None work --> FullSearch
    
    PlayCached --> BgSearch[Fresh search continues]
    FullSearch --> Gate[Open gate: full search+check / skip / 60s total; 30s empty fail]
    Gate --> StreamChecker[StreamChecker: concurrent Range probes + Chrome UA]
    
    Gate -- Best working ready --> StartMpv[MpvPlayer::play via RoutedPlayer / proxy]
    StartMpv --> Monitor[ui_slint playback_watch]
    
    Monitor -- Stream Failed --> Fallback[switch_source: next working candidate]
    Fallback --> StartMpv
    
    BgSearch --> SaveCache[Save verified links to TitleCache]
```

---

### Subtitle Ingestion & Local Normalization

```mermaid
flowchart LR
    Provider[Provider Subtitle Track] --> Prefetch[SubtitlePrefetch: Filter by user language preference]
    Prefetch --> Fetcher[UreqSubtitleFetcher: Size cap & provider headers]
    Fetcher --> Normalize[normalize_subtitle: Unpack ZIP/GZ, convert UTF-16/CP1252 to UTF-8]
    Normalize --> Cache[SubtitleCache: Write to <data>/subtitles/<hash>.vtt]
    Cache --> Attach[MpvPlayer::add_subtitles: Local file attachment only]
```

---

## 4. Code Navigation Guide ("Where is X?")

| Component / Task | File Location |
|---|---|
| **Product UI (Slint)** | `crates/ui_slint/ui/`, `crates/ui_slint/src/bridge/` |
| **Settings (menu, categories, search)** | `crates/ui_slint/ui/settings*.slint`, `ui/extension_tiles.slint`, `ui/extensions_{plugins,repos}.slint`; `src/bridge/settings_sections.rs`, `src/settings_search.rs`, `src/installed_filter.rs`, `src/plugin_filter.rs`, `src/repository_filter.rs`; pictures at five window sizes: `tests/settings_layout_tests.rs` |
| **Stream open / check gate** | `crates/playback_session/` (`open_with`, `run_open`, `open_gate`, `open_run`) |
| **Plugin updates (check, notice, update)** | `docs/PLUGIN_UPDATES.md`; `app_services/src/plugin_updates.rs`, `plugin_change_run.rs`, `plugin_catalog.rs`, `extension_update.rs`, `plugin_change.rs`, `plugin_recovery.rs`, `plugin_change_claims.rs`, `extension_startup.rs`; `extension_repo/src/{plugin_disk,change_journal,recovery_plan,recovery_steps,plugin_replacement,rollback_store}.rs`; `ui_slint/src/plugin_rows.rs`, `bridge/plugin_update_callbacks.rs`, `bridge/extension_catalog.rs` (`check_plugin_updates_at_launch`), `ui/plugin_updates.slint` |
| **Live TV guide / zapping** | `docs/LIVE_TV.md`; `app_services/src/live_content.rs`; `ui_slint/src/live_guide_*.rs`, `bridge/live_guide*.rs`, `bridge/channel_playback.rs`, `bridge/channel_zapping.rs`, `ui/live_guide.slint`, `ui/channel_overlay.slint` |
| **Launch & Home refresh** | `ui_slint/src/bridge/{plugin_startup,home_loading,arrived_rows,home_refresh}.rs`, `home_timing.rs`; `app_services/src/{extension_on_demand,home_rows}.rs`; `extension_runtime/src/plugin_worker_starts.rs`; `storage/src/plugin_provider_store.rs` |
| **Stream that broke off (lost connection)** | proxy: `stream_proxy/src/{patience,resumed_body}.rs`; end or interruption: `app_services/src/playback_resume.rs` (`has_ended_early`); asking the hosts: `playback_session/src/ask_again.rs`; `ui_slint/src/interruption.rs` (rules), `bridge/stream_recovery.rs`, `ui/stream_interruption.slint`; tracks and pause kept: `player_mpv/src/{kept_tracks,track_keeping}.rs`; real libmpv: `app_shell/src/stream_drop_live_tests.rs` |
| **Playback failure fallback** | `crates/ui_slint/src/playback_watch.rs`, `bridge/stream_opening.rs` (`switch_source`); a source that failed in the player stays broken for the rest of the video (`player_failures.rs`, `Session::sources_seen`) |
| **Plugin settings (the plugin's own screens + plain list)** | `docs/PLUGIN_SETTINGS.md`; sidecar `sidecar/settingsui/*`, `PluginSettings*.kt`, overlay `android-stubs` (`android/view`, `android/widget`, `android/content/res`); `core_model/src/plugin_settings_ui.rs`, `plugin_page.rs`; `extension_runtime/src/{rpc_settings_ui,plugin_worker_settings_ui}.rs`; `app_services/src/plugin_settings*.rs`; `ui_slint/src/{settings_ui_worker,settings_ui_place}.rs`, `ui/plugin_settings_{surface,dialog}.slint`, `bridge/plugin_settings_{surface,calls,input,pages,dialog}.rs`; web pages: `plugin_pages/`, `cloudflare_window/src/pages/` |
| **Self-updater** | `crates/app_updater/`; Slint wiring `ui_slint/src/bridge/update_callbacks.rs` |
| **WebView2 runtime check / install** | `crates/webview_runtime/`; Slint `ui/webview_dialog.slint`, `src/webview_prompt.rs`, `bridge/webview_dialog.rs`; wiring `app_shell/src/webview_wiring.rs` |
| **Direct video, ANGLE, what the PC decodes** | `crates/video_layer/`, `vendor/glutin/`; player side `player_mpv/src/{direct_output,video_outputs,load_gate}.rs`; UI `ui_slint/src/bridge/{app_window,direct_video}.rs`; wiring `app_shell/src/video_wiring.rs` |
| **Sources without sound or of another video** | `app_services/src/{source_flaw,title_length,mp4_head,matroska_head,playlist_head}.rs` (check), `playback_session/src/open_gate.rs` (ranking), `player_mpv/src/{sound_watch,length_watch}.rs`, `ui_slint/src/flaw_watch.rs`, `bridge/source_flaws.rs` (while playing) |
| **"Switch to a smoother source"** | `player_mpv/src/{playback_health,stream_notice}.rs`, `ui_slint/src/smoother_source.rs`, `bridge/smoother_switch.rs` |
| **Subtitles earlier / later** | `player_api/src/subtitle_delay.rs`, `app_services/src/subtitle_timing.rs` (how long a delay lasts), `player_mpv/src/subtitle_delay.rs`; `ui_slint/src/subtitle_timing_text.rs`, `bridge/subtitle_timing.rs`, `ui/subtitle_timing.slint`; "Match a line": `subtitle_store/src/subtitle_lines.rs`, `bridge/subtitle_line_match.rs` |
| **Subtitles found online** | `crates/online_subtitles/` (search, ranking); `ui_slint/src/{missing_subtitles,online_subtitle_query,online_subtitle_list,online_subtitle_text}.rs`, `bridge/online_subtitle_{search,panel}.rs`, `ui/online_subtitles.slint` (key O); files: `app_shell/src/online_subtitle_files.rs` |
| **OS display/sleep keep-awake** | `crates/display_awake/`; policy `ui_slint/src/keep_awake_policy.rs`, bridge `ui_slint/src/bridge/keep_awake_sync.rs`; wiring `app_shell/src/main.rs` |
| **egui shell (reference only)** | `crates/ui_app/` (workspace `exclude`) |
| **Service Construction Root** | `crates/app_shell/src/service_wiring.rs` |
| **OS Data Folder & Logs Setup** | `crates/app_shell/src/app_paths.rs`, `logging_setup.rs`, `log_category.rs`, `debug_logs.rs` |
| **Sidecar Process Transport** | `crates/extension_runtime/src/sidecar_process_transport.rs` |
| **Local stream proxy** | `crates/stream_proxy/`; wiring `crates/app_shell/src/stream_proxy_router.rs` |
| **Default stream User-Agent** | `crates/core_model/src/stream_user_agent.rs` (`DEFAULT_STREAM_USER_AGENT`) |
| **Stream HTTP probe** | `crates/extension_repo/src/http_probe.rs`; used by `app_services::StreamChecker` |
| **Sidecar JSON-Lines RPC Gateway** | `crates/extension_runtime/src/rpc_provider_gateway.rs` |
| **Per-plugin worker pool** | `crates/extension_runtime/src/plugin_worker_pool.rs`, `plugin_worker_maps.rs` |
| **libmpv FFI & Loaders** | `crates/player_mpv/src/mpv_api.rs`, `libmpv_locator.rs` |
| **SQLite Schema Migrations** | `crates/storage/src/schema_migrations.rs` |
| **Subtitle Cleaner & Decompressor** | `crates/subtitle_store/src/normalize_subtitle.rs` |
| **Stream Title Disk Cache** | `crates/title_cache/src/title_cache.rs` |
| **Delete all saved data** | `crates/app_shell/src/wipe_helper.rs`, `data_wipe.rs`; Slint Settings > Storage |
| **Release scripts & workflow** | `scripts/build_release.ps1`, `scripts/build_release.sh`, `.github/workflows/release.yml`, `docs/RELEASING.md` |
| **Portable exe launcher** | `crates/portable_launcher/` (launches `cloudstream.exe`) |
| **Plugin compatibility check (smoke)** | `tools/extension_recorder/` (`--mode smoke`), `tools/plugin_reply_check/`, `tools/cloudflare_answer/` |
| **Workspace Coding Invariants** | `RULES.md` |

---

## 5. Step-by-Step Modification Recipes ("How do I do X?")

### Recipe 1: Adding a Slint UI callback / bridge hook

1. **Slint UI**: Add the property/callback in the relevant `.slint` under `crates/ui_slint/ui/`.
2. **Bridge**: Wire it in `crates/ui_slint/src/bridge/` (call into `UiServices` / `app_services` / `playback_session`; keep UI thread free — spawn work and use request tickets / generations for late answers).
3. **Services**: Prefer extending `app_services` (or `playback_session`) rather than putting I/O in the bridge.
4. **Check**: `cargo check -p ui_slint` (or `cargo run -p app_shell`). See `crates/ui_slint/README.md` for bridge pitfalls.

---

### Recipe 2: Changing a Slint layout or screen

1. **Location**: `crates/ui_slint/ui/` (screens/widgets) and matching bridge modules under `crates/ui_slint/src/bridge/`.
2. **Pure rules**: Prefer tested Rust helpers next to the bridge (e.g. `source_menu.rs`, `browse_filters.rs`) over logic in `.slint`.
3. **Check**: `cargo run -p app_shell` / `just run`.

---

### Recipe 3: Adding or updating an Application Service

1. **Location**: `crates/app_services/src/`.
2. **Design Limits**:
   - Files ≤ 600 lines. Functions ≤ 40 lines, ≤ 4 arguments.
   - Accept collaborators via traits (`Arc<dyn ProviderGateway>`, stores, `Arc<dyn Clock>`).
   - Log significant lifecycle steps with `tracing::info!` and warnings with `tracing::warn!`.
3. **Export**: Declare module and re-export in `crates/app_services/src/lib.rs`.
4. **Wire in Composition Root**: Update `build_services` in `crates/app_shell/src/service_wiring.rs` to construct the service.

---

### Recipe 4: Adding a database migration and store method

1. **Append Migration**: In `crates/storage/src/schema_migrations.rs`, append a new SQL string to `MIGRATIONS`:
   ```rust
   const MIGRATIONS: &[&str] = &[
       // ... existing migrations
       "ALTER TABLE bookmarks ADD COLUMN custom_tag TEXT;",
   ];
   ```
   *Never modify or reorder existing migrations.*
2. **Implement Store Query**: In the target store (e.g. `bookmark_store.rs`), implement methods using rusqlite named parameter bindings (`params![...]`).
3. **Write Unit Test**: Use `Database::open_in_memory()` to verify migration execution and query behavior.

---

### Recipe 5: Modifying stream checking or playback fallback

1. **Stream Checking**: `crates/app_services/src/stream_checker.rs` (Range probe via `UreqProbe`; default UA `DEFAULT_STREAM_USER_AGENT`).
2. **Open / wait gate**: `crates/playback_session/src/open_gate.rs` + `open_run.rs` (`FIRST_WORKING_SECS` = 30 empty fail, `TOTAL_SECS` = 60 then start best working; skip starts best so far).
3. **Proxy routing**: `crates/app_shell/src/stream_proxy_router.rs` (HLS or progressive with headers/referer; never DASH).
4. **Playback fallback**: `crates/ui_slint/src/playback_watch.rs` + `bridge/stream_opening.rs` (`switch_source`) when status goes `Failed`.

---

### Recipe 6: Writing concurrent code and mandatory race tests

> [!IMPORTANT]
> Any file introducing or modifying shared state across threads (`Mutex`, `RwLock`, atomics, channels, worker threads) **must include race tests** in the same change.

Required race test elements:
1. **Multi-threaded Stress Testing**: Spawn multiple threads running hundreds or thousands of iterations while asserting state invariants hold.
2. **Deterministic Interleaving**: Step through known race edge cases (e.g. source switch arriving precisely when stream probe finishes).
3. **Proof of Failure**: Verify that removing synchronization or generation guards causes the test to fail.
4. **Generation Counters**: Protect asynchronous requests with a generation `u64` to discard stale thread completions.

---

## 6. Invariants, Quality Gates & Project Rules (RULES.md)

All code must pass these quality gates. They run once, when all stages of a task are finished, not per change or commit (RULES.md §8):

| Check | Tool / Rule | Constraint |
|---|---|---|
| **Formatting** | `cargo fmt --all -- --check` | Standard Rust formatting (`rustfmt.toml`). |
| **Lints** | `cargo clippy --workspace --all-targets -- -D warnings` | Zero warnings permitted across workspace. |
| **File Limit** | `python scripts/check_file_lengths.py` | ≤ 600 lines per non-test Rust file (clippy counts functions only). |
| **Function Limit**| Clippy `too_many_lines` | ≤ 40 lines per function. |
| **Parameter Limit**| Clippy `too_many_arguments` | ≤ 4 parameters per function (use structs for more). |
| **Complexity** | Clippy `cognitive_complexity` | ≤ 10 per function. |
| **Panics / Unwraps**| Clippy restrictions | Deny `unwrap_used`, `expect_used`, `panic`, `unreachable`, `todo`. |
| **Indexing** | Clippy `indexing_slicing` | Denied. Must use `.get()` or pattern matching. |
| **Unsafe Code** | `#![forbid(unsafe_code)]` | Forbidden everywhere except localized `#[allow(unsafe_code)]` in `cloudflare_window/src/windows_presentation.rs`, `display_awake/src/windows_backend.rs`, `video_layer/src/windows_*.rs`, `player_mpv` (libmpv FFI/GL, surface address), `extension_runtime` (OS sandbox spawn), and `ui_slint` (generated bindings / GL texture borrow). |
| **Token Safety** | `core_model::redact_url` | Never log sensitive tokens or complete signed stream links. |
| **No real names** | manual review | Never mention a real plugin or plugin-repository name in code, comments, file names, branches, or commits: use made-up names, fingerprints, or env vars (RULES.md §14). |
| **License Check** | `cargo deny check` | Validates GPL-3.0 compatibility and dependency advisories. |
| **Vulnerabilities** | `cargo audit` | Known security advisories for the locked dependencies. |

---

## 7. Developer Commands & Environment Variables

### Daily Developer Commands
```powershell
# Run every quality gate (fmt, clippy, tests, deny, audit, file lengths): once, when all stages are finished
just gates

# Run all unit and integration tests across workspace
cargo test --workspace

# Run the Slint desktop shell (product UI)
cargo run -p app_shell
# just run

# Build the Kotlin JVM extension sidecar
just sidecar

# Run Kotlin sidecar JUnit tests
powershell -File scripts/test_sidecar.ps1

# Windows x64 release files into dist/: NSIS installer + single-file portable exe (-Kind installer|portable)
powershell -File scripts/build_release.ps1

# Linux AppImage for this PC's CPU; first run: scripts/build_release.sh --install-deps
scripts/build_release.sh

# External memory monitor (Linux /proc, zero app changes): live TUI, --once, or --json for fast AI reads
just memwatch
just memwatch --json --regions

# GitHub builds all of them: .github/workflows/release.yml (manual run, or a v* tag makes a draft release)
```

### Environment Variables
- `CS_DATA_DIR`: Base path for data storage (defaults to `%LOCALAPPDATA%\CloudStreamRs` on Windows, `~/.local/share/cloudstream-rs` on Linux).
- `CS_SIDECAR_HOME`: Directory containing `cs-sidecar` distribution (`bin/cs-sidecar.bat`).
- `CS_SIDECAR_JAVA_HOME`: JDK 21 installation path for the sidecar.
- `CS_LIBMPV_PATH`: Explicit file path to `libmpv-2.dll` / `libmpv.so`.
- `CS_VERIFY_HELPER`: Explicit file path to the `cloudstream-verify` binary (`cloudflare_window`).
- `CS_PAGES_ALLOW_LOCAL`: `1` lets web pages of plugins come from this computer, for tests with local pages (`scripts/check_plugin_pages.py`). Never set it otherwise: it keeps plugins out of the home network.
- `CS_WEBVIEW2_PROBE`: `missing`, `unsupported` or `installed` pretends that WebView2 status (`app_shell::webview_wiring`), to try the WebView2 dialog on a PC that has the runtime. It pretends only for the launch check: Install runs Microsoft's real setup and the check after it reads the real registry.
- `CS_VERIFY_GPU` (alias: `CS_WEBVIEW2_GPU`): `on` lets the Cloudflare helper use the GPU on Linux (WebKitGTK `HardwareAccelerationPolicy::Always`, skipping `WEBKIT_DISABLE_DMABUF_RENDERER` / `GDK_GL`) and Windows (WebView2; off by default on both platforms to save memory, `cloudflare_window::webview_memory`). `CS_WEBVIEW2_EXTRA_ARGS` adds WebView2 browser switches, for measuring a candidate.
- `CS_VIDEO_RENDERER`: `gpu` (what every start uses), `texture` or `cpu`, for finding a problem; not a setting (an old stored `video_renderer` is not read). `gpu`: on Windows direct video (above, `crates/video_layer`), elsewhere a texture of the window's OpenGL context; `texture`: the texture on Windows too; `cpu`: pictures in memory, also what is used when the window has no OpenGL. Whatever fails falls back in this order for the rest of that run.
- `CS_VIDEO_ADAPTER`: the start of a graphics card's name (`AMD Radeon(TM) Graphics`): direct video uses that one instead of the system's first, to try a laptop's built-in graphics on a PC with two cards.
- `CS_WINDOW_LIBRARY`: `driver` draws the window with the graphics driver's OpenGL instead of ANGLE (Windows), which also leaves direct video out.
- `CS_MPV_LOG`: When set, enables verbose internal libmpv console logging (`terminal=yes, msg-level=all=v`) and keeps verbose mpv event logs (`"v"`) forwarded into `player-logs.jsonl` even when the Settings debug switch is off.
- `CS_PORTABLE_EXE`: Set by `portable_launcher` to the outer portable `.exe` path so `app_updater` and `wipe_helper` know the portable binary location.
- `CS_PAYLOAD_ARCHIVE` / `CS_PAYLOAD_ID`: Used at compile time by `crates/portable_launcher/build.rs` to embed the compressed runtime archive and its fingerprint.
- `CS_OUT_DIR`: Output directory override for `scripts/build_release.sh` and `scripts/ci_test_appimage_commit.sh`.
- `CS_TEST_SAMPLECINE_CS3`, `CS_CACHE_VIDEO`, `CS_FROM_START_VIDEO`, `CS_BENCH_VIDEO`, `CS_TEST_VIDEO_URL`, `CS_TEST_SUBTITLE_URL`, `CS_TEST_TS_SEGMENT`, `CS_ONLINE_TITLES` / `CS_ONLINE_ANSWERS`: Inputs for live/ignored T4 integration tests and `scripts/record_sidecar_replies.py`.
- Packages (`scripts/build_release.ps1`) carry `libmpv-2.dll`, ANGLE's two files, `sidecar\` and `jre\` next to the program; the app finds them there (`sidecar_discovery::bundled_install`). A `portable.txt` next to the program makes it keep its data in `data\` beside it (`app_paths::portable_data_dir`).
- `CS_RECORDER_SEED_URL` / `CS_RECORDER_AGGREGATOR` / `CS_RECORDER_KNOWN_REGIONAL`: extension recorder seed repository, aggregator plugin, and optional known-regional JSON path. `CS_TEST_OFFICIAL_REPO_URL`, `CS_TEST_OFFICIAL_PLUGIN`, `CS_TEST_OFFICIAL_PROVIDER`, `CS_TEST_REPOS_DB_URL`, `CS_TEST_*_PROVIDER`, `CS_TEST_HOMEMEDIA_PREFS` / `_NAME`: real inputs for ignored live tests (never written in code or commits: RULES.md §14).
- `RUST_LOG`: Tracing filter directive (e.g. `RUST_LOG=cloudstream=debug,ui_slint=debug,playback_session=debug`).

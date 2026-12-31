# app_services

Use-case services the UI calls. Collaborators are trait objects or stores so services are
tested with fakes and wired to real implementations only in `app_shell`. The UI-facing bundle is
`UiServices`.

| Piece | Responsibility |
|---|---|
| `RepositoryService` | Add/remove repositories, list plugins, build catalog index, import discovered repos. `plugin_catalog.rs` keeps the lists: a slow, older reading never replaces a newer one |
| `PluginChangeRun` | One press of Install, Update or Update all. When a download is not the listed file, the repository's list is read again (at most once per repository) and the plugin tried once more: docs/PLUGIN_UPDATES.md |
| `ExtensionService` | Install/uninstall/update `.cs3` (an update keeps the old file until the new one loads; `plugin_update` / `outdated_plugins` use the official newer-version rule, but the viewer presses Update instead of auto-update, an owner-approved deviation: docs/PLUGIN_UPDATES.md), load into the gateway, trust flag, resident worker cap, provider list (`providers()` for Search/Browse; `home_providers()` / `select_home_provider()` / `extension_for_provider()` / `pick_preview_candidates()` in `home_providers.rs` for enabled `has_main_page == true` Home providers and featured preview sampling) |
| Plugin changes | `plugin_change.rs`: one journaled engine for install, update, Revert and reinstall (typestate steps, a single SQLite commit point). `plugin_recovery.rs`: `reconcile` / `recover_all`, run after any failure and at launch, quarantining a file that matches no recorded version ("Needs reinstalling", an owner-approved deviation). `plugin_change_claims.rs`: per-plugin claims, within a window and across windows through `extensions/.locks/`. `extension_startup.rs`: recover, then load each plugin under its claim. `extension_on_demand.rs`: what each plugin registered is saved for its exact file and app version, so the next launch offers it without running it (`register_known`, then `load_pending` for the rest). See docs/PLUGIN_UPDATES.md |
| `PluginIndex` | In-memory searchable index of plugins across repositories |
| `CatalogService` | Multi-provider search, home page shelves (`home_for_provider` skips the gateway when `!provider.has_main_page`), title details (`is_live_provider` / `is_live_media`: live TV, docs/LIVE_TV.md) |
| `BrowseService` (`BrowseClient`) | TMDB Discover browse (genre/year/rating filters) |
| `TrailerService` | A title's trailers to streams (port of `getTrailers`: at most three, extractors first, a `raw` trailer's own address when they find nothing) |
| `StreamResolver` | Title/episode → playable links (retry empty/timeout, extractor fallback, best-first sort) |
| `LinkSearch` | Streaming link-search poll protocol over the gateway |
| `StreamChecker` / `LinkHealth` | HTTP Range probes (run serially by `playback_session`; `check_worker_count` is exported but unused) |
| `PlaybackService` | Start/pause/seek/volume/cache limits, resume position, progress every 5 s, resume-pointer rules (only for `PlaybackKind::Title`; none for a live channel or a trailer); a place is stored only from a stream that really played and is not far too short for the title (`playback_resume::place_reached`); a stream that ended below 90 % of its known length was interrupted (`has_ended_early`): it keeps its place and is not watched; `PlaybackLinkHooks` (`getVideoInterceptor` + `extractorVerifierJob`; provider subtitles keep direct download, an approved deviation) |
| `subtitle_timing` | How far the open video's subtitles are moved (`move_subtitles`, `set_subtitle_delay`); kept for another source or subtitle of that video, gone with the next video and when playback stops, as in the official app |
| `InterceptedFetcher` | Streams HTTP fetches through an open sidecar `getVideoInterceptor` (RAII body close); used by `StreamChecker` and `app_shell::InterceptedUpstream` |
| `RoutedPlayer` / `RequestRouter` | Wrap any `VideoPlayer` so a router (e.g. stream proxy) can rewrite each `play` |
| `LibraryService` | Bookmarks, continue-watching (max 20), resume pointers, the language group (dub/sub) last chosen per title |
| `SettingsService` | Typed settings (see below) |
| `clear_key` / `stream_label` | ClearKey DRM key normalization, pipe-URL header extraction, stream labels & kinds |
| `Clock` / `SystemClock` / `ServiceError` | Injectable wall clock and unified service error envelope |
| `measure_storage` / `clean_regenerable` | Data-folder size breakdown and regenerable cleanup |
| `CleanupScheduler` / `CleanupHandle` / `StorageCleanupRunner` | Single-worker post-Home + hourly hygiene, storage-cap enforcement, and manual cleanup (resets hourly cadence) |

### Settings (`SettingsService` + sibling modules)

One `impl SettingsService` per group: providers / debug / autoplay / skip lookup / sources-valid-from
(`settings_service.rs`); audio & subtitle languages (`language_settings.rs`, up to 4 preferred
subs, the only ones downloaded); preferred resolution (`preferred_resolution_setting.rs`, default 1080p); stream proxy;
video cache size & ahead share; storage cap GB; plugin worker limit & park-during-playback switch; Cloudflare allowed hosts;
home provider; preferred anime group (`dub_setting.rs`, Subbed by default — owner-approved deviation; plus poster Dub/Sub badge toggles and multi-select search Sub/Dub filter `matches_dub_filter`).

### Stream check

`StreamChecker::check` asks the host for the first bytes via `HttpProbe`. `LinkHealth::Working` carries
the size, embedded subtitle languages and `SeekSupport` (`FromStartOnly` when the host ignored the
range, so it can only be read from its start; `seek_support.rs`); `Broken` is a log-ready reason. `ask` is the same,
but tells a host that is out of reach apart from one that refuses.

`flaw` says why a stream that works is a bad choice, only when the bytes read prove it: `NoSound`
(a picture and surely no sound, in the stream or in separate audio files) or `WrongLength`
(`source_flaw.rs`, which reads `mp4_head.rs`, `matroska_head.rs` and `playlist_head.rs`). How long a
title should be is `ExpectedLength` (`title_length.rs`): too short is under half the runtime with 5
minutes missing, or under 90 s when it is unknown; too long is over 3 times the runtime and an hour
more, or an episode over 4 h. Only films and episodes are judged, by a runtime of 1 to 300 minutes.
The official app plays whatever ranks first by quality: an owner-approved deviation.

`check` takes the link mutably. When the host answers HTTP 403 to the browser User-Agent and the
link names none of its own, it asks once more as a media player (`FALLBACK_STREAM_USER_AGENT`);
if that works, the link keeps that User-Agent, so the player and stream proxy send it too (some
live-TV hosts refuse every `Mozilla/5.0` agent). CloudStream Android always sends the browser
one: an owner-approved deviation.

Test: `cargo test -p app_services`.

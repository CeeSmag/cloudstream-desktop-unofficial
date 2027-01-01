# ui_slint

The product UI (Slint 1.19, edition 1.19, Deep Obsidian Cinema theme + custom TV controls in
`ui/controls.slint` and vector `Path` icons in `ui/icons.slint`). `.slint` files in `ui/` draw; Rust in
`src/bridge/` connects them to `app_services` and never blocks the window: every slow call runs on a
worker thread (`background_work.rs`) and comes back as a `UiEvent` (`src/ui_events.rs`), drained by a
200 ms timer.

| Part | Responsibility |
|---|---|
| `bridge/app_start.rs` | window, wiring, plugin load, the UI tick (200 ms) and the 16 ms video frame timer, which runs only while the player is open. A background result wakes the UI at once (`background_work.rs`: one wake at a time; the tick is the fallback) |
| `bridge/plugin_startup.rs`, `bridge/home_refresh.rs`, `bridge/arrived_rows.rs`, `home_timing.rs` | launch: known plugins are offered without running, the last session's Home shows at once, then the fresh one goes over it in place (unchanged shelves and pictures stay; scroll, focus and the expanded shelf follow their shelf; a row that failed keeps its saved titles). Without a saved Home, rows show as they arrive, in the provider's order. The other plugins load after the fresh Home. `Home shown` in the log says when, per source |
| `bridge/*_callbacks.rs` | screen and settings buttons (home, catalog, details, player, preferences…) |
| `bridge/*_loading.rs`, `bridge/home_preview.rs`, `bridge/title_search.rs` | Home shelves (only enabled `has_main_page == true` providers appear in Home drop-downs via `sync_home_providers` and load shelves; search-only plugins show a dedicated Home empty state while remaining active in Search and Browse), Home Featured Hero Carousel (`ui/home_hero.slint` + `HomePreview` global: HD 1280px `backgroundPosterUrl` with 20% top-biased crop, 500px `logoUrl`, color-coded rating, year, duration, plot, cast, genre chips, one more slide loaded when the viewer steps past the last; `home_preview_item.rs` keeps only the shown texts, never a whole title page; slides turn on their own only among loaded ones and while the banner is seen), top-right provider actions (`HomeActions` in `ui/top_bar.slint`: active provider `PluginSettingsDialog` when `has_settings`, Refresh Home, and provider-scoped Search via `SearchScope`), title pages, Browse (TMDB + provider match), search |
| `bridge/stream_opening.rs`, `bridge/stream_events.rs`, `bridge/subtitle_delivery.rs` | open / refresh sources via `playback_session`; subtitle delivery (preferred languages only, 40 files split evenly, leftovers after discovery, failure refunds; none started without a language) & Sources/Subtitles Focus controls; `bridge/subtitle_language_change.rs` restarts it when the languages change |
| `bridge/player_polling.rs` | playback status on the UI tick; frames on the 16 ms timer |
| `bridge/event_dispatch.rs` + `*_events.rs` | show background results; answers of replaced requests are dropped |
| `request_tickets.rs` | a ticket per request kind (home, search, browse, details, open, skips, channel info / open, asking the sources again) |
| `live_guide_*.rs`, `live_playback.rs`, `bridge/live_guide*.rs`, `bridge/channel_*.rs`, `ui/live_guide.slint`, `ui/channel_overlay.slint` | the Guide list Home of a live-channel provider, one-action Watch, live player mode, PageUp/PageDown zapping (docs/LIVE_TV.md) |
| `playback_watch.rs` | next source on failure (max 3), next episode on end |
| `interruption.rs`, `bridge/stream_recovery.rs`, `ui/stream_interruption.slint` | a film or episode that ends below 90 % of its known length was interrupted: the player stays open at the place ("The connection was lost"), nothing counts as watched and no next episode starts. The hosts of the video's sources are asked at once and then after 2, 4, 8, 10, 10... s for 2 min (`playback_session::ask_again`); when the source answers, it is opened once more with everything as it was (`PlaybackRequest::is_reopened`), another one only when this one refuses, or twice in a row does not answer while the other does. After that the player waits for "Try again" (Space). Three stops at the same place are the end of a file that is cut short. The official app takes a lost connection for a player error and goes to the next source: an owner-approved deviation |
| `flaw_watch.rs`, `bridge/source_flaws.rs` | a source that turns out to have no sound, or a length that shows it is another video than the title: one the app chose is left for the best other one at the same place (at most twice per video), one the viewer picked is only told about; an ended video far too short does not lead to the next episode. `FlawWatch::place` says where any other source goes on: where this one was wanted to start, as long as it has shown nothing. Trailers and channels are only told to have no sound. Not in the official app (owner-approved). Tests: `source_flaws_window_tests.rs` |
| `bridge/app_window.rs`, `bridge/direct_video.rs`, `ui/direct_video.slint`, `bridge/gl_video.rs` | where the video is shown: on the player's own surface behind the window (Windows; the background is see-through only then), as a texture, or as a picture |
| `smoother_source.rs`, `bridge/smoother_switch.rs`, `ui/smoother_source.slint` | "Switch to a smoother source", offered when this PC cannot keep up (key B; gone after 20 s; never by itself) |
| `source_menu.rs`, `track_menu.rs` | player Sources (always sorted by file size, single-select resolution filter, subtitle tags; see "The Sources menu" below) and track menus |
| `subtitle_timing_text.rs`, `bridge/subtitle_timing.rs`, `bridge/subtitle_line_match.rs`, `ui/subtitle_timing.slint` | subtitles earlier or later: the Subtitles panel's Timing row and its panel, keys Z / X (100 ms) and Shift+Z / Shift+X (1 s), typed milliseconds, reset. "Match a line" (`bridge/subtitle_line_match.rs`, only for subtitles the app keeps as files) stops the video and lists the lines around that moment; the chosen one is shown at that time and the video goes on. The delay lives in `PlaybackService`; the screen is told on every tick |
| `missing_subtitles.rs`, `online_subtitle_{query,list,text}.rs`, `bridge/online_subtitle_{search,panel}.rs`, `bridge/subtitle_online_setting.rs`, `ui/online_subtitles.slint` | subtitles found online (`online_subtitles`). By itself for a preferred language that neither the provider nor the video has, once the video plays and the provider's search has ended or brought nothing for 20 s: the best three, through the provider's own delivery (`SubtitleDelivery::submit_online`, one at a time). On request: the list in the Subtitles panel (key O), which also asks which title it is when that is not sure. One search per video under the `OnlineSubtitles` ticket; what was found is ranked anew for another source, and nothing known is asked again. Tests open videos through `bridge/online_subtitle_rig.rs` |
| `skip_segments.rs`, `seek_bar.rs`, `seek_scheduler.rs` | skip parts and prompt, seek bar extras, key seeks |
| `feedback_text.rs`, `check_text.rs` | player pop-ups, buffering text, the opening panel |
| `browse_filters.rs`, `pagination.rs`, `plugin_filter.rs`, `repository_filter.rs` | Browse filters/pagination, plugin & repository search/sort |
| `language_flag.rs`, `language_table.rs`, `language_country.rs` | plugin languages as "🇬🇧 English" (port of the official `SubtitleHelper`; English names instead of the phone's language); one drop-down choice per language |
| `episode_facts.rs`, `episode_identity.rs`, `episode_groups.rs`, `dub_groups.rs`, `poster_badges.rs`, `posters.rs`, `shelf_pager.rs`, `bridge/home_expanded.rs` | Episode facts & upcoming detection (future air date or bracketed `[UPCOMING]` title tag; unlike official CloudStream which only hides the card play icon, playback, auto-next, season Play, and stale resume pointers are all blocked for upcoming episodes with a clear notice — intentional improvement), structural episode identity (`episode_identity.rs`: 1-based fallback numbering per dub group, `(dub, season, episode)` deduplication, canonical ascending playback order for auto-next, and exact-then-structural `(season, episode)` resume matching without silent Episode 1 fallback when a saved episode disappears), episode grouping, Dub/Sub title-page selection (single-group titles do not lock `title_dub_choice` until multiple groups exist: deliberate deviation from official quirk), anime poster Dub/Sub badges & search filter, Home shelf memory rule (a collapsed row builds 10 posters, and only shelves near the viewport build any: `build_shelves_in`, the others keep their place empty; expanded grid shows pages of 20) |
| `home_scroll.rs` | Home keeps its place: Home is rebuilt each time it shows, so its vertical and per-row sideways scroll live in the `HomeScroll` global and come back; only Home pressed on Home, or new shelves, go to the top (`tests/home_scroll_render_tests.rs`) |
| `focus_grid.rs`, `bridge/focus_*.rs`, `performance_text.rs` | remote / keyboard navigation, Settings > Performance texts |
| `ui/settings.slint`, `ui/settings_*.slint`, `ui/extension_tiles.slint`, `bridge/settings_sections.rs`, `settings_search.rs`, `installed_filter.rs` | Settings: a menu made of the left rail's own items, one category on the right. `SettingsView` (global) holds the category, the "Find a setting" search and the row to point out (`SettingsView.show`, `open_settings_at`). A new setting is a `SettingRow` in a `SettingGroup`; name it in the group's `shown`, or its heading stays away when only that row fits a search (checked by `settings_groups_tests.rs`). Plugins and repositories are equal tiles in a `TileGrid`; one search line serves the installed plugins and those to install. `tests/settings_layout_tests.rs` draws every category at five window sizes and fails when something passes the page's edge |
| `startup_progress.rs`, `discovery_progress.rs` | the start-up screen's text/bar and background repo-discovery progress |
| `layer_stack.rs`, `bridge/layer_lifecycle.rs`, `bridge/layer_preload.rs`, `bridge/layer_suspend.rs`, `bridge/layer_restore.rs`, `bridge/layer_snapshots.rs` | 4-layer sliding-window (`N + N-1`) RAM/cache ownership controller (`ActiveLayer`, `Layer2Residency`, `MainTab`, `PlayerOrigin`): keeps at most 1 active Layer 2 tab in RAM while inactive Main-pages suspend to `page_cache` (or SQLite for Library); keeps parent Layer 2 (`N-1`) warm `Full` on `2 -> 3` (instant `Details -> Back`), suspends `N-2` to `page_cache` on normal VOD `3 -> 4` (0 decoded pixels for `libmpv`), keeps `Home` warm `DataOnly` in RAM (never suspended to `page_cache`, still 0 decoded pixels for `libmpv`) during `PlaybackKind::Trailer` previews opened from Details over Home, asynchronously warms suspended Layer 2 `DataOnly` on `4 -> 3` (including `continue_watching` for Home before `HomePage` mounts so Back has zero layout reflow) via cancellable `RequestKind::PagePreload`, routes inactive-tab background arrivals straight to `page_cache`, and keeps Live TV `LiveGuide` metadata `DataOnly` across `2 -> 4 -> 2` |
| `bridge/view_surface.rs`, `bridge/surface_reconcile.rs`, `bridge/surface_registry.rs`, `bridge/asset_store.rs`, `bridge/asset_delivery.rs`, `bridge/asset_placeholders.rs`, `bridge/poster_hydrate.rs`, `bridge/icon_hydrate.rs`, `bridge/home_hero_surface.rs`, `bridge/details_artwork.rs`, `bridge/viewport_hydration.rs`, `bridge/viewport_pitches.rs`, `bridge/details_lifecycle.rs`, `bridge/details_viewport_hydration.rs`, `details_viewport.rs`, `icon_address.rs` | every picture on screen belongs to a **surface** (`ViewSurface`: a poster model, a plugin or repository list, the Home hero, a Details band) that reports its window (none off screen); `reconcile_surface` holds what it shows in `asset_store` (`asset_residency`; unheld pictures go to the PC tier's pool, `MemoryBudget::image_pool_mib`, 0 while the player is open), shows stored ones, loads the rest centre first in the surface's own `ArtworkScope` (cancelled when it leaves the screen) and delivers them per frame (`asset_delivery`, pixels built off the UI thread). Poster tiles show a 16x24 preview while they reload (`asset_placeholders`, 4 MiB cap, cleared by the player). One visibility rule: `reconcile_all_surfaces` after any change of screen; `hide_tab_surfaces` when a tab's data leaves memory. Scroll pitches come from `ui/viewport_layout.slint`. Static Home Hero+shelf skeleton (zero `animation-tick()` redraw churn); canonical Details teardown (`Session` + Slint reset + hidden surfaces + Layer 3 ephemeral `<data>/cache/details_artwork/` wipe + GPU drain redraw); icons at `ArtworkSize::Icon` |
| `bridge/watched_state.rs` | the title page after the player: the Resume / Play button and the episodes' marks are read again from the database (never from the provider) and changed in place; everything else on the page stays. Request kind `WatchedState`; not after a trailer or a live channel |
| `bridge/player_exit.rs`, `player_release_guard.rs`, `playback_plugin_parker.rs` | immediate Layer 4 exit teardown (frame/GL/proxy/session/UI + generation-guarded GL detach and immediate background `libmpv` release + immediate `<data>/sources/` and `<data>/subtitles/` purge), and 20 s playback-settled idle plugin JVM parking |
| `cloudflare_prompts.rs`, `bridge/cloudflare_*.rs` | what the viewer hears of site checks: `PromptQueue` is a pure typed state machine (`OnCard` > `NeedsPermission` > `NeedsInput` > `Failed` > `Verifying` > `Verified`; a check that runs out of sight is not announced; after a tick the card stays up to 10 s, until the site answers or asks once more (`prompt_phase.rs::CARD_LINGERS`); deterministic expiry, same-tier cycling) projected one-way into `CloudflareBannerState` + `CloudflareBannerPhase`. Never drawn in the player, where the button "2 sources need a check" (key V) counts what waits; failures from before or during a video are dropped (`forget_failures`) and a refusal gets a short pop-up. Tests: `tests/player_check_bar_render_tests.rs`, `bridge/cloudflare_drain_tests.rs` |
| `check_card_layout.rs`, `check_page_input.rs`, `bridge/check_card.rs`, `bridge/check_page.rs`, `ui/check_card.slint` | the check card: Slint draws the frame, `cloudstream-verify` puts the site's page exactly inside it (Windows), or sends its picture, which `DrawnPage` draws there pixel for pixel (Linux), so size and place are decided once (`CardLayout`) and sent to both. Nothing in the frame may move: that would redraw the whole window all the time, behind the page. No card under a dialog; over a video only after the player's "2 sources need a check" button. After a late pass the sources are looked for again (at most twice per video) or a search that missed a provider is repeated (once). On Linux the mouse and, after a click in the page, the keys go to the page (`bridge/check_page.rs`; Escape or the page's end gives the keyboard back, in the player to the player). With `CS_VERIFY_WINDOW=own` the check has its own window and the banner says so |
| `bridge/extension_*.rs`, `bridge/repo_list.rs`, `bridge/plugin_list.rs`, `repository_discovery.rs`, `plugin_rows.rs`, `bridge/plugin_update_callbacks.rs`, `ui/plugin_updates.slint` | Settings > Repositories, one repository's plugins, aggregator repo discovery, Settings > Plugins, trust & removal; plugin updates checked once after Home, top-bar notice, outdated plugins first with Update / Update all (docs/PLUGIN_UPDATES.md) |
| `settings_ui_worker.rs`, `settings_ui_place.rs`, `bridge/plugin_settings_surface.rs`, `bridge/plugin_settings_input.rs`, `ui/plugin_settings_surface.slint`, `bridge/plugin_settings_dialog.rs`, `ui/plugin_settings_dialog.slint` | a plugin's own settings screens (`PluginSettingsSurface`): the worker runs a visit on its own thread and passes input on in order, `settings_ui_place` says where the picture goes, the surface shows it over the darkened app and asks before a web page or the clipboard; the plugin is loaded anew after a change. Without a screen of its own a plugin gets the plain list, `PluginSettingsDialog` (`app_services::settings_form`); both use the `PluginSettings` ticket. docs/PLUGIN_SETTINGS.md |
| `webview_prompt.rs`, `bridge/webview_dialog.rs`, `ui/webview_dialog.slint` | Microsoft Edge WebView2 (Windows): read at every launch in the background; after Home, a missing runtime opens the `WebViewDialog` modal (Install / Not now; closing is not remembered, the next launch asks again), the install's progress, the Settings > Site checks row, and the dialog when a Cloudflare check fails for want of it. Texts and the "open by itself" rule are pure (`webview_prompt.rs`); the status comes through `webview_runtime::StatusBoard`, the install through `InstallGate` |
| `text_sanitize.rs`, `windows_fonts.rs`, `flag_font.rs`, `ui/icon.png` | folds mathematical Unicode text, registers Windows fallback fonts and the bundled flag font (`fonts/TwemojiFlags.ttf`, CC-BY 4.0; Windows has no flag glyphs), embeds window/taskbar icon |

Navigation: the whole window is one `FocusScope`; keys a widget does not use bubble to it and go to
`focus_navigation` (Home, grids, title page; Settings hands Down to its menu, Tab to controls).
An open modal (`SecurityDialog`, `WebViewDialog`, `PluginSettingsDialog`) takes every key first; "back" closes it.
Grid column counts and the top bar's narrow/wide layout come from Rust (`follow_window_width`):
reading a size in Slint to choose a layout makes a binding loop.

What the app has to say about itself (plugins, repositories, Home) goes to `app-notice`, which waits while
the player is open; `notice` is for what the viewer just did and for the video. With direct video everything
drawn under the player is seen through it, so `!player-open` belongs on whatever is not the player's.

Notes: no `transform-scale` on tiles (FemtoVG drew nothing for it); no std `Slider` in the player
(dragging drops its binding; `DragBar` instead).
The player's Back button exits fullscreen and returns to a maximized details page.

The mouse pointer is hidden by Rust, not by a `mouse-cursor` binding: Slint hands the pointer to the
OS only while a mouse event is handled, and the controls hide on a timer with no event after it.
`bridge/cursor_sync.rs` sets it on the winit window (feature `pointer-hiding` = slint's
`unstable-winit-030`, on by default) when the player's controls change (`chrome-visibility-changed`)
and on every UI tick; the rule is `cursor_policy.rs`. Slint's `unstable-winit-030` forces X11 and
Wayland on, so the `--no-default-features` lint pass (`just clippy-strict`) leaves the feature out.

A click on the video goes through `click_sorter.rs` instead of Slint's `double-clicked`: the first
click waits 250 ms, a second one inside that is fullscreen (no pause), otherwise the frame tick
pauses. Pausing on each click paused and resumed the video on a double click.

**Sources that can't skip ahead** (the host sends the video only from its start; `SeekSupport` from
the stream check): `from_start_plan.rs` decides where one starts (`StartPlan`: catch up within
`CATCH_UP_LIMIT_MS` = 5 min, else start over) and which jumps go (`seek_allowed`: only inside
`PlaybackStatus.downloaded`). `bridge/stream_opening.rs` applies it when the open starts a stream and
on every switch, with the words of `feedback_text::from_start_feedback`; picking one in the Sources
menu past 5 min first asks (`bridge/start_over_confirm.rs`, `ui/skip_ahead.slint`; an answer for a
video no longer open is dropped). Deviation from the official app (always 0, no jumps): owner's choice.
Tests: `start_over_confirm_window_tests.rs`.

**A list that changes while it is on screen is updated in place** (`set_row_data` / `push` /
`remove` on the one `VecModel`, as `bridge/source_picker.rs::show_rows` does): setting a new model
rebuilds every row, and a click pressed on the old row and released on the new one is lost. The
Sources menu is redrawn on every check result, so most clicks were dropped. A row whose content can
change between press and release takes what it acts on at press time (`SourceRow`'s
`pressed-index`). Test: `source_picker_window_tests.rs`.

**The Sources menu** starts on the preferred resolution of the Settings. That filter is the app's, so
it never empties the list (`SourceFilter::settle`): when no source passes it, all are shown with a
line that says so. While the menu is open it can give way but not come back, or the list would
shrink when the first source of that resolution arrives; every opening decides anew. A filter the
viewer pressed stays, even with nothing to show. While the pointer is on the list, its rows keep
their places and new sources come below them; otherwise the list is best first.

**A size that Rust loads pictures by** (`ViewportEvents`) must be right when `init` runs, and the
`changed` handler must watch the very size that is told. Slint takes the first value it sees as the
start of a watched property, so a wrong first answer is never corrected by itself: the Recommended
row told 20px and its last posters stayed empty. A part inside a layout has no size yet in `init`;
take the page's. Sizes outlive a title (`DetailsViewportState::go_to_start`), and a grid that gets
other columns is looked at again (`surface_registry::follow_columns`). Test:
`pictures_in_view_window_tests.rs`.

**`Session` is a `RefCell` on the UI thread.** Take a borrow, copy out what you need, and let it
go before calling anything that takes `ctx`: a borrow kept across such a call is a panic the moment
that call borrows mutably, and a panic on the UI thread closes the app. A temporary counts too:
`f(ctx, &ctx.session.borrow().x.clone())` keeps the borrow for the whole of `f` (that is how
every title page with a logo or recommended titles crashed). Bind the copy with `let` first.

Test: `cargo test -p ui_slint` (unit + headless render & window constraint tests in `tests/`).
Bridge code can be driven on a real headless window with real services through
`bridge/test_bridge.rs` (`TestBridge`), which is what catches such borrows
(`catalog_events_window_tests.rs`, `event_dispatch_window_tests.rs`).

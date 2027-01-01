# Quality Assurance & Release Verification Runbook (`docs/QA.md`)

Repeatable QA procedures, regression matrix, failure-injection checks, and release sign-off criteria for `cloudstream-desktop-unofficial` (`app_shell` + `ui_slint`).

See also:
- [RULES.md](../RULES.md) — coding standards, §8 gates, §9 test tiers & mandatory race tests
- [docs/RELEASING.md](RELEASING.md) — build, minisign verification, and artifact packaging
- [docs/MEMORY.md](MEMORY.md) — memory budgets and measurement tools (`just memwatch`, `just memory`)

---

## 1. Tiered Verification Matrix

| Tier / Gate | Command | Scope | Frequency |
|---|---|---|---|
| **Format** | `cargo fmt --all -- --check` | Workspace formatting | End of a task / Push / PR |
| **Clippy (Linux / Windows)** | `cargo clippy --workspace --all-targets -- -D warnings` (`-A clippy::cognitive_complexity` with Wayland on Linux; strict with `--no-default-features`) | Lints, zero panics/unwraps, complexity | End of a task / Push / PR |
| **Unused Deps & Docs** | `scripts/check_dead_code.sh` | `cargo-machete` + `-D rustdoc::broken_intra_doc_links` | End of a task / Push / PR |
| **Architecture & Unsafe** | `python3 scripts/check_architecture.py` & `python3 scripts/check_unsafe_audit.py` | One-way crate graph, 0 cycles, `RULES.md` §8 unsafe allowlist + `// SAFETY:` | End of a task / Push / PR |
| **File Lengths & Scripts** | `python3 scripts/check_file_lengths.py` & `shellcheck scripts/*.sh` | 600-line production cap, script unit tests, shell hygiene | End of a task / Push / PR |
| **Supply Chain** | `cargo deny check` & `cargo audit` | License allowlist (`deny.toml`), advisories, yanked crates | End of a task / Push / PR |
| **T1 / T2 / Race / Prop / Slint / BDD** | `cargo test --workspace` (or `cargo nextest run --workspace`) | Unit, integration, deterministic race, `proptest`, headless Slint render/constraints/interaction, Cucumber `.feature` journeys | End of a task / Push / PR |
| **Coverage** | `scripts/coverage.sh` | `cargo-llvm-cov` line/branch/function report (`target/coverage/`) + per-crate thresholds | Nightly / Pre-release |
| **Mutation** | `scripts/run_mutants.sh --diff` / `--core` | `cargo-mutants` on PR diff or 6 core crates (`core_model`, `skip_times`, `title_cache`, `subtitle_store`, `stream_proxy`, `playback_session`) | PR diff / Nightly |
| **Unsafe Transitive Audit & Metrics** | `cargo geiger` & `python3 scripts/quality_metrics.py` | Dependency unsafe footprint + per-crate LOC/tests/coverage/mutants JSON & Markdown | Nightly / Pre-release |
| **Fuzz Corpus & Benchmarks** | `scripts/run_fuzz_sanity.sh` & `just bench-quick` | Parser stress/corpus replay + Criterion hot-path regression check | Nightly / Pre-release |
| **Player memory** | `t4_memory_playback` (nightly job `player-memory`) | Peak proportional memory of the real libmpv playing a generated 1080p clip, against a budget | Nightly |
| **T3 / T4 Live** | `just live`, `python scripts/check_verify_window.py <helper>`, `python scripts/check_verify_card.py <helper>` (Windows), `python3 scripts/check_verify_picture.py <helper>` with `GDK_BACKEND=wayland` and `x11` and `python3 scripts/check_no_camera_request.py <helper>` (Linux), `python scripts/check_verify_log.py <helper>`, `python scripts/check_resolve_pages.py <helper>` and `python scripts/check_plugin_pages.py <helper>` (Windows), `cargo test -p cloudflare_bridge --test t4_windows_saved_passes -- --ignored` (Windows) | Real sidecar + libmpv playback, native WebView2/WebKitGTK cookie/window checks, and Windows WebView2 saved-pass lifecycle | Pre-release |

---

## 2. Pre-Release Smoke Checklist

Run on **both** Linux (`CloudStream-<ver>-x86_64.AppImage`) and Windows (`CloudStream_<ver>_x64-setup.exe` + `CloudStream_<ver>_x64_portable.exe`).

### Startup & Packaging
- [ ] Verify release signature before smoke testing (`minisign -Vm SHA256SUMS -p crates/app_updater/update_signing_key.pub && sha256sum -c SHA256SUMS`).
- [ ] Clean-data cold launch completes splash screen without crash or blank frame; window maximizes and restores cleanly without shrinking (`window_constraints_tests` covers layout constraints).
- [ ] Windows portable exe unpacks into `%LOCALAPPDATA%\CloudStreamRs\runtime-<version>-<payload_id>`, launches with the CloudStream icon, and exits cleanly with zero orphan `java` / `cloudstream-verify` processes.
- [ ] Windows without Vulkan SDK / GPU driver loads `libmpv-2.dll` using bundled `vulkan-1.dll` (see `docs/RELEASING.md`).

### Core User Journeys
- [ ] **Plugins & repositories**: Settings → Repositories, add an address → open it, search and sort its plugins → install one → Settings → Plugins, "more" menu: Trust / Stop trusting → confirm providers appear in top bar → uninstall and verify providers disappear without restart.
- [ ] **Plugin settings**: Home, the provider list: the gear is there only for providers whose plugin has settings → open it: the plugin's own screen over the darkened app → scroll, switch something, type and paste with Ctrl+V → Escape goes back a page, then closes → "Saved the settings of ..." → open again: the change is still there. A plugin's web link and its "Paste" button ask first. Settings → Plugins, "more" → "Edit stored values" shows the plain list.
- [ ] **Catalog & Library**: Switch provider → Home shelves load with hydrated posters → Search returns results → open Details → toggle Bookmark → verify item appears in Library.
- [ ] **Playback & Resume**: Start movie/episode → playback opens best working stream → seek, pause/resume, adjust volume, switch audio & subtitle tracks → leave player → verify item appears in Continue Watching at saved position → reopen and resume.
- [ ] **Subtitle timing**: Subtitles → **Timing** → move them with the buttons, a typed number and the keys Z / X (with Shift 1 s) while the video plays and while it is paused → they move at once → switch the source: the delay stays → next episode, or close and reopen: it is gone. **Match a line you hear** as someone starts to speak: the video stops, the list is at that moment, the chosen line is in step and the video goes on.
- [ ] **Online subtitles**: choose a language the provider has no subtitles in → play a film → soon after the search for sources ends "Arabic (online)" is on by itself. Subtitles → **Find subtitles online** (or the key O): the files per language, the best first; Enter on another one → "… is on", the first is marked "Added". Move them, switch the source → they stay; next episode → its own files. A title no database knows for sure → the list asks which one it is. A file named after another title or episode stands last, says so, and is never on by itself. Without internet → the reason and **Try again**. Settings → Audio & subtitles → **Find missing subtitles online** off → nothing by itself, the list still works. A live channel or a trailer has no such entry.
- [ ] **Skip & Next Episode**: Verify Skip Intro / Skip Credits / Next Episode prompt appears at expected timestamps and advances episode cleanly.
- [ ] **Settings & Diagnostics**: Find "logs" with **Find a setting** → turn **Write detailed logs** on → trigger Home + Player action → inspect `<data>/logs/debug/*.jsonl` for valid JSON Lines across categories → run Storage → **Clean up now** and confirm UI stays responsive.
- [ ] **Low-End Hardware**: Verify the Low-end performance profile (1 resident plugin process, 128 MB video cache) and compare process-tree memory with the budgets in `docs/MEMORY.md`.

---

## 3. Failure-Injection Playbooks

| Scenario | How to Inject | Expected App Behavior | Automated Coverage |
|---|---|---|---|
| **Sidecar JVM crash / hang** | Kill a running plugin `java` process mid-session (or trigger timeout) | App stays alive; next provider call restarts the worker and replays `startup_calls`; user sees a human-readable error if retries exhaust. | `extension_runtime/tests/sidecar_process_transport.rs`, `t2_streaming_search_protocol.rs` |
| **Broken stream fallback** | Return 404/500/invalid body on highest-quality stream URL while lower-quality mirror returns 200 | `playback_session` probes candidates, marks broken link, starts playback on the highest-ranked working link, persists health to `TitleCache`. | `playback_session` tests, `tests/bdd/features/stream_playback_and_fallback.feature` |
| **A source without sound** | Offer a film with two sources, the better one an mp4 with a picture only | The check ranks it last, so the other plays. When only the player can tell (a playlist that does not name its sound), the app goes on to the best other source at the same place, at most twice per video; one the viewer picked stays and the player says "This source has no sound". | `app_services/src/source_flaw_tests.rs`, `playback_session` tests, `ui_slint/src/bridge/source_flaws_window_tests.rs`, `player_mpv/tests/t4_stream_without_sound.rs` |
| **Leaving before a video starts** | Watch a film for some minutes and leave; open it again and press Back while it still loads; again with a first source that does not play; and once with a film never opened before | The title page still says the same Resume time, the next source goes on at that time, and the new film has no Continue watching entry | `app_services/src/playback_resume_tests.rs`, `playback_service_tests.rs`, `ui_slint/src/bridge/source_flaws_window_tests.rs` |
| **A clip or a whole season instead of the title** | Offer a film whose first source is a 22 s clip; offer an episode as one file of 6 h 20 min; then each as the only source | Another source plays when there is one. Alone it plays, and the player says what is wrong (with a saved place past its end it has nothing to play there: the player closes and says so). The clip leaves the saved position as it was and does not lead to the next episode. | `app_services/src/title_length_tests.rs`, `playback_service_tests.rs`, `ui_slint/src/bridge/source_flaws_window_tests.rs` |
| **Trust changes** | Sign in to a plugin or change its settings; Settings > Plugins: trust it, use it, take the trust back, restart in between | It stays signed in each time; `<data>/sidecar_trusted/plugin_homes` names the side its data count on |
| **Site check card** | Open a title whose sites check visitors: one new site, two at once, one that wants its box ticked, one that passes by itself. Try **Skip**, **Larger**, **Load again**, moving, resizing and minimising the app, a second monitor and 150 % scaling; let a check come up while a video plays | Nothing shows for the first seconds: a check that passes by itself is never seen. The card opens with the page that has the box (about 10 s), in dark and without taking the keyboard, and stays inside its frame. The box is in view when it appears. The card stays with a ticked site until it has answered (10 s at most), then goes on to the next one; a page is never loaded again by itself, and after 20 s in which nothing happens **Load again** appears; a skipped site stays quiet for 5 minutes; a site that refuses three ticks is said not to accept the check and stays quiet for 30, one whose box nobody ticked for 5; over a video only the "needs a check" button appears, once a check does not go on by itself, never a bar, also not a red one after the video for a check that failed before or during it; new sources join the list after the pass. `cloudstream.log` has one "site check finished" line per check | `cloudflare_bridge/tests/t2_check_card.rs`, `ui_slint/src/bridge/check_card_tests.rs`, `scripts/check_verify_card.py` (Windows), `scripts/check_verify_picture.py` (Linux) |
| **Sign-in page in a plugin's settings (Windows)** | Open the settings of a plugin with a sign-in page; type into it, follow links, let it open a second window, resize and minimise the app, close with the X while the page loads; pull the network cable. Sign in, restart the app and open it again; remove the plugin | The page lies exactly in the plugin's window with the site's true address above it, and questions of the app stay readable. The sign-in is still there after a restart and gone after removing the plugin; no `cloudstream-verify` is left after closing. Without the WebView2 runtime the app offers to open the page in the viewer's browser | `scripts/check_plugin_pages.py` (Windows), `plugin_pages` tests, `PluginPagesTest`, `ui_slint/src/bridge/plugin_settings_surface_tests.rs` |
| **Direct video (Windows)** | Play a 2K video; resize, maximise, go full screen, minimise and restore; switch the source; leave and play another. Repeat with `CS_VIDEO_RENDERER=texture`, `CS_WINDOW_LIBRARY=driver`, and with `libEGL.dll` renamed. Try an HDR film, subtitles, a second monitor and 150 % scaling | The same picture every time, controls and subtitles over it, no flash of the desktop. `cloudstream.log` says "mpv presents on a surface of its own (direct video)" only in the first case, each video leaves a "playback health" line with 0 dropped frames, and after a fallback the next start tries direct video again | `player_mpv/tests/t4_direct_output.rs`, `ui_slint/src/bridge/direct_video_window_tests.rs`, `scripts/measure_player.py` (Windows) |
| **A PC that cannot keep up** | `python scripts/measure_player.py <exe> <4K 10-bit H.264 clip with sound> --also <2K clip>=720 --power 30 --setting preferred_resolution=2160p --seconds 15` | After 5 to 10 s of stutter (5 when it is bad) the player offers "Switch to a smoother source"; it never switches by itself; B or a click switches and goes on at the same place | `player_mpv/src/playback_health_tests.rs`, `ui_slint/src/bridge/smoother_switch_window_tests.rs` |
| **Graphics too slow for the window (Windows)** | On a PC with built-in graphics besides its card: set `CS_VIDEO_ADAPTER` to the built-in one's name, play a 4K60 HDR film and make the window fill a 4K screen; then play it in a small window. On a PC that keeps up, minimise the app and cover it for 15 s each | After about 5 s of stutter the picture is drawn smaller and enlarged, still fills the window, and stops stuttering, without a message; the log says `smaller_pictures=true`. After 5 minutes the full size is tried again. A window under 900 lines is always drawn at its own size. A minimised or covered window causes neither smaller pictures nor a message | `player_mpv/src/{playback_relief,picture_size}.rs` tests, `ui_slint/src/bridge/direct_video_window_tests.rs` |
| **Cloudflare verification** | With **Ask before checking a new site** on, hit a CF-challenged host; test **Decline**, **Allow**, saved-pass reuse across restarts/subdomains, and refusal (`rejected=<id>`) | Decline unblocks sidecar promptly; Allow launches `cloudstream-verify`, saves domain/host-only passes outside `<data>/sidecar`, reuses on restart without launching helper, and retires refused passes without marking the origin browser-only. | `cloudflare_bridge/tests/t2_watch.rs`, `t2_saved_passes.rs`, `t4_windows_saved_passes.rs`, `scripts/check_verify_window.py`, `ui_slint/tests/ui_interaction_tests.rs` |
| **Corrupted cache recovery** | Truncate/overwrite a JSON file in `<data>/sources/`, corrupt a subtitle in `<data>/subtitles/`, or place invalid image bytes in `<data>/artwork/` | App logs `warn!`, treats entry as cache miss, re-fetches cleanly without panic or UI freeze. | `title_cache`, `subtitle_store`, `poster_artwork` unit & integration tests |
| **Corrupted / unreadable HTML subtitle** | Serve an HTML Cloudflare/404 page with HTTP 200 at a subtitle URL | `normalize_subtitle` rejects HTML payload; broken track is never attached to mpv. | `subtitle_store/src/normalize_subtitle_tests.rs`, `tests/bdd/features/subtitles_pipeline.feature`, `fuzz/fuzz_targets/subtitle_normalize.rs` |
| **Storage cap pressure / wipe** | Fill `<data>/artwork/` past cap or trigger full data wipe in Settings | Scheduled/manual cleanup trims regenerable caches without touching `cloudstream.db` bookmarks/progress; wipe confirmation removes data cleanly. | `app_services/tests/storage_cleanup_tests.rs`, `cleanup_scheduler_race_tests.rs` |

---

## 4. Release Sign-Off Criteria

A release tag (`v*`) may be published only when:
1. All **fast gates** (`just gates`) pass on both **Windows** and **Linux** CI, plus the Windows **Sidecar Kotlin/Gradle** job passes.
2. Zero `cargo deny check` or `cargo audit` failures.
3. Whole-workspace coverage (`scripts/coverage.sh`) meets or exceeds every per-crate threshold in `scripts/coverage_config.json`.
4. PR diff mutation testing (`scripts/run_mutants.sh --diff`) has zero unexplained surviving logic mutants (any equivalent mutants documented below).
5. All **Pre-Release Smoke Checklist** items pass on Linux AppImage and Windows Installer + Portable builds.
6. Draft GitHub Release contains all expected binaries plus valid `SHA256SUMS` and `SHA256SUMS.minisig`.

---

## 5. Documented Coverage Exclusions & Equivalent Mutants

- **Coverage / Mutation Exclusions**: Explicitly listed in `scripts/coverage_config.json` and `.cargo/mutants.toml`. Restricted solely to thin `libmpv` FFI bindings, Win32 AppContainer / Linux Landlock syscall wrappers, native WebView window loops, Slint generated bindings / GUI bridge glue, and `main()` wiring entrypoints.
- **Equivalent Mutants**: Recorded here after mutation runs when a surviving mutant cannot change observable behavior:
  - `title_cache/src/title_prune.rs` (`log_report` & `kept_title.rs:41` / `title_cache.rs:110` `if removed > 0 { tracing::info!(...) }` guards): log-only side effects that do not alter return values or disk state.
  - `subtitle_store/src/subtitle_prefetch.rs` (`Shared::log_summary`): log-only summary emitter.
  - `skip_times/src/skip_fetcher.rs` (`UreqSkipFetcher::get_text`, `MAX_BYTES` arithmetic): live-network HTTP client covered by `tests/live_lookup.rs` (`#[ignore]`).
  - `cloudflare_bridge/src/disk_pass_book.rs` (`open_read_lock` match guard `is_shared_fallback_error(error.kind())` on Windows): Win32 `CreateFileW` maps both directories and read-only files to `PermissionDenied`, whereas Unix distinguishes `EISDIR` vs `EACCES`; the pure predicate itself is 100% killed by unit tests.
  - `cloudflare_window/src/outbox.rs` (`Outbox::status`) & `webview2_cookies.rs` (`read_cookies`): thin 1-line stdout / WebView2 COM hand-overs exercised end-to-end by `scripts/check_verify_window.py` and `t4_windows_saved_passes`.

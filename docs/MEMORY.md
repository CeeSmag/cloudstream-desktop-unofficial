# Memory Budget & Optimization Summary

Target: run the full process tree (`cloudstream` + plugin JVMs + `cloudstream-verify` browser processes) comfortably on a **4 GB PC**.

## Acceptance Budgets (Whole Process-Tree PSS)

| Scenario | Description | Budget |
|---|---|---|
| **S1** | Cold start to idle Home (1 resident plugin, Low-end profile) | **<= 450 MiB** (measured: **320.5 MiB**) |
| **S3** | Playing 1080p HLS for 10 min (128 MB cache) | **<= 700 MiB** (est. ~520 MiB; player alone: 205–240 MiB) |

*(Other scenarios S2 switch provider, S4 4K progressive, S5 Browse 3 pages, S6 leave player are tracked without fixed budgets.)*

## How to Measure

```bash
# Live external monitor (Linux /proc, zero app changes, auto-finds CloudStream):
just memwatch                                              # live TUI (q/f/r/s/c)
just memwatch --once --regions                             # instant table + top smaps regions (~70 ms)
just memwatch --json                                       # instant JSON snapshot for scripts/AI (~60 ms)
just memwatch --record mem.jsonl --duration 60             # JSONL recording + peak summary

# Timed budget benchmark (Linux PSS / Windows working set):
# Always measure with a scratch data dir (never the real user profile)
CS_DATA_DIR=$(mktemp -d) python3 scripts/measure_memory.py --launch --label S1 --duration 120 -- ./cloudstream
python3 scripts/measure_memory.py --pid <pid> --label S3 --duration 600 --max-total-mib 700
just memory --pid <pid> --label S1
```

- **`scripts/memwatch.py`** (`just memwatch`, tests: `scripts/memwatch_test.py`) is a standalone, zero-dependency Python 3 tool (Linux `/proc` only; touches no app code). It classifies the process tree by ancestry only (excluding other apps' WebKit processes), reports exact kernel footprint (`PSS + SwapPss`), reads deduplicated DRM GPU VRAM/GTT via `/proc/<pid>/fdinfo/*` (kept separate from RAM footprint), flags stale AppImage FUSE mounts, and optionally groups top `/proc/<pid>/smaps` regions (`--regions` / `r`). Unreadable processes report `access denied` / `exited`, never `0`.
- **Linux** reports PSS (`/proc/<pid>/smaps_rollup`, shared pages counted once); **Windows** reports working set (upper bound) — do not compare across OSes.
- Pass env vars to `env` as separate words; verify `using JVM sidecar` in `cloudstream.log`.
- Nightly CI (`.github/workflows/quality-nightly.yml` `player-memory`) runs `t4_memory_playback` with `CS_BENCH_MAX_PSS_MIB=400` on a generated 1080p clip.
- Process names under `cloudstream` (Linux AppImage): `cloudstream` (app + libmpv), `cloudstream-jvm` (symlink to `java`; Windows shows `java.exe`), `cloudstream-ver` (helper), `WebKitWebProces` / `WebKitNetworkPr` (WebKit children).

## Measured Progress (Linux Wayland, 16-core / 31 GB, v0.5.2, 2026-11-22)

| Milestone | Peak Tree PSS | Breakdown |
|---|---|---|
| Initial S1 baseline (2 plugins, unlimited) | **1338.5 MiB** | app 896.5, jvm 442.0 |
| After shelf cap (3b-1: 10/row, 20/page) | **816.8 MiB** | app 356.3 (-60%), jvm 460.4 |
| After Low-end profile (S1: 1 resident plugin) | **639.2 MiB** | app 361.3, jvm 277.9 |
| After `ImageStore` + 240 px tiles (3b-2) | **526.8 MiB** (502 settled) | app 159.8, jvm 367.0 |
| After lean JVM flags (1b, cold cache) | **369.7 MiB** | app 233.2, jvm 136.4 (-70%) |
| After lazy player init (2f, `DeferredPlayer`) | **320.5 MiB** | app 183.6, jvm 136.8 (1 JVM) |
| S3 4K HEVC `vaapi-copy`: Software vs GPU zero-copy (2e) | App **712.3 vs 712.2 MiB** | App CPU **60.6% -> 12.8%** (-79%) |
| Cloudflare helper (6 real heavy pages / real session, H1–H4) | **1960 -> 318 MiB** / **1023 -> 196 MiB** settled | Burst peak unchanged (~1.1 GiB for first 25–30 s) |

**Key findings:** Decoded posters (not allocator/GL) dominated idle app RAM; hardware decoding (`vaapi-copy`) was already active; GPU zero-copy is a major CPU/battery win (-79% CPU on 4K) rather than a RAM win; retained Cloudflare browser windows (`~150–460 MiB` each) dwarfed the rest of the app until bounded and slimmed.

## Decision Log

| Step | Change | Measured Delta | Rollback / Setting |
|---|---|---|---|
| **S1** | Auto RAM-tier presets (`memory_budget`: Low-end <=6 GB, Balanced <=12 GB, High-end >12 GB) + user overrides in Settings > General. | Low-end vs Auto: 639 vs 801 MiB | Choose **Auto** or custom values in Settings |
| **1b** | `JvmProfile::Lean` (SerialGC, `-Xms16m`, C1-only, 48 MB code cache, 128 MB metaspace, 64 MB direct mem, `MALLOC_ARENA_MAX=2` Linux). | 2 JVMs: 448 -> 136 MiB (-70%) | `CS_JVM_PROFILE=legacy` |
| **1d** | `WorkerLease`: never park in-flight plugins; stop oldest idle plugin *before* starting a new one (`make_room`). | Peak JVMs stays at limit (1 on Low-end) | Adjust **Plugin processes** in Settings |
| **1f** | Close quiet Cloudflare helper after idle TTL (Low-end 2 min, Balanced 5 min, High-end never). | Covered by unit/T2 tests | Set **Never** in Settings |
| **1g** | Bounded pipe/playlist reads (sidecar reply 32 MiB, log line 64 KiB, HLS subtitle 16 MiB). | Safety cap | Named constants |
| **2b+2c** | Recycled tight-stride (16-px aligned) render buffers (`FrameShared::publish`), 1280x1080 cap. | CPU -21% (9.3 -> 7.3 s / 40 s), PSS -3 MiB | Revert commit |
| **2e** | Zero-copy OpenGL video (`GlVideoTarget`, `mpv_gl_output.rs`, `gl_video.rs`). Verified Linux/Wayland; unverified Windows. | 4K app CPU 60.6% -> 12.8% (-79%); RAM flat | Settings > Video output > Software / `CS_VIDEO_RENDERER=cpu` |
| **2f** | `DeferredPlayer`: load/init libmpv on first play (`probe_libmpv` still checks presence at startup). | Idle Home 364 -> 320 MiB (-44 MiB) | Wire `MpvPlayer::auto_detect` directly |
| **3b-1** | Collapsed Home rows load 10 posters; expanded `ShelfPager` pages 20; collapse frees models. | App 896 -> 356 MiB (-60%) | Constants in `ui_slint/src/shelf_pager.rs` |
| **3b-2** | UI `ImageStore` (64 MiB LRU, pinned per screen), 240 px tile decode, loader cache 144 -> 16 MiB. | App 361 -> 160 MiB (Low-end) | `poster_limits.rs`, `poster_artwork`, `service_wiring.rs` |
| **3f** | Release profile: thin LTO, `codegen-units = 1`, `strip = true`, `panic = "unwind"`. | Binary 60.7 -> 39.7 MB (-35%) | Remove `[profile.release]` |
| **H1** | `context_reaper.rs`: release passed helper windows after 2 min idle or LRU above `--max-windows` (2/4/8; 30 s grace). | 6 pages: 1.97 -> 1.08 GiB (0 web procs after 2 min: 195 MiB) | Set **Verified browser windows kept** to 8 |
| **H3** | Helper prints `fetched` status on browser fetches so active helpers are not closed as idle. | Verified by T2 test | — |
| **H4** | `context_slimming.rs`: after 10 s quiet, Linux replaces browser with tiny same-origin page (destroying heavy process); Windows navigates to `/robots.txt`. | 6 pages: 1.96 GiB -> 318 MiB settled (real session: 1023 -> 196 MiB) | Remove `slim_if_quiet` in `helper_app.rs` |
| **M1** | Image downscaling & height caps (`Avatar` 128x128, `EpisodeThumb` 224x144, Hero height cap 720 px), opaque RGB8 decode (-25%), 64 MiB decode cap, no double caching between `ArtworkLoader` (8 MiB) & `ImageStore`. | Verified by T1/T2 + 4-thread race tests | `poster_artwork`, `ui_slint/src/bridge/image_store.rs` |
| **M2** | Suspend background UI artwork during playback (`artwork_suspend.rs`): clear Slint images, `ImageStore`, and `ArtworkLoader` RAM; unmount background UI under `!player-open`; re-hydrate active screen from `DiskCache` on exit. | Verified by T2 window tests | `ui_slint/src/bridge/artwork_suspend.rs`, `ui/app.slint` |
| **M3** | Lazy single-active external subtitles & audio tracks in `player_mpv` (`external_tracks.rs`): keep lightweight metadata and attach at most 1 external sub + 1 external audio track in `libmpv`; clear Sources UI model when panel closes. | Verified by T1/T2, concurrent stress test & 8/8 live `libmpv` T4 tests | `player_mpv/src/external_tracks.rs` |
| **M4** | Immediate player exit cleanup + 60 s idle `libmpv` teardown (`player_exit.rs`, `idle_player_reaper.rs`, `DeferredPlayer::release`, `StreamProxyRouter::release`, `GlOutput::release_target`, `FrameShared::clear_generation`). | Verified by T1/T2 + concurrent `play`/`release` stress tests | `ui_slint/src/bridge/player_exit.rs` |
| **M5** | Strict viewport-only image hydration/eviction (`viewport_window.rs`, `viewport_hydration.rs`, `ViewportEvents`) across Home, Browse, Search, Library, Live Guide & Extensions + inactive-tab/Details release & stale-completion guard. | Verified by T1 + T2 window tests (500-channel Live Guide, 12-shelf Home, tab switch) | `ui_slint/src/bridge/viewport_hydration.rs` |
| **M6** | Idle plugin JVM parking 20 s after settled playback (`ProviderGateway::park_idle_workers`, `PluginWorkerPool::park_all_idle_workers`, `playback_plugin_parker.rs`); never parks leased/search/interceptor/verifier/settings-UI workers. | Verified by T1/T2 + 5-thread concurrent park/search stress test | Settings > General > **Park idle plugins while watching** (Low-end/Balanced: On; High-end: Off) |
| **M7** | Canonical Details teardown (`details_lifecycle.rs`), `ArtworkScope` cancellation with `job_id` isolation & pre-decode liveness check (`poster_artwork`), zero `ArtworkLoader` RAM cache (`ARTWORK_LOADER_MEMORY_BYTES = 0`), and vertical+horizontal viewport-gated Details hydration (`details_viewport.rs`, `details_viewport_hydration.rs`). | Verified by T1/T2 + 6-thread cancellation stress test + 50-cycle Details open/close window test (0 retained vectors, flat `ImageStore`, 0 `ArtworkLoader` RAM) | `poster_artwork`, `ui_slint/src/bridge/details_lifecycle.rs`, `details_viewport_hydration.rs`, `app_shell/src/service_wiring.rs` |
| **M8** | 4-Layer Memory & Cache Architecture: (1) Layer 4 (`Video-player`) immediate GL detach + background `libmpv` release (`player_release_guard.rs`, `player_exit.rs`) and immediate `<data>/sources/` + `<data>/subtitles/` purge (with startup crash hygiene); (2) Layer 3 (`Details-page`) epoch-isolated ephemeral disk tier (`<data>/cache/details_artwork/`, `artwork_ephemeral_cache.rs`) wiped immediately on Details exit; (3) Layer 2 (`Main-pages`) session-scoped non-blocking `page_cache` crate (`<data>/cache/pages/*.json`), `ImageStore::evict_unpinned()`, and typed `LayerController` (`layer_stack.rs`, `layer_lifecycle.rs`, `layer_suspend.rs`, `layer_restore.rs`) so only the single active foreground layer/tab holds RAM while inactive Main-pages suspend to disk and background arrivals write directly to `page_cache`. | Verified by T1/T2 + deterministic/stress race tests across `title_cache`, `subtitle_store`, `poster_artwork`, `page_cache`, and 10-cycle multi-tab / Details / Live TV layer lifecycle window tests | `page_cache`, `poster_artwork/src/artwork_ephemeral_cache.rs`, `ui_slint/src/layer_stack.rs`, `ui_slint/src/bridge/layer_*.rs`, `ui_slint/src/bridge/player_exit.rs` |
| **M9** | Sliding 2-Layer (`N + N-1`) Residency over M8 (`Layer2Residency::{Suspended, DataOnly, Full}` in `layer_stack.rs`, async data-only `layer_preload.rs` with `RequestKind::PagePreload`): (1) `2 -> 3` (Details) keeps parent Layer 2 (`N-1`) warm `Full` in RAM so `Details -> Back` is zero-I/O and zero-decode (while still purging Layer 3 RAM + `details_artwork/` and refreshing SQLite Continue Watching/Library); (2) `3 -> 4` (Player) suspends Layer 2 (`N-2`) to `page_cache` (0 RAM) and drops all decoded pixels (`ImageStore = 0`) while keeping Layer 3 (`N-1`) metadata warm; (3) `4 -> 3` purges Layer 4, restores Details artwork, and asynchronously warms Layer 2 `DataOnly` off the UI thread (zero pixel decoding while covered; cancelled cleanly on binge `4 -> 3 -> 4` or fast Back `4 -> 3 -> 2`); (4) Live TV `2 -> 4 -> 2` keeps LiveGuide (`N-1`) metadata `DataOnly` with 0 decoded pixels during playback. | Verified by T1 transition-matrix tests, T2 sliding-window / binge / fast-back / tab-switch-from-Details / Live TV window tests, and concurrent preload/invalidation burst tests | `ui_slint/src/layer_stack.rs`, `ui_slint/src/bridge/layer_{lifecycle,preload,restore,suspend}.rs` |
| **H5** | Windows: every helper window opens in one WebView2 browser (`webview2_environment.rs`: same folder, same options); a hidden resolve gets a private named profile (`webview_memory::resolve_profile_name`) instead of a folder of its own, which started a whole browser tree (browser, GPU, network, utility, renderer) per resolve. | Fetch-like load (3 checks + 2 resolves, `scripts/measure_verify_window.py`): peak commit **462 -> 275 MiB** (-40%), private working set 255 -> 136 MiB, 22 -> 13 processes. After the resolves end the shared browser keeps ~15 MiB of their private profiles. | Revert `webview2_resolve.rs` to a folder per resolve |
| **H6** | Windows: `MemoryUsageTargetLevel::Low` on hidden resolves and on quiet (slimmed) verification windows; `Normal` again when a window is checked or shown. | Quiet helper: private working set 84 -> ~7 MiB (commit mostly kept: the trim gives back working set) | `webview_memory::memory_level` |
| **H7** | Windows browser switches (`webview_memory::browser_arguments`): no spare renderer, no back/forward cache, no SmartScreen, translation, page hints, autofill uploads, casting, background networking. | Part of the H5 figure; all native checks and the Windows T4 tests pass | Edit `DISABLED_FEATURES` / `SWITCHES` |
| **H8** | GPU off by default (`webview_memory::GPU_OFF_SWITCHES`: `--disable-gpu --disable-gpu-compositing`): the GPU process is the biggest single item (~64 MiB commit) and the helper shows only small check pages. | Peak commit 275 -> **189 MiB** (-31% more), settled 200 -> 116 MiB; native checks pass; a real session (portable build, Dec 6) passed a live Cloudflare check in 3 s and a saved pass, with no extra challenge. | `CS_VERIFY_GPU=on` (or `CS_WEBVIEW2_GPU=on`) |
| **H9 (dropped)** | `--renderer-process-limit=2`. | Peak commit 275 -> 233 MiB alone, nothing over H8 together; weakens site isolation between plugin pages. | — |
| **H10** | Linux: host WebKitGTK 4.1 directly (`webkit_environment.rs`, dropping `wry`) and open hidden `WebViewResolver` jobs as ephemeral in-memory `WebView`s (`is_ephemeral(true)`) inside the helper's one shared `WebKitWebContext` (`RESOLVE_PROFILE_FOLDERS = false` on Linux too) instead of a per-resolve `WebContext` + throwaway folder. | Fetch-like load (`scripts/measure_verify_window.py`, 3 checks + 2 resolves, clean desktop): peak PSS **359.7 -> 319.8 MiB** (`anon` 229.9 -> 188.6 MiB, private 242.0 -> 206.6 MiB), **7 -> 5 processes** (`WebKitNetworkPr` 3 -> 1: 89.9 -> 38.8 MiB); zero folders under `--resolve-profiles`; pass-to-resolve and resolve-to-resolve cookie isolation verified. | Revert `webkit_resolve.rs` to per-resolve `WebContext` |
| **H11** | Linux: `CacheModel::DocumentViewer` (`webview_memory::webkit_cache_mode`), spell-checking & favicon DB off, per-view BFCache off (`enable_page_cache = false`), and `context.clear_cache()` on detach. | Neutral on the local `Cache-Control: no-store` fixture (319.8 MiB peak); prevents RAM/disk resource caches and BFCache retention on real sites. | `webview_memory::webkit_cache_mode` |
| **H12** | Linux: GPU off by default (`HardwareAccelerationPolicy::Never` + pre-init `WEBKIT_DISABLE_DMABUF_RENDERER=1` and `GDK_GL=disable`, `webview_memory::webkit_gpu_policy` / `webkit_gpu_env`). | Fetch-like load: peak PSS 319.8 -> **261.8 MiB** (-58.0 MiB; `anon` 188.6 -> 155.3 MiB; **-97.9 MiB PSS / -74.6 MiB anon** vs pre-H10), settled 222.5 -> **181.6 MiB**, released 160.1 -> **132.8 MiB**, GPU VRAM 10.6 -> **0.3 MiB** (-97%); every `WebKitWebProcess` drops `libLLVM` and GPU to 0.0 MiB. Real AppImage session (Dec 6): two live Cloudflare checks passed cleanly with no extra challenge loop and sources loaded + played. | `CS_VERIFY_GPU=on` (or `CS_WEBVIEW2_GPU=on`, sets `WebKitGpuPolicy::Always`) |
| **H13** | Linux: per-use WebKit page settings (`webview_memory::webkit_page_settings`: DNS prefetch, smooth scrolling, nav gestures, WebSQL/AppCache off everywhere; image autoload, WebGL, WebAudio off and audio muted on hidden resolves & slimmed quiet stubs) + pool already-slimmed `TINY_PAGE` stubs into **one** `WebKitWebProcess` via `related_view()` (active checks & resolves remain isolated so `recycle()` still destroys heavy challenge heaps). | 3 stayed-open slimmed origins: **261.2 -> 203.3 MiB** PSS (-57.9 MiB), **144.4 -> 87.6 MiB** anon (-39%), **5 -> 3 processes** (`WebKitWebProces` 3 -> 1: 138.8 -> 70.3 MiB PSS); all 3 post-slim cross-origin fetches pass. | `webview_memory::webkit_page_settings` / remove `related_view` anchor in `webkit_browser.rs` |
| **H14 (dropped)** | Linux `webkit_web_context_set_process_model(SharedSecondaryProcess)` / `set_web_process_count_limit` and `WEBKIT_DISABLE_COMPOSITING_MODE=1`. | Both context process-model APIs are deprecated no-ops in WebKitGTK 2.26+ / 4.1 (`MultipleSecondaryProcesses` only); `WEBKIT_DISABLE_COMPOSITING_MODE=1` gave zero gain over H12 (`288.6` vs `288.2 MiB`). | — |

**Dropped / Skipped:** `1e` (zero-JVM startup cache: breaks aggregator/extractor load side effects), `H2` (WebKit memory pressure limits: no effect on live page heaps), `1c` (AppCDS: 1b already cut 70%), `2a` (already HW-decoding), `3e` string interning (<0.5 MB), `3g` `mimalloc` (allocator ruled out), offloading unselected `PlayableLink` structs (~50–150 KB) to disk (negligible RAM vs. clearing Slint `sources` model).

## Remaining Gaps
- S2, S4–S6 whole-tree live GUI PSS measurements for M1–M6 not yet re-run; Windows GPU zero-copy (`2e`) not yet benchmarked; the Windows helper figures (H5–H9) come from the local fetch-like load, not yet from a real session with heavy pages; whether the hidden resolves of that session matched is not logged (the app closed before their limit).

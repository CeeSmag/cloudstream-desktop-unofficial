# RULES.md — Rust Coding Standards for AI Contributors

Binding rules for any AI agent writing code in this project (the Rust rewrite of CloudStream).
Read this file fully before every task. If a rule conflicts with a request, say so and ask; never silently break a rule.

---

## 1. Project Goals (non-negotiable)

1. **UI** resembles the original CloudStream UI (reference: `app/` and `shared/` in the Kotlin source), implemented in Rust.
2. **Video player is mpv** (libmpv). No other player backend.
3. **Extensions run at 100% fidelity**: providers, extractors, plugins, scripts, and their behavior must match the Kotlin reference.
4. **Parity is proven by tests** (see §9), not assumed. A feature is not "done" until its parity test passes.
5. **Cross-platform builds (Windows & Linux) stay green**: no change or new implementation may break the Windows or Linux build (compilation, lints, tests, or release packaging).

> Decided: extensions run in an out-of-process **JVM sidecar** (`sidecar/cs-sidecar`: converted DEX bytecode against Android stubs). The Wasm route was spiked and not taken (retained under `spikes/wasmtime_host/`). Code against the `ProviderGateway` trait (§3), never the concrete runtime.
> `player_mpv`: loads libmpv **dynamically** at runtime via `libloading` (`libmpv-2.dll` / `.so.2` / `.dylib`; see `libmpv_locator`). The libmpv C API is generally thread-safe. mpv is GPLv2+ (the client API is ISC): confirm the licensing consequences of linking before distribution.

---

## 2. Architecture

- Cargo **workspace**, one crate per bounded concern. Suggested layout:

```
crates/
  core_model/        # pure data types (Movie, Episode, SearchResponse, ...). No I/O.
  extension_api/     # ProviderGateway trait + error types between the app and extension runtimes
  extension_runtime/ # JSON-lines RPC to the JVM sidecar, behind ProviderGateway
  extension_repo/    # repository manifests, install/update/remove of plugins, stream probes
  player_api/        # VideoPlayer trait + player types
  player_mpv/        # libmpv wrapper (dynamic load + localized FFI unsafe; see §8)
  storage/           # settings, library, history (SQLite)
  subtitle_store/    # subtitle download, cleaning and disk cache
  title_cache/       # saved stream links per title
  skip_times/        # intro/recap/credits times from online databases
  stream_proxy/      # local HTTP proxy that lets the player open HLS streams (headers, ranges, redirects)
  app_services/      # use cases behind the screens
  playback_session/  # search + check + open (shell-agnostic; wired from ui_slint)
  poster_artwork/    # poster download/cache for the UI (off the UI thread)
  memory_budget/     # memory limits from RAM, profile and viewer overrides (pure, no I/O)
  app_updater/       # self-update verify/install helpers
  cloudflare_bridge/ # sidecar CF file exchange without main WebView chrome
  cloudflare_window/ # cloudstream-verify helper (tao + wry)
  ui_slint/ app_shell/ # product UI: Slint screens, and main() wiring only, no logic
  ui_app/            # egui reference shell (workspace exclude; not product)
  portable_launcher/ # the single-file Windows portable exe
# native Rust extractors (no JVM): planned, not started; add their crates when there is code
```

Tests live next to the code (`src/*_tests.rs`, `crates/*/tests/`), grouped by the tiers in §9.

- **Dependency direction is one-way**: `ui_slint → services → traits ← implementations`. `core_model` depends on nothing internal. No cycles. Enforce with `cargo deny`/`cargo-modules` in CI.
- `app_shell` is the only place where concrete implementations are wired to traits (dependency injection by constructor).
- Navigating the repo must be obvious from folder names alone; each crate has a `README.md` (purpose, public API, how to test) of ≤ 40 lines.

---

## 3. No Coupling

- Cross-crate and cross-module interaction goes through **traits or plain data types**, never through another module's internals.
- No global mutable state, no `static mut`, no hidden singletons. Pass dependencies explicitly.
- A module must be removable by deleting its folder, its `mod` line, and its wiring in `app_shell`. If that breaks unrelated code, the design is wrong.
- Public items are the minimum necessary (`pub(crate)` by default). No `pub use` re-export chains that hide where things live.
- UI never calls network, mpv, or storage directly; it calls service traits.
- Extractors and providers know nothing about the UI or player.

## 4. No God Files / God Functions

- Function: ≤ **40 lines**, one responsibility, ≤ 4 parameters (otherwise take a config/struct).
- File: ≤ **600 lines**. Split by responsibility before exceeding.
- Module `mod.rs` contains declarations and re-exports only, no logic.
- No `utils.rs`, `helpers.rs`, `common.rs`, `misc.rs`, `manager.rs` dumping grounds. Name by what it does.
- One extractor / one provider / one screen / one service per file.
- Complexity: `clippy::cognitive_complexity` is a **nursery** lint (off by default) and `too_many_lines` / `too_many_arguments` default to looser limits, so they MUST be enabled and tightened explicitly in `clippy.toml` (see §8). If splitting a function would exceed the argument limit, group parameters into a struct rather than adding `#[allow]`.

## 5. Naming (self-explanatory)

- Files: `snake_case`, describe content: `parse_m3u8_playlist.rs`, `resolve_stream_urls.rs`, `episode_list_screen.rs`.
- Functions: verb + object: `fetch_episode_list`, `parse_search_results`, `build_request_headers`. Booleans: `is_/has_/can_`.
- Types: nouns, no abbreviations (`ExtensionRepositoryManifest`, not `ExtRepoMf`). No `Data`, `Info`, `Handler`, `Manager`, `Helper` suffixes unless truly the domain term.
- Error types: `<Domain>Error` (`NetworkRequestError`, `ExtensionLoadError`).
- Tests: `<unit>_<scenario>_<expected>` e.g. `parse_m3u8_missing_header_returns_error`.
- No single-letter names except trivial iterator/closure vars. No `tmp`, `data2`, `foo`.

## 6. Logging, Errors, Fallbacks (mandatory everywhere)

- Use `tracing` for all logs. No `println!`/`eprintln!`/`dbg!` in committed code.
  - `error!` failures that affect the user; `warn!` recovered/fallback paths; `info!` lifecycle events; `debug!`/`trace!` data flow.
  - Every log line carries context fields (`provider`, `url`, `plugin_id`, `request_id`...). Never log secrets, tokens, or full cookies.
- Errors: `thiserror` for library crates, `anyhow` only in `app_shell` and tests. Every error type carries **what failed, where, and why**, and keeps its `source()`.
- **No `unwrap()`, `expect()`, `panic!`, `unreachable!` on fallible paths** in non-test code. These are *restriction* lints, off by default: deny `clippy::unwrap_used`, `expect_used`, `panic`, `unreachable`, `todo`, `indexing_slicing` in the workspace `[lints]` table; tests are exempted via `allow-unwrap-in-tests` / `allow-expect-in-tests` / `allow-panic-in-tests` / `allow-indexing-slicing-in-tests` in `clippy.toml`. Indexing is via `.get()`.
- Every fallible operation has an explicit **handling decision**: propagate with context, retry with backoff, fall back, or surface to the user. "Ignore" must be a commented, logged decision.
- Every external boundary (network, filesystem, mpv, extension execution, parsing) has:
  1. a timeout,
  2. a logged failure path,
  3. a defined fallback (e.g. next mirror/extractor, cached result, empty-with-notice) or a clear user-visible error.
- An extension crashing/panicking/timing out must **never** crash the app: isolate, log, mark the extension as failed, continue.
- User-facing errors are human-readable; the technical detail goes to the log.

### Debug Logging Wiring (mandatory)

Settings → General → **Write detailed debug logs** must capture everything happening in the app so bugs can be reproduced and fixed from `logs/debug/*.jsonl` without adding ad-hoc prints:

1. **Register every crate and module route**: Any new workspace crate that logs MUST be listed in `OWN_TARGETS` and mapped in `LogCategory::ROUTES` (`crates/app_shell/src/log_category.rs`). Unit tests in `log_category.rs` enforce that no logging crate is silently dropped.
2. **Wire every verbose / subprocess / native diagnostic hook**: Any new player verbosity switch, sidecar/worker flag, proxy diagnostic mode, or helper subprocess (e.g. `player_mpv`, JVM sidecars, `cloudstream-verify`) MUST be wired into `ui_slint::bridge::debug_logging` so toggling Debug logging enables/disables it both live and on startup.
3. **Log key transitions with structured fields**: Add `tracing::debug!` breadcrumbs at user actions, screen/state transitions, and background task boundaries (with structured fields like `tab`, `provider`, `state`, `elapsed_ms`; never secrets, tokens, or full cookies). When Debug logging is off, `LevelFilter::OFF` skips formatting so these cost nothing.
4. **Structured JSON Lines format**: `logs/debug/*.jsonl` files MUST emit valid one-JSON-object-per-line records (including session markers) while `logs/cloudstream.log` stays concise, human-readable text.

## 7. Debuggability & Changeability

- Small pure functions; side effects at the edges. Prefer returning values over mutating shared state.
- Make illegal states unrepresentable (enums, newtypes) instead of runtime flags and magic strings/numbers.
- No magic constants: named `const`s with doc comments.
- Config over code: URLs, timeouts, retry counts live in typed config structs with defaults.
- Add: new feature = new file + one registration line. Remove: delete file + that line. Modify: change one place.
- Comments explain **why**, never restate what. Public items have `///` docs with an example when non-obvious.
- Keep behavior deterministic where possible (inject clock/RNG/HTTP) so bugs are reproducible in tests.

## 8. Code Quality Gates

Must pass before every commit:

```
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings          # Linux default uses -A clippy::cognitive_complexity + strict --no-default-features pass
bash scripts/check_dead_code.sh                                # cargo-machete + cargo doc -D rustdoc::broken_intra_doc_links
shellcheck scripts/*.sh                                        # shell script linting
python3 scripts/check_architecture.py                          # one-way dependency direction, 0 cycles (§2)
python3 scripts/check_unsafe_audit.py                          # unsafe allowlist + // SAFETY: comments (§8)
cargo test --workspace                                         # T1/T2/race/property/Slint/BDD
cargo deny check                                               # licenses/advisories
cargo audit                                                    # known vulnerabilities
python3 scripts/check_file_lengths.py                          # 600-line file limit (§4); clippy counts functions only
python3 scripts/check_private_names.py --history               # no real plugin or repository name in git (§14)
```

`just gates` runs all of them (`fmt clippy clippy-strict dead-code shellcheck arch unsafe-audit test deny audit lengths` on Unix; `fmt clippy dead-code arch unsafe-audit test deny audit lengths` on Windows). Deep/nightly QA (`just qa-full` / `.github/workflows/quality-nightly.yml`) runs coverage (`scripts/coverage.sh`), mutation testing (`scripts/run_mutants.sh`), `cargo-geiger`, quality metrics (`scripts/quality_metrics.py`), fuzz corpus sanity (`scripts/run_fuzz_sanity.sh`), and Criterion benchmark sanity (`just bench-quick`). The `lengths` recipe also runs
`python -m unittest discover -s scripts -p "*_test.py"` before the file-length check (same as CI's
`project-rules` job). Files already over 600 lines when the check landed are listed in
`scripts/file_length_baseline.txt`: they may shrink but not grow, and the baseline line must go once
they are within the limit.

CI (`.github/workflows/ci.yml`) runs the same gates on every push and pull request — clippy and tests on
both Windows and Linux — plus Kotlin sidecar tests; keep the gate lists in this file, the justfile, and
CI aligned. On Linux clippy runs with `-A clippy::cognitive_complexity`: a Wayland dependency (calloop)
turns on `tracing/log` there, and clippy then counts the `log` branch every tracing macro expands to as
complexity of the function. Windows enforces the lint. (`just clippy` on Unix uses the same `-A`.)

**Windows and Linux build integrity (mandatory):**
- No change or new implementation may break either the Windows or Linux build (debug, release, tests, clippy, or packaging scripts).
- Gate OS-specific code, imports, syscalls, and tests with `#[cfg(windows)]` / `#[cfg(unix)]` (or `#[cfg(target_os = "...")]`) and put OS-specific crates under `[target.'cfg(...)'.dependencies]` in `Cargo.toml`.
- Every `#[cfg(...)]` item called from shared code must have a compiling counterpart or fallback on the other OS (no unused imports, dead-code warnings under `-D warnings`, or missing symbols on either target).
- Avoid OS-specific assumptions in shared code and tests (hardcoded path separators, shell commands, line endings, or environment variables). When editing platform-gated code or dependencies, audit both OS branches and confirm CI passes on both Windows and Linux.

Required `clippy.toml` at the workspace root (limits mirror §4):

```toml
too-many-lines-threshold = 40
too-many-arguments-threshold = 4
cognitive-complexity-threshold = 10
allow-unwrap-in-tests = true
allow-expect-in-tests = true
allow-panic-in-tests = true
allow-indexing-slicing-in-tests = true
```

and in the root `Cargo.toml` (each crate inherits with `[lints] workspace = true`):

- `[workspace.lints.rust]`: `unsafe_code = "deny"`, `missing_docs = "warn"`.
- `[workspace.lints.clippy]`: `all = "warn"` (low priority); deny `unwrap_used`, `expect_used`, `panic`,
  `todo`, `unreachable`, `indexing_slicing`, `print_stdout`, `print_stderr`, `dbg_macro`; warn
  `cognitive_complexity`, `too_many_lines`, `too_many_arguments`.

- Most crates `#![forbid(unsafe_code)]`. Localized `allow(unsafe_code)` only in `cloudflare_window/src/windows_presentation.rs` (borrowed Tao HWND conversion), `player_mpv` (libmpv FFI, including the OpenGL render context and the GL texture it draws into: `mpv_render_api/gl.rs`, `mpv_gl_output.rs`; approved by the owner for zero-copy video), `ui_slint` (one `// SAFETY:` block that borrows that texture as a Slint image),
  `extension_runtime` (OS sandbox spawn), and `ui_slint`'s generated Slint bindings; each hand-written
  `unsafe` block needs a `// SAFETY:` comment.
- Pin dependencies; justify each new dependency in the commit message. Prefer std/small crates.

## 9. Test Tiers (T1–T4)

Every change ships with tests at the appropriate tiers. Tiers run in order; a lower tier failing blocks higher ones.

| Tier | Name | Scope | Rules |
|---|---|---|---|
| **T1** | Unit | One function/type in isolation | No I/O, no network, no sleeps. Fast (<1s/crate). Cover happy path, edge cases, each error variant. |
| **T2** | Integration | Several modules/crates together, via trait seams | Mock HTTP server (recorded fixtures), temp dirs, fake mpv. No real internet. Includes race tests (see below). |
| **T3** | Parity / Contract | New Rust behavior vs. the **Kotlin reference** | See §10. Golden files and extension-behavior comparisons. |
| **T4** | End-to-end | Real app flow: launch → search → open → resolve → play (mpv headless) | Runs against recorded or local test servers; UI driven by test harness; slow, run in CI nightly + before release. |

- Bug fix = first write a failing test at the lowest tier that reproduces it, then fix.
- Tests are as clean as production code (naming, size, no coupling).
- No flaky tests: fix or delete, never retry-until-green.

### Boundary tests (the Rust app and the JVM sidecar)

- **Recorded replies**: the shapes the real sidecar sends (search, home page, details of a movie and of a series, link search updates) are kept as trimmed, address-free fixtures in `crates/extension_runtime/tests/fixtures/sidecar_replies/` and decoded through the gateway in `t2_recorded_sidecar_replies.rs`. A reply the Rust types cannot read must fail there. When the sidecar's output changes, re-record with `scripts/record_sidecar_replies.py` and review the diff.
- **Protocol tests**: `t2_streaming_search_protocol.rs` drives the real JSON-lines process transport against `fake_sidecar`, whose scripted link search follows the real one's rules and counts what was started and cancelled.
- **Opening-flow tests**: `crates/playback_session/src/open_run_tests.rs` and `open_persist_tests.rs` run the whole opening of a video (gateway, search, checks, wait, playback, closing) against a scripted provider and assert that playback waits for the whole search and all checks and plays the best stream, that skipping plays at once and leaves the search running, that a silent provider ends in an error, that a search that never ends is cut at the cap, and that closing (or opening and closing fifty videos) leaves nothing running.
- **Subtitle tests**: `crates/subtitle_store` is tested with a real local web server (`t2_http_fetcher.rs`), scripted fetchers for retries and cleaning, and race tests for the parallel downloads; `crates/ui_slint/src/bridge/subtitle_delivery_tests.rs` runs the whole delivery (local files, saved list, late arrivals, leaving) against a fake subtitle host; `player_mpv/tests/t4_subtitle_selection.rs` checks the automatic choice with the real libmpv.
- **Sidecar tests**: the Kotlin tests in `sidecar/cs-sidecar/src/test` run with `scripts/test_sidecar.ps1`.

### Race tests (mandatory for concurrent code)

Any file that shares state between threads (`Mutex`, `RwLock`, `Condvar`, atomics, channels, spawned threads, async tasks) or coordinates work that can be cancelled or replaced while it runs (a video opened, closed or switched while its search, checks or subtitles are still going) **must have real race tests**, in the same change that adds or edits it. Tests that only wake a waiter after a short sleep are not race tests.

1. **Stress test**: several threads, thousands of iterations, asserting an invariant that must hold for *every* interleaving: each item delivered exactly once, nothing handed to the wrong owner, lengths of parallel lists always equal, at most one video open, the result independent of the order answers arrive in, all threads finish (join with a timeout so a deadlock fails the test instead of hanging the run).
2. **Deterministic interleaving test** for every window you can name: write the exact order of steps that used to go wrong ("old file's `FileLoaded` arrives after the switch", "video A opens its list after video B replaced it") and assert the outcome.
3. **Show the test can fail**: for a race fix, run the new test against the old behaviour (revert or mutate the fix) and confirm it fails, then restore the fix. A race test that was never seen failing proves nothing.
4. **Make the race testable**: put the check and the change under one lock, tag work with a generation so stale work is recognised, and move the logic into a function that does not need libmpv, the network or a window. Do not test by sleeping for "long enough".
5. Race tests are T2. Keep each under about two seconds, with no real network and no real player; invariants are checked after joining the threads. A test that fails once in a hundred runs is a real bug in the code or in the test: fix it, do not rerun it.
6. The same applies to the JVM sidecar: concurrent Kotlin code needs a test that interleaves threads. If the module has no test setup yet, adding one is part of the change.
7. In review of any concurrent change ask: what is checked and acted on in two separate steps? what is read before and used after another thread can change it? which order do the locks nest in? what happens if the viewer closes at this exact point?

## 10. Parity Testing (100% same behavior)

- A dedicated `tests/t3_parity/` suite proves extension and behavior equivalence with the Kotlin implementation.
- **Golden fixtures**: for each provider/extractor, record from the Kotlin reference: input (URL/query/HTML fixture) → output (`SearchResponse`, `LoadResponse`, `ExtractorLink`, subtitles, headers, referer, quality, ordering). The Rust run must match byte-for-byte on normalized JSON.
- **Behavior checks** include: request headers/cookies sent, redirect handling, error and fallback behavior, ordering of results, null/empty handling, pagination, rate-limit/retry behavior, JS interpreter outputs (`JsInterpreter` test vectors from the Kotlin tests are ported 1:1).
- The Kotlin test suites in `library/src/commonTest` are ported to Rust (T1) and their vectors reused as T3 fixtures.
- Each real extension gets a parity case; the CI report lists extensions as `PASS` / `FAIL` / `UNTESTED`. Releases require zero `FAIL`.
- Any intentional deviation is written down (commit message and the crate README) with a reason, and requires user approval.
- Status: the full T3 suite is not built yet; the recorded sidecar replies (§9, boundary tests) are the current parity check.
- Never mark parity "done" from reading code; only from a passing T3 run.

## 11. Git Workflow

- Larger work happens on a feature branch; small, finished changes may go straight to `main`. Releases are made by tagging `main` (see `docs/RELEASING.md`).
- **Commit when each stage of an implementation is finished** (owner's rule, 2026-11-09, changed 2026-12-01): when a stage is done (a step or phase of a plan, or a fix / docs change that stands on its own) make a local commit straight away, so each stage can be undone on its own with `git revert`/`git reset`. Small tweaks inside a stage go into that stage's commit, not a commit each. Never leave a finished stage uncommitted, never batch several stages into one commit, never one giant commit at the end. Each commit has its tests passing and all §8 gates green; not mid-stage, not with failing tests.
- Commit locally only. Never push, tag or release unless the owner says so.
- One logical change per commit. Don't mix refactor + feature + formatting.
- Message format (Conventional Commits): `type(scope): imperative summary` — types: `feat`, `fix`, `refactor`, `test`, `docs`, `chore`, `perf`. Body explains *why* and lists tests added.
- Never `--no-verify`, never force-push shared branches, never commit secrets, build output (`target/`), or large binaries.
- Never commit or push a real plugin or repository name, in a file, a file name, a branch name or a commit message (§14).
- Do not commit unless the §8 gates pass; report honestly if something was skipped or failing.

## 12. AI Working Procedure

1. Read this file and the relevant crate `README.md`.
2. State the plan briefly (files to add/change, tiers of tests).
3. Write the failing test(s) first (T1/T2, and T3 for behavior parity). Concurrent code also gets race tests (§9).
4. Implement within the size/coupling limits; add logging and error handling as you go.
5. Run the gates in §8 and the affected tiers.
6. Commit (§11). Update the crate `README.md` if public behavior changed.
7. Report: what changed, what was tested, what was **not** verified. Never claim success without having run the tests.

## 13. Releasing

Releases are built by GitHub when a `v*` tag is pushed, or by the two scripts in `scripts/`. Steps, file names and the
`vulkan-1.dll` requirement are in `docs/RELEASING.md`. Never publish without running the gates in §8 first.

## 14. No plugin or repository names (owner's rule, 2026-11-29)

Real CloudStream plugin names and plugin-repository names (owners, repository names, hosts, `repo.json`
addresses) are **never** tracked in git or pushed to GitHub: not in code, comments, tests, fixtures, docs,
file or folder names, branch names, or commit messages. This applies to every AI session and every person.

- **Write made-up names instead**: `example-owner/example-videos`, `ExampleTube`, `SampleCine`, `HomeMedia`,
  `AddonHubA`, `ArabicSiteA`… Describe a plugin by what it is ("a media-server plugin", "an aggregator
  plugin", "a plugin that reads its bundled assets"), not by its name. Reports, smoke results and catalogs
  stay in gitignored folders (`tools/**/replies/`, `cache/`, `logs/`).
- **When code must recognise a real plugin** (the content rule's reviewed list, settings hints), store
  `content_policy::fingerprint` / `reviewed_key` values, never the names. `plugin-content-policy --key
  <repository url> <internal name>` prints a reviewed entry's fingerprint.
- **Real data lives in `local_data/`** (gitignored; layout in `docs/LOCAL_DATA.md`): the real listings of the
  census test, the reviewed plugins' names, the recorder's seed repository and regional list, and
  `local_data/private_names.txt`, the list of real names the check below looks for. Tests that need real
  data read it from there or from `CS_TEST_*` environment variables, and skip (or are `#[ignore]`d) without it.
- **Check before every commit**: `python3 scripts/check_private_names.py` (tracked files) and
  `--history` (also every commit message, branch and tag). It needs `local_data/private_names.txt`; when you
  find a real name that is not in that list, add it there (never to a tracked file).
- **Exceptions, because they are not plugin repositories**: the upstream CloudStream app
  (`recloudstream/cloudstream`, linked from `README.md`), and the pinned desktop client the sidecar is built
  from (`scripts/setup_sidecar.ps1`, `scripts/prepare_sidecar_repo.sh`) with its author in `LICENSE`, which
  the GPL requires. Extractor hosts built into the CloudStream library (`voe.sx`…) and public sites a test
  compares with (`archive.org`) are not plugin names either.
- If a request would put a real name in git, say so and use a made-up name or `local_data/` instead.

When uncertain about requirements (especially extension fidelity trade-offs), **ask** rather than guess.

# RULES.md — Engineering Standards for AI Contributors

Binding rules for any AI agent writing code in this project (the Rust rewrite of CloudStream).
Read this file fully before every task. If a rule conflicts with a request, say so and ask; never silently break a rule.

---

## 1. Project Goals (non-negotiable)

1. **UI** resembles the original CloudStream UI (reference: `app/` and `shared/` in the Kotlin source), implemented in Rust (`ui_slint`).
2. **Video player is mpv** (`libmpv`, dynamically loaded via `libloading` in `player_mpv`). No other player backend.
3. **Extensions run at 100% fidelity** via the out-of-process **JVM sidecar** (`sidecar/cs-sidecar`): providers, extractors, plugins, scripts, and their behavior must match the Kotlin reference. Code against the `ProviderGateway` trait (§3), never the concrete runtime.
4. **Parity is proven by tests** (§9–§10), not assumed. A feature is not "done" until its tests pass.
5. **Cross-platform builds (Windows & Linux) stay green**: no change may break either OS (compilation, lints, tests, or release packaging).

---

## 2. Architecture

- Cargo **workspace**, one crate per bounded concern:

```
crates/
  core_model/        # pure data types (Movie, Episode, SearchResponse, ...). No I/O.
  extension_api/     # ProviderGateway trait + error types between the app and extension runtimes
  extension_runtime/ # JSON-lines RPC to the JVM sidecar, behind ProviderGateway
  extension_repo/    # repository manifests, install/update/rollback/remove of plugins, stream probes
  player_api/        # VideoPlayer trait + player types
  player_mpv/        # libmpv wrapper (dynamic load + localized FFI/GL unsafe; see §8)
  storage/           # settings, library, history (SQLite)
  subtitle_store/    # subtitle download, cleaning, and disk cache
  online_subtitles/  # finds subtitles online (TheSubtitleDB), ranks them; no player, no disk
  title_cache/       # saved stream links per title
  page_cache/        # session-scoped Layer 2 page snapshots on disk
  skip_times/        # intro/recap/credits times from online databases
  stream_proxy/      # local HTTP proxy for streams (headers, ranges, redirects)
  app_services/      # use cases behind the screens
  playback_session/  # search + check + open (shell-agnostic; wired from ui_slint)
  poster_artwork/    # poster download/cache for the UI (off the UI thread)
  memory_budget/     # memory limits from RAM, profile, and viewer overrides (pure, no I/O)
  content_policy/    # video-only plugin/provider policy rules (pure, no I/O)
  log_capture/       # per-thread tracing capture for tests
  app_updater/       # self-update verify/install helpers
  cloudflare_bridge/ # sidecar CF/resolver file exchange without main WebView chrome
  cloudflare_window/ # cloudstream-verify helper (tao + WebKitGTK / WebView2)
  webview_runtime/   # Windows WebView2 Runtime detection and installer helper
  display_awake/     # OS display and sleep inhibitor for Windows and Linux during playback
  video_layer/       # Shows the player's own picture surface behind the window (Windows)
  ui_slint/          # product Slint UI + bridge
  app_shell/         # main() wiring and logging setup only, no domain logic
  portable_launcher/ # single-file Windows portable launcher
```

- **One-way dependency direction**: `ui_slint → app_services → traits ← implementations`. `core_model` depends on nothing internal. Zero cycles (enforced by `scripts/check_architecture.py`).
- `app_shell` is the only crate that wires concrete implementations to traits (constructor injection).
- Tests live next to code (`src/*_tests.rs`, `crates/*/tests/`), grouped by tier (§9).
- Every crate has a concise `README.md` (**≤ 60 lines**): purpose, key invariants, public API entrypoints, how to test.

---

## 3. No Coupling, Lock Discipline & UI-Thread Rules

- Cross-crate and cross-module interaction goes through **traits or plain data types**, never another module's internals.
- **No global mutable state**, no `static mut`, no hidden singletons. Pass dependencies explicitly.
- **Removability test**: deleting a feature's folder, its `mod` line, and its `app_shell` wiring must not break unrelated modules.
- **Minimal visibility**: `pub(crate)` by default; `pub` only for real crate APIs. No opaque `pub use` chains that hide ownership.
- UI never calls network, `libmpv`, or SQLite directly; it calls `app_services` / traits. Extractors and providers know nothing about UI or player.
- **Lock discipline**:
  - Never hold a `Mutex`/`RwLock` across network I/O, disk I/O, subprocess waits, sleeps, or external callbacks.
  - Clone or move data out, drop the guard, then perform I/O or invoke callbacks.
  - When multiple locks must be acquired, document and enforce one global lock order.
- **UI thread responsiveness**: Never block the Slint UI thread on network, heavy SQLite queries, file decoding, or subprocesses. Offload to background workers and deliver results via ticketed `UiEvent`s (cancelling stale tickets on navigation/replacement).

---

## 4. Size & Complexity Limits (No God Files / God Functions)

Separate **real complexity** from **formatting height**:

- **Function complexity**: `clippy::cognitive_complexity` **≤ 10** (hard limit). Reduce nesting with early returns, `let ... else`, and small pure helpers.
- **Function length**: Target **≤ 45 lines**; hard Clippy cap **65 lines** (`too-many-lines-threshold = 65`).
  - Do **not** shatter a linear 50-line transaction or flat `match` into one-call-site micro-helpers that obscure control flow.
  - Localized `#[allow(clippy::too_many_lines)]` with a one-line justification comment is allowed **only** for pure exhaustive `match` dispatchers, declarative struct builders, or linear `#[test]` functions.
- **Function parameters**: **≤ 4 domain parameters**; hard Clippy cap **5** (`too-many-arguments-threshold = 5`, so `&self` + 4 domain inputs fits naturally without fake tuples).
  - Group **> 4 domain inputs** or **≥ 2 boolean flags** into a typed config struct or enum.
- **File length**: **≤ 600 lines** outside test files (enforced by `scripts/check_file_lengths.py`). Split by cohesive responsibility before exceeding.
- **Module hygiene**: `mod.rs` holds declarations and wiring/re-exports only. No `utils.rs`, `helpers.rs`, `common.rs`, `misc.rs`, or `manager.rs` dumping grounds — name files after what they do.

---

## 5. Naming (Self-Explanatory)

- Files: `snake_case`, describing content (`parse_m3u8_playlist.rs`, `playback_gate.rs`, `rollback_store.rs`).
- Functions: verb + object (`fetch_episode_list`, `recover_interrupted_backups`). Booleans: `is_/has_/can_/should_`.
- Types: clear nouns, no cryptic abbreviations (`ExtensionRepositoryManifest`, not `ExtRepoMf`). Avoid vague `Data`/`Info`/`Manager`/`Helper` suffixes unless truly the domain term.
- Error types: `<Domain>Error` (`RepoError`, `ServiceError`, `GatewayError`).
- Tests: `<unit>_<scenario>_<expected>` (e.g., `update_checked_rolls_back_on_zero_provider_regression`).
- No single-letter names outside trivial iterator/closure vars. No `tmp`, `data2`, `foo`.

---

## 6. Errors, Fallbacks, RAII & Resource Safety (Mandatory)

- **No `unwrap()`, `expect()`, `panic!`, `unreachable!`, `todo!`, or unchecked `slice[i]`** in non-test code (denied in `[workspace.lints.clippy]`; tests exempted in `clippy.toml`). Use `.get()`, `?`, and explicit error mapping.
- **Typed errors**: `thiserror` in library crates, `anyhow` only in `app_shell` and tests. Preserve `source()` and carry *what failed, where, and why*. User-facing messages are human-readable; technical details go to logs.
- **Explicit handling**: Every fallible call has a deliberate decision — propagate with context, retry with bounded backoff, fall back, or surface to the user. Silent ignore requires a comment explaining why.
- **External boundary contract**: Every boundary (HTTP, filesystem, `libmpv`, sidecar RPC, WebView helper, parser) has:
  1. a bounded timeout,
  2. a logged failure path,
  3. a defined fallback or clear user error.
- **Fault isolation**: A crashing, hanging, or panicking plugin or helper process must **never** crash the app.
- **RAII & crash-safe mutations**:
  - Every temporary file, backup, OS handle, wake lock, or child process is owned by a `#[must_use]` RAII guard whose `Drop` cleans up or restores safely on unwind.
  - Multi-step disk/DB mutations write to `.tmp` then atomically rename, verify the new artifact **before** committing SQLite state, and recover interrupted backups on startup.
- **Bounded memory & I/O**: Every cache (LRU/byte cap), queue, channel, HTTP body read, pipe line, playlist read, and image decode MUST enforce a named `const` upper bound.

### Logging & Debug Logging Wiring (Mandatory)

- Use `tracing` everywhere. Zero `println!`/`eprintln!`/`dbg!` in committed code.
  - `error!`: user-visible failures; `warn!`: recovered/fallback paths; `info!`: lifecycle events; `debug!`/`trace!`: data flow.
  - Always attach structured fields (`provider`, `extension`, `request_id`, `elapsed_ms`). **Never log secrets, tokens, or raw cookie values** (wrap sensitive values in redacting newtypes whose `Debug` hides contents).
- Settings → Updates & logs → **Write detailed logs** must capture full diagnostics into `logs/debug/*.jsonl`:
  1. Register every logging crate in `OWN_TARGETS` and `LogCategory::ROUTES` (`crates/app_shell/src/log_category.rs`).
  2. Wire every native/subprocess verbosity toggle (`player_mpv`, JVM sidecars, `cloudstream-verify`) into `ui_slint::bridge::debug_logging` (both live toggle and startup).
  3. Emit `tracing::debug!` breadcrumbs at user actions, layer/state transitions, and background task boundaries.
  4. Keep `logs/debug/*.jsonl` valid one-JSON-object-per-line and `logs/cloudstream.log` concise human-readable text.

---

## 7. Idiomatic Rust, Changeability & Security Boundaries

- **Pure core, thin shell**: Keep decision logic, state machines, parsers, and policies in pure functions/structs (inject clocks/RNG/HTTP traits for deterministic T1 tests); keep OS/UI/FFI wrappers thin.
- **Make illegal states unrepresentable**: Use enums and validated newtypes instead of loosely coupled booleans or magic strings.
- **Safe numeric conversions**: Avoid silent lossy `as` casts on untrusted sizes, timestamps, or indices — prefer `TryFrom`, `usize::try_from`, or saturating arithmetic.
- **Borrow at boundaries**: Accept `&str`, `&Path`, `&[T]` instead of owned `String`/`PathBuf`/`Vec` unless ownership transfer is required. Avoid redundant `.clone()` in hot loops.
- **Named constants & typed config**: No magic numbers; timeouts, limits, and retry counts live in documented `const`s or typed config structs with defaults.
- **Comments explain *why***, not what. Public items have `///` rustdoc comments.
- **Security boundaries for untrusted input**:
  - Validate every plugin/cache filename against a path jail (`safe_file_name` / canonical prefix check) before touching disk.
  - Validate every external URL scheme (`http`/`https`) and host policy before fetching or opening in a browser.
  - Redact credentials, cookies, and tokens from logs, errors, and `Debug` output.

---

## 8. Code Quality Gates & Platform Integrity

Workspace gates (`just gates` on Unix: `fmt clippy clippy-strict dead-code shellcheck arch unsafe-audit test deny audit lengths`; on Windows: without `clippy-strict` and `shellcheck`):

```
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings          # Unix default uses -A clippy::cognitive_complexity + strict --no-default-features pass
bash scripts/check_dead_code.sh                                # cargo-machete + cargo doc -D rustdoc::broken_intra_doc_links
shellcheck scripts/*.sh                                        # shell script linting
python3 scripts/check_architecture.py                          # one-way dependency direction, 0 cycles (§2)
python3 scripts/check_unsafe_audit.py                          # unsafe allowlist + // SAFETY: comments
cargo test --workspace                                         # T1/T2/race/property/Slint/BDD
cargo deny check                                               # licenses/advisories
cargo audit                                                    # known vulnerabilities
python3 scripts/check_file_lengths.py                          # 600-line file limit (§4) + script unit tests
```

- **Gates run once, at the end**:
  - **While stages are under way**: run no gates and no tests, neither per change nor per commit. Only compile what you work on (`cargo check -p <crate>`). Tests are still written with the code they cover (§9).
  - **When all stages of the task are finished**: run the full workspace `just gates` once and confirm 100% green. Fix what fails and run it again until it is. A task is not finished, and nothing is pushed or tagged, before that.
  - **Work split over branches**: the run that counts is the one on the merged result. It is not repeated when the merge changed nothing in the tested tree.
- Keep `RULES.md`, `justfile`, `clippy.toml`, and `.github/workflows/ci.yml` aligned whenever gates change.
- Deep/nightly QA (`just qa-full` / `.github/workflows/quality-nightly.yml`): coverage, mutation testing, `cargo-geiger`, metrics, fuzz sanity, Criterion benches.

Required `clippy.toml` at workspace root:

```toml
too-many-lines-threshold = 65
too-many-arguments-threshold = 5
cognitive-complexity-threshold = 10
allow-unwrap-in-tests = true
allow-expect-in-tests = true
allow-panic-in-tests = true
allow-indexing-slicing-in-tests = true
```

Workspace `[workspace.lints]` in root `Cargo.toml` (inherited by every crate via `[lints] workspace = true`):
- Rust: `unsafe_code = "deny"`, `missing_docs = "warn"`, `unreachable_pub = "warn"`.
- Clippy: `all = "warn"`; deny `unwrap_used`, `expect_used`, `panic`, `todo`, `unreachable`, `indexing_slicing`, `print_stdout`, `print_stderr`, `dbg_macro`; warn `cognitive_complexity`, `too_many_lines`, `too_many_arguments`.

- **Unsafe allowlist**: Crates use `#![forbid(unsafe_code)]`. Localized `#[allow(unsafe_code)]` is permitted **only** in the audited allowlist enforced by `scripts/check_unsafe_audit.py` (`cloudflare_window/src/windows_presentation.rs`, `display_awake/src/windows_backend.rs`, `video_layer/src/windows_*.rs`, `player_mpv` FFI/GL + surface address, `extension_runtime` OS sandbox spawn, `ui_slint` generated bindings + GL texture borrow). Every hand-written `unsafe` block requires a `// SAFETY:` invariant comment.
- **Dependencies**: Prefer `std` or small audited crates; justify any new dependency in the commit message.
- **Windows & Linux build integrity (mandatory)**:
  - Gate OS-specific code, imports, syscalls, and tests with `#[cfg(windows)]` / `#[cfg(unix)]` / `#[cfg(target_os = "...")]` and place OS-specific deps under `[target.'cfg(...)'.dependencies]`.
  - Every `#[cfg(...)]` item called from shared code must have a compiling counterpart on the other OS (zero dead-code or unused-import warnings on either target).
  - Never assume OS path separators, shell commands, line endings, or environment variables in shared code/tests.

---

## 9. Test Tiers (T1–T4) & Mandatory Race Tests

Every change ships with tests at the lowest appropriate tier, running fastest first:

| Tier | Name | Scope | Rules |
|---|---|---|---|
| **T1** | Unit | Pure logic/types in isolation | No I/O, no network, no sleeps (< 1 s/crate). Cover happy path, boundaries, and every error variant. |
| **T2** | Integration | Multi-module/crate flows via trait seams | Local mock HTTP, temp dirs, fake mpv/sidecar. No real internet. Includes **race tests**. |
| **T3** | Parity / Contract | Rust behavior vs. Kotlin reference | Golden fixtures and recorded sidecar/extractor replies (§10). |
| **T4** | End-to-end | Full app/helper flow (headless mpv / real browser helper) | Local test servers; run before release and in nightly/manual checks. |

- **Bug fix rule**: Write the test that reproduces the bug first, then fix. In the final run (§8), also show that it fails without the fix.
- **Zero flaky tests**: Never retry-until-green; fix deterministic synchronization or delete the flaky assertion.
- **Boundary coverage**: Keep recorded sidecar fixtures (`crates/extension_runtime/tests/fixtures/sidecar_replies/`), JSON-lines protocol tests, opening-flow tests, subtitle delivery tests, and Kotlin sidecar tests (`sidecar/cs-sidecar/src/test`) green.

### Race Tests (Mandatory for Concurrent / Cancellable Code)

Any code sharing state across threads (`Mutex`, `RwLock`, `Condvar`, atomics, channels, spawned threads) or coordinating cancellable/replaceable work **must ship with real race tests in the same change** (never rely on "sleep long enough"):

1. **Stress test**: Multiple threads hammering concurrent transitions/arrivals for hundreds/thousands of iterations, joining with a hard timeout (deadlock = failure) and asserting global invariants hold after every run.
2. **Deterministic interleaving test**: Reproduce exact dangerous orderings (stale completion after switch, uninstall mid-update, quiet-mode toggle racing incoming request) and assert exact outcomes.
3. **Prove the test fails without the fix**: For race fixes, verify the test fails before the fix and passes after.
4. **Keep T2 race tests fast (< ~2 s)** with no real network, window, or player. Apply the same standard to concurrent Kotlin sidecar code.

---

## 10. Parity Testing

- Prove behavior equivalence with upstream Kotlin CloudStream via golden fixtures, recorded sidecar reply contracts, and ported unit vectors (`library/src/commonTest`).
- Verify request headers/cookies, redirects, error/fallback handling, ordering, null/empty handling, pagination, and JS interpreter outputs.
- Any intentional deviation from upstream behavior must be owner-approved and documented in the commit message and crate `README.md` / `docs/`.
- Never claim parity from reading code alone; only from passing tests.

---

## 11. Git Workflow

- **Sync `main` with remote first (mandatory)**: Before planning, analyzing code, or making any change, run `git fetch origin` and check whether local `main` matches `origin/main`. If local `main` is behind `origin/main`, fast-forward it first (`git merge --ff-only origin/main`). If local `main` has diverged (ahead and behind) or the working tree is dirty so a fast-forward cannot complete, stop, report the exact status to the owner, and ask how to reconcile before planning or editing.
- Releases are cut by tagging `main` (`docs/RELEASING.md`).
- **Commit per finished stage**: When each logical stage of a plan (or standalone fix/docs change) is done and compiles, make one local Conventional Commit immediately (the gates come once, after the last stage: §8) so every stage is cleanly revertible. Do not batch unrelated stages into one giant commit; do not commit broken or mid-stage code.
- **Local only by default**: Never `git push`, tag, or publish a release unless the owner explicitly asks.
- **Conventional Commits**: `type(scope): imperative summary` (`feat`, `fix`, `refactor`, `test`, `docs`, `chore`, `perf`, `style`). Body explains *why*; what was verified is said once the gates have run (last commit or report).
- Never `--no-verify`, never force-push shared branches, never commit secrets, `target/`, or large binaries.
- Never commit or push a real plugin or repository name anywhere (§14).

---

## 12. AI Working Procedure

1. Sync local `main` with `origin/main` (§11: `git fetch origin`, fast-forward if behind, or stop and ask if diverged/dirty) **before** analyzing, planning, or editing.
2. Read `RULES.md` and the target crate's `README.md`.
3. State a concise plan (files to add/change, pure rules vs. thin I/O wrappers, test tiers).
4. Write or update tests (T1/T2, plus race tests for concurrent state; reproducing test first for bugs).
5. Implement within architecture, lock, RAII, and size/complexity rules; wire debug logging where applicable.
6. Commit each finished stage locally (§11) without running gates; after the last one, run the full `just gates` once (§8).
7. Update crate `README.md` / `docs/` when behavior or public APIs change.
8. Report concisely: what changed, what was tested, and what was **not** verified. Never claim success without running checks.

---

## 13. Releasing

Releases are built by GitHub Actions (`.github/workflows/release.yml`) when a `v*` tag matching `Cargo.toml`'s `[workspace.package].version` is pushed (Windows x64 installer + portable, Linux x86_64/aarch64 AppImages, minisign-signed `SHA256SUMS` + `SHA256SUMS.minisig`). Follow `docs/RELEASING.md`. Never tag or publish without §8 gates green.

---

## 14. No Plugin or Repository Names (Non-Negotiable)

Real CloudStream plugin names and plugin-repository names (owners, repository names, third-party hosts, `repo.json` addresses) must **never** appear in commits, code, comments, tests, fixtures, docs, release notes, file/folder names, or branch names.

- **Use made-up names**: `example-owner/example-videos`, `ExamplePlugin`, `DemoPlugin`, `SampleCine`, `SampleLive`, `AddonHubA`, `ArabicSiteA`. Describe plugins by role ("an aggregator plugin", "a live-TV plugin").
- **Runtime matching**: When code must recognize a real plugin, use opaque fingerprints (`content_policy::fingerprint` / `reviewed_key`), never plaintext names.
- **Local/ignored tests**: Pass real inputs only via environment variables (`CS_TEST_*`, `CS_RECORDER_*`), never hard-coded.
- **Permitted exceptions**: Upstream CloudStream (`recloudstream/cloudstream`), the pinned desktop reference repo used to build the sidecar (`scripts/setup_sidecar.ps1`, `scripts/prepare_sidecar_repo.sh`, `LICENSE`), built-in library extractors, and public test sites (`archive.org`).
- If a user prompt includes a real plugin/repository name, never echo it into repo files, commits, or release notes — substitute a made-up name instead.

When uncertain about requirements or fidelity trade-offs, **ask** rather than guess.

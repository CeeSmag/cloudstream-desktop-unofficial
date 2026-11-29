# CloudStream extension recorder

Finds what the desktop runtime lacks for the **video plugins** people use, before a viewer hits it.
Linux and Windows.

1. **Crawl** (`catalog.py`): downloads the seed repository's aggregator plugin, lets it announce
   its repositories in a sidecar, and reads every plugin list.
2. **Filter** (`content_filter.py`): keeps video plugins only, with the app's own rule
   (`crates/content_policy`, through its `plugin-content-policy` command; nothing is reimplemented
   here). Games, music, audio, audiobooks, podcasts and tools are left out and listed in
   `replies/excluded_plugins.json` with the reason.
3. **Scan** (`api_scan.py`, default), **load** (`load_test.py`) or **smoke** (`smoke_run.py`):
   - `--mode scan` downloads the video plugins and runs the static API gap scanner
     (`sidecar/api-scanner`): every reference to an Android or CloudStream class is checked against
     the runtime's classes, whether or not that code would run in a crawl. Report:
     `replies/api_gaps.md` (ranked: what to implement first) and `replies/api_gaps.json`.
   - `--mode load` loads each plugin in sidecar workers and records the replies (load-time errors only):
     `replies/summary.md`, `replies/results.json`, `replies/details/`.
   - `--mode smoke` uses each plugin like a viewer, in a fresh sidecar per plugin, loaded untrusted
     as the app installs it: home (two rows), search (a title the home page showed, else `--query`
     words), details, the streaming link search, and the app's stream check on the best 3 links.
     Every reply is read and every stream checked by **the app's own code**
     (`tools/plugin_reply_check`, through `reply_check.py`), so "works here" means the app can read
     it. A Cloudflare challenge opens **the app's verify window** for you to solve
     (`cloudflare_answer.py` -> `tools/cloudflare_answer`: the app's watcher and `cloudstream-verify`,
     "Verify" pressed for you; the call waits while the window is open, up to the sidecar's 4
     minutes; solved sites are kept in `cache/cloudflare_passes/`, so each is solved once). With
     `--cloudflare decline` (unattended runs) challenges are declined at once (`cloudflare_watch.py`).
     Fewer workers mean fewer windows at a time. Each failure gets a kind
     (`failure_kind.py`): `app` (ours: a missing stub, a reply the app cannot read, the sandbox, a
     crash; unknown errors count as ours), `timeout`, `site` (host gone, refused, HTTP errors, the
     site changed), `cloudflare` (the app passes it with its verify window), `empty` (answered with
     nothing; lines in `failure_kind.HARMLESS_NOTICES`, each with why, never count as a cause). Plugins in `local_data/extension_recorder/known_regional.json` (repository, name, reason; edited by a person; form: `known_regional.example.json`) or
     with listing `status: 0` are `expected`: run and shown, never counted. Report:
     `replies/smoke.md` (ours to fix, grouped by error, then every plugin by step) and
     `replies/smoke.json`. Exit code 1 when a plugin that is not expected has an `app` failure.
     Not covered: playback in mpv, subtitles, and the OS sandbox (the tool starts the sidecar
     itself, without the AppContainer / Job Object the app adds on Windows).

## Requirements

- Python 3.10+, JDK 21, `cargo` (builds the content-policy command, and for smoke mode
  `plugin-reply-check`, on first use).
- A built `cs-sidecar` (found in `CS_SIDECAR_HOME`, `target/bundle-cache/cs-sidecar-dist`, the sidecar
  checkout, or `C:\cs3d\repo\cs-sidecar\build\install\cs-sidecar`).
- For scan mode, a built `api-scanner`: `--build-scanner` builds it on Linux
  (`scripts/prepare_sidecar_repo.sh`, then `:api-scanner:installDist`); on Windows run
  `scripts\setup_sidecar.ps1`, then `gradlew :api-scanner:installDist` in `C:\cs3d\repo`. Or point
  `--scanner-home` / `CS_API_SCANNER_HOME` at one.

## Usage

```sh
python3 recorder.py                         # scan every video plugin (needs a built api-scanner)
python3 recorder.py --build-scanner         # Linux: build the scanner first
python3 recorder.py --mode load --workers 8 # load-time audit in 8 sidecars
python3 recorder.py --max-plugins 20        # only the first 20 video plugins
python3 recorder.py --only-repo --repo-url https://raw.githubusercontent.com/<owner>/<repo>/refs/heads/main/repo.json
                                            # one repository that has no aggregator plugin
python3 recorder.py --plugins ArabicSiteA,ArabicSiteB # only these plugins (internal names)
python3 recorder.py --mode smoke --only-repo --repo-url <repo.json> --workers 4
                                            # use every plugin of one repository like a viewer
```

Windows: `.\record_extensions.cmd [-Mode scan|load|smoke] [-OnlyRepo] [-Plugins A,B] [-Workers 8] [-MaxPlugins 20]`.

| Option | Default | |
|---|---|---|
| `--mode` | `scan` | `scan` (static report), `load` (load every plugin) or `smoke` (use every plugin) |
| `--repo-url` | `CS_RECORDER_SEED_URL`, else `local_data/extension_recorder/seed_repository.txt` | seed repository (real repositories are not written in git: RULES.md, docs/LOCAL_DATA.md) |
| `--aggregator` | `CS_RECORDER_AGGREGATOR`, else `local_data/extension_recorder/aggregator.txt`, else the one plugin that declares no content type | internal name of the seed's aggregator plugin |
| `--only-repo` | off | read only `--repo-url`'s plugin lists; without it the seed must have an aggregator plugin (`--aggregator`), else the run stops |
| `--plugins` | all | comma-separated internal names to work on |
| `--workers` | `4` | sidecars (load, smoke) or scanner threads (scan) |
| `--max-plugins` | `0` (all) | cap after filtering |
| `--timeout` | `45` | load mode: seconds per plugin load |
| `--untrusted` | off | load mode: load untrusted (bytecode verifier on) |
| `--trusted` | off | smoke mode: load trusted (default untrusted, as the app installs plugins) |
| `--cloudflare` | `window` | smoke mode: `window` opens the app's verify window for a challenge (Windows: built from `crates/cloudflare_window`, with the pinned `WebView2Loader.dll` from `target/bundle-cache`, which `scripts\build_release.ps1` downloads; or `CS_VERIFY_HELPER`), `decline` answers no at once |
| `--compare` | none | smoke mode: an earlier `replies/smoke.json`; `smoke.md` starts with "Got worse" / "Got better" and the run exits 1 when a plugin got worse (check a fix against the plugins that worked) |
| `--query` | `love`, `حب`, `a` | smoke mode: search words when the home page offers no title (repeatable) |
| `--sidecar-home`, `--scanner-home`, `--jdk21` | auto | explicit locations |
| `--build-scanner` | off | Linux: build api-scanner first |

## Output

Everything below is ignored by git (`.gitignore`).

- `replies/discovered_repositories.json`, `replies/all_plugins_catalog.json`: what the crawl found
- `replies/excluded_plugins.json`: plugins left out, with the reason ("not a video plugin (it declares Others)")
- `replies/api_gaps.md` / `api_gaps.json` (scan): gaps by status (missing members, missing classes,
  neutralised UI calls, broken stubs) and plugins that would not load untrusted
- `replies/summary.md`, `results.json`, `details/` (load)
- `replies/smoke.md`, `smoke.json` (smoke)
- `cache/`: downloaded plugins (`plugins/<name>_<version>.cs3`) and sidecar workspaces (each a data
  folder laid out like the app's: `sidecar/` and `extensions/`, the only place the sidecar loads from)
- `logs/error-logs/`: trace, errors, one dump per failing plugin

## Modules and tests

`recorder.py` (entry point), `catalog.py`, `content_filter.py`, `api_scan.py`, `load_test.py`,
`smoke_run.py`, `smoke_steps.py`, `smoke_report.py`, `failure_kind.py`, `reply_check.py`,
`cloudflare_watch.py`, `cloudflare_answer.py`, `cargo_build.py`, `sidecar_process.py` (one sidecar over JSON lines), `sidecar_env.py` (JDK /
sidecar / scanner discovery), `http_fetch.py`, `tool_log.py`; `analyze_failures.py` groups a load
run's errors.

Tests: `python3 -m unittest discover -s tools/extension_recorder -p "*_test.py"` (CI runs them; no
network; the contract tests run the real content-policy and plugin-reply-check commands when cargo
is present, and `cloudflare_answer_test.py` runs the real cloudflare-answer with
`cloudflare_bridge`'s fake helper; `cloudflare_watch_test.py` and `cloudflare_answer_test.py` hold
the race tests).

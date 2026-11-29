# Local data: real plugin names stay on your PC

Real CloudStream plugin names and plugin-repository names are never tracked in git or pushed
(RULES.md §14). Everything real that the tools and some tests need lives in **`local_data/`** at the
root of the checkout. The folder is in `.gitignore`; nothing in it is ever committed. Set
`CS_LOCAL_DATA` to keep it somewhere else.

A fresh clone has no `local_data/`. Everything still builds and the normal tests pass: the tests that
need real data say they were skipped, the ignored live tests stay ignored, and the name check says it
has nothing to check.

## Layout

| File | Used by | What it holds |
|---|---|---|
| `private_names.txt` | `scripts/check_private_names.py`, `scripts/record_sidecar_replies.py` | One real name per line (plugins, repository owners, repository names, hosts); `#` starts a comment. Matched case-insensitively as whole words. |
| `rename_map.json` | the maintainer, when cleaning up | `[[real, made-up], ...]`: the made-up name each real one became. |
| `content_policy/census.json` | `crates/content_policy/tests/census.rs` | `{"expected": {"total", "video", "reviewed", "refused": [...], "kept": [...]}, "listings": [{"repositoryUrl", "internalName", "tvTypes"}]}`: every listing of the real repositories and the pinned verdicts. |
| `content_policy/reviewed.json` | `tools/extension_recorder/recorder_test.py`, people | `[{"repository", "internalName", "key"}]`: which real plugin each fingerprint of `content_policy::REVIEWED` stands for. |
| `extension_recorder/seed_repository.txt` | `tools/extension_recorder` | The seed repository's `repo.json` address (first line that is not a comment). Or `CS_RECORDER_SEED_URL`, or `--repo-url`. |
| `extension_recorder/aggregator.txt` | `tools/extension_recorder` | Internal name of the seed's aggregator plugin. Or `CS_RECORDER_AGGREGATOR`, or `--aggregator`. |
| `extension_recorder/known_regional.json` | `tools/extension_recorder` (smoke mode) | Plugins that only work in some places; form in `tools/extension_recorder/known_regional.example.json`. |

## Recognising a real plugin in code

Code that must treat a real plugin specially keeps a **fingerprint**, not its name:

- The content rule's reviewed list (`crates/content_policy/src/review_list.rs`): `reviewed_key(repository
  url, internal name)`. Print one with
  `cargo run -p content_policy --features cli --bin plugin-content-policy -- --key <repository url> <internal name>`,
  and add the names to `content_policy/reviewed.json`.
- Settings hints (`crates/app_services/src/plugin_setting_hints.rs`): `content_policy::fingerprint(&[internal
  name])` and `fingerprint(&[internal name, key])`.

A fingerprint is 64-bit FNV-1a: it keeps the name out of the source, it is not a secret.

## Live tests with real plugins

The ignored live tests and the opt-in Kotlin tests read every real name from the environment:

| Test | Variables |
|---|---|
| `extension_runtime` `t3_samplecine_loads` | `CS_TEST_SAMPLECINE_CS3`, `CS_TEST_SAMPLECINE_PROVIDER` |
| `extension_runtime` `t3_parity_archive_video` | `CS_TEST_ARCHIVE_CS3`, `CS_TEST_ARCHIVE_PROVIDER` |
| `extension_runtime` `t3_aggregator_repository` | `CS_TEST_AGGREGATOR_CS3`, `CS_TEST_REPOS_DB_URL` |
| `extension_runtime` `t4_plugin_settings` | `CS_TEST_HOMEMEDIA_CS3`, `CS_TEST_HOMEMEDIA_PROVIDER`, `CS_TEST_HOMEMEDIA_PREFS` |
| `extension_repo` `t2_official_repository_live`, `app_shell` `t4_end_to_end` | `CS_TEST_OFFICIAL_REPO_URL`, `CS_TEST_OFFICIAL_PLUGIN` (+ `CS_TEST_OFFICIAL_PROVIDER`) |
| `cs-sidecar` `PluginSettingsRealPluginTest` | `CS_TEST_HOMEMEDIA_JAR`, `CS_TEST_HOMEMEDIA_NAME` |
| plugin-runtime / api-scanner asset tests | `CS_TEST_ASSETSITE_CS3`, `CS_TEST_ASSETSITE_JAR` |

Keep a script that sets them in `local_data/` (for example `local_data/live_tests.ps1`).

## Before every commit

```powershell
python scripts/check_private_names.py            # tracked files and file names
python scripts/check_private_names.py --history  # also every commit message, branch and tag
```

When you meet a real name that is not in `private_names.txt` yet, add it there.

# cloudflare_answer

Development tool, not shipped. The `cloudflare-answer` command is the app's Cloudflare handling
for one sidecar folder, so `tools/extension_recorder`'s smoke mode can get past a challenge the
way a viewer does in the app.

- It runs `cloudflare_bridge::spawn_watcher` on `--exchange <dir>` (the sidecar's
  `<data>/cloudflare`) with the app's verify window (`--helper`, `cloudstream-verify` from
  `crates/cloudflare_window`) and its browser profile (`--profile <dir>`), and optionally saved
  passes (`--passes <dir>`, `SavedPasses::on_disk`). This is how `app_shell::start_cloudflare_watch`
  builds it.
- The person who started the run is the viewer: a site that asks is approved at once
  (`WatchHandle::verify_now`, the banner's Verify), and the window opens for them to solve.
- Every event is one JSON line on stdout: `{"event": "asked" | "allowed" | "verifying" | "passed" |
  "failed" | "dismissed", "host", "id", "reason"}`.
- It runs until stdin closes; then the watcher stops, which closes the window. Exit code 2 for bad
  arguments or a missing helper.

It lives outside `crates/` for the same reason as `tools/plugin_reply_check`: a wiring of concrete
parts for a tool, not a product crate.

**Run:** started by the recorder (`--mode smoke`, `--cloudflare window`, the default).

**Test:** `cargo test -p cloudflare_answer` (arguments, wiring, event lines). The whole command with
`cloudflare_bridge`'s fake helper (no window) runs in
`tools/extension_recorder/cloudflare_answer_test.py` (`RealAnswerContractTest`).

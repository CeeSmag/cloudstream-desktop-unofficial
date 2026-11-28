# plugin_reply_check

Development tool, not shipped. The `plugin-reply-check` command lets
`tools/extension_recorder` (smoke mode) ask the app's own code two questions about a plugin it
drives in a sidecar:

1. **Could the app read this reply?** `{"decode": "<method>", "result": <reply>}` is read with
   `extension_runtime::check_reply`, the same types `RpcProviderGateway` decodes into, and answers
   `{"ok": true, "summary": {...}}` or `{"ok": false, "reason": "<serde error>"}`.
2. **Would the app find these streams playable?** `{"check": [<links>], "best": 3}` keeps the
   links the player can open, best first (`app_services::playable_links_best_first`), and probes
   the best N like the app does before playing (`StreamChecker` over `extension_repo::UreqProbe`:
   `Range: bytes=0-`, Chrome user agent, the link's headers and referer, 8 s per probe). It answers
   `{"ok": true, "playable": n, "checked": [{"host", "source", "quality", "type", "working", "detail"}]}`.

One JSON request per line on stdin, one answer per line on stdout, until stdin closes. Hosts are
written as `core_model::redact_url` gives them; no stream address is ever printed.

It lives outside `crates/` because it wires concrete parts (`extension_runtime`, `UreqProbe`)
next to `app_services`, which the product layering forbids for library crates
(`scripts/check_architecture.py`).

**Run:** `cargo run -q -p plugin_reply_check` (the recorder starts it itself).

**Test:** `cargo test -p plugin_reply_check` (fake probe, no network).

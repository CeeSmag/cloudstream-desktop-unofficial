# cloudflare_window

`cloudstream-verify` hosts the viewer's Cloudflare check in a separate process: WebView2 on Windows,
WebKitGTK 4.1 (WebKit 2.40 or newer) on Linux. The app starts it with `--exchange <dir> --profile <dir>`
and talks to it over stdin and stdout.

- One window checks one **origin** at a time (`waiters.rs`). The request whose challenged GET opened it owns
  it; requests for the same origin wait with it, and each gets exactly one answer file and one status.
  `cancel` retires one request and leaves the check running for the others; a viewer's retry asks for a
  check of its own. Without a card the window starts concealed and may be shown only while the owner has a confirmed
  top-level challenge (Windows: the app's foreground grant is used at most once per presentation action).
- **The card** (`card_desk.rs`): a browser runs a page it does not show at almost a standstill (measured on
  Windows over 6 s: 1 frame against 991, 8 timer ticks against 113), so a check shows as soon as its challenge
  has loaded. One check at a time: the one on the card stays until it is answered, then the one the viewer
  chose, then the oldest. On Windows the window has no border, belongs to the app's window (above it, never
  above other programs, hidden with it when minimised), follows it, and is shown without taking the keyboard.
  On Linux it is a small ordinary window: Wayland does not let a program place its windows.
- The page is never told that it is visible when it is not, and nothing in it is clicked for the viewer.
- Navigation hides the previous document first; downloads and popups are refused. TLS uses the browser's
  default validation.
- The helper reads the challenge origin's own response and takes a scoped cookie snapshot (domain, path,
  flags, expiry: `browser_cookies.rs`); a pass needs a fresh `cf_clearance` after a challenge and is also
  reported on the `passed` status line (`cloudflare_bridge` saved passes). Never challenged and landed on a
  same-origin 2xx document: the result says `transport=browser` and the sidecar fetches through the browser.
- Who answered decides, not the status (`MainResponse::site_answered`): 403/429/503 with an HTML or plain
  body are Cloudflare's own block; with a data body (JSON, XML) they are the site's answer. Once passage is
  confirmed the window hides, results go out and requests retire; a later close or click changes nothing.
- A verified same-origin document can stay hidden for sidecar browser fetches; an off-origin redirect cannot
  become it (see `CloudflareSolver`). Debug log: body kind, who answered, redirect target, cookie names only.
- Both platforms share **one** browser context across checks and resolves (`webview2_environment.rs` on
  Windows; direct `webkit2gtk::WebContext` in `webkit_environment.rs` on Linux with `DocumentViewer` cache
  and BFCache off). Active Linux checks stay in separate `WebKitWebProcess`es so slimming frees heavy heaps.
- `context_reaper.rs` (pure) releases `browserOnly`/fetched windows after 2 minutes, unused cookie-passed
  windows after 20 s, and excess windows LRU above `--max-windows <n>` (30 s grace); active checks/fetches stay.
- A passed window quiet for 10 s shrinks (`context_slimming.rs`): Linux replaces it with a tiny same-origin
  stub pooled in one `WebKitWebProcess` (`related_view`); Windows navigates to `robots.txt` at low memory.
- Hidden `WebViewResolver` windows (`resolve_manager.rs`, `page_resolve.rs`, `webview2_resolve.rs`,
  `webkit_resolve.rs`, `resolve_blacklist.rs`, `resolve_queue.rs`) cap concurrency to 1 (low-end) / 2 (default)
  and never share cookies or write disk folders: Linux uses ephemeral `WebView`s; Windows private named profiles
  at low memory. *Approved deviation:* `useOkhttp` uses the browser's network stack directly.
- Both platforms draw without the GPU by default (`CS_VERIFY_GPU=on` or `CS_WEBVIEW2_GPU=on` turns it back
  on: Windows `GPU_OFF_SWITCHES`, Linux `HardwareAccelerationPolicy::Never` + `WEBKIT_DISABLE_DMABUF_RENDERER=1`
  + `GDK_GL=disable`). `CS_WEBVIEW2_EXTRA_ARGS` adds Windows switches (`scripts/measure_verify_window.py`).

## Web pages of plugins (`--pages`, Windows)

The same program shows the web pages in a plugin's settings (`docs/PLUGIN_SETTINGS.md`), started with
`--pages --profile <dir> --plugin <name> --owner <window>` by `crates/plugin_pages` and spoken to in JSON
lines: `PageOrder`s in, `PageEvent`s out. It ends when its input ends, after the last orders were done.

- `pages/tab.rs` is one web view: a window on the app's window and what the plugin asks of it;
  `tab_events.rs` what the browser tells; `popup.rs` the windows a page opens after a click; `cookies.rs`
  the plugin's cookies, read through a hidden view of the same profile; `gate.rs` (pure) keeps plugin and
  page apart until it is known that the page is not from the viewer's own network.
- `page_address.rs` (pure) says which addresses are public, `page_identity.rs` (pure) makes the browser
  consistent with the phone a plugin wants to be.
- Checked by `scripts/check_plugin_pages.py <helper>` with local pages on a stand-in app window.

Test: `cargo test -p cloudflare_window` (decision and race tests); `python3 scripts/check_verify_window.py
<helper>` (Linux: X11 + `xdotool` + WM);
`scripts/check_verify_card.py <helper>` (Windows: the card on a stand-in app window); `scripts/measure_verify_window.py` for memory.

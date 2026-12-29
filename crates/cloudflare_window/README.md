# cloudflare_window

`cloudstream-verify` hosts the viewer's Cloudflare check in a separate process: WebView2 on Windows,
WebKitGTK 4.1 (WebKit 2.40 or newer) on Linux. The app starts it with `--exchange <dir> --profile <dir>`
and talks to it over stdin and stdout.

- One window checks one **origin** at a time (`waiters.rs`). The request whose challenged GET opened it owns
  it; requests for the same origin wait with it, and each gets exactly one answer file and one status.
  `cancel` retires one request and leaves the check running for the others; a viewer's retry asks for a
  check of its own. Without a card the window starts concealed and may be shown only while the owner has a confirmed
  top-level challenge (Windows: the app's foreground grant is used at most once per presentation action).
- **Out of sight first** (Windows; `check_stage.rs`, `window_place.rs`): the viewer sees a check only when there
  is something for them to do. A browser runs a page it does not show at almost a standstill (over 6 s: 1 frame
  against 991), so until then the window is open but lies just outside every screen, where the page runs at full
  speed. It lies next to the screen the app is on, so nothing changes size when it comes on the card.
- **A page that only waits rests** (`SiteWindow::rest_or_wake`): once its box is there, a page has nothing to do
  until the viewer sees it, but would go on drawing. While another site is on the card, the card is closed or the
  app is minimised, the browser is told that nobody sees the page, and pauses it.
- **When the viewer is needed** (`viewer_need.rs`, `check_box.rs`): Cloudflare's widget tells the page around it
  `interactiveBegin` when it wants a click; a script passes that on and scrolls the page to the box, which would
  else often lie below the small card. Should that word ever
  change, a page that has run for 12 s without an answer is shown as well.
- **A page starts visible** (`webview2_protocol.rs`, `Observer::admit`): every navigation hides the browser, so its
  response is held until the check has judged it and, if the viewer may see its page, shown the browser again. Shown
  only after the page had arrived, it lost a race of 1 to 4 ms with the page's first script now and then.
- **After a tick the card stays with its site** (`ViewerNeed::awaits_answer`) until that passed, failed or asks once
  more, whose page then starts on the card; at most 10 s (`cloudflare_bridge::ANSWER_TIME`), then the next site has
  its turn. The window is closed meanwhile (`CheckStage::await_page`): without a page it is a black hole.
- **A page that stands still is loaded again** (`ViewerNeed::take_standstill`, Windows): 12 s before the viewer's eyes
  with neither its box nor an answer, twice, then the check ends with `CHECK_STOOD_STILL`. Never while a box waits or
  within 12 s of a press; time on a closed card, in a minimised app or behind another site does not count. On Linux
  boxes are not heard of, so nothing is loaded again there.
- **A box that appeared out of sight is not the one the viewer gets** (`ViewerNeed::take_fresh_start`): when they
  come to it, the page is loaded once more on the card. A page takes in where its window is as it starts, and
  outside every screen is a place no browser of a visitor has. In the logs one site of fourteen showed a box
  there, every time, and refused every answer to it; with its page on the card from the start the same site had
  passed by itself.
- **A site that refuses answers is not asked for ever** (`Refusal`): after the second refused answer the check ends
  with `CHECK_REFUSED`. Only a page the viewer answered counts (`ViewerSign`): its box reported a tick
  (`interactiveEnd`), or they pressed in the page after its box appeared, heard of on Windows by the keyboard
  going to the page (the card never takes it by itself), on Linux as the press itself. Each refusal leaves one
  `info` line, "the site did not accept the answer to its check": `new_pass=Some(false)` means that the helper
  finds no new pass in the browser, `Some(true)` that there is one and it was not taken, `after_tick` and `after_press` how long after each
  sign (None: not heard of). A page nobody answered leaves "the check loaded itself anew" with the same facts.
- **The browser is told of every move** of its window (`BrowserView::moved`, also for plugins' pages): WebView2
  does not notice by itself, and its page then reports the place out of sight while the press is on the card.
  Telling it was not enough for the site above: it refused ticks on pages that knew their place too.
- **The card** (`card_desk.rs`): one check at a time: the one the viewer just asked to see, else the one on the card
  while it has a page or an answer to come, then the one they chose, then the oldest that needs them. The window has no border, belongs to the app's window (above it,
  never above other programs, hidden with it when minimised), follows it, and never takes the keyboard by itself.
- **Linux** has no place out of sight: Wayland does not let a program place its windows. A check is a small
  ordinary window there, shown as soon as its challenge has loaded.
- **Dark** (`webview2_environment.rs::prefer_dark`, on Linux GTK's dark setting): pages are asked for their dark
  version, as the app around them is dark; the pages in plugins' settings too. A page that has none stays light.
- Nothing in the page is clicked, typed or answered for the viewer: the tick is theirs.
- **What a check adds to a page** is listed in `additions.rs`: our script, dark, the start out of sight, and that a page
  starts only once it is shown. The program always has all of it. A build with `--features check-lab` leaves out what
  `CS_CHECK_LAB_WITHOUT` names, for `scripts/check_lab.py`: a window in which a person ticks the same real sites in several
  versions, the one from before checks ran out of sight among them, to find out which part a site minds.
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
  become it (see `CloudflareSolver`).
- **The detailed log** (Settings > Updates & logs) tells each check in lines that begin with `check:` and carry its
  id, summed up in the last, `check: ended:` (`check_story.rs`): why each page was loaded, where it was and whether
  it was visible, the widget's reports by name and its error number, files that did not load, passes that came and
  went out ("pass 1", "pass 2"), Cloudflare's reference and data centre. `page_notes.rs` (pure) reduces the
  browser's reports to that; addresses, cookies and answers never get further. Nothing of it is listened to while
  the log is off (`BrowserSource::is_detailed`). The helper follows the switch with its next check (`log_switch.rs`).
- Both platforms share **one** browser context across checks and resolves (`webview2_environment.rs` on
  Windows; direct `webkit2gtk::WebContext` in `webkit_environment.rs` on Linux with `DocumentViewer` cache
  and BFCache off). Active Linux checks stay in separate `WebKitWebProcess`es so slimming frees heavy heaps.
- `context_reaper.rs` (pure) releases `browserOnly`/fetched windows after 2 minutes, unused cookie-passed
  windows after 20 s, and excess windows LRU above `--max-windows <n>` (30 s grace); active checks/fetches stay.
- A passed window soon leaves the site's heavy page (`context_slimming.rs`: after 3 s, or 10 s where the sidecar
  fetches through it). Linux replaces it with a tiny same-origin stub pooled in one `WebKitWebProcess`
  (`related_view`); Windows navigates to `robots.txt` at low memory and runs an empty page in its place.
- Hidden `WebViewResolver` windows (`resolve_manager.rs`, `page_resolve.rs`, `webview2_resolve.rs`,
  `webkit_resolve.rs`, `resolve_blacklist.rs`, `resolve_queue.rs`) cap concurrency to 1 (low-end) / 2 (default)
  and never share cookies or write disk folders: Linux uses ephemeral `WebView`s; Windows private named profiles
  at low memory. One thing is handed to them, as a new tab would have it: the page's own site's kept
  `cf_clearance`, with the reach the site gave it, and then the browser keeps its own user agent.
  Those pages open first. While a page waits, one that found nothing gives way after half its time (at most 8 s);
  one that stays the site's check ends after 8 s and says so. `resolveopen-<id>.txt` tells the sidecar when the
  plugin's own time starts (`scripts/check_resolve_pages.py`). *Approved deviation:* `useOkhttp` uses the browser's network stack directly.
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
`scripts/check_verify_card.py <helper>` (Windows: the card on a stand-in app window); `scripts/check_verify_log.py
<helper>` (Windows: the detailed log, with marked secrets); `scripts/check_lab_try.py <helpers>`
(Windows: the test window with made-up sites); `scripts/measure_site_checks.py`
(Windows: processor time, memory and waiting time of checks) and `scripts/measure_verify_window.py` for memory.

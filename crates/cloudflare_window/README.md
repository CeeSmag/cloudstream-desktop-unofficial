# cloudflare_window

`cloudstream-verify` hosts the viewer's Cloudflare check in a separate process: WebView2 on Windows,
WebKitGTK 4.1 (WebKit 2.40 or newer) on Linux. The app starts it with `--exchange <dir> --profile <dir>`
and talks to it over stdin and stdout.

- One window checks one **origin** at a time (`waiters.rs`). The request whose challenged GET opened it owns
  it; requests for the same origin wait with it, and each gets exactly one answer file and one status.
  `cancel` retires one request and leaves the check running for the others; a viewer's retry asks for a
  check of its own. With a window of its own (`CS_VERIFY_WINDOW=own`) it starts concealed and may be shown only while the owner has a confirmed
  top-level challenge (Windows: the app's foreground grant is used at most once per presentation action).
- **A check's page is left alone** (`webview2_protocol.rs`; `tests/check_pages_are_left_alone.rs` keeps it so): no
  script of ours runs in it, nothing in it is listened to, it is not scrolled, and it is not loaded again unless the
  viewer asks for it. The app once put a script into every page and loaded pages again by itself. In two tests a
  person met the same two sites in several versions of this program: with the script none of 4 visits got in; without
  it all 13 in which they came to see the box did, 9 with every page on the card and 4 with the first pages out of
  sight. So the place was not the reason.
- **A check runs out of sight until it needs the viewer** (`check_course.rs`). In every visit of those tests
  the first page loaded itself anew after about 3 s, the second brought a pass and did the same, and only the third,
  after about 10 s, had the box. So the window of the first pages is open outside every screen (`window_place.rs`; on Linux it is never on one),
  and the browser takes them for seen: hidden pages run at almost a standstill. A check that ends there is never seen. A
  check is for the viewer from the first of these on, and for good: the site sends a challenge page although it was
  sent a pass that came during this check; a page stays for 8 s (the box is on it, as a rule); the check has run for
  30 s; the viewer asks to see it (`show`). A page that runs then comes onto the card as it is. The unseen part goes on
  while the card is closed for a video or a dialog. `MAX_UNSEEN` = 2 checks at once run so (`docs/MEMORY.md` H17).
- **A page for the viewer starts on the card** (`SiteWindow::let_in`): its response is held until the check has judged
  it and its window is open, uncovered and told to the browser, so its first script finds it visible and in its place.
  Pages whose turn has not come, unseen or on the card, have not run a line; one that waited over 30 s is asked for anew.
- **A page nobody sees knows it** (`SiteWindow::rest_or_wake`), once it is for the viewer: while the card is closed or
  the app minimised the browser is told that the page is hidden, and pauses it. Nothing is loaded again when it comes back.
- **What is known comes from outside the page** (`viewer_need.rs`): presses (on Windows the keyboard going to the
  page, which the card never does by itself; on Linux the press), new documents, and passes.
- **After a press the card stays with its site** (`ViewerNeed::awaits_answer`) until that passed, failed or asks once
  more; at most 10 s (`cloudflare_bridge::ANSWER_TIME`), then the next site has its turn. The window is closed while
  there is no page (`CheckStage::await_page`): it would be a black hole.
- **Nothing happens** (`ViewerNeed::offer_change`): after 20 s before the viewer's eyes without a new page or a press the
  app is told (`stands-still`), and the card offers "Load again". Only the viewer's word (`load-again`) loads a page.
- **A site that refuses answers is not asked for ever** (`Refusal`): after the third refused answer the check ends
  with `CHECK_REFUSED`. Only a page with a press in it counts. From outside, any press is an answer, so a viewer who
  has the check shown early and presses in the two pages before the box still has one to give. Each refusal leaves
  one `info` line, "the site did not accept the answer to its check": `has_new_pass` says whether the browser holds a
  pass that came since the last page, `after_press` how long after the press the next page came.
- **Passes from before** are known from the start (`webview2_cookies.rs`): DevTools lists them all, WebView2's own list
  leaves out those bound to a site (partitioned) while the window is still on an empty page.
- **The browser is told of every move** of its window (`BrowserView::moved`, also for plugins' pages): WebView2 does not
  notice by itself, and its page would report a place it is not in.
- **The card** (`card_desk.rs`): one check at a time: the one the viewer just asked to see, else the one on the card
  while it has a page or an answer to come, then the one they chose, then the oldest that waits. It is large enough for
  the box below Cloudflare's longest text (`ui_slint::check_card_layout::USUAL`); the viewer can scroll and enlarge it. The window has no border, belongs to the app's window (above it,
  never above other programs, hidden with it when minimised), follows it, and never takes the keyboard by itself.
- **Linux: the app draws the page** (`check_window.rs`, `picture_window.rs`). Wayland does not let a program place its
  windows, so the page runs in a `gtk::OffscreenWindow`, which is never on the screen, and its picture goes to the app
  over stdout: only while the page is on the card, only the part that changed (`picture_pixels.rs`), at most 30 a second,
  none while the page is still. Everything else a check does is the same as on Windows.
  - The window is as large as the card in the screen's own pixels and the page is enlarged by the app's scale
    (`PictureWindow::fit_page`, for every new view), so text is sharp at 150 %.
  - The viewer's mouse and keys come back as `input` commands and are given to the page as ordinary GTK events
    (`picture_input.rs`): left button, wheel and keys, no context menu. Each names the page it was meant for, and one for
    a page that is gone is dropped. A window-focus event is sent on Wayland only: on X11 a made-up one ends the program.
  - A held response is let in from an idle callback (`webkit_navigation.rs`): WebKit tells the page's process a moment
    later that it is visible, and the page would start hidden.
  - One difference from a window that a page can see: `outerWidth` and `outerHeight` are 0. A person compared the two ways on
    eight real sites: all eight let them in both ways, six of them without showing anything on the card.
  - `CS_VERIFY_WINDOW=own` brings back the small ordinary window, shown as soon as its challenge has loaded.
- **Dark** (`webview2_environment.rs::prefer_dark`, on Linux GTK's dark setting): pages are asked for their dark
  version, as the app around them is dark; the pages in plugins' settings too. A page that has none stays light.
- Nothing in the page is clicked, typed or answered for the viewer: the tick is theirs.
- **The check lab** (`check_lab.rs`, only with `--features check-lab`, never in the program people get): with
  `CS_CHECK_LAB=in-view` every page starts on the card, the first one too. `scripts/check_lab.py` is a window in which a
  person meets the same real sites in this version and in the shipped program, and ticks them.
- Navigation hides the previous document first; downloads and popups are refused. TLS uses the browser's
  default validation.
- No page gets the camera or the microphone, and nobody is asked for them: off in the page's settings on Linux, refused
  by this program on Windows (`webview2_environment::refuse_capture`; the pages in plugins' settings are refused
  everything they ask for, `pages/tab_events.rs::harden`). `tests/no_camera_request.rs` keeps it so.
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
  it was visible, presses, files that did not load, passes that came and went out ("pass 1", "pass 2"), Cloudflare's
  reference and data centre. `page_notes.rs` (pure) reduces the
  browser's reports to that; addresses, cookies and answers never get further. Nothing of it is listened to while
  the log is off (`BrowserSource::is_detailed`). The helper follows the switch with its next check (`log_switch.rs`).
- All checks share **one** browser context (`webview2_environment.rs` on Windows; direct
  `webkit2gtk::WebContext` in `webkit_environment.rs` on Linux with `DocumentViewer` cache and BFCache off).
  Active Linux checks stay in separate `WebKitWebProcess`es so slimming frees heavy heaps. Plugins' hidden
  pages have a browser of their own on Windows (next section): a check goes straight to its site, over HTTP/3
  too, as in an ordinary browser.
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

## The viewer's own network is out of a plugin's reach

A plugin can steer a hidden page and the pages in its settings, and may ask for more in the window of a site that
was passed. None of these brings anything from the viewer's own network.

- **The guard** (`src/home_guard`) is the only way out of a browser that a plugin steers: a SOCKS5 server on this
  computer, in this program. It looks the name up, refuses it when one of its addresses is at home (private,
  loopback, link-local…, or this computer's own network, `page_address.rs`), and connects to the address it judged.
  `mod.rs` has the places and threads, `socks.rs` what the browser says, `destination.rs` the decision, `route.rs`
  the viewer's proxy (`CONNECT`), `relay.rs` the bytes. Judging messages or documents instead always left a way in:
  a page can ask for something else, and a name can lead elsewhere the next moment.
- `system_routes.rs` asks the system which proxy is set for a site (Windows: `NetworkInformation`; Linux: GIO), in
  the connection's own thread, for at most 4 s. The guard's judgement comes first either way.
- **Hidden pages** use it through a browser of their own (`webview2_environment::guarded_options`), started with the
  first page and gone with the last; on Linux through the ephemeral view's own network session. A guard for the
  shared browser would also carry the checks and take HTTP/3 from them, which a site can notice.
- **Calls between browsers** (WebRTC) do not take a browser's proxy by themselves. On Windows a switch keeps them to it
  (`HomeGuard::browser_switches`). WebKitGTK has none: a hidden page reached any address and port in the viewer's network
  over UDP and TCP, and was told this computer's own addresses, so no page has WebRTC on
  Linux (`WebKitPageSettings::webrtc`), a site's check neither: a plugin chooses the site, and its server can ask for a
  check. A check's page can still send the ordinary requests any page in a browser can, without reading the answers.
- **Requests in a passed site's window** (`page_fetches.rs`) go straight, like the check. A name that leads home is
  refused before the request, and an answer that came from an address at home is not handed on. The browser itself
  names that address; nothing is added to the page.
- Checked with local pages by `scripts/check_plugin_pages.py` and `scripts/check_resolve_pages.py`.

## Web pages of plugins (`--pages`, Windows)

The same program shows the web pages in a plugin's settings (`docs/PLUGIN_SETTINGS.md`), started with
`--pages --profile <dir> --plugin <name> --owner <window>` by `crates/plugin_pages` and spoken to in JSON
lines: `PageOrder`s in, `PageEvent`s out. It ends when its input ends, after the last orders were done.

- `pages/tab.rs` is one web view: a window on the app's window and what the plugin asks of it;
  `tab_events.rs` what the browser tells; `tab_scripts.rs` the plugin's scripts and objects in it;
  `popup.rs` the windows a page opens after a click; `cookies.rs` the plugin's cookies, read through a
  hidden view of the same profile.
- Every plugin's browser is started with a guard of its own (above). Its folder is `<profile dir>/<plugin>`, so the
  browsers of two plugins can run at once.
- `page_address.rs` (pure) says which addresses are public, `page_identity.rs` (pure) makes the browser
  consistent with the phone a plugin wants to be.
- Checked by `scripts/check_plugin_pages.py <helper>` with local pages on a stand-in app window.

Test: `cargo test -p cloudflare_window` (decision and race tests); `python3 scripts/check_verify_window.py
<helper>` (Linux: X11 + `xdotool` + WM);
`GDK_BACKEND=wayland|x11 python3 scripts/check_verify_picture.py <helper>` (Linux: the course of checks on the drawn
card, and that pages are left alone); `scripts/check_no_camera_request.py <helper>` (Linux: no page has the desktop ask
for the camera);
`scripts/check_verify_card.py <helper>` (Windows: the course of checks on a stand-in app window, and that pages are left alone); `scripts/check_verify_log.py
<helper>` (Windows: the detailed log, with marked secrets); `scripts/check_lab_try.py <helpers>`
(Windows: the test window with made-up sites); `scripts/measure_site_checks.py`
(Windows: processor time, memory and waiting time of checks) and `scripts/measure_verify_window.py` for memory.

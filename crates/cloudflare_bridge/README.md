# cloudflare_bridge

Routes Cloudflare verification between the Kotlin sidecar, Slint banner, and native
`cloudstream-verify` process. There is no GUI code in this crate.

- `request-<id>.txt` names the effective URL and method of the response that triggered
  verification. `result-<id>.txt` carries the outcome and browser identity on success:
  cookies, or `transport=browser` when the browser was not challenged and has no cookies to give.
- Untrusted and trusted plugins ask in a folder of their own (`exchange_folders.rs`): requests of the second have
  `trusted-` before their id inside the app and its helper, and their answers go to that folder only.
- State is shared by what owns it. Permission belongs to a host. The prompt, the check and the browser
  document belong to an **origin** (`VerifyRequest::origin_key`: scheme, host, port). Only the result
  file, the exact address to open and the terminal status belong to one request.
- The first request of an origin owns the prompt (`prompt_owners.rs`): its events reach the banner and its
  exact address is what the viewer opens. Later requests of that origin are quiet: they are still sent to
  the helper (which checks the origin once and answers them all), but raise no events. For a site the viewer
  has not allowed, a later request is answered "ask again next time" at once instead of holding a plugin
  thread. Dismissing the prompt retires the whole group; if the provider withdraws the owner, the oldest
  waiting request takes the prompt over.
- **When a check starts.** A public site's check starts at once (`AllowedHosts::set_ask_first(true)`, Settings >
  Site checks, brings the question back). IP addresses and local names always ask. A site the viewer skipped, or
  whose check failed, is left alone for 5 minutes (`skipped_sites.rs`; Refresh and Try again lift it). One that
  refused the viewer's answers (`CHECK_REFUSED`) is left alone for 30 minutes, whatever they press; pages that
  loaded themselves anew with nobody there do not count, and their check ends as any other unanswered one. At
  most `MAX_SITES_WAITING` sites wait at a time; the others are answered "ask again next time".
- **The card** (`card_placement.rs`, `WatchHandle::place_card`): where the app wants the check shown. It goes to
  the helper as the `card` command, first thing after every start. `checking` says that a check runs out of
  sight, or that its site works on the viewer's answer; `needs-input` that it cannot go on without the viewer, `shown`
  which one is on the card. Checks run out of sight whether or not the app has room for its card. `CardHost` says how
  the page gets there: in the helper's window on the app's (`AppWindow`, Windows), as a picture the app draws
  (`Picture`, Linux), or not at all (`OwnWindow`).
- **A page the app draws** (`CardHost::Picture`): between the status lines the helper writes pictures, a header line
  (`picture_header.rs`) and the changed part's RGB bytes. `helper_output.rs` reads both, each with a limit on its size;
  `check_picture.rs` keeps the newest whole picture for the interface (`WatchHandle::picture`). The viewer's mouse and
  keys go back with `WatchHandle::page_input` (`page_input.rs`), at once instead of at the watcher's next round. A
  picture and an input both name their page, so nothing meant for one page reaches the next.
- **A check that is under way is not wasted** (`watch_expiry.rs`): it goes on after its search gave up. Its pass
  is kept, and `Passed { too_late: true }` tells the app to fetch again. But when it turns out to need the viewer
  and nobody waits for the site any more, it is dropped instead of asking them.
- One `info` line, "site check finished", says how each check went (`check_times.rs`: host, outcome, time until
  shown, total time, `calls` = how many of its pages called for the viewer, `app_buttons` = presses in the app; ticks are
  not counted; `reason` when it failed). The detailed log adds lines with the request's id: what the plugin asks for, how
  old a saved pass is, what is kept of a new one, how long the site is left alone. What the site then says to the
  plugin's own connection is in the sidecar's lines (`cloudflare_sidecar`), which name the site instead of the id.
- Verify, Open, Dismiss, and terminal statuses refer to an individual request ID. A pending prompt
  retires when the provider withdraws it.
- Try again starts a fresh check of the failed request's exact destination. If the
  original sidecar call has ended, the retry reports its result to the app.
- The folder is looked at up to 33 times a second; a file is opened only when its name says that it is new and
  wanted (`exchange.rs::fresh_files`). A reader on Windows that does not let others delete the file (Java's and
  Python's do not) is refused while our rename still has it open, so the sidecar looks again at its next poll
  (`CloudflareSolver.readAnswer`). Rust's readers let others delete and are not refused.
- `VerifyHelper` starts the helper on demand. The watcher tracks which child owns
  an active request. If it exits after publishing the answer, the watcher recovers
  the status from that answer. Only viewer-initiated presentation can request Windows
  foreground permission.
- The `fetch-<id>.txt` exchange serves browser requests from a verified same-origin document.
- The `resolve-<id>.txt` exchange (`resolve_exchange.rs`, `watch_resolves.rs`) forwards `WebViewResolver`
  requests silently to `cloudstream-verify`, with the site's kept clearance if there is one
  (`hidden_page_clearance`), without showing the Cloudflare permission banner, cancelling
  on withdrawal and emitting `CloudflareEvent::ResolveRuntimeMissing` if the browser runtime is absent.

- `WatchHandle::set_helper_windows` sets how many verified browser windows the helper keeps (`--max-windows`).
- **Playback Quiet Mode** (`playback_gate.rs`, `watch_playback.rs`): during Layer 4 playback (`set_playback_quiet(true)`),
  saved passes still answer in 0 s, hidden checks defer without poisoning decline memory, hidden resolves finish empty,
  visible interactive checks stay intact, and `park_helper_if_idle()` stops `cloudstream-verify` once idle.
- **Saved passes** (`WatchConfig::passes`, `SavedPasses::on_disk(<data>/cloudflare_passes)`): the helper reports
  each pass on stdout (`passed\t…\t<json>`); the watcher keeps it (`SavedPass`, governed by its earliest
  applying `cf_clearance`) in a `PassBook` (`DiskPassBook`: one JSON file per scope, locked writes). Later
  requests answer at once (`source=saved`); `rejected=<id>` retires a refused pass; `reask_guard` stops loops.

Run `cargo test -p cloudflare_bridge` for exchange, protocol, prompt-owner, watcher, quiet-mode and pass tests.

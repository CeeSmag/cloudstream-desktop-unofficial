# stream_proxy

A small local HTTP proxy for HLS streams. The player is given `http://127.0.0.1:<port>/s/<token>/<id>.<ext>`
instead of the stream's address; the proxy fetches every playlist, segment and key with the provider's headers
and referer, resolves relative addresses like the player would, and rewrites playlists to point back at itself.

- **Safe by construction:** loopback only, a random per-stream token, GET/HEAD only, `http`/`https` upstream only,
  cookies and credentials only to the host the stream started on, no real URL in the addresses the player logs.
- **Public API:** `StreamSpec` (url, headers, referer, optional custom `Upstream`, `ManifestHint`), `StreamGroupSpec` / `ProxiedGroup` (a video and its separate
  audio files, each with only its own headers), `ProxyConfig` (limits and timeouts), `StreamProxy` (`start`, `open`,
  `open_group`, `close`, `shutdown`, `port`).
- **DASH rewriting:** when `ManifestHint::Dash` is set (used for intercepted DASH streams; plain DASH stays direct),
  `dash_rewrite` + `dash_template` rewrite static and dynamic MPDs (`BaseURL`, `SegmentTemplate`, `SegmentList`,
  `Initialization`, license URLs) via `quick-xml` without leaking origin URLs into proxy paths.
- **Why (checked with the real libmpv):** libmpv asks for `Range: bytes=0-` on every request, so a host that refuses
  ranges cannot be played directly; through the proxy it plays. Headers on every piece and segments named `.jpg` are
  *not* a problem for libmpv, so they are no reason to proxy. A playlist is always read whole and the player's range
  is answered over the rewritten text.
- **A lost connection is waited out** (`patience.rs`, `ProxyConfig::patience`, 30 s): once a stream has worked, a
  request whose lookup, connect or answer fails is asked again with growing pauses, and an answer that breaks off in
  the middle goes on where it stopped (`resumed_body.rs`). libmpv only waits; asked for less it skips pieces (holes)
  or decodes half of one ("Invalid NAL unit size"). A dead host at opening fails as fast as ever, an answer (404,
  500) is final, and closing or replacing the stream ends the wait at once. When the time is over a recorded stream
  fails until it is opened again, so the player cannot skip into a hole; a live one is asked anew each time.
  Before each new try the host is asked for the first byte of something it gave before: when it answers that for 3 s
  and still not the piece, only that piece is bad and the player skips it. The official app has no such wait: an
  owner-approved deviation.
- **Dependencies:** std sockets and threads, `ureq` for upstream requests, `quick-xml` for DASH MPD rewriting.
- **Not here:** DASH-to-HLS transcoding, CENC decryption (HLS AES-128 needs nothing: the player decrypts, the proxy only
  carries the key request with the right headers).
- **Test:** `cargo test -p stream_proxy` (fake origin servers on real sockets, race tests for sessions, the gate and
  shutdown). With the real libmpv: `CS_LIBMPV_PATH=... CS_TEST_TS_SEGMENT=<any .ts file> cargo test -p app_shell --lib -- --ignored hls`.

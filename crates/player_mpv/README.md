# player_mpv

`VideoPlayer` backed by libmpv, loaded at runtime (`libmpv-2.dll` / `mpv-2.dll`, `libmpv.so.2` /
`libmpv.so`, `libmpv.dylib`), so the app builds and starts without it and can report a clear error
if it is missing.

- **Unsafe:** confined to the libmpv FFI modules (`src/mpv_api.rs`, `src/mpv_api/properties.rs`,
  `src/mpv_log.rs`, `src/mpv_render_api.rs`, `src/mpv_gl_output.rs`, `src/com_surface.rs`); everything else
  is safe Rust.
- **Outputs** (`video_outputs`): direct (Windows: mpv presents on a surface the app shows behind its window,
  `direct_output`), a texture of the window (`mpv_gl_output`), or pictures in memory (`frame_renderer`). A
  player that loses one moves to the next during the video.
- **Keeping up:** `playback_health` follows dropped frames; a PC that loses a tenth of them over 10 s, or
  15 % in each of four seconds in a row, does not keep up. When the graphics card decodes, the pictures are
  then drawn at 1/1.5 of the window's size and enlarged (`playback_relief`, `picture_size`; windows of 900
  lines and more), and the full size is tried again after 5, 10, 20... minutes and for the next stream.
  When that does not help, or the processor decodes, `PlayerNotice::CannotKeepUp` is raised once.
- **No sound:** `sound_watch` raises `PlayerNotice::NoSound` once for a stream that shows a picture but
  has had no audio of its own for 2 s and no separate audio file that plays or is still on its way.
- **Length:** for a stream that does not say how long it is, mpv's `duration` is what it has read so far;
  `length_watch` tells that from a real length (`PlaybackStatus::whole_length_ms`).
- **A stream that broke off** ends like one that is over (libmpv 0.41 plays out what it has and says "end of file";
  none of its options helps). `status_tracker` keeps the length known until then, so the app can tell
  (`app_services::has_ended_early`). `PlaybackRequest.is_reopened`: `kept_tracks` puts the viewer's audio, subtitles
  and pause back once the stream is loaded again.
- **Log:** at most 20 of mpv's warnings and errors per 10 s are logged as such, the rest in detail only (`log_burst`).
- **Late pictures:** while the processor decodes, `late_pictures` lets mpv show pictures that are a little
  late instead of leaving nearly all of them out, until the sound is 0.15 s ahead.
- **Locating libmpv:** `CS_LIBMPV_PATH`, then the executable's folder, then the working folder, and
  (on Linux/macOS) the bare library names via the system dynamic loader.
- **Diagnostics:** 30 s after a stream loads, `playback_diagnostics` logs one `info` line (decoder,
  codec, frame rates, size, video output) and a `warn` if the video is decoded in software
  (`diagnostics_timer` decides when). A mpv log line that says the graphics device was lost or hardware
  decoding failed (`hwdec_problem`) is logged as a `warn` too. Both go to `player-logs.jsonl`.
- **Cache:** `cache_limits` sets the bytes kept ahead of and behind the playing position
  (`VideoPlayer::set_cache_limits`, any time) and, per stream, how far ahead mpv reads: one minute for
  HLS/DASH (many requests, HTTP 429 risk), ten hours for a plain file (only the byte limit counts).
  Seen with the real libmpv: a lowered behind limit trims at once, a lowered ahead limit keeps what was
  read, a raised one is read up to once playback goes on (`cache_limit_live_tests.rs`, needs
  `CS_CACHE_VIDEO`).
- **Seeking per stream:** `PlaybackRequest.seeking` sets `force-seekable` before each `loadfile`:
  `Anywhere` (`yes`, the default) or `WithinDownloaded` (`no`) for a host that sends the stream only
  from its start, so mpv plays it at once from 0 instead of reading up to a start point.
  `PlaybackStatus.downloaded` comes from `demuxer-cache-state` (`cached_ranges`). Real libmpv with a
  local host that ignores ranges: `t4_from_start_stream.rs` (needs `CS_FROM_START_VIDEO`, a WebM/MKV).
- **Subtitle delay:** `subtitle_delay` sets `sub-delay` (seconds, above zero later). Seen with the real
  libmpv (`subtitle_delay_live_tests.rs`): it moves files and tracks inside the stream alike, at once and
  while paused, stays over a `loadfile`, and an hour either way does not stop the picture.
- **Lazy external tracks:** `external_tracks` holds metadata for external subtitles and separate
  audio files, exposing them in `tracks()` with virtual IDs while attaching **at most one**
  external subtitle (`sub-add` / `sub-remove`) and **at most one** external audio track
  (`audio-add` / `audio-remove`) to libmpv at a time.
- **Test:** `cargo test -p player_mpv`; the tests that need libmpv are ignored:
  `CS_LIBMPV_PATH=...\libmpv-2.dll cargo test -p player_mpv -- --ignored`
  (`t4_playback_diagnostics` takes about 35 s).

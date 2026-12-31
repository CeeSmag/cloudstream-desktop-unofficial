# player_api

Player-neutral contract: what the app asks of a video player and what it reports back.
`player_mpv` implements `VideoPlayer`; app services and UI depend only on this crate.

- **`VideoPlayer`:** play / pause / seek / stop / volume, cache limits, status, tracks,
  subtitle delay (`SubtitleDelay`, at most an hour either way),
  external subtitles (`add_subtitles`, `pending_subtitles`), preferred audio/subtitles, verbose
  logging, chapters, and (when embedded) surface size + `latest_frame`. A wrapper that forwards to
  another player (`RoutedPlayer` in `app_services`) must implement every method, including those
  with default bodies — a forgotten one silently keeps the default.
- **Public API:** see `src/lib.rs` (`VideoPlayer`, `PlaybackRequest` with `Seeking`
  and `is_reopened` (the stream that just broke off: the viewer's tracks and pause stay),
  `PlaybackStatus` with its `downloaded` `TimeRange`s and `whole_length_ms` (none while a length only
  follows what was read), `PlayerNotice` (audio left out, no sound, cannot keep up), `PlayerError`, tracks, languages, frames,
  chapters, cache limits).
- **Test:** `cargo test -p player_api`

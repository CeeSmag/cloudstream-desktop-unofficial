# subtitle_store

Downloads the subtitle files a provider offers, cleans them up (unpacks, decodes, detects the
kind) and keeps them on disk, so the player only ever opens local files. Files found online
(`online_subtitles`) take the same way; which address goes through whom is decided by the
`SubtitleFetcher` the app wires (`app_shell::online_subtitle_files`).

| Part | Responsibility |
|---|---|
| `SubtitleFetcher` / `UreqSubtitleFetcher` | one HTTP download: 5 s timeout (3 s connect), 8 MB cap, the provider's headers. A fetcher may refuse to ask (`FetchError::NotAsked`: no second try) and may keep an answer from naming more addresses (`may_name_addresses`) |
| `normalize_subtitle` | unzip or gunzip, decode (`text_encoding`: UTF-8, UTF-16 with or without its mark, Windows-1252; `arabic_code_pages`: Windows-1256 and ISO-8859-6, known by their whole words of Arabic letters, with the provider's language label as a hint), refuse web pages, detect the format |
| `hls_subtitles` | flatten a segmented M3U8 subtitle playlist into one WebVTT file |
| `host_circuit` | per-session host circuit breaker (`HostCircuit`): trips after 3 consecutive failures so remaining URLs on a blocked host skip immediately |
| `SubtitleCache` | files under `files/` named by a hash of their address plus extension, a time to live, a JSONL list per title under `titles/`; `prune` |
| `SubtitleCache::keep_only_title` | only the video opened last keeps subtitles: the other titles' lists and every file its own list does not name are removed, and a late download of a replaced video is not noted (same lock) and its file removed; `discard_unclaimed` removes a file that finished after its video was replaced and that no video took |
| `SubtitleLoader` | cache lookup, then download with retries (`LoadOptions`: 2 attempts, 300 ms backoff), then clean and store |
| `read_subtitle_lines` | the lines of a saved SRT, VTT or ASS file with their times, for "Match a line" and the automatic sync in the player; what it cannot read is left out |
| `SubtitlePrefetch` | pausable worker threads (`set_paused`) that download preferred languages first, skip tripped hosts, and report failures via `PrefetchCallbacks` |

Files: `<folder>/files/<hash>.<ext>`, lists in `<folder>/titles/<hash>.jsonl` (TTL set by the caller).

Test: `cargo test -p subtitle_store` (includes a real local HTTP server and race tests).

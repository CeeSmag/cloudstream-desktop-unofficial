# playback_session

Shell-agnostic stream opening and live source refresh. Searches provider links via `StreamResolver`
on a dedicated poller while checking candidates concurrently in rank order with `StreamChecker`,
seeds from `TitleCache` (fresh titles start at once; stale titles get a short probe window),
supports subtitle-priority gating of background checks (`CheckPriority`), and enforces the open gate
(full search + all checks, viewer skip, or 60 s total cap; 30 s empty fail), picking the **best**
working stream: one without a known flaw first (`SourceFlaw`: no sound, or another video than the
title), then one that can skip ahead (`SeekSupport` from the check), then the largest file
matching `PreferredResolution`, falling back across resolutions, with `link_rank` as tie-breaker.
`SeekPolicy::SeekableOnly` (the viewer turned off sources that can't skip ahead) never picks or
counts the others. A saved seed starts at once only when it can skip ahead and has no known flaw.

Deviations from the official app (which ranks by quality only): a silent or wrong video plays only
when nothing better works, and seekable sources rank first, because a host that ignores HTTP ranges
can be resumed only by reading everything before the resume point.

| Part | Responsibility |
|---|---|
| `run_open` / `OpenRequest` / `SeekPolicy` | Full stream open with progress, incremental snapshot, and first-working hooks |
| `refresh_sources` / `RefreshRequest` | Drops cached links and re-searches while keeping the playing stream pinned |
| `open_with` / `check_and_pick` / `OpenTarget` | Core open loop over a `StreamResolver` and optional `OpenCache` |
| `best_source` | The same choice among the sources checked so far, for a change while a video plays |
| `ask_again` | After a stream broke off: whether its source, or else another one of the video, answers again |
| `OpenControl` / `LiveSources` / `CheckPriority` / `LoadFocus` | Shared skip/cancel/subtitle-priority/focus controls and live snapshot of streams/subtitles |
| `QueueBudget` / `language_shares` / `subtitle_rank` / `matches_subtitle_label` | External subtitle budget: up to `MAX_SUBTITLE_DOWNLOADS` (40) files in preferred languages only, an even share each, unused shares lent out only after discovery ends (`open_leftovers`); failure refunds, per-language reserve, preferred-language satisfaction |
| `save_open_kept` / `cached_title_from_open` / `title_key` | Converts `CheckedOpen` into `CachedTitle` and saves under `TitleCache::keep_only` |
| `OpenProgress` / `CheckedOpen` / `OpenError` | Progress counters, verified link + subtitle list, and structured failure reasons |

Test: `cargo test -p playback_session` (includes scripted provider opening flows and race tests).

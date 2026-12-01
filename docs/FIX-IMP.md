# FIX-IMP: where Phases 1–5 differ from the official app

The plan in `docs/GAPS.md` (items 1, 4, 8) was implemented in Phases 1–5. This file lists what
was found **wrong and in need of a fix** when that work was checked against the official code
(`cloudstream-master`, read on 2026-12-01). Each entry says what we do, what the official app
does (file and line), why it matters, and the fix.

Paths: **ours** are relative to this repository; **official** ones are under
`app/src/main/java/com/lagradost/cloudstream3/` of `cloudstream-master`, unless they start with
`library/`.

**All 13 findings below are fixed** (the "Fixed in" column; commits on `feat/official-parity-gaps`).

Already fixed while checking (not repeated below):

- the crash on title pages with a logo or recommended titles (`5138f8c`);
- no panic hook, so panics never reached the log (`8426ac2`);
- the missing dub race test (`61bda15`);
- `check_reply`'s `playData` ignoring the Sub group (`ad814a6`).

| # | Phase | Finding | Weight | Fixed in |
|---|---|---|---|---|
| [D1](#d1-the-opening-group-lets-the-resumed-episode-win) | 2 | The opening group lets the resumed episode win | High | `ab52440` |
| [D2](#d2-the-group-is-remembered-only-when-the-viewer-taps-a-pill) | 2 | The group is remembered only when the viewer taps a pill | Medium | `ab52440` |
| [D3](#d3-switching-group-resets-the-episode-range) | 2 | Switching group resets the episode range | Medium | `ab52440` |
| [D4](#d4-next--previous-follow-the-providers-order-not-season-order) | 2 | Next / previous follow the provider's order, not season order | Low | `ab52440` |
| [A1](#a1-the-first-separate-audio-file-is-always-selected) | 3 | The first separate audio file is always selected | High | `3cc5069` |
| [A2](#a2-no-notice-when-audio-files-are-left-out) | 3 | No notice when audio files are left out (a plan item not done) | Low | `a7e94b3` |
| [T1](#t1-the-trailer-button-shows-before-any-trailer-is-known-to-play) | 4 | The Trailer button shows before any trailer is known to play | High | `330db39` |
| [T2](#t2-only-one-trailers-streams-are-offered) | 4 | Only one trailer's streams are offered | Medium | `330db39` |
| [T3](#t3-the-raw-trailer-fallback-uses-the-wrong-condition) | 4 | The raw-trailer fallback uses the wrong condition | Medium | `330db39` |
| [T4](#t4-trailer-subtitles-are-passed-to-the-player) | 4 | Trailer subtitles are passed to the player | Low | `330db39` |
| [T5](#t5-no-setting-to-turn-trailers-off) | 4 | No setting to turn trailers off | Low | `330db39` |
| [R1](#r1-recommendations-are-filtered-by-the-wrong-provider-name) | 4 | Recommendations are filtered by the wrong provider name | Medium | `ab52440` |
| [E1](#e1-a-zero-runtime-is-hidden) | 4 | A zero runtime is hidden | Low | `ab52440` |

---

## D1. The opening group lets the resumed episode win

**Status:** fixed in `ab52440`.

**Ours:** `crates/ui_slint/src/dub_groups.rs:40` (`initial_dub`) and
`crates/ui_slint/src/bridge/details_page.rs:145`. The order is:

1. the group of the episode the viewer left off at;
2. the group remembered for the title;
3. the Settings default;
4. the provider's first group.

The doc comment says the official app does the same. It does not.

**Official:** `ui/result/ResultViewModel2.kt:2677` sets
`preferDubStatus = getDub(mainId) ?: preferDubStatus`. That is the group stored for the title,
else the default the page was opened with (`ui/result/ResultFragment.kt:289`).

Then `ResultViewModel2.kt:2391-2395` picks the group and season with the smallest
`|season − remembered season|`, plus `100000` when the group is not the preferred one. The
resumed episode never chooses the group.

**Why it matters:** a viewer watches Dub episode 5, then switches the page to Sub without
watching. The official app reopens on Sub; ours reopens on Dub.

**Fix:**
- Order: remembered, then the Settings default.
- When neither exists in the title, the group whose seasons are nearest the remembered season,
  as the `100000` penalty does.
- Drop `DubHints::resumed`, correct the doc comment, and update the tests in `dub_groups.rs`.

## D2. The group is remembered only when the viewer taps a pill

**Status:** fixed in `ab52440`.

**Ours:** `LibraryService::set_dub_choice` is called only from `choose_dub`
(`crates/ui_slint/src/bridge/dub_picker.rs:81`). A title the viewer never switched follows the
current Settings default.

**Official:** `postEpisodeRange` (`ResultViewModel2.kt:2069-2073`) stores the shown group,
season and range start for the title every time a range is shown, including when the page first
opens (`setDub`, `setResultSeason`, `setResultEpisode`). Once opened, a title keeps its group even
if the default changes later.

**Why it matters:** changing Settings > "Anime episodes" changes the group of every title opened
before, which the official app never does.

**Fix:** also store the opening group when the page is shown (`store_details_session` in
`bridge/catalog_events.rs`), and when the season changes if season memory is adopted. Add a test:
change the default after the first opening, and the title must reopen on its first group.

## D3. Switching group resets the episode range

**Status:** fixed in `ab52440`.

**Ours:** `switch_group` sets `session.details.episode_chunk = 0`
(`crates/ui_slint/src/bridge/dub_picker.rs:121`). A viewer looking at episodes 41–60 in Sub lands
on 1–20 in Dub.

**Official:** `changeDubStatus` (`ResultViewModel2.kt:1843`) re-posts the same season and range.
`postEpisodeRange` (`:2004-2011`) moves to the range with the closest start episode when the new
group has fewer episodes ("dub has less episodes then sub").

**Fix:** keep the range: pick the chunk of the new group whose first episode number is closest
to the current chunk's first episode. Make that a pure rule next to `keep_season`, with a test.

## D4. Next / previous follow the provider's order, not season order

**Status:** fixed in `ab52440`.

**Ours:** `Session::episodes` is the group in the provider's order. Next and previous step
through that list (`episode_item` in `bridge/details_callbacks.rs:238`, `play_next_episode` in
`bridge/playback_reactions.rs`, `previous_episode` in `bridge/player_timeline.rs`).

**Official:** the generator walks the group's episodes sorted by season, each season in the
provider's order (`ResultViewModel2.kt:2082-2087`).

**Why it matters:** only for providers that list a group's seasons out of order (rare); then
"next" can jump to another season.

**Fix:** order `rows_of_group` (or the list next/previous use) by season with a stable sort, so
the provider's order inside each season is kept. Add a test with seasons listed 2, 1.

## A1. The first separate audio file is always selected

**Status:** fixed in `3cc5069`.

**Ours:** `crates/player_mpv/src/audio_attacher.rs:19` (`audio_add_flag`) adds file 0 with
`select` and the rest with `auto`. The module comment assumes the stream has no audio of its own.

**Official:** `getAudioSources` (`ui/player/CS3IPlayer.kt:1817`) merges each `AudioFile` into the
media (`MergingMediaSource`, `:1421`) and lets the player's track selection choose. A stream
that has its own audio keeps playing it; the added files are offered as extra tracks. A
video-only stream plays the first added file, the only audio there is.

**Why it matters:** a provider that adds other-language audio to a stream that already has
audio makes us switch away from the stream's own audio.

**Fix:**
- At `FileLoaded`, before adding, read whether the stream already has an audio track.
- Add file 0 with `select` only when it has none; otherwise add every file with `auto`.
- Pass that flag into `add_audio_in_background`.
- Cover both cases in `tests/t4_separate_audio.rs` (a local file with and without its own audio)
  and in the `audio_add_flag` unit test.

## A2. No notice when audio files are left out

**Status:** fixed in `a7e94b3`.

**Ours:** when the proxy cannot start, audio files that need their own headers are dropped with a
log warning only (`crates/app_shell/src/stream_proxy_router.rs:120`, `played_directly`). The plan
(Phase 3) also promised an on-screen message that separate audio may be missing.

**Official:** no equivalent (ExoPlayer always sends each file's headers), so this is our own
promise, not a parity difference.

**Fix:** give `VideoPlayer` a polled notice (like `pending_subtitles`), for example
`take_notices() -> Vec<PlayerNotice>`. `RoutedPlayer` takes the router's notices and returns them
there. The UI tick shows them through the feedback pop-up. Add notices to the `RoutedPlayer`
forwarding test.

## T1. The Trailer button shows before any trailer is known to play

**Status:** fixed in `330db39`.

**Ours:** `show_trailer_button` (`crates/ui_slint/src/bridge/trailer_playback.rs:28`) shows the
button whenever the provider lists any trailer. Extraction starts only when it is pressed, and
can end in "no trailer could be opened".

**Official (TV layout, the one our 10-foot UI follows):** the trailers are extracted in the
background when the page loads (`loadTrailers`, `ResultViewModel2.kt:2441`). The "Play trailer"
button is shown only when that produced at least one stream (`ui/result/ResultFragmentTv.kt:548-565`:
`resultPlayTrailer.isGone = extractedTrailerLinks.isEmpty()`).

The phone layout plays them in a player inline in the header instead
(`ui/result/ResultFragmentPhone.kt:249-330`). That is not adopted: there is one player here.

**Fix:**
- Start trailer extraction off the UI thread when the page is shown, under a new request ticket
  kind (`RequestKind::Trailers`), so a late answer for another page is dropped.
- Show the button only when streams came back. Pressing it plays them without extracting again.
- Add a race test: open page A, open page B, A's trailers answer late, and B's button must not
  show A's trailers.

## T2. Only one trailer's streams are offered

**Status:** fixed in `330db39`.

**Ours:** `TrailerService::first_playable` (`crates/app_services/src/trailer_service.rs:32`)
stops at the first trailer that has streams.

**Official:** `getTrailers(loadResponse, 3)` (`ResultViewModel2.kt:2450-2501`) extracts up to
three trailers in parallel (`amap`) and keeps them all. The player gets the mirrors of every one
of them (`ResultFragmentTv.kt:551`: `trailersLinks.flatMap { it.mirros }`), so a broken stream
falls through to the next trailer.

**Fix:** extract up to three trailers (in parallel, bounded), and return the streams of all of
them in trailer order, each trailer's best first. Update `trailer_service_tests.rs`.

## T3. The raw-trailer fallback uses the wrong condition

**Status:** fixed in `330db39`.

**Ours:** `trailer_service.rs:59` plays the raw address when the extractors returned **no
streams**. An extractor error is also turned into "no streams", so it can fall back too.

**Official:** `ResultViewModel2.kt:2461-2472` plays the raw address only when
`loadExtractor(...)` returned **false**, meaning no extractor matched the address. An extractor
that matched but found nothing gives that trailer no streams (no fallback). An exception skips
the trailer (`:2491-2493`).

The sidecar already sends "matched" as `PlayableLinks.success`
(`sidecar/cs-sidecar/src/main/kotlin/sidecar/ProviderService.kt`, `extract`).

**Fix:** fall back only when `!extracted.success && trailer.is_raw`. On a gateway error, skip the
trailer (log it) instead of trying the raw address. Add tests for: matched-but-empty, no match,
and error.

## T4. Trailer subtitles are passed to the player

**Status:** fixed in `330db39`.

**Ours:** `find_and_announce` (`crates/ui_slint/src/bridge/trailer_playback.rs:100`) hands the
trailer's subtitles to the open.

**Official:** the TV trailer player gets `ExtractorLinkGenerator(extractedTrailerLinks, emptyList())`
(`ResultFragmentTv.kt:557-560`), and the phone page ignores them ("I don't care about subtitles
yet", `ResultFragmentPhone.kt:1103`).

**Fix:** open the trailer with no subtitles, and stop collecting them in `TrailerService`.

## T5. No setting to turn trailers off

**Status:** fixed in `330db39`.

**Official:** `LoadResponse.isTrailersEnabled` comes from the `show_trailers_key` setting, on by
default (`utils/AppContextUtils.kt:435-438`). When it is off, trailers are neither extracted nor
offered (`ResultFragmentTv.kt:550`, `ResultFragmentPhone.kt:328`).

**Ours:** no such setting.

**Fix:**
- Add `SettingsService::show_trailers()` / `set_show_trailers()` (default `true`), in a group
  file like `dub_setting.rs`, with a Settings > Preferences row.
- When it is off, skip the extraction of T1 and hide the button.

## R1. Recommendations are filtered by the wrong provider name

**Status:** fixed in `ab52440`.

**Ours:** `title_extras` keeps only recommendations whose `apiName` equals the **page's
provider** (`crates/ui_slint/src/bridge/details_page.rs:90`).

**Official:** `setRecommendations` keeps those whose `apiName` equals the **first
recommendation's** `apiName` (`ResultFragmentPhone.kt:1450-1458`:
`matchAgainst = validApiName ?: rec?.firstOrNull()?.apiName`).

**Why it matters:** a plugin whose recommendations name another of its providers (a sub-provider)
shows them in the official app and nothing in ours.

**Fix:** filter by the first item's `api_name`. Opening a recommendation already uses the item's
own provider. Add a test where every recommendation names another provider.

## E1. A zero runtime is hidden

**Status:** fixed in `ab52440`.

**Ours:** `episode_runtime_text` drops a runtime of 0 or less
(`crates/ui_slint/src/episode_facts.rs:89`).

**Official:** `EpisodeAdapter.kt:327-331` writes `runTime * 60` through `secondsToReadable` for
any non-null value, so `0` shows as `0m`.

**Fix:** keep it as the official app does (`Some(0)` gives `"0m"`; `None` gives nothing), or
record it as a deliberate deviation in the crate README. It is cosmetic. The decision is the
owner's.

---

## Checked and correct (no fix needed)

- **Phase 1 data:**
  - `runTime` is read as minutes. The library's comment says seconds, but the official UI
    multiplies by 60 (`EpisodeAdapter.kt:329`), and plugins are written against the UI.
  - `Score` `{"data": n}` over 10⁹, `DubStatus`, `ShowStatus`, `NextAiring.unixTime` in seconds,
    `SeasonData.displaySeason`, and `AudioFile(url, headers)` all match the library.
- **Phase 2:**
  - Labels "Dub" / "Sub" (`ResultViewModel2.kt:220-227`).
  - A per-title memory keyed by the title.
  - Sub as the default: an approved deviation (official: every group is ticked in `display_sub_key`,
    so Dub).
- **Phase 3:**
  - Each audio file is fetched with only its own headers (`createOnlineSource(audio.headers, …)`,
    `CS3IPlayer.kt:1824`).
  - Stream-generation guards against stale attaches.
- **Phase 4:**
  - `seasonToTxt` (`ResultViewModel2.kt:587-604`).
  - The next-airing countdown and both texts (`:240-276`, `next_season_episode_format`).
  - "Coming soon…" hides Play / Resume / episodes (`ResultFragmentTv.kt:692-849`,
    `ResultFragmentPhone.kt:991`).
  - Status shown for series only (`:347-351`) and the age rating.
  - The logo with the poster headers (`ResultFragmentPhone.kt:971-976`).
  - Episode facts: rating above 0.1 as "Rated: %.1f", "Upcoming in …" hiding play and progress, a
    long date otherwise (`EpisodeAdapter.kt:260-325`).
  - Trailers looked at: no more than three.
- **Phase 5:** the official app runs plugins in its own process, many coroutines at once, so
  several calls per plugin is the official behaviour. Cancelling a call matches cancelling its
  coroutine. Nothing to port.

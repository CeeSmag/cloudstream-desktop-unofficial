# Gaps compared with the official app

What the official CloudStream Android app does that this app does not, as of Dec 1, 2026.

**How this was found:** by reading both codebases (the official app's source and this repository,
plus the pinned plugin runtime in `C:\cs3d\repo`). Neither app was run and no plugin was tried, so
every item is "the code does not handle it", not "a viewer saw it fail".

The plugin library the sidecar ships (`android-reference/library`) is nearly the same as the
official one (see item 11), so most gaps are in how the app uses what plugins send, not in missing
plugin API.

---

## Plugin compatibility

### Most important

1. **Anime dub/sub lists are merged.** *Fixed:* every group is kept (`core_model::episode_list`),
   the title page shows Dub / Sub pills (`ui_slint::dub_groups`, `bridge/dub_picker.rs`), the
   choice is remembered per title, and Settings > Preferences > "Anime episodes" sets the default
   (Sub unless the viewer picks Dub; the official default is Dub, changed on the owner's decision).
   Anime plugins send episodes grouped by language (`{"Dubbed": [...], "Subbed": [...]}`), and the
   groups usually point to *different* streams. `episodes_list_or_groups` in
   `crates/core_model/src/load_details.rs` keeps only the first non-empty group, and `BTreeMap`
   order puts `"Dubbed"` first. An anime with a dub always plays the dub, with no way to pick the
   sub. The code comment says the same episodes repeat in every group, which is not true.
   The official app has a dub/sub picker on the title page and a default preference
   (`display_sub_key`, `getApiDubstatusSettings`).

2. **`WebViewResolver` does nothing on desktop.** *Fixed:* the library overlay
   (`WebViewResolver.jvm.kt`) installs a set-once `PageResolveBackend` wired in `CloudflareSetup.kt`
   to `PageResolve.kt`, which exchanges atomic `resolve-`/`resolveevent-`/`resolvereply-`/
   `resolveresult-` files with `cloudflare_bridge` (forwarded silently without any Cloudflare
   permission banner) and `cloudstream-verify` (`cloudflare_window`: hidden throwaway WebView2 /
   WebKitGTK windows under `<data>/webview_resolver/<id>`, deleted on finish, honoring
   `interceptUrl`, `additionalUrls`, `script`/`scriptCallback`, custom headers/`userAgent`, and
   the official resource blacklist; missing WebView2 surfaces the install dialog once per run).
   *Approved deviation:* `useOkhttp` uses the browser's own network stack on both Windows and Linux
   rather than proxying sub-requests through OkHttp cross-process. Was:
   In the pinned library's `WebViewResolver.jvm.kt`, the interceptor only passes the request
   through, and `resolveUsingWebView(request, …)` is `TODO("Not yet implemented")`. Plugins and
   extractors use it to load a page in a browser and catch the hidden stream address. With the
   pass-through they get the raw page back and find nothing, without an error. Built-in extractors
   that depend on it: Filemoon, Filesim, StreamWish (its fallback), GenericM3U8, WatchSB. The same
   goes for any plugin that uses it (`usesWebView`). The Cloudflare verify window
   (`cloudflare_window` / `cloudstream-verify`) could be the basis for a real one.

3. **Torrent and magnet streams are thrown away.**
   `playable_links_best_first` drops `TORRENT` / `MAGNET` links
   (`crates/app_services/src/stream_resolver.rs`, test `best_first_drops_torrents_and_sorts_by_quality`),
   and `TorrentLoadResponse`'s `magnet` / `torrent` fields are not read into `LoadDetails`.
   `content_policy` still allows torrent plugins, so they install and then never play.
   The official app streams them through a built-in torrent server (`ui/player/Torrent.kt`).

4. **Separate audio tracks are dropped.** *Fixed:* `PlayableLink.audio_tracks` →
   `PlaybackRequest.audio_files`, served with their own headers through the stream proxy
   (`open_group`) and added by the player after the video loads (`player_mpv::audio_attacher`).
   `ExtractorLink.audioTracks: List<AudioFile>` lets a plugin send a video-only stream plus separate
   audio files. `core_model::PlayableLink` has no field for them, so such streams would play
   silent. mpv can attach extra audio (`audio-files` / `audio-add`), so this is fixable.

5. **Hooks that run during playback are never called.** *Fixed:*
   - `MainAPI.getVideoInterceptor(extractorLink)`: `sidecar/VideoInterception.kt` opens the
     provider's interceptor and streams responses over chunked RPC (`open_video_interceptor`,
     `video_interceptor_fetch`, `video_interceptor_read`, `video_interceptor_close`,
     `close_video_interceptor`); `extension_runtime` pins the owning worker against parking;
     `app_services::InterceptedFetcher` + `PlaybackLinkHooks` probe and manage the lifecycle; and
     `app_shell::InterceptedUpstream` routes HLS, progressive, separate audio, and intercepted DASH
     (rewritten by `stream_proxy` using `quick-xml`) through the local proxy even when the user's
     proxy switch is off. *Approved deviation:* provider subtitles keep direct download (pre-fetched
     before stream selection).
   - `MainAPI.extractorVerifierJob(extractorData)`: `PlayableLink.extractor_data` flows through
     `PlaybackService` to `start_extractor_verifier_job` / `cancel_extractor_verifier_job` in the
     sidecar, cancelling any prior job on source switch or stop and ignoring `NotImplementedError`.
   Was:
   - `MainAPI.getVideoInterceptor(extractorLink)`: the official player sends every video request
     through the provider's own OkHttp interceptor (headers that change, token refresh). Our player
     and `stream_proxy` never call into the JVM for this.
   - `MainAPI.extractorVerifierJob(extractorData)`: the "keep the link alive" job, run while a link
     plays, is never started.

   Neither name appears anywhere in our code.

### Also missing

6. **DRM.** Only a fixed ClearKey `kid` / `key` is used. `DrmExtractorLink.licenseUrl` (keys from a
   license server), `keyRequestParameters` and `kty` are ignored. Widevine / PlayReady are not
   possible with mpv; the official app supports them through ExoPlayer.

7. **Per-provider settings are ignored.**
   - Time limits: `loadLinksTimeoutMs`, `searchTimeoutMs`, `quickSearchTimeoutMs`, `loadTimeoutMs`,
     `getMainPageTimeoutMs` (we use the fixed limits in `extension_runtime/src/call_timeouts.rs`).
   - `instantLinkLoading` (play the first link at once).
   - `sequentialMainPage`, `sequentialMainPageDelay`, `sequentialMainPageScrollDelay` (load Home
     rows one at a time with a delay). Not checked: whether our Home loads rows in parallel; if it
     does, sites that rely on this setting may answer "too many requests".

8. **Title-page fields are lost.** *Fixed:* all are read (`core_model`) and shown: season names,
   status and age rating, next airing, "Coming soon…", logo (with `posterHeaders`), episode
   date / runtime / rating, a "Recommended" row, and a Trailer button
   (`app_services::TrailerService`, played as `PlaybackKind::Trailer`). Was: `LoadDetails` did not
   read:
   - `trailers` and `recommendations`;
   - `showStatus` (ongoing / completed) and `nextAiring`;
   - `comingSoon` (the official app shows "coming soon" instead of trying to play);
   - `seasonNames` (`SeasonData`), so specials and named seasons show as plain numbers;
   - `contentRating`, `logoUrl`, `posterHeaders` of the title;
   - per-episode `date`, `score` and `runTime`.

9. **Plugin screens and actions do not appear.**
   - `Plugin.openSettings`: a plugin's own settings screen cannot be shown. Our settings
     (`docs/PLUGIN_SETTINGS.md`) cover only the values a plugin saves in `SharedPreferences`.
   - `Plugin.registerVideoClickAction`: actions are kept in `VideoClickActionHolder` in the sidecar
     but there is no RPC method or UI for them.

10. **Adult content.** There is no "enable NSFW" switch, so `MainAPI.settingsForProvider.enableAdult`
    is always false and plugins that check it never show adult content. In the other direction, NSFW
    plugins are listed without asking, while the official app hides them until the viewer opts in
    (`enable_nsfw_on_providers_key`, Home filters, `AutoDownloadMode.NsfwOnly`).

11. **The pinned plugin library is about a month behind.**
    The official library has 13 extractors the pinned one lacks (Hexload, HubuCloud, Playmate,
    Vixeo, Odysseusa, Handfacesnap, Namefacesnap, Thebesthostertv, Vidmatrixa, VidChampions,
    Antarcticadocs, Nameitweb, FirestreamSite), and newer versions of others (DoodExtractor,
    StreamWishExtractor, Vidara, Vids, Vidsonic, Streamcash, Flyfile, Firestream, helpers such as
    `AesHelper`, `JWPlayerHelper`, `M3u8Helper`). Plugins that hand links to those hosts through
    `loadExtractor` get nothing back. Fix: move the pin in `scripts/setup_sidecar.ps1` /
    `prepare_sidecar_repo.sh`.

12. **Plugin file hash is not checked.** Listings carry `fileHash`; the official app verifies the
    download against it. `extension_repo::plugin_download_guard` checks HTTPS, host, ZIP magic and
    `fileSize` only. This is a security gap.

13. **No site address override.** When a provider's domain changes, the official app lets the
    viewer override `mainUrl` (`override_site_key`, `canBeOverridden`) and applies fixes from a
    shared providers list (`MainAPI.overrideData`). Here the viewer must wait for a plugin update.

14. **Search lookups are unused.** `quickSearch` / `hasQuickSearch`, and `getLoadUrl` with
    `supportedSyncNames` (find a title by its id on a tracking site). Only worth doing once account
    sync exists (below).

---

## App features

Features of the official app that this app does not have. Some may be left out on purpose; this
list does not judge that.

- **Downloads:** downloading videos (including HLS) with a queue, and offline playback.
- **Tracking accounts:** sync with AniList, MyAnimeList, Simkl and Kitsu. The official local
  library also has statuses (watching, plan to watch, on hold, dropped, completed); ours has
  bookmarks only.
- **Subtitles:**
  - search online (OpenSubtitles, Subdl, SubSource, Addic7ed);
  - load a subtitle file from disk;
  - timing offset;
  - styling (font, size, colour, outline, background).
- **Player:**
  - playback speed;
  - aspect ratio, resize and zoom;
  - thumbnail previews on the seek bar (`PreviewGenerator`);
  - filler-episode marks (`FillerEpisodeCheck`);
  - source and quality priority profiles (`ui/player/source_priority`); we have a preferred
    resolution only;
  - AnimeSkip as a skip-time source (we have AniSkip, TheIntroDB and IntroDB).
- **Sending video elsewhere:** open in an external player (VLC, mpv and others), copy the stream
  link, open in a browser, Chromecast and FCast.
- **Search:** history, suggestions, and filters by type or quality.
- **Profiles and data:**
  - several user profiles with a PIN, and a lock;
  - backup and restore of settings, library and repositories;
  - notifications when a followed show gets new episodes (subscriptions).
- **Network:** DNS-over-HTTPS, and a jsDelivr mirror for regions where GitHub is blocked.
- **Provider filters:** by language, and a preferred media type (official first-run setup).
- **Plugin management:**
  - automatic plugin updates and auto-install of new plugins (left out on purpose, see
    `docs/PLUGIN_UPDATES.md`);
  - a local plugins folder for testing one's own plugins;
  - "safe mode", which skips loading plugins after a crash;
  - plugin voting and a plugin details page.

---

## Suggested order

Items 1 to 4 first: they decide whether a plugin plays at all, or plays the wrong thing. Item 11
(moving the library pin) is cheap and helps every plugin that uses the built-in extractors.

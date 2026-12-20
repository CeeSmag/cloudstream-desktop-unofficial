# Live TV: the Guide list Home and live playback

A provider of **live channels only** gets a TV-style Home (the *Guide list*) instead of the poster
shelves, and its channels play in a live mode. Every other provider keeps the usual Home,
unchanged. The switch is automatic: it follows the selected Home provider.

## When the guide is used

`app_services::is_live_provider(&ProviderInfo.types)` decides, from the types the plugin reports
(`api.supportedTypes`): at least one type is recognised and **every** recognised type is `Live`
(`TvChannel`, the older spelling, counts as `Live`; labels are read by `content_policy`). A plugin
that offers films or series *and* live channels keeps the shelves. Single titles (search results,
title pages, bookmarks) use `is_live_media(media_type)`.

`bridge/home_loading.rs` sets `HomeLayout` (`ui/types.slint`) as the load starts, so the guide's
own loading state shows at once; `catalog_events::show_home` then fills either the shelves or the
guide (`bridge/live_guide.rs`).

## Why this layout

Researched against cable / streaming guides (EPG time grids: Pluto TV, Sling, YouTube TV), channel
tile grids (Samsung TV Plus, Pluto "Channels") and IPTV players (TiviMate, OwnTV, IPTVnator), plus
Apple's tvOS *Live viewing apps* guidelines:

- A time grid needs programme data; live plugins usually have none (an M3U playlist), so it would
  be empty.
- A channel list with groups and an info panel is the quickest way to find one channel among
  hundreds, with a mouse or a remote.
- From Apple's guidelines: start watching in one action, mark live content (LIVE badge), confirm a
  channel change at once (it covers the load), offer favourites, and let the viewer browse channels
  over the playing video with the current one marked.

The official CloudStream app has no live layout (it only filters Home by `TvType.Live`). This is an
intentional UI deviation (RULES.md §10), approved by the owner.

## The guide

| Column | What it shows |
|---|---|
| Groups | `★ Favourites`, then one group per Home row of the provider (for example one per category: News, Sports…) |
| Channels | the group's channels, numbered across the whole guide (`01 [logo] Name`), a dot on the one playing |
| Panel | large logo, name, group, LIVE badge, the plugin's description (read 300 ms after the channel is chosen), **Watch** and **Add to favourites** |

Keys (`src/live_guide_focus.rs`, pure): ↑ ↓ inside a list (↑ at the top of the groups or the
panel goes to the top bar; ↑ from the first channel goes to the search box), ← → between the
columns and the panel buttons, Enter watches (or presses the focused button), F toggles the
favourite, `/` goes to the search box. Mouse: click chooses, double-click watches.

**Search** (the box above the channels): as the viewer types, the list shows the channels of
**every** group whose name or group holds every typed word, in any case and in guide order, each
listed once (`live_guide_model::search_channels`; favourites are skipped because their channels
are in the provider's rows too). The panel then shows each result's own group. While searching no
group is highlighted, and channel up / down in the player move through the results. Enter, ↓ or
Back leaves the box for the results. Choosing a group or emptying the box shows the group again.
The search works on the rows Home already loaded, so it never asks the plugin.

A channel the provider lists in several rows (a channel in two categories) is in each of those
groups with **one** number, the one of its first listing; search lists it once.

Favourites are Library bookmarks of the provider (no new storage). A favourite keeps its channel's
number; one the provider no longer lists has none.

The guide keeps its place (`Session::live_guide`) when the viewer comes back from the player.

## Watching a channel

**Watch** does not open a title page (`bridge/channel_playback.rs`): the plugin's `load` answer
gives the stream data (`dataUrl` of a `LiveStreamLoadResponse`), then the usual open runs with
`PlaybackItem::is_live = true`, which means:

- it starts on the **first working source** (`OpenControl::skip` is set before the open). The other
  sources are still checked and listed in Sources. A channel host that refuses the browser
  User-Agent with 403 is asked again as a media player, and the channel plays with the agent that
  worked (`app_services` README, Stream check).
- no progress or resume pointer is saved, and resume is always 0
  (`PlaybackService::save_progress` / `resume_position_ms`). Channels never reach Continue watching
  or the Home banner.
- the player shows a `● LIVE` pill and a **Channels** button instead of the seek bar and the time.
  ±10 s and ← → do nothing (`live_playback::relative_seek_target`).

A live title opened from Search or the Library goes through its title page as before. Its Play
button marks it live from the title's type.

## Changing channel in the player

- **PageUp / PageDown** (CH+ / CH−) move to the next or previous channel of the guide's chosen
  group, wrapping (`bridge/channel_zapping.rs`). The new channel's number and name show at once.
  The channel opens once the presses pause for 250 ms, so a quick burst opens only the last one.
- **C** or the **Channels** button opens the channel list over the video
  (`ui/channel_overlay.slint`): ↑ ↓, Enter switches, Esc or C closes.

Late answers are dropped by request tickets: `ChannelInfo` (descriptions), `ChannelOpen` (stream
data), then the usual `Open`. Race tests are in `request_tickets.rs`.

## Plugin side (optional, official-compatible)

Nothing above needs a plugin change. These help both apps and use only the public API:

- `HomePageList(name, list, isHorizontalImages = true)` shows channel logos in wide frames in the
  official app.
- A few Home rows by category (in the plugin's language: Arabic names for an Arabic plugin, else
  English), for example News, General, Entertainment, Sports, Religious, with the playlist's other
  categories folded into them; a channel in each of its rows. Country rows would split a category
  across many groups, and dozens of small rows are slow to browse.
- `posterUrl` = the channel's logo, `plot` = a short description (country · categories · streams ·
  notes such as geo-blocked), `tags` = categories and country.

## Tests

- `app_services`: `live_content_tests.rs`, plus the live cases in `playback_service_tests.rs`.
- `ui_slint`: `live_guide_model_tests.rs`, `live_guide_focus_tests.rs`, `live_playback.rs`, the
  ticket race tests in `request_tickets.rs`, and `tests/live_guide_render_tests.rs` (headless: the
  guide draws, follows the channel, the player's live mode, and the shelves come back unchanged).
- `extension_runtime`: `t2_recorded_sidecar_replies.rs` decodes `main_page_live.json` /
  `load_live.json`, recorded from a real live plugin (renamed `SampleLive`, addresses replaced).

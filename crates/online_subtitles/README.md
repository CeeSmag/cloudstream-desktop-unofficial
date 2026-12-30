# online_subtitles

Finds subtitles online for a film or episode whose provider has none in the viewer's languages. Today it
asks one site, TheSubtitleDB; a second one would only implement `SubtitleSite`. Nothing here touches the
player or the disk: found files are downloaded and cleaned by `subtitle_store`, like a provider's.

`OnlineSubtitles::find(query, language, video, keep_going)` gives `Found::Files` (the best first) or
`Found::UnsureTitle` (up to five titles to choose from). It asks in this order and stops at the first that knows:

1. The ids the provider gave (MyAnimeList with the episode's own number, IMDb, TheMovieDB with season and episode).
2. Without an id: the site's search by name, kind and year. Only a sure match is taken (same name in some
   language, the year within one, the same kind, no second one that fits); otherwise the viewer chooses.
3. A double episode under its first number; machine-made files last, and marked.

| Part | Responsibility |
|---|---|
| `TitleId`, `LanguageCode` | ids and languages, checked so nothing else can get into an address |
| `clean_name`, `is_same_name` | the title inside "film X 2010 translated"; the same name in other spellings |
| `release_name` | what a release name tells: group, source, episodes, trailer, cinema recording |
| `rank_files` | leaves out what is of another episode, orders the rest, marks what does not suit (a length that does not fit, 25 pictures a second); the same order every time |
| `automatic_picks` | the three files loaded without asking |
| `Tsdb` | the site: its documented addresses only (`/v1`, `/get`), answers read leniently |
| `UreqSiteFetcher` | one request: 8 s, size cap, redirects followed one by one, HTTPS and public computers only |
| `RequestSpacing` | at least a second between two requests, whoever asks |
| `SitePauses` | leaves the site alone after "too many requests", as long as it asks, or after three failures (5 min) |
| `AnswerMemory`, `DownloadMemory` | nothing known is asked again in one run (24 answers, 1 MB of files) |

What is sent: an id or name and year, season, episode and language, with the User-Agent `CloudStream-rs`.
The log has one line per search with counts; the detailed log says why files were left out. Never an address.

Test: `cargo test -p online_subtitles`. The real site: add `--test live_lookup -- --ignored --test-threads=1`.

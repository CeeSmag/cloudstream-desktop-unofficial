# online_subtitles

Finds subtitles online for a film or episode whose provider has none in the viewer's languages. Today it
asks one site, TheSubtitleDB; a second one would only implement `SubtitleSite`. Nothing here touches the
player or the disk: found files are downloaded and cleaned by `subtitle_store`, like a provider's.

`OnlineSubtitles::find(query, language, video, keep_going)` gives `Found::Files` (the best first) or
`Found::UnsureTitle` (up to five titles to choose from). It asks in this order and stops at the first that knows:

1. The ids the provider gave (MyAnimeList with the episode's own number, IMDb, TheMovieDB with season and episode).
2. Without an id: the site's search by name, kind and year. Only a sure match is taken (same name in some
   language, the year within one, the same kind); otherwise the viewer chooses. Of several with the same name,
   year and kind the files of two tell which it is: exactly one has some that fit the video's length, and every
   other has some that do not, or a tenth of the files at most. Without a year nothing is sure.
3. A double episode under its first number; machine-made files last, and marked.

| Part | Responsibility |
|---|---|
| `TitleId`, `LanguageCode` | ids and languages, checked so nothing else can get into an address |
| `clean_name` (`provider_words`, `season_words`) | the title, year, season and episode inside "Download X (2010) Dual Audio 720p" |
| `spelling` | the same name in other spellings |
| `matching`, `told_apart` | which of the found titles is the wanted one |
| `release_name` | what a release name tells: group, source, episodes, trailer, cinema recording |
| `TitleNames` (`release_head`) | whether a release name says that the file is of another title or episode; names in another script, abbreviations and slips say nothing |
| `rank_files` | leaves out what is of another episode, orders the rest, marks what does not suit (a length that does not fit, 25 pictures a second); the same order every time |
| `automatic_picks` | the three files loaded without asking, never one of another title |
| `Tsdb` | the site: its documented addresses only (`/v1`, `/get`), answers read leniently |
| `UreqSiteFetcher` | one request: 8 s, size cap, redirects followed one by one, HTTPS and public computers only |
| `RequestSpacing` | at least a second between two requests, whoever asks |
| `SitePauses` | leaves the site alone after "too many requests", as long as it asks, or after three failures (5 min) |
| `AnswerMemory`, `DownloadMemory` | nothing known is asked again in one run (24 answers, 1 MB of files) |

What is sent: an id or name and year, season, episode and language, with the User-Agent `CloudStream-rs`.
The log has one line per search with counts; the detailed log says why files were left out. Never an address.

Test: `cargo test -p online_subtitles`. The real site: add `--test live_lookup -- --ignored --test-threads=1`;
`titles_by_name` reads a list of names (`CS_ONLINE_TITLES`) and keeps the answers in `CS_ONLINE_ANSWERS`.

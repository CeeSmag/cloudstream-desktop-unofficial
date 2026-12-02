# poster_artwork

Poster and artwork images for the UI, loaded off the UI thread. The UI asks for an address and
gets decoded RGBA pixels back once; it never touches the network itself.

| Part | Responsibility |
|---|---|
| `poster_address` / `poster_address_for` | cleans a provider's address: `//host` → `https://host`, spaces and non-ASCII percent-encoded, size-aware TMDB rewriting (`Hero` → `/t/p/w1280/`, `Logo` → `/t/p/w500/`, `Tile`/`Full`/`Icon` → `/t/p/w342/`) |
| `ArtworkFetcher` / `UreqArtworkFetcher` | one download: 10 s timeout, browser User-Agent, caller `ArtworkHeaders` (provider poster headers or site `Referer`), 12 MB cap |
| `decode_artwork` / `ArtworkSize` | JPEG, PNG, WebP, GIF → RGBA, shrunk to at most 1280 px wide (`Hero`, Home hero & Details backdrops), 500 px (`Logo`, title logos), 360 px (`Full`, details poster & episode thumbs), 240 px (`Tile`, row tiles) or 96 px (`Icon`, repository and plugin icons); SVG and ICO are not decoded (the caller shows its own fallback) |
| `DiskCache` | downloaded files in `<data>/artwork/` named by address hash (`.img`), 14 days, at most 256 MB (`prune`) |
| `ArtworkLoader` | 6 worker threads, newest request first, one download per address+size however many tiles ask, 144 MB default LRU memory (24 MiB in `app_shell`), one answer per request (also on shutdown); `request` / `request_sized` use disk, `request_ephemeral` / `request_ephemeral_sized` skip disk (hero/details backdrops and logos), `cached` / `cached_sized` / `forget_memory` for the memory cache |

Why the TMDB rewrite: TMDB-based providers hand out `original` images, often several megabytes.
The old UI cut downloads at 2 MB, so those posters never decoded and Home showed no pictures.

Built in `app_shell::service_wiring::build_artwork`, handed to the UI as `UiServices::artwork`.

Test: `cargo test -p poster_artwork` (T1 rules, race tests of the loader with a scripted fetcher,
T2 downloads from a local web server).

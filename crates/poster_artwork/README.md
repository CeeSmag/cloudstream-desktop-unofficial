# poster_artwork

Poster and artwork images for the UI, loaded off the UI thread. The UI asks for an address and
gets decoded RGBA pixels back once; it never touches the network itself.

| Part | Responsibility |
|---|---|
| `poster_address` / `poster_address_for` | cleans a provider's address: `//host` → `https://host`, spaces and non-ASCII percent-encoded, size-aware TMDB rewriting (`Hero` → `w1280`, `Logo` → `w500`, `Tile`/`Full` → `w342`, `EpisodeThumb` → `w300`, `Avatar`/`Icon` → `w185`) |
| `ArtworkFetcher` / `UreqArtworkFetcher` | one download: 10 s timeout, browser User-Agent, caller `ArtworkHeaders` (provider poster headers or site `Referer`), 12 MB cap |
| `decode_artwork_bounds` / `ArtworkSize` | JPEG, PNG, WebP, GIF → RGB8 (opaque) or RGBA8 (alpha), capped in both width and height (`Hero` 1280×720, `Logo` 500×250, `Full` 360×540, `Tile` 240×360, `EpisodeThumb` 224×144, `Avatar` 128×128, `Icon` 96×96) with 64 MiB decode allocation guard; SVG/ICO skipped |
| `DiskCache` / `DiskCacheTier` | Layer 2 persistent files in `<data>/artwork/` stored as versioned pre-decoded `.px` thumbnails (`artwork_pixel_cache.rs`, skipping CPU image decode & resize on return; legacy `.img` files auto-upgrade on read), 14 days, at most 256 MB (`prune`); Layer 3 ephemeral Details files in `<data>/cache/details_artwork/` (`artwork_ephemeral_cache.rs`, epoch-prefixed `e{epoch}_<hash>.img`) wiped immediately on Details exit and app startup |
| `FailedAddresses` (`artwork_failures.rs`) | a request that failed in a way another try would repeat (4xx except 408/429, unreadable image, too large, unsupported) is answered from memory for 30 min (at most 512, oldest dropped first), so a list refresh does not download and warn about the same missing icon again; no network, timeouts, 5xx, 408 and 429 are tried again on the next request |
| `ArtworkLoader` | 6 worker threads, newest request first, one download per address+size, `job_id`-isolated `ArtworkScope` cancellation (`next_scope` / `request_scoped_without_memory_cache` / `request_scoped_ephemeral_disk` / `cancel_scope` skips decoding cancelled in-flight fetches), epoch-guarded ephemeral disk clearing (`begin_ephemeral_session` / `begin_ephemeral_clear` / `finish_ephemeral_clear` / `clear_ephemeral_cache`), zero-budget-safe `MemoryCache` (0 bytes in `app_shell`), one answer per request |

Why the TMDB rewrite: TMDB-based providers hand out `original` images, often several megabytes.
The old UI cut downloads at 2 MB, so those posters never decoded and Home showed no pictures.

Built in `app_shell::service_wiring::build_artwork`, handed to the UI as `UiServices::artwork`.

Test: `cargo test -p poster_artwork` (T1 rules, race tests of the loader with a scripted fetcher,
T2 downloads from a local web server).

# storage

Settings, repositories, installed extensions, bookmarks, watch progress and resume
pointers in one SQLite file (`<data_dir>/cloudstream.db`). It commits with `synchronous=FULL`:
plugin changes use one upsert as their durable point of no return (docs/PLUGIN_UPDATES.md).

- **Public API:** `Database` plus one store per concern (`SettingsStore`, `RepositoryStore`,
  `InstalledExtensionStore`, `BookmarkStore`, `WatchProgressStore`, `ResumeStore`, `DubChoiceStore`,
  `PluginProviderStore`). Stores share
  an `Arc<Database>`.
- **Schema:** forward-only steps in `src/schema_migrations.rs` (`PRAGMA user_version`); append a
  new string to extend, never edit or reorder earlier steps. Current versions:
  1. `settings`, `repositories`, `installed_extensions`, `bookmarks`, `watch_progress`
  2. `icon_url` on `repositories` and `installed_extensions` (NULL = not fetched, empty = none)
  3. `resume_pointers` (one row per show/movie) plus a one-shot copy of the latest
     `watch_progress` row per `(provider, detail_url)` (empty `detail_url` skipped; season/episode
     left NULL)
  4. `installed_at` on `installed_extensions` (`DEFAULT 0` for existing rows)
  5. `declared_types` on `installed_extensions` (JSON list of the listing's `tvTypes`)
  6. `title_dub_choice` (the language group the viewer last chose per title)
  7. `file_sha256` on `installed_extensions` (SHA-256 of the installed file; NULL = recorded once
     at the next launch)
  8. `plugin_providers` (what a plugin registered when it last ran; valid only for that file digest
     and app version)
- **Time:** callers pass timestamps in; nothing here reads the clock.
- **Test:** `cargo test -p storage` (in-memory databases).

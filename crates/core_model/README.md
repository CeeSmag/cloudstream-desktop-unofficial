# core_model

Pure data types shared across the app. No I/O.

- **Public API:** see `src/lib.rs`.
- **`redact_url`:** `host#fingerprint` of a stream address for logs (stream links carry tokens); use it wherever an address is logged.
- **`DEFAULT_STREAM_USER_AGENT`:** Chrome desktop string matching CloudStream Android (`MainAPI.USER_AGENT`) when a link names no User-Agent; shared by stream check, mpv, and the stream proxy so a host that accepts the Android player is not failed by a probe. **`FALLBACK_STREAM_USER_AGENT`:** a media player's string the stream check tries once when a host refuses the browser one with 403 and the link names none (owner-approved deviation; see `app_services` README).
- **`LoadDetails` & `SearchResult`:** provider `load` and `search`/`main_page` replies. Anime episodes keep every language group tagged with `DubStatus`; anime search results leniently decode `dub_status` and `episodes` counts; title-page extras (trailers, recommendations, next airing, season names…) are read leniently so one odd value never hides the title.
- **`plugin_settings_ui`:** `SettingsUiMode`, `SettingsUiOpenSpec`, `SettingsUiInput`, `SettingsUiFrame`, and `SettingsUiUpdate` for live offscreen plugin settings sessions.
- **Test:** `cargo test -p core_model`
- **Rules:** follow the workspace `RULES.md`.

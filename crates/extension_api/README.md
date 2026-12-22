# extension_api

The contract between the app and an extension runtime. Implementations (JVM sidecar pool,
fakes, unavailable stub) live elsewhere; app services and shells depend only on this crate.

- **Public API:** `ProviderGateway`, `GatewayError`.
- **`ProviderGateway`:** load/unload extensions; `search`, `main_page`, `load`, `load_links`,
  streaming link search (`start_link_search` / `poll_link_search` / `cancel_link_search`),
  video interception (`open_video_interceptor`, `video_interceptor_fetch`, `video_interceptor_read`,
  `video_interceptor_close`, `close_video_interceptor`), verifier jobs (`start_extractor_verifier_job` /
  `cancel_extractor_verifier_job`), `plugin_settings` / `save_plugin_settings`, live settings UI
  (`open_settings_ui`, `input_settings_ui`, `poll_settings_ui`, `close_settings_ui`), `extract`,
  `take_added_repositories`, `extend_call_deadline`,
  `shutdown`, `set_debug_logging`, resident-worker cap (`set_resident_worker_limit`),
  start on first use (`register_parked`, `start_provider`, `load_extension_aside` / `release_aside`,
  `plugins_with_reports` / `take_reported_providers`). Optional methods
  have no-op or `Unavailable` defaults for runtimes that cannot support them.
- **`GatewayError`:** `Unavailable`, `Timeout`, `Transport`, `Remote`, `Decode`.
- **Test:** `cargo test -p extension_api`
- **Rules:** follow the workspace `RULES.md`.

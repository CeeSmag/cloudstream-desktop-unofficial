# Plugin updates: checked at launch, updated by the viewer

Plugins get new versions in their repositories. Before this feature the app never compared them
with what was installed. Reinstalling by hand also had problems: it made a trusted plugin sandboxed
again, wrote over a file the running plugin still held open, and deleted the old plugin when the new
one was refused.

## The rule

`app_services::plugin_update(installed, catalog)` (`plugin_updates.rs`) matches an installed plugin
to its listing by internal name and repository, however the repository's address is spelled
(`RepositoryId`, the same match the content backfill uses). The answer is one of:

- **Outdated:** the listing's version is higher than the installed one, or it is `-1` ("always
  update"). This is the official rule (`PluginManager.OnlinePluginData.isOutdated`). A listing whose
  status is down (`0`) is never offered.
- **Up to date:** the listing's version is the same or lower.
- **Unknown:** no repository is recorded, the repository does not list the plugin, or it could not
  be read. Nothing is shown, so "Up to date" only appears when the plugin was actually checked.

The installed version is the listing's version recorded at install time.

## When it runs

Once per launch, after Home is on screen, so it never slows the start
(`extension_catalog::check_plugin_updates_at_launch`, called from `mark_home_arrived`). It reads the
same catalog as the Extensions page and warms its index, so opening that page later is instant.
At launch a repository that cannot be read is only logged: being offline is not worth a pop-up.

The count is computed again from the current installed list every time the rows are rebuilt (after
the catalog, an install, an update, a removal). A catalog answer that arrives late can therefore
never bring back a plugin that was just updated (`outdated_plugins_late_catalog_after_update_reports_nothing`).

## What the viewer sees

- **Top bar:** "1 plugin update" or "N plugin updates" (just the count in a narrow window), while any
  plugin can be updated (`ui/plugin_updates.slint`, `PluginUpdatePill`). The remote reaches it after
  the five tabs.
- **Pressing it** opens Settings → Extensions → Plugins, scrolled to the installed plugins
  (`bridge/plugin_update_callbacks.rs`).
- **Installed plugins:**
  - Outdated plugins come first, highlighted, with "Update available · v5" and an **Update** button.
  - Plugins confirmed current show "Up to date".
  - When two or more can be updated, **Update all (N)** updates them one after another.
- A plugin that is not a video plugin is never offered an update; it only offers Remove.

The count, the buttons and the scroll request share the `PluginUpdates` global, so `app.slint` does
not grow.

## Updating safely

`ExtensionService::update_checked` (`extension_update.rs`) and `install_with_trust` (when replacing
an already-installed plugin) do the following, in order:

1. **Downloads** the new version next to the installed file (`ExtensionInstaller::download_staged`,
   `<name>.cs3.part`), with the usual checks: HTTPS on the repository's host, ZIP, a safe name and,
   when the listing publishes a `fileHash`, a matching SHA-256. The listed `fileSize` is only a hint,
   as in the official app: repositories publish it from a different build step, and refusing a
   size that was a few bytes off blocked working updates. If the download fails, nothing changes.
2. **Unloads** the running plugin (after recording how many video providers it offered). Windows
   keeps the file open while it runs; file renames retry transient file locks.
3. **Replaces** the file (`StagedPlugin::replace`). The old file is kept as `<name>.cs3.old` behind
   a panic-safe `PluginBackup` whose `Drop` auto-restores if an unwind happens.
4. **Loads and validates BEFORE writing SQLite**: the new version loads while SQLite still points
   at the old version, and a regression from `>= 1` providers to `0` is treated as a failure. If the
   app crashes or is killed mid-load, `recover_interrupted_updates` automatically restores
   `<name>.cs3.old` back to `<name>.cs3` at next startup before loading plugins.
5. **Commits or rolls back**:
   - On success, SQLite commits the new version and the previous working copy is archived under
     `<extensions>/.rollback/` (`RollbackStore`), enabling a one-click **Revert to vN** button in
     Settings → Extensions → Plugins in case the new version misbehaves later (cleaned up on uninstall).
   - If the new version fails to load, is refused by the sandbox, or drops all providers, the old
     file, SQLite record and providers are restored and verified reloaded; the viewer sees exact
     version progression (`v7 → v8 failed (…); returned to v7`) and an inline note on the row.

The sidecar converts each plugin to a JVM jar once and keeps it in `<data>/sidecar/cache/plugins/`.
It reuses that jar only when its stamp (`<name>-jvm.jar.sha256`) holds the SHA-256 of the plugin file
being loaded (`PluginJarStamp`, patched into the pinned loader by `scripts/patch_extension_loader.py`).
Upstream compared modification times instead. A rolled-back or reverted plugin keeps its old time,
so the refused version's jar was loaded in its place, the fallback failed, and it kept failing on
every launch. A failed-conversion marker likewise applies only to the bytes that failed. A jar with
no stamp (made before this change) is converted again on its next load.

Every change to an installed plugin holds one lock: install, update, uninstall, trust, the settings
reload, and the unload inside the launch backfill. An update therefore can never be half-way when a
backfill or a removal runs. The race tests are in `extension_update_tests.rs`. Both failed with the
lock removed.

## Difference from the official app

The official app updates outdated plugins by itself at launch (setting `auto_update_plugins`, on by
default) and posts a quiet notification. Here the viewer is told and presses Update. The owner chose
this so that a plugin never changes without the viewer knowing. It is an intentional deviation
(RULES.md §10).

The official app runs plugins as they are and keeps no converted copy, so it has no cached jar that
could go stale. Our stamp check only keeps the desktop conversion in step with the file on disk.

## Tests

- `app_services`:
  - `plugin_updates_tests.rs`: the rule.
  - `extension_update_tests.rs`: update, rollback, and race tests.
- `extension_repo`: `plugin_replacement_tests.rs` covers the staged download, the backup, restore and
  discard.
- `ui_slint`:
  - `plugin_rows_tests.rs`: outdated plugins listed first, nothing marked without a catalog.
  - `tests/plugin_update_render_tests.rs`: the rows, Update all, and the top-bar notice.

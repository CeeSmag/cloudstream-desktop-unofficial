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
same catalog as Settings → Plugins and warms its index, so opening that page later is instant.
At launch a repository that cannot be read is only logged: being offline is not worth a pop-up.

The count is computed again from the current installed list every time the rows are rebuilt (after
the catalog, an install, an update, a removal). A catalog answer that arrives late can therefore
never bring back a plugin that was just updated (`outdated_plugins_late_catalog_after_update_reports_nothing`).

## A new build while the app is open

The lists are read once per run of the app (and again when a repository is added or removed). When an
author publishes a new build meanwhile, the download is the new file and the fingerprint in memory
the old one. The file is refused, as it must be, and before this every further press of Update failed
the same way until the app was restarted.

A download whose SHA-256 is not the listed one is an error of its own
(`RepoError::NotTheListedFile`). It is the only one `app_services::PluginChangeRun` answers: it reads
that repository's list again and tries once more with the plugin's entry there.

- **Once.** One press of Install, Update or Update all is one run. It reads a repository's list again
  at most once, also when that fails, and tries a plugin at most twice. There is no timer.
- **As strict as before.** The entry goes through every rule again: video plugins only, address and
  size, the newer-version rule, a list that marks the plugin as down. An entry with the same
  fingerprint is not downloaded again, and neither is one without a fingerprint: nothing would show
  that its file is the right one now.
- **Install as trusted never takes another file by itself.** The viewer agreed to the file they were
  warned about. The list is read again, and they are asked to press Install again.
- **Update all** goes on with the new list: the other plugins of that repository are tried with
  their entry there at once.
- No claim or lock is held while the list is read.

| What the list says now | What the viewer reads after "X was not updated and stays at v1:" |
|---|---|
| another file, and it fits | (it is updated: "Updated X (v1 → v3)") |
| it still does not fit, or names the same file | the file in its repository does not match the list yet. Its author has probably just published a new version; try again in a few minutes |
| it cannot be read | the file in its repository is not the one on the list, and the list could not be read again. Try again later |
| the plugin is gone | its repository no longer offers it |
| nothing newer, or down | its repository no longer offers a newer version |
| not a video plugin any more | X is not a video plugin (and why) |

An install says "X could not be installed:" and the same reason. "Try again in a few minutes" is for
hosts that serve the list and the file from caches of different age (GitHub: about five minutes).
Fingerprints and addresses are only in the log, where one line says that the list was read again and
why.

The tiles, the "outdated" marks and the top bar show the list read again. Lists are read on several
threads, so `PluginCatalog` numbers when each was asked for and answered: a reading replaces the one
in place only when it was asked for after that one was in. A slow reading therefore never brings an
older list back, and neither does one of all repositories that a change of them has overtaken. A list
that cannot be read keeps the plugins it had. On screen, `RequestKind::ExtensionsCatalog` drops a late
look at the lists.

## What the viewer sees

- **Top bar:** "1 plugin update" or "N plugin updates" (just the count in a narrow window), while any
  plugin can be updated (`ui/plugin_updates.slint`, `PluginUpdatePill`). The remote reaches it after
  the five tabs.
- **Pressing it** opens Settings → Plugins at its top, without an earlier search
  (`bridge/plugin_update_callbacks.rs`).
- **Installed plugins:**
  - Outdated plugins come first whatever the order, with "v5 is ready" and an **Update** button.
  - Plugins confirmed current show "Up to date".
  - When two or more can be updated, **Update all (N)** updates them one after another.
- A plugin that is not a video plugin is never offered an update; it only offers Remove.

The count and the buttons share the `PluginUpdates` global, so `app.slint` does not grow. Trust, the
way back to the version before and Remove are in each tile's "more" menu.

## Updating safely

Update, Revert, reinstalling over an installed plugin and a fresh install all run through one engine
(`app_services::plugin_change`). It combines three standard techniques: a **write-ahead intent
journal**, **one commit point** and **crash-only recovery**. Its rollback is the same code that runs
after a crash, so every failure exercises it.

### The facts

- SQLite's record of each plugin holds the **SHA-256 of its file** (`file_sha256`, migration 7).
- Before a change touches any file, it writes a **journal**, `extensions/.journal/<name>.cs3.json`
  (`extension_repo::change_journal`). The journal holds the kind of change, the previous record and
  its file's SHA-256, and the next record and its file's SHA-256.
- Every file write is **durable** (`extension_repo::plugin_disk`): it writes a temp file,
  `sync_all`s it, renames it, then syncs the folder. Renames retry transient Windows file locks.
- The database commits with `synchronous=FULL`, so one committed statement survives a power cut.

### The steps

The steps are typestate (`ChangeInProgress` → `Swapped` → `Verified` → `Committed`). Each consumes the
one before, so code cannot commit before verifying or skip finishing. Each is `#[must_use]`.

1. **Claim** the plugin: within the window, then across app windows (see *Locks*).
2. **Recover first** (`reconcile`): a change interrupted earlier is finished or undone before a new
   one starts. A plugin that needs reinstalling refuses every change except Remove and Install.
3. **Stage** the new file as `<name>.cs3.part`: a download (HTTPS on the repository's host, ZIP, a
   safe name, and a matching `fileHash` when published) or a copy from `.rollback/` for Revert.
   The listed `fileSize` is only a hint, as in the official app. If staging fails, nothing has
   changed.
4. **Journal** the change, then **unload** the running plugin, counting how many video providers it
   offered.
5. **Swap**: the installed file becomes `<name>.cs3.old` and the staged file takes its place.
6. **Verify**: check the new file's SHA-256 and load it. A sandbox refusal, a failed load, or a drop
   from `>= 1` video providers to `0` fails the change. A fresh install keeps its old behaviour: a load
   failure other than a sandbox refusal is still installed, and the error is shown.
7. **Commit**: one SQLite upsert of the new record, with its digest. This is the only point of no
   return.
8. **Finish**: move the old file into `.rollback/` for **Revert to vN** (metadata first, both
   durable, both digests checked), then remove the journal.

### Recovery

`reconcile(file_name)` runs on any failure during a change and at launch for every plugin, before
anything is loaded. It reads the journal, the SQLite record and the SHA-256 of each file, and hands
them to the pure planner `extension_repo::plan_recovery`. The planner decides by digest, never by
file name:

| SQLite records | Files on disk | Action |
|---|---|---|
| the journal's next version | any | **Roll forward**: archive the old file, drop `.part`, remove the journal |
| the journal's previous version | the previous file is in place or in `.old` | **Roll back**: restore `.old`, drop `.part`, remove the journal, reload and verify |
| no record (an install) | any | **Undo the install**: remove its files and the journal |
| neither version, or its bytes are gone | — | **Quarantine** |
| (no journal) its digest | file matches | nothing; leftovers removed |
| (no journal) its digest | file does not match | **Quarantine** |
| (no journal) no digest yet (an older row) | any | a `.cs3.old` from an older app is put back as that app did; then the installed file's digest is recorded, once |

Every step is idempotent and the journal goes last, so a recovery cut short is simply planned and run
again. A **quarantined** plugin keeps all its files and is not loaded. Its row says **Needs
reinstalling** with the reason, and only Remove is offered. Installing it again clears the
quarantine.

After a rollback, "returned to vN" is reported only once the previous version reloaded with a
matching digest and the same provider count (`RollbackOutcome::Restored`). Otherwise the outcome
says `RestoredNotLoaded`, `RecoveryPending` (retried at the next launch) or `NeedsReinstall`. A
change interrupted by a crash is reported once at launch ("Finished the interrupted update of X
(v8)", "Restored X v7 after an interrupted update", "X needs reinstalling: …").

### Invariants

The tests assert these after every failure, crash and race:

- **I1.** After `reconcile`, `<name>.cs3` has exactly the SHA-256 that SQLite records, or the plugin
  is quarantined and not loaded.
- **I2.** The SQLite record is wholly the previous one or wholly the next one.
- **I3.** No `.part`, `.old` or journal remains after a finished change or recovery.
- **I4.** `.rollback/` holds the previous version (file and metadata, digests matching) only if the
  change committed and was an update or reinstall.
- **I5.** What the runtime loaded is the file SQLite records.
- **I6.** At most one change per plugin at a time, across threads and app windows.

### Locks

`ChangeClaims` (`plugin_change_claims.rs`) gives one claim per plugin file. It works in two levels,
taken in this order and released in reverse:

1. **Within a window**: a `Mutex<HashSet>` plus a `Condvar`. The mutex is held only to claim or
   release, never across I/O. Different plugins change in parallel.
2. **Across windows**: an OS lock (`File::try_lock`) on `extensions/.locks/<name>.lock`, polled.
   There is one file per plugin, because Linux `flock` locks also conflict between two handles in
   one process.

Both waits are bounded (`ClaimWaits::STANDARD`: 10 minutes within a window, 60 s for another
window). After that the change fails with `ServiceError::Busy` ("… is still being changed in another CloudStream
window; try again in a moment"). Every path that changes or loads an installed plugin holds a claim: install, update,
Revert, uninstall, trust, the settings save and reload, the unload inside the launch backfill, and
the launch recovery and load (per plugin). Trust re-reads the record under the claim, so it can no
longer write back a version an update just replaced.

### Windows durability

Windows cannot sync a folder, so after a rename only the file itself is synced. NTFS journals its
metadata, but a rename right before a power cut is less certain there than on Linux. Recovery is
designed for exactly that: a rename that did not survive leaves files whose digests the planner
still recognises. This has not been checked on a real Windows PC.

### Converted jars

The sidecar converts each plugin to a JVM jar once and keeps it in `<data>/sidecar/cache/plugins/`
(trusted plugins: `<data>/sidecar_trusted/cache/plugins/`, which untrusted ones cannot reach). Removing the plugin
deletes it from both.
It reuses that jar only when its stamp (`<name>-jvm.jar.sha256`) holds the SHA-256 of the plugin file
being loaded (`PluginJarStamp`, patched into the pinned loader by `scripts/patch_extension_loader.py`).
Upstream compared modification times instead. A rolled-back or reverted plugin keeps its old time,
so the refused version's jar was loaded in its place, the fallback failed, and it kept failing on
every launch. A failed-conversion marker likewise applies only to the bytes that failed. A jar with
no stamp (made before this change) is converted again on its next load.

## Difference from the official app

The official app reads the lists again whenever it looks for updates (its HTTP cache keeps each for 15
minutes). A file that does not match its `fileHash` is refused there too, without another try and
without telling the viewer why. Reading the list again and trying once more, the messages above, and
asking again before another file is trusted are our own.

The official app updates outdated plugins by itself at launch (setting `auto_update_plugins`, on by
default) and posts a quiet notification. Here the viewer is told and presses Update. The owner chose
this so that a plugin never changes without the viewer knowing. It is an intentional deviation
(RULES.md §10).

The official app has no rollback: it overwrites the plugin file and shows a toast if loading fails.
The journaled engine above is our own design. One part changes what the viewer sees: a plugin whose
file matches no version the app recorded, with no interrupted change to explain it, is **not loaded**
and must be reinstalled. The official app would run whatever file is there. The owner approved this
deviation (RULES.md §10).

The official app runs plugins as they are and keeps no converted copy, so it has no cached jar that
could go stale. Our stamp check only keeps the desktop conversion in step with the file on disk.

## Tests

- `app_services`:
  - `plugin_updates_tests.rs`: the rule.
  - `plugin_change_run_tests.rs`: a build published while the app runs, every row of the table above,
    what is not tried again, and a race test (an author who keeps publishing, two updaters, two
    viewers). `plugin_catalog_tests.rs` and `repository_service_tests.rs`: a slow, older reading
    never replaces a newer one (race tests).
  - `plugin_change_tests.rs`: every kind of change (update, Revert, reinstall, install), broken by a
    disk error and by a simulated power cut at **every** disk write (`FaultyDisk`), then recovered
    in a fresh service, with I1–I5 checked each time. Also: an archive failure after the commit does
    not downgrade, quarantine, and race tests (a stale trust change, two windows, launch load during
    an update).
  - `plugin_recovery_tests.rs`, `plugin_change_claims_tests.rs` (race tests for both lock levels),
    `extension_update_tests.rs`.
- `extension_repo`: `recovery_plan_tests.rs` (every row of the table, corrupt journals),
  `change_journal_tests.rs`, `plugin_disk_tests.rs`, `recovery_steps_tests.rs`,
  `rollback_store_tests.rs`, `plugin_replacement_tests.rs`.
- `storage`: migration 7 and the `synchronous=FULL` check.
- `ui_slint`:
  - `plugin_rows_tests.rs`: outdated plugins listed first, nothing marked without a catalog, the
    "Needs reinstalling" row.
  - `tests/plugin_update_render_tests.rs`: the rows, Update all, and the top-bar notice.
  - `bridge/extension_changes_window_tests.rs`: what is on screen after a list was read again.

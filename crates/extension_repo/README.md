# extension_repo

Repository manifests and plugin install/update/remove.

- **Install gate:** `ExtensionInstaller::install` requires an HTTPS download URL on the repository host (or GitHub family / subdomain), ZIP magic (`PK`), and, when the listing publishes a `fileHash` (`sha256:<hex>`, `sha256-<hex>` or bare hex), a matching SHA-256 (`published_digest.rs`). Like the official app, the listed `file_size` is only a hint: a difference is logged, never refused.
- **Update & rollback:** `ExtensionInstaller::download_staged` downloads next to the installed file (`.cs3.part`); after unloading, `StagedPlugin::replace` swaps it in with a panic-safe `PluginBackup` (`.cs3.old`, retrying transient locks) to `discard`, `archive_to`, or `restore`. `recover_interrupted_backups` restores leftover `.cs3.old` files on startup, and `RollbackStore` keeps one previous working copy under `.rollback/` for one-click revert (`docs/PLUGIN_UPDATES.md`).
- **Public API:** see `src/lib.rs`.
- **Test:** `cargo test -p extension_repo`
- **Rules:** follow the workspace `RULES.md`.

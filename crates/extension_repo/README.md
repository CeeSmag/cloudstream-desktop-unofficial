# extension_repo

Repository manifests and plugin install/update/remove.

- **Install gate:** `ExtensionInstaller::install` requires an HTTPS download URL on the repository host (or GitHub family / subdomain), ZIP magic (`PK`), and, when the listing publishes a `fileHash` (`sha256:<hex>`, `sha256-<hex>` or bare hex), a matching SHA-256 (`published_digest.rs`; another one is `RepoError::NotTheListedFile`, every other refusal `Rejected`). Like the official app, the listed `file_size` is only a hint: a difference is logged, never refused.
- **Safe changes (pieces of the engine in `app_services::plugin_change`):** `plugin_disk.rs`: the `PluginDisk` trait and `RealDisk`, with durable writes, renames and copies (temp file, `sync_all`, rename, folder sync on Unix) and `digest_of`; `faulty_disk.rs` (feature `test-support`) can fail or "lose power" at any write. `change_journal.rs`: the intent journal `extensions/.journal/<name>.cs3.json`, capped at `MAX_JOURNAL_BYTES`, where an unreadable journal means quarantine. `recovery_plan.rs`: the pure `plan_recovery`, which decides by SHA-256 to roll forward, roll back or quarantine. `recovery_steps.rs`: reads the facts and runs the chosen steps idempotently, removing the journal last. `plugin_replacement.rs`: `download_staged` writes `<name>.cs3.part` and gives a `StagedPlugin` (removed on drop unless `put_in_place` or `hand_over`). `RollbackStore` keeps the previous version in `.rollback/` for Revert, metadata first, and refuses a copy whose digest does not match (`docs/PLUGIN_UPDATES.md`).
- **Public API:** see `src/lib.rs`.
- **Test:** `cargo test -p extension_repo`
- **Rules:** follow the workspace `RULES.md`.

# extension_repo

Repository manifests and plugin install/update/remove.

- **Install gate:** `ExtensionInstaller::install` requires an HTTPS download URL on the repository host (or GitHub family / subdomain), ZIP magic (`PK`), and a matching `file_size` when the listing publishes one.
- **Update:** `ExtensionInstaller::download_staged` downloads next to the installed file (`.cs3.part`, same checks) and changes nothing else; after the caller unloads the plugin, `StagedPlugin::replace` puts it in place and keeps the old file (`.cs3.old`) as a `PluginBackup` to `discard` once the new one loads or `restore` if it does not (`docs/PLUGIN_UPDATES.md`).
- **Public API:** see `src/lib.rs`.
- **Test:** `cargo test -p extension_repo`
- **Rules:** follow the workspace `RULES.md`.

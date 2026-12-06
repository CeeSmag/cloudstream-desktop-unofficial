//! Updating and rolling back installed plugins (`docs/PLUGIN_UPDATES.md`).
//!
//! The viewer keeps a working plugin whatever happens: the new file is downloaded before anything
//! is unloaded, the new version is loaded and checked BEFORE SQLite commits the new version, and
//! any failure (or mid-update crash) restores the previous version on disk, in SQLite, and in the
//! sidecar runtime. On success, one rollback copy of the previous version is kept in `.rollback/`.

use std::collections::HashMap;
use std::path::Path;

use content_policy::{RepositoryId, Verdict};
use core_model::{InstalledExtension, PluginListing, ProviderInfo};
use extension_api::GatewayError;
use extension_repo::{
    plugin_path_in, recover_interrupted_backups, PluginBackup, RollbackStore, StagedPlugin,
};

use crate::content_support::{judge_installed, judge_listing, listing_label};
use crate::extension_service::map_security_error;
use crate::plugin_update_outcome::{validate_updated_providers, UpdateRollback};
use crate::{ExtensionService, PluginHit, ServiceError};

impl ExtensionService {
    /// Updates `installed` to the version `hit` offers, keeping its trust and install time.
    ///
    /// Order: download next to the installed file, unload the running plugin (Windows keeps the
    /// file open while it runs), put the new file in place with the old one as a backup, load and
    /// validate the new version BEFORE recording it in SQLite, then commit and archive the old
    /// version for optional manual revert. Any failure rolls back to the old version.
    ///
    /// # Errors
    /// [`ServiceError::NotFound`] when the plugin is no longer installed or `hit` is another
    /// plugin, [`ServiceError::NotVideo`], the download's error, or the new version's load error
    /// ([`ServiceError::SecurityBlocked`] when the sandbox refuses it).
    #[tracing::instrument(level = "debug", skip_all, fields(plugin = %installed.internal_name, to = hit.plugin.version), err)]
    pub fn update(
        &self,
        installed: &InstalledExtension,
        hit: &PluginHit,
    ) -> Result<Vec<ProviderInfo>, ServiceError> {
        self.update_checked(installed, hit)
            .map_err(|rollback| *rollback.cause)
    }

    /// Like [`Self::update`], returning a structured [`UpdateRollback`] on failure so the UI knows
    /// both versions and whether the previous version was verified restored and reloaded.
    pub fn update_checked(
        &self,
        installed: &InstalledExtension,
        hit: &PluginHit,
    ) -> Result<Vec<ProviderInfo>, UpdateRollback> {
        let _changes = self.lock_changes();
        let to = hit.plugin.version;
        let current = self
            .recorded(&installed.file_name)
            .map_err(|err| untouched_rollback(installed.version, to, err))?;
        let verdict = self
            .judge_update(&current, hit)
            .map_err(|err| untouched_rollback(current.version, to, err))?;
        let staged = self
            .installer
            .download_staged(&hit.plugin, &hit.repository_url)
            .map_err(|err| untouched_rollback(current.version, to, err.into()))?;
        let path = plugin_path_in(self.installer.extensions_dir(), &current.file_name)
            .map_err(|err| untouched_rollback(current.version, to, err.into()))?;
        if staged.target() != path {
            let err = ServiceError::NotFound(format!(
                "{} is stored under another file name",
                current.internal_name
            ));
            return Err(untouched_rollback(current.version, to, err));
        }
        let updated = updated_record(&current, &hit.plugin);
        let plan = ReplacementPlan {
            previous: PreviousVersion {
                record: &current,
                path: &path,
            },
            updated: &updated,
            verdict: &verdict,
        };
        self.apply_staged_replacement(&plan, staged)
    }

    /// Restores any `.cs3.old` backups left behind by an interrupted update and deletes stray
    /// `.cs3.part` downloads before plugins are loaded at startup.
    pub fn recover_interrupted_updates(&self) -> Vec<String> {
        let _changes = self.lock_changes();
        recover_interrupted_backups(self.installer.extensions_dir())
            .into_iter()
            .map(|entry| entry.file_name)
            .collect()
    }

    /// Maps installed plugin `file_name`s to their saved manual-rollback version, if any.
    pub fn rollback_versions(&self) -> HashMap<String, i64> {
        self.rollback_store().list_versions()
    }

    /// Reverts an installed plugin back to its archived previous working version (`v8 -> v7`).
    /// If the archived version cannot load, the current version is put back cleanly.
    #[tracing::instrument(level = "debug", skip_all, fields(file = %file_name), err)]
    pub fn rollback_version(&self, file_name: &str) -> Result<InstalledExtension, ServiceError> {
        let _changes = self.lock_changes();
        let current = self.recorded(file_name)?;
        let path = plugin_path_in(self.installer.extensions_dir(), &current.file_name)?;
        let store = self.rollback_store();
        let (staged, target_record) = store.stage_restore(file_name)?;
        let previous = PreviousVersion {
            record: &current,
            path: &path,
        };
        let target = InstalledExtension {
            trusted: current.trusted,
            installed_at_ms: current.installed_at_ms,
            ..target_record
        };
        self.unload_for_update(&previous);
        let backup = match staged.replace() {
            Ok(backup) => backup,
            Err(error) => {
                let _ = self.reload_previous(&previous);
                return Err(error.into());
            }
        };
        let verdict = judge_installed(&self.policy, &target);
        match self.commit_reverted(&target, &path, verdict) {
            Ok(()) => {
                if let Err(error) = backup.discard() {
                    tracing::warn!(extension = %file_name, %error, "could not delete revert backup");
                }
                store.remove(file_name);
                tracing::info!(extension = %file_name, from = current.version, to = target.version, "reverted plugin to previous version");
                Ok(target)
            }
            Err(error) => {
                let rollback = self.roll_back_update(&previous, backup, (target.version, error));
                Err(*rollback.cause)
            }
        }
    }

    /// Atomically replaces an already-installed plugin when triggered via `install` / `install_trusted`,
    /// preserving the previous working version if the replacement fails to load.
    pub(crate) fn replace_existing_on_install(
        &self,
        records: (&InstalledExtension, &InstalledExtension),
        staged: StagedPlugin,
        verdict: &Verdict,
    ) -> Result<Vec<ProviderInfo>, ServiceError> {
        let (existing, replacement) = records;
        let path = staged.target().to_path_buf();
        let plan = ReplacementPlan {
            previous: PreviousVersion {
                record: existing,
                path: &path,
            },
            updated: replacement,
            verdict,
        };
        self.apply_staged_replacement(&plan, staged)
            .map_err(|rollback| *rollback.cause)
    }

    /// Shared atomic swap used by both `update_checked` and `install_with_trust` over an existing
    /// plugin: unloads old, swaps file, loads & validates new BEFORE DB commit, archives old on
    /// success, or rolls back completely on failure.
    fn apply_staged_replacement(
        &self,
        plan: &ReplacementPlan<'_>,
        staged: StagedPlugin,
    ) -> Result<Vec<ProviderInfo>, UpdateRollback> {
        let prev_providers = self.providers_of(&plan.previous.record.file_name).len();
        self.unload_for_update(&plan.previous);
        let backup = match staged.replace() {
            Ok(backup) => backup,
            Err(error) => {
                let reload = self.reload_previous(&plan.previous);
                return Err(UpdateRollback {
                    from_version: plan.previous.record.version,
                    to_version: plan.updated.version,
                    cause: Box::new(error.into()),
                    restored: reload.is_ok(),
                    rollback_error: reload.err().map(|e| e.to_string()),
                });
            }
        };
        match self.load_and_commit_update(plan, prev_providers) {
            Ok(providers) => Ok(self.finish_update(plan, backup, providers)),
            Err(error) => Err(self.roll_back_update(
                &plan.previous,
                backup,
                (plan.updated.version, error),
            )),
        }
    }

    fn commit_reverted(
        &self,
        target: &InstalledExtension,
        path: &Path,
        verdict: Option<Verdict>,
    ) -> Result<(), ServiceError> {
        self.reload_after_trust(target, path, verdict)?;
        self.installed.upsert(target)?;
        Ok(())
    }

    pub(crate) fn rollback_store(&self) -> RollbackStore {
        RollbackStore::new(self.installer.extensions_dir().to_path_buf())
    }

    /// The record of `file_name` as it is now (another change may have run since the caller read
    /// it).
    pub(crate) fn recorded(&self, file_name: &str) -> Result<InstalledExtension, ServiceError> {
        self.installed()?
            .into_iter()
            .find(|extension| extension.file_name == file_name)
            .ok_or_else(|| ServiceError::NotFound(format!("{file_name} is not installed")))
    }

    /// Refuses a listing of another plugin or of a plugin that is not a video plugin.
    fn judge_update(
        &self,
        current: &InstalledExtension,
        hit: &PluginHit,
    ) -> Result<Verdict, ServiceError> {
        let same_repository = current
            .repository_url
            .as_deref()
            .is_some_and(|url| RepositoryId::of(url) == RepositoryId::of(&hit.repository_url));
        if hit.plugin.internal_name != current.internal_name || !same_repository {
            return Err(ServiceError::NotFound(format!(
                "{} is not offered by that repository",
                current.internal_name
            )));
        }
        let verdict = judge_listing(&self.policy, &hit.repository_url, &hit.plugin);
        if let Verdict::NotVideo(refusal) = &verdict {
            return Err(ServiceError::NotVideo {
                plugin: listing_label(&hit.plugin).to_owned(),
                reason: refusal.to_string(),
            });
        }
        Ok(verdict)
    }

    fn unload_for_update(&self, previous: &PreviousVersion<'_>) {
        let file_name = &previous.record.file_name;
        if let Err(error) = self.gateway.unload_extension(previous.path) {
            tracing::warn!(extension = %file_name, %error, "the extension runtime did not unload before the update");
        }
        self.unregister(file_name);
    }

    /// Loads and checks the new version BEFORE writing it to SQLite so an unexpected crash during
    /// load leaves SQLite pointing at the previous version for startup recovery.
    fn load_and_commit_update(
        &self,
        plan: &ReplacementPlan<'_>,
        previous_providers: usize,
    ) -> Result<Vec<ProviderInfo>, ServiceError> {
        let providers =
            self.load_judged(plan.previous.path, plan.updated.trusted, plan.verdict)?;
        if let Err(reason) = validate_updated_providers(previous_providers, providers.len()) {
            return Err(ServiceError::Gateway(GatewayError::Unavailable(
                reason.to_owned(),
            )));
        }
        self.installed.upsert(plan.updated)?;
        Ok(providers)
    }

    /// The new version did not load: the old file, record and providers come back.
    fn roll_back_update(
        &self,
        version: &PreviousVersion<'_>,
        backup: PluginBackup,
        failure: (i64, ServiceError),
    ) -> UpdateRollback {
        let (to_version, error) = failure;
        let previous = version.record;
        let mapped = map_security_error(
            error,
            &previous.internal_name,
            &previous.file_name,
            previous.trusted,
        );
        tracing::warn!(extension = %previous.file_name, from = previous.version, to = to_version, error = %mapped, "the update did not load; restoring the old version");
        self.unload_for_update(version);
        let rollback_err = self.restore_previous_version(version, backup);
        UpdateRollback {
            from_version: previous.version,
            to_version,
            cause: Box::new(mapped),
            restored: rollback_err.is_none(),
            rollback_error: rollback_err,
        }
    }

    fn restore_previous_version(
        &self,
        version: &PreviousVersion<'_>,
        backup: PluginBackup,
    ) -> Option<String> {
        let previous = version.record;
        if let Err(err) = backup.restore() {
            tracing::error!(extension = %previous.file_name, %err, "could not put the old plugin file back");
            return Some(err.to_string());
        }
        if let Err(err) = self.installed.upsert(previous) {
            tracing::error!(extension = %previous.file_name, %err, "could not restore the old plugin record");
            return Some(err.to_string());
        }
        if let Err(err) = self.reload_previous(version) {
            tracing::error!(extension = %previous.file_name, %err, "the old version could not be loaded again");
            return Some(err.to_string());
        }
        None
    }

    fn reload_previous(&self, version: &PreviousVersion<'_>) -> Result<(), ServiceError> {
        let previous = version.record;
        let verdict = judge_installed(&self.policy, previous);
        self.reload_after_trust(previous, version.path, verdict)
    }

    fn finish_update(
        &self,
        plan: &ReplacementPlan<'_>,
        backup: PluginBackup,
        providers: Vec<ProviderInfo>,
    ) -> Vec<ProviderInfo> {
        let previous = plan.previous.record;
        let updated = plan.updated;
        if let Err(error) = self.rollback_store().save_from_backup(backup, previous) {
            tracing::warn!(extension = %updated.file_name, %error, "could not archive the old plugin version for manual revert");
        }
        tracing::info!(
            extension = %updated.file_name,
            from = previous.version,
            to = updated.version,
            providers = providers.len(),
            "plugin updated"
        );
        providers
    }
}

/// The installed version an update replaces: its record and file.
struct PreviousVersion<'a> {
    record: &'a InstalledExtension,
    path: &'a Path,
}

/// Bundled parameters for an atomic plugin file + record replacement.
struct ReplacementPlan<'a> {
    previous: PreviousVersion<'a>,
    updated: &'a InstalledExtension,
    verdict: &'a Verdict,
}

fn untouched_rollback(from_version: i64, to_version: i64, error: ServiceError) -> UpdateRollback {
    UpdateRollback {
        from_version,
        to_version,
        cause: Box::new(error),
        restored: true,
        rollback_error: None,
    }
}

/// Builds an [`InstalledExtension`] record from a repository listing (caller sets `installed_at_ms`).
pub(crate) fn build_install_record(
    listing: &PluginListing,
    repository_url: &str,
    path: &Path,
    trusted: bool,
) -> InstalledExtension {
    InstalledExtension {
        file_name: crate::extension_service::file_name_of(path),
        internal_name: listing.internal_name.clone(),
        repository_url: Some(repository_url.to_owned()),
        version: listing.version,
        trusted,
        icon_url: listing
            .icon_url
            .clone()
            .filter(|icon| !icon.trim().is_empty()),
        installed_at_ms: 0,
        declared_types: Some(listing.tv_types.clone()),
    }
}

/// `current` at the listing's version, keeping its trust, install time and repository.
fn updated_record(current: &InstalledExtension, listing: &PluginListing) -> InstalledExtension {
    InstalledExtension {
        version: listing.version,
        icon_url: listing
            .icon_url
            .clone()
            .filter(|icon| !icon.trim().is_empty())
            .or_else(|| current.icon_url.clone()),
        declared_types: Some(listing.tv_types.clone()),
        ..current.clone()
    }
}

#[cfg(test)]
#[path = "extension_update_tests.rs"]
mod tests;

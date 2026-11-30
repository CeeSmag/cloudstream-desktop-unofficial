//! Updating an installed plugin to the newer version its repository offers
//! (`docs/PLUGIN_UPDATES.md`). The viewer keeps a working plugin whatever happens: the new file is
//! downloaded before anything is unloaded, and the old one is kept until the new one loads.

use std::path::Path;

use content_policy::{RepositoryId, Verdict};
use core_model::{InstalledExtension, PluginListing, ProviderInfo};
use extension_repo::{plugin_path_in, PluginBackup};

use crate::content_support::{judge_installed, judge_listing, listing_label};
use crate::extension_service::map_security_error;
use crate::{ExtensionService, PluginHit, ServiceError};

impl ExtensionService {
    /// Updates `installed` to the version `hit` offers, keeping its trust and install time.
    ///
    /// Order: download next to the installed file, unload the running plugin (Windows keeps the
    /// file open while it runs), put the new file in place with the old one as a backup, record
    /// the new version and load it. If anything after the download fails, the old file, record and
    /// providers come back and the error is returned.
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
        let _changes = self.lock_changes();
        let current = self.recorded(&installed.file_name)?;
        let verdict = self.judge_update(&current, hit)?;
        let staged = self
            .installer
            .download_staged(&hit.plugin, &hit.repository_url)?;
        let path = plugin_path_in(self.installer.extensions_dir(), &current.file_name)?;
        if staged.target() != path {
            return Err(ServiceError::NotFound(format!(
                "{} is stored under another file name",
                current.internal_name
            )));
        }
        let previous = PreviousVersion {
            record: &current,
            path: &path,
        };
        self.unload_for_update(&previous);
        let backup = match staged.replace() {
            Ok(backup) => backup,
            Err(error) => {
                // `replace` already put the old file back: only the plugin needs loading again.
                self.reload_previous(&previous);
                return Err(error.into());
            }
        };
        let updated = updated_record(&current, &hit.plugin);
        match self.place_update(&updated, &path, &verdict) {
            Ok(providers) => Ok(finish_update(&current, &updated, backup, providers)),
            Err(error) => Err(self.roll_back_update(&previous, backup, error)),
        }
    }

    /// The record of `file_name` as it is now (another change may have run since the caller read
    /// it).
    fn recorded(&self, file_name: &str) -> Result<InstalledExtension, ServiceError> {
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

    fn place_update(
        &self,
        updated: &InstalledExtension,
        path: &Path,
        verdict: &Verdict,
    ) -> Result<Vec<ProviderInfo>, ServiceError> {
        self.installed.upsert(updated)?;
        self.load_judged(path, updated.trusted, verdict)
    }

    /// The new version did not load: the old file, record and providers come back.
    fn roll_back_update(
        &self,
        version: &PreviousVersion<'_>,
        backup: PluginBackup,
        error: ServiceError,
    ) -> ServiceError {
        let previous = version.record;
        let mapped = map_security_error(
            error,
            &previous.internal_name,
            &previous.file_name,
            previous.trusted,
        );
        tracing::warn!(extension = %previous.file_name, error = %mapped, "the update did not load; keeping the old version");
        self.unload_for_update(version);
        if let Err(restore_error) = backup.restore() {
            tracing::error!(extension = %previous.file_name, %restore_error, "could not put the old plugin file back");
        }
        if let Err(record_error) = self.installed.upsert(previous) {
            tracing::error!(extension = %previous.file_name, %record_error, "could not restore the old plugin record");
        }
        self.reload_previous(version);
        mapped
    }

    fn reload_previous(&self, version: &PreviousVersion<'_>) {
        let previous = version.record;
        let verdict = judge_installed(&self.policy, previous);
        if let Err(error) = self.reload_after_trust(previous, version.path, verdict) {
            tracing::error!(extension = %previous.file_name, %error, "the old version could not be loaded again");
        }
    }
}

/// The installed version an update replaces: its record and file.
struct PreviousVersion<'a> {
    record: &'a InstalledExtension,
    path: &'a Path,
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

fn finish_update(
    previous: &InstalledExtension,
    updated: &InstalledExtension,
    backup: PluginBackup,
    providers: Vec<ProviderInfo>,
) -> Vec<ProviderInfo> {
    if let Err(error) = backup.discard() {
        // Harmless: the next update overwrites a leftover backup.
        tracing::warn!(extension = %updated.file_name, %error, "could not delete the old plugin file");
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

#[cfg(test)]
#[path = "extension_update_tests.rs"]
mod tests;

//! Updating and reverting installed plugins (`docs/PLUGIN_UPDATES.md`).
//!
//! Both run through the change engine (`plugin_change`): the new file is staged before anything
//! is unloaded, loaded and checked BEFORE SQLite records it, and any failure (or a crash) puts the
//! previous version back on disk, in SQLite and in the runtime. On success the replaced version is
//! kept in `.rollback/` for "Revert".

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use content_policy::{RepositoryId, Verdict};
use core_model::{InstalledExtension, PluginListing, ProviderInfo};
use extension_repo::{ChangeKind, PluginPaths, RollbackStore};

use crate::content_support::{judge_installed, judge_listing, listing_label};
use crate::plugin_change::ChangePlan;
use crate::plugin_update_outcome::{RollbackOutcome, UpdateRollback};
use crate::{ExtensionService, PluginHit, ServiceError};

impl ExtensionService {
    /// Updates `installed` to the version `hit` offers, keeping its trust and install time.
    ///
    /// # Errors
    /// [`ServiceError::NotFound`] when the plugin is no longer installed or `hit` is another
    /// plugin, [`ServiceError::NotVideo`], [`ServiceError::NeedsReinstall`], the download's error,
    /// or the new version's load error ([`ServiceError::SecurityBlocked`] when the sandbox refuses
    /// it).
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
    /// both versions and where the previous version stands.
    pub fn update_checked(
        &self,
        installed: &InstalledExtension,
        hit: &PluginHit,
    ) -> Result<Vec<ProviderInfo>, UpdateRollback> {
        let to = hit.plugin.version;
        let untouched = |from_version, cause| UpdateRollback {
            from_version,
            to_version: to,
            cause: Box::new(cause),
            rollback: RollbackOutcome::Restored,
        };
        let _claim = self
            .claim(&installed.file_name)
            .map_err(|error| untouched(installed.version, error))?;
        let current = self
            .prepare_change(&installed.file_name)
            .map_err(|error| untouched(installed.version, error))?;
        let verdict = self
            .judge_update(&current, hit)
            .map_err(|error| untouched(current.version, error))?;
        let staged = self
            .installer
            .download_staged(&hit.plugin, &hit.repository_url)
            .map_err(|error| untouched(current.version, error.into()))?;
        let plan = ChangePlan {
            kind: ChangeKind::Update,
            label: current.internal_name.clone(),
            next: updated_record(&current, &hit.plugin),
            previous: Some(current.clone()),
            verdict: Some(verdict),
        };
        match self.apply_change(plan, staged) {
            Ok(done) => Ok(done.providers),
            Err(failure) => Err(UpdateRollback {
                from_version: current.version,
                to_version: to,
                cause: Box::new(failure.cause),
                rollback: failure.rollback,
            }),
        }
    }

    /// Maps installed plugin `file_name`s to their saved manual-rollback version, if any.
    pub fn rollback_versions(&self) -> HashMap<String, i64> {
        self.rollback_store().list_versions()
    }

    /// Reverts an installed plugin back to its archived previous working version (`v8 -> v7`).
    /// If the archived version cannot load, the current version is put back.
    ///
    /// # Errors
    /// [`ServiceError::NotFound`] when it is not installed, [`ServiceError::NeedsReinstall`], a
    /// missing or damaged saved copy, or the saved version's load error.
    #[tracing::instrument(level = "debug", skip_all, fields(file = %file_name), err)]
    pub fn rollback_version(&self, file_name: &str) -> Result<InstalledExtension, ServiceError> {
        let _claim = self.claim(file_name)?;
        let current = self.prepare_change(file_name)?;
        let paths = PluginPaths::new(self.installer.extensions_dir(), file_name)?;
        let (saved, staged) = self.rollback_store().stage_copy(&paths)?;
        let next = InstalledExtension {
            trusted: current.trusted,
            installed_at_ms: current.installed_at_ms,
            ..saved
        };
        let plan = ChangePlan {
            kind: ChangeKind::Revert,
            label: current.internal_name.clone(),
            verdict: judge_installed(&self.policy, &next),
            next,
            previous: Some(current),
        };
        self.apply_change(plan, staged)
            .map(|done| done.record)
            .map_err(|failure| failure.cause)
    }

    /// The plugin's change, applied over the installed `existing` record when there is one: a
    /// reinstall keeps the previous version until the new one loads.
    pub(crate) fn install_plan(
        &self,
        record: InstalledExtension,
        listing: &PluginListing,
        verdict: Verdict,
    ) -> Result<ChangePlan, ServiceError> {
        let label = listing_label(listing).to_owned();
        let mut plan = ChangePlan {
            kind: ChangeKind::Install,
            label,
            previous: None,
            next: record,
            verdict: Some(verdict),
        };
        let file_name = plan.next.file_name.clone();
        let quarantined = matches!(
            self.reconcile(&file_name)?,
            extension_repo::RecoveryOutcome::Quarantined(_)
        );
        if let Some(existing) = self.recorded_if_any(&file_name)? {
            plan.next.installed_at_ms = existing.installed_at_ms;
            // A quarantined plugin has no version to keep: it is installed afresh over it.
            if !quarantined && existing.file_sha256.is_some() {
                plan.kind = ChangeKind::Reinstall;
                plan.previous = Some(existing);
            }
        }
        Ok(plan)
    }

    pub(crate) fn rollback_store(&self) -> RollbackStore {
        RollbackStore::with_disk(
            self.installer.extensions_dir().to_path_buf(),
            Arc::clone(self.installer.disk()),
        )
    }

    /// The record of `file_name` as it is now (another change may have run since the caller read
    /// it).
    pub(crate) fn recorded(&self, file_name: &str) -> Result<InstalledExtension, ServiceError> {
        self.recorded_if_any(file_name)?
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
        file_sha256: None,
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

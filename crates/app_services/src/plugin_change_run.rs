//! Installs and updates as the viewer asks for them (`docs/PLUGIN_UPDATES.md`).
//!
//! The plugin lists are read once per run of the app. A plugin whose author published a new build
//! since then is refused: its file is not the one the list in memory names. Then, and only then,
//! that repository's list is read again and the plugin tried once more with its entry there, which
//! goes through every rule again. The fingerprint check stays as strict as it is.

use std::collections::HashMap;
use std::slice;

use core_model::{FileDigest, InstalledExtension, ProviderInfo};
use extension_repo::{listed_digest, RepoError};

use crate::content_support::require_video;
use crate::plugin_index::IndexedRepository;
use crate::{
    plugin_update, ExtensionService, PluginHit, PluginUpdate, RepositoryService, ServiceError,
    UpdateRollback,
};

/// Why nothing was installed after a plugin's file was not the one the list names. The text is for
/// the viewer: fingerprints and addresses are only in the log.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum StaleListing {
    /// The list as it is now does not name the file either.
    #[error("the file in its repository does not match the list yet. Its author has probably just published a new version; try again in a few minutes")]
    NotMatchingYet,
    /// The list could not be read again.
    #[error("the file in its repository is not the one on the list, and the list could not be read again. Try again later")]
    Unreadable,
    /// The list no longer has the plugin.
    #[error("its repository no longer offers it")]
    Gone,
    /// The list no longer has a newer version (or marks the plugin as down).
    #[error("its repository no longer offers a newer version")]
    NotNewer,
    /// The list names another file than the one the viewer agreed to trust.
    #[error(
        "its author has published another file since the warning. The list is up to date now; press Install again"
    )]
    ChangedSinceWarning,
}

/// What an install came to.
#[derive(Debug)]
pub struct InstallAttempt {
    /// The entry it was tried with last: a newer one than asked for when the list was read again.
    pub hit: PluginHit,
    /// The providers the plugin offers, or why it was not installed.
    pub result: Result<Vec<ProviderInfo>, ServiceError>,
}

/// One press of Install, Update or Update all. A repository's list is read again at most once in
/// it, however many of its plugins need that.
pub struct PluginChangeRun<'a> {
    extensions: &'a ExtensionService,
    repositories: &'a RepositoryService,
    /// What the lists read again in this run hold, by repository; `None` for one that could not be
    /// read.
    read_again: HashMap<String, Option<IndexedRepository>>,
}

impl<'a> PluginChangeRun<'a> {
    /// A run that has not read any list again yet.
    pub fn new(extensions: &'a ExtensionService, repositories: &'a RepositoryService) -> Self {
        Self {
            extensions,
            repositories,
            read_again: HashMap::new(),
        }
    }

    /// Installs `hit` sandboxed.
    pub fn install(&mut self, hit: &PluginHit) -> InstallAttempt {
        let extensions = self.extensions;
        let attempt = |hit: PluginHit| InstallAttempt {
            result: extensions.install(&hit.plugin, &hit.repository_url),
            hit,
        };
        let first = attempt(hit.clone());
        let Some(refused) = first.result.as_ref().err().and_then(Mismatch::of) else {
            return first;
        };
        let (hit, result) = match self.other_file(hit, refused) {
            Ok(entry) => {
                let second = attempt(entry);
                (second.hit, second.result.map_err(in_plain_words))
            }
            Err(reason) => (first.hit, Err(reason)),
        };
        InstallAttempt { hit, result }
    }

    /// Installs `hit` as trusted, which the viewer agreed to after a warning about that very file.
    /// Another file is therefore never installed here: the list is read again and the viewer asked
    /// to press Install again.
    ///
    /// # Errors
    /// [`ServiceError::StaleListing`] in that case, else as [`ExtensionService::install_trusted`].
    pub fn install_trusted(&mut self, hit: &PluginHit) -> Result<Vec<ProviderInfo>, ServiceError> {
        self.extensions
            .install_trusted(&hit.plugin, &hit.repository_url)
            .map_err(|error| match Mismatch::of(&error) {
                Some(refused) => self
                    .other_file(hit, refused)
                    .err()
                    .unwrap_or_else(|| StaleListing::ChangedSinceWarning.into()),
                None => error,
            })
    }

    /// Updates `installed` to the version `hit` offers, or to the one its repository offers by now.
    /// Returns the version installed.
    ///
    /// # Errors
    /// As [`ExtensionService::update_checked`]; [`ServiceError::StaleListing`] when the file and
    /// the list do not fit together, or the list read again has nothing to update to.
    pub fn update(
        &mut self,
        installed: &InstalledExtension,
        hit: &PluginHit,
    ) -> Result<i64, UpdateRollback> {
        let untouched =
            |cause| UpdateRollback::untouched(installed.version, hit.plugin.version, cause);
        // Another plugin of this run had the list read again: `hit` may be out of date too.
        let is_read_again = matches!(self.read_again.get(&hit.repository_url), Some(Some(_)));
        let first = if is_read_again {
            self.newer_entry(installed, hit).map_err(untouched)?
        } else {
            hit.clone()
        };
        let failure = match self.extensions.update_checked(installed, &first) {
            Ok(_) => return Ok(first.plugin.version),
            Err(failure) => failure,
        };
        let Some(refused) = Mismatch::of(&failure.cause) else {
            return Err(failure);
        };
        self.read_list_again(&first, refused);
        let entry = self
            .newer_entry(installed, &first)
            .and_then(|entry| refused.other_than(entry))
            .map_err(untouched)?;
        match self.extensions.update_checked(installed, &entry) {
            Ok(_) => Ok(entry.plugin.version),
            Err(failure) => Err(UpdateRollback {
                cause: Box::new(in_plain_words(*failure.cause)),
                ..failure
            }),
        }
    }

    /// The entry the list has now for `hit`, whose file was `refused`, when it names another file.
    fn other_file(
        &mut self,
        hit: &PluginHit,
        refused: Mismatch,
    ) -> Result<PluginHit, ServiceError> {
        self.read_list_again(hit, refused);
        refused.other_than(self.entry_now(hit)?)
    }

    /// The entry the list has now for the plugin of `hit`, when it still updates `installed`.
    fn newer_entry(
        &self,
        installed: &InstalledExtension,
        hit: &PluginHit,
    ) -> Result<PluginHit, ServiceError> {
        let entry = self.entry_now(hit)?;
        // Read again: it may have been updated in another window since.
        let current = self.extensions.recorded(&installed.file_name)?;
        match plugin_update(&current, slice::from_ref(&entry)) {
            PluginUpdate::Outdated { hit, .. } => Ok(*hit),
            PluginUpdate::UpToDate | PluginUpdate::Unknown => Err(StaleListing::NotNewer.into()),
        }
    }

    /// The entry of `hit`'s plugin in the list read again in this run.
    fn entry_now(&self, hit: &PluginHit) -> Result<PluginHit, ServiceError> {
        let Some(Some(repository)) = self.read_again.get(&hit.repository_url) else {
            return Err(StaleListing::Unreadable.into());
        };
        let entry = repository.entry(&hit.plugin.internal_name).ok_or(
            // Missing from what could be read is not yet gone.
            if repository.is_complete {
                StaleListing::Gone
            } else {
                StaleListing::Unreadable
            },
        )?;
        require_video(
            &self.extensions.policy,
            &entry.repository_url,
            &entry.plugin,
        )?;
        Ok(entry)
    }

    /// Reads the list of `hit`'s repository again, unless this run already did.
    fn read_list_again(&mut self, hit: &PluginHit, refused: Mismatch) {
        let url = &hit.repository_url;
        if self.read_again.contains_key(url) {
            return;
        }
        let fresh = match self.repositories.read_again(url) {
            Ok(fresh) => {
                tracing::info!(
                    plugin = %hit.plugin.internal_name,
                    repository = %url,
                    listed = %refused.listed,
                    downloaded = %refused.downloaded,
                    is_complete = fresh.is_complete,
                    "a plugin's file is not the one on its list, so the list was read again"
                );
                Some(fresh)
            }
            Err(error) => {
                tracing::warn!(
                    plugin = %hit.plugin.internal_name,
                    repository = %url,
                    listed = %refused.listed,
                    downloaded = %refused.downloaded,
                    %error,
                    "a plugin's file is not the one on its list, and the list could not be read again"
                );
                None
            }
        };
        self.read_again.insert(url.clone(), fresh);
    }
}

/// A download that is not the file its listing names.
#[derive(Clone, Copy)]
struct Mismatch {
    listed: FileDigest,
    downloaded: FileDigest,
}

impl Mismatch {
    /// The mismatch `error` is about; `None` for every other failure.
    fn of(error: &ServiceError) -> Option<Self> {
        match error {
            ServiceError::Repo(RepoError::NotTheListedFile {
                listed, downloaded, ..
            }) => Some(Self {
                listed: *listed,
                downloaded: *downloaded,
            }),
            _ => None,
        }
    }

    /// `entry` when its fingerprint is another one, so that its file is worth downloading. One
    /// without a fingerprint is not: nothing would show that its file is the right one now.
    fn other_than(self, entry: PluginHit) -> Result<PluginHit, ServiceError> {
        match listed_digest(&entry.plugin) {
            Some(digest) if digest != self.listed => Ok(entry),
            _ => Err(StaleListing::NotMatchingYet.into()),
        }
    }
}

/// After the second try: a file that still is not the listed one is said without fingerprints.
fn in_plain_words(error: ServiceError) -> ServiceError {
    if Mismatch::of(&error).is_some() {
        StaleListing::NotMatchingYet.into()
    } else {
        error
    }
}

#[cfg(test)]
#[path = "plugin_change_run_tests.rs"]
mod tests;

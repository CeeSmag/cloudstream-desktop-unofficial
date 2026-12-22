//! One engine for every change to an installed plugin's file: install, update, revert and
//! reinstall (`docs/PLUGIN_UPDATES.md`, "Updating safely").
//!
//! Write-ahead intent journal, one commit point, crash-only recovery:
//!
//! 1. the new file is staged (`<file>.cs3.part`) and the journal written durably, naming both
//!    versions and their SHA-256 ([`Journaled`]);
//! 2. the running plugin is unloaded and the files swapped: old to `<file>.cs3.old`, new in place
//!    ([`Swapped`]);
//! 3. the new file's digest is checked and it is loaded and judged BEFORE anything is recorded
//!    ([`Verified`]);
//! 4. one SQLite upsert records the new version with its digest: the only point of no return
//!    ([`Committed`]);
//! 5. recovery finishes it (the old version archived for "Revert", leftovers and journal removed).
//!
//! Each step consumes the one before, so nothing can be committed unverified. Any failure, and a
//! change dropped unfinished, runs [`ExtensionService::reconcile`], which undoes everything SQLite
//! has not recorded; a crash leaves the journal and the next start does the same.

use content_policy::Verdict;
use core_model::{InstalledExtension, ProviderInfo};
use extension_api::GatewayError;
use extension_repo::{
    remove_journal, write_journal, ChangeJournal, ChangeKind, PluginPaths, RecordedFile,
    RecoveryOutcome, RepoError, StagedPlugin,
};

use crate::content_support::judge_installed;
use crate::extension_service::map_security_error;
use crate::plugin_recovery::change_word;
use crate::plugin_update_outcome::{validate_updated_providers, RollbackOutcome};
use crate::{ExtensionService, ServiceError};

/// What a change is meant to do.
pub(crate) struct ChangePlan {
    /// Install, update, revert or reinstall.
    pub(crate) kind: ChangeKind,
    /// The plugin's name for people (security notices).
    pub(crate) label: String,
    /// The record in place now, with its file's digest (`None` for an install).
    pub(crate) previous: Option<InstalledExtension>,
    /// The record to commit; its digest is the staged file's.
    pub(crate) next: InstalledExtension,
    /// The new version's content verdict; `None`: judged by its providers' types.
    pub(crate) verdict: Option<Verdict>,
}

/// A change that committed.
pub(crate) struct ChangeDone {
    /// The record now in SQLite.
    pub(crate) record: InstalledExtension,
    /// The providers the new version offers.
    pub(crate) providers: Vec<ProviderInfo>,
    /// Why the new version did not load, when the change is kept anyway (a fresh install that
    /// failed for a reason other than the sandbox stays installed, to load at the next start).
    pub(crate) load_error: Option<ServiceError>,
}

/// A change that did not commit, and where the previous version stands.
pub(crate) struct ChangeFailure {
    /// Why the change failed.
    pub(crate) cause: ServiceError,
    /// Where the previous version stands.
    pub(crate) rollback: RollbackOutcome,
}

impl ChangeFailure {
    fn untouched(cause: ServiceError) -> Self {
        Self {
            cause,
            rollback: RollbackOutcome::Restored,
        }
    }
}

impl ExtensionService {
    /// Runs `plan` with `staged` as the new file. The caller holds the plugin's claim and reconciled
    /// the plugin first (`prepare_change`).
    pub(crate) fn apply_change(
        &self,
        plan: ChangePlan,
        staged: StagedPlugin,
    ) -> Result<ChangeDone, ChangeFailure> {
        let journaled = self.journal_change(plan, staged)?;
        let swapped = journaled.swap()?;
        let verified = swapped.verify()?;
        let committed = verified.commit()?;
        Ok(committed.finish())
    }

    /// Step 1: writes the journal and hands the staged file over to it.
    fn journal_change(
        &self,
        plan: ChangePlan,
        staged: StagedPlugin,
    ) -> Result<Journaled<'_>, ChangeFailure> {
        let ChangePlan {
            kind,
            label,
            previous,
            next,
            verdict,
        } = plan;
        let paths = PluginPaths::new(self.installer.extensions_dir(), &next.file_name)
            .map_err(|error| ChangeFailure::untouched(error.into()))?;
        if staged.target() != paths.target() {
            let error =
                ServiceError::NotFound(format!("{label} is stored under another file name"));
            return Err(ChangeFailure::untouched(error));
        }
        let previous = previous
            .map(|record| recorded_file(&record, &label))
            .transpose()
            .map_err(ChangeFailure::untouched)?;
        let journal = ChangeJournal::new(kind, previous, RecordedFile::new(&next, staged.digest()));
        let disk = self.installer.disk();
        if let Err(error) = write_journal(disk.as_ref(), &paths, &journal) {
            // A journal half-written is harmless (it names nothing that changed); try to tidy.
            let _ = remove_journal(disk.as_ref(), &paths);
            return Err(ChangeFailure::untouched(error.into()));
        }
        staged.hand_over();
        Ok(Journaled(ChangeInProgress {
            previous_providers: self.providers_of(paths.file_name()).len(),
            service: self,
            paths,
            journal,
            label,
            verdict,
            settled: false,
        }))
    }

    /// The record of `file_name`, reconciled and fit to be changed.
    ///
    /// # Errors
    /// The reconcile error, [`ServiceError::NotFound`] when it is not installed, or
    /// [`ServiceError::NeedsReinstall`] when it is quarantined.
    pub(crate) fn prepare_change(
        &self,
        file_name: &str,
    ) -> Result<InstalledExtension, ServiceError> {
        if let RecoveryOutcome::Quarantined(reason) = self.reconcile(file_name)? {
            return Err(ServiceError::NeedsReinstall {
                plugin: file_name.to_owned(),
                reason: reason.to_string(),
            });
        }
        self.recorded(file_name)
    }
}

/// The previous version as the journal names it; its digest must be known.
fn recorded_file(record: &InstalledExtension, label: &str) -> Result<RecordedFile, ServiceError> {
    record
        .file_sha256
        .map(|digest| RecordedFile::new(record, digest))
        .ok_or_else(|| ServiceError::NeedsReinstall {
            plugin: label.to_owned(),
            reason: "the installed file's digest is not known".into(),
        })
}

/// A change between its journal and its end. Dropped unsettled (a path the steps did not
/// foresee), it is undone like any failure.
struct ChangeInProgress<'s> {
    service: &'s ExtensionService,
    paths: PluginPaths,
    journal: ChangeJournal,
    label: String,
    verdict: Option<Verdict>,
    previous_providers: usize,
    settled: bool,
}

/// Step 1 done: the journal is written and the new file staged.
#[must_use = "a change must be swapped, verified, committed and finished, or it is undone"]
struct Journaled<'s>(ChangeInProgress<'s>);

/// Step 2 done: the new file is in place, the old one is `<file>.cs3.old`.
#[must_use = "a change must be verified, committed and finished, or it is undone"]
struct Swapped<'s>(ChangeInProgress<'s>);

/// Step 3 done: the new file is the one staged and it loaded (or may stay unloaded).
#[must_use = "a change must be committed and finished, or it is undone"]
struct Verified<'s> {
    change: ChangeInProgress<'s>,
    done: ChangeDone,
}

/// Step 4 done: SQLite records the new version.
#[must_use = "a committed change must be finished"]
struct Committed<'s> {
    change: ChangeInProgress<'s>,
    done: ChangeDone,
}

impl<'s> Journaled<'s> {
    /// Unloads the running plugin (Windows keeps its file open) and swaps the files.
    fn swap(mut self) -> Result<Swapped<'s>, ChangeFailure> {
        let change = &mut self.0;
        if change.journal.previous.is_some() {
            change.unload();
        }
        match change.swap_files() {
            Ok(()) => Ok(Swapped(self.0)),
            Err(error) => Err(self.0.abort(error.into())),
        }
    }
}

impl<'s> Swapped<'s> {
    /// Checks the new file's digest, then loads and judges it.
    fn verify(mut self) -> Result<Verified<'s>, ChangeFailure> {
        let change = &mut self.0;
        if let Err(error) = change.check_next_digest() {
            return Err(self.0.abort(error));
        }
        let loaded = change
            .load_next()
            .and_then(|providers| change.check_provider_count(providers));
        let mut record = change.journal.next.record.clone();
        record.file_sha256 = Some(change.journal.next.digest);
        let done = match loaded {
            Ok(providers) => ChangeDone {
                record,
                providers,
                load_error: None,
            },
            Err(error) if change.keeps_despite(&error) => ChangeDone {
                record,
                providers: Vec::new(),
                load_error: Some(error),
            },
            Err(error) => return Err(self.0.abort(error)),
        };
        Ok(Verified {
            change: self.0,
            done,
        })
    }
}

impl<'s> Verified<'s> {
    /// The commit point: one SQLite upsert of the new record with its digest.
    fn commit(self) -> Result<Committed<'s>, ChangeFailure> {
        let Verified { mut change, done } = self;
        match change.service.installed.upsert(&done.record) {
            Ok(()) => Ok(Committed { change, done }),
            Err(error) => Err(change.abort(error.into())),
        }
    }
}

impl Committed<'_> {
    /// Finishes the change: archive the old version, remove leftovers and the journal. A failure
    /// here changes nothing the viewer sees: the next start finishes it.
    fn finish(self) -> ChangeDone {
        let Committed { mut change, done } = self;
        change.settled = true;
        let file_name = change.paths.file_name();
        let kind = change_word(change.journal.kind);
        let from = change.journal.previous.as_ref().map(|p| p.record.version);
        change.service.remember_loaded(file_name);
        match change.service.reconcile(file_name) {
            Ok(RecoveryOutcome::RolledForward { version, .. }) => {
                tracing::info!(extension = %file_name, change = kind, ?from, to = version, providers = done.providers.len(), "plugin change finished");
            }
            Ok(other) => {
                tracing::error!(extension = %file_name, change = kind, outcome = ?other, "a recorded plugin change did not finish as expected");
            }
            Err(error) => {
                tracing::warn!(extension = %file_name, change = kind, %error, "the plugin change is recorded; its leftovers are cleaned at the next start");
            }
        }
        done
    }
}

impl ChangeInProgress<'_> {
    fn unload(&self) {
        let file_name = self.paths.file_name();
        if let Err(error) = self.service.gateway.unload_extension(self.paths.target()) {
            tracing::warn!(extension = %file_name, %error, "the extension runtime did not unload the plugin before its files changed");
        }
        self.service.unregister(file_name);
    }

    fn swap_files(&self) -> Result<(), RepoError> {
        let disk = self.service.installer.disk();
        let target = self.paths.target();
        if target.is_file() {
            disk.rename_durably(target, &self.paths.backup())?;
        }
        disk.rename_durably(&self.paths.staged(), target)
    }

    fn check_next_digest(&self) -> Result<(), ServiceError> {
        let disk = self.service.installer.disk();
        let found = disk.digest_of(self.paths.target())?;
        if found == Some(self.journal.next.digest) {
            return Ok(());
        }
        Err(ServiceError::Repo(RepoError::Invalid {
            url: self.paths.target().display().to_string(),
            reason: "the installed file is not the one that was staged".into(),
        }))
    }

    fn load_next(&self) -> Result<Vec<ProviderInfo>, ServiceError> {
        let next = &self.journal.next.record;
        self.service
            .load_record(next, self.paths.target(), self.verdict.as_ref())
            .map_err(|error| map_security_error(error, &self.label, &next.file_name, next.trusted))
    }

    /// A new version that drops every provider the old one offered is not accepted.
    fn check_provider_count(
        &self,
        providers: Vec<ProviderInfo>,
    ) -> Result<Vec<ProviderInfo>, ServiceError> {
        if self.journal.previous.is_none() {
            return Ok(providers);
        }
        match validate_updated_providers(self.previous_providers, providers.len()) {
            Ok(()) => Ok(providers),
            Err(reason) => Err(ServiceError::Gateway(GatewayError::Unavailable(
                reason.to_owned(),
            ))),
        }
    }

    /// A fresh install stays when it fails to load for a reason other than the sandbox (as it
    /// always did: it loads at the next start); everything else is undone.
    fn keeps_despite(&self, error: &ServiceError) -> bool {
        self.journal.kind == ChangeKind::Install
            && !matches!(error, ServiceError::SecurityBlocked(_))
    }

    fn abort(&mut self, cause: ServiceError) -> ChangeFailure {
        self.settled = true;
        let rollback = self.undo();
        tracing::warn!(
            extension = %self.paths.file_name(),
            change = change_word(self.journal.kind),
            from = ?self.journal.previous.as_ref().map(|p| p.record.version),
            to = self.journal.next.record.version,
            error = %cause,
            ?rollback,
            "plugin change failed and was undone"
        );
        ChangeFailure { cause, rollback }
    }

    /// Undoes the change and reports where the previous version stands.
    fn undo(&self) -> RollbackOutcome {
        self.unload();
        match self.service.reconcile(self.paths.file_name()) {
            Err(error) => RollbackOutcome::RecoveryPending {
                reason: error.to_string(),
            },
            Ok(RecoveryOutcome::Quarantined(reason)) => RollbackOutcome::NeedsReinstall {
                reason: reason.to_string(),
            },
            Ok(_) if self.journal.previous.is_none() => RollbackOutcome::Restored,
            Ok(_) => self.reload_previous(),
        }
    }

    /// Loads the version SQLite records again and checks its file and providers.
    fn reload_previous(&self) -> RollbackOutcome {
        let not_loaded = |reason: String| RollbackOutcome::RestoredNotLoaded { reason };
        let record = match self.service.recorded(self.paths.file_name()) {
            Ok(record) => record,
            Err(error) => return not_loaded(error.to_string()),
        };
        let disk = self.service.installer.disk();
        match disk.digest_of(self.paths.target()) {
            Ok(found) if found.is_some() && found == record.file_sha256 => {}
            Ok(_) => {
                return RollbackOutcome::NeedsReinstall {
                    reason: "its file is not the one that was installed".into(),
                }
            }
            Err(error) => return not_loaded(error.to_string()),
        }
        let verdict = judge_installed(&self.service.policy, &record);
        match self
            .service
            .load_record(&record, self.paths.target(), verdict.as_ref())
        {
            Ok(providers) if providers.len() >= self.previous_providers => {
                self.service.remember_loaded(self.paths.file_name());
                RollbackOutcome::Restored
            }
            Ok(providers) => not_loaded(format!(
                "it offers {} of its {} providers",
                providers.len(),
                self.previous_providers
            )),
            Err(error) => not_loaded(error.to_string()),
        }
    }
}

impl Drop for ChangeInProgress<'_> {
    fn drop(&mut self) {
        if self.settled {
            return;
        }
        self.settled = true;
        let rollback = self.undo();
        tracing::error!(extension = %self.paths.file_name(), ?rollback, "a plugin change was left unfinished and was undone");
    }
}

#[cfg(test)]
#[path = "plugin_change_tests.rs"]
mod tests;

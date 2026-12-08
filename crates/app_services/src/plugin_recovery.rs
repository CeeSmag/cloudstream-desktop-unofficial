//! Crash-only recovery of plugin files (`docs/PLUGIN_UPDATES.md`, "Updating safely").
//!
//! [`ExtensionService::reconcile`] reads the facts of one plugin (its change journal, its SQLite
//! record, the SHA-256 of its files), lets the pure `extension_repo::plan_recovery` decide, and
//! runs the steps. The same routine undoes a failed change at once and finishes or undoes a change
//! a crash interrupted at the next start, so the rollback path is the recovery path. A plugin
//! whose file matches neither version is quarantined: it is not loaded until it is installed again.

use std::collections::{BTreeSet, HashMap};
use std::sync::PoisonError;

use core_model::InstalledExtension;
use extension_repo::{
    journaled_file_names, plan_recovery, read_disk_facts, remove_journal, run_recovery_steps,
    ChangeKind, PluginPaths, RecoveryFacts, RecoveryOutcome, RecoveryPlan, BACKUP_EXTENSION,
    STAGED_EXTENSION,
};

use crate::{ExtensionService, ServiceError};

/// A plugin whose files startup recovery changed, or that it keeps from loading.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveredChange {
    /// The installed file name.
    pub file_name: String,
    /// The plugin's name for people (its internal name, else the file name).
    pub plugin: String,
    /// What recovery did.
    pub notice: RecoveryNotice,
}

/// What startup recovery did to one plugin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecoveryNotice {
    /// A change that had been recorded was finished; `version` is in place.
    Finished {
        /// The kind of change ("update", "revert", "reinstall", "install").
        change: &'static str,
        /// The version now in place.
        version: i64,
    },
    /// A change that had not been recorded was undone.
    Undone {
        /// The kind of change; `None` for a leftover of an older app version.
        change: Option<&'static str>,
        /// The version in place again; `None` when an unfinished install was removed.
        version: Option<i64>,
    },
    /// The plugin is not loaded until it is installed again (why).
    NeedsReinstall {
        /// Why.
        reason: String,
    },
    /// Recovery could not run (why); the plugin is not loaded and recovery runs again at the next
    /// start.
    Failed {
        /// What failed.
        reason: String,
    },
}

impl RecoveredChange {
    /// One sentence for the viewer.
    pub fn message(&self) -> String {
        let plugin = &self.plugin;
        match &self.notice {
            RecoveryNotice::Finished { change, version } => {
                format!("Finished the interrupted {change} of {plugin} (v{version})")
            }
            RecoveryNotice::Undone {
                change,
                version: Some(version),
            } => {
                let change = change.unwrap_or("update");
                format!("Restored {plugin} v{version} after an interrupted {change}")
            }
            RecoveryNotice::Undone { version: None, .. } => {
                format!("Removed the unfinished install of {plugin}")
            }
            RecoveryNotice::NeedsReinstall { reason } => {
                format!("{plugin} needs reinstalling: {reason}")
            }
            RecoveryNotice::Failed { reason } => format!(
                "{plugin} was not loaded: an interrupted change could not be finished ({reason})"
            ),
        }
    }
}

impl ExtensionService {
    /// Brings the files of `file_name` in line with SQLite and returns where it stands. Run before
    /// every change, to undo a change that failed, and for every plugin at startup. The caller
    /// holds the plugin's claim.
    ///
    /// # Errors
    /// [`ServiceError`] when the facts cannot be read or a step fails; the journal is then kept,
    /// so running it again resumes.
    pub(crate) fn reconcile(&self, file_name: &str) -> Result<RecoveryOutcome, ServiceError> {
        let paths = PluginPaths::new(self.installer.extensions_dir(), file_name)?;
        let disk = self.installer.disk();
        let facts = read_disk_facts(disk.as_ref(), &paths)?;
        let recorded = self.recorded_if_any(file_name)?;
        let plan = plan_recovery(&RecoveryFacts {
            journal: &facts.journal,
            recorded: recorded.as_ref(),
            target: facts.target,
            backup: facts.backup,
            has_staged: facts.has_staged,
        });
        log_plan(file_name, &plan);
        run_recovery_steps(disk.as_ref(), &paths, &self.rollback_store(), &plan.steps)?;
        if let Some(digest) = &plan.record_digest {
            self.installed
                .set_file_digest_if_missing(file_name, digest)?;
        }
        self.note_quarantine(file_name, &plan.outcome);
        Ok(plan.outcome)
    }

    /// Reconciles every plugin that has a record, a journal or a leftover file, before plugins
    /// load at startup, each under its claim.
    pub(crate) fn recover_all(&self) -> Vec<RecoveredChange> {
        let records = self.installed.list().unwrap_or_else(|error| {
            tracing::error!(%error, "could not read the installed plugins before recovery");
            Vec::new()
        });
        let names: HashMap<String, String> = records
            .iter()
            .map(|record| (record.file_name.clone(), record.internal_name.clone()))
            .collect();
        self.files_to_reconcile(&records)
            .into_iter()
            .filter_map(|file_name| {
                let plugin = names
                    .get(&file_name)
                    .cloned()
                    .unwrap_or_else(|| file_name.clone());
                let notice = self.recover_one(&file_name)?;
                Some(RecoveredChange {
                    file_name,
                    plugin,
                    notice,
                })
            })
            .collect()
    }

    /// Removes the journal and leftovers of a plugin that is no longer recorded (uninstall).
    pub(crate) fn forget_change_files(&self, file_name: &str) -> Result<(), ServiceError> {
        let paths = PluginPaths::new(self.installer.extensions_dir(), file_name)?;
        remove_journal(self.installer.disk().as_ref(), &paths)?;
        self.reconcile(file_name).map(drop)
    }

    /// Installed file names kept from loading, with why (quarantined, or recovery failed).
    pub fn held_back_plugins(&self) -> HashMap<String, String> {
        self.held_back
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Whether `file_name` is kept from loading.
    pub(crate) fn is_held_back(&self, file_name: &str) -> bool {
        self.held_back
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains_key(file_name)
    }

    /// The record of `file_name`, if it has one.
    pub(crate) fn recorded_if_any(
        &self,
        file_name: &str,
    ) -> Result<Option<InstalledExtension>, ServiceError> {
        Ok(self
            .installed
            .list()?
            .into_iter()
            .find(|record| record.file_name == file_name))
    }

    fn recover_one(&self, file_name: &str) -> Option<RecoveryNotice> {
        // Under the claim: another window may be in the middle of changing this plugin.
        let recovered = self
            .claim(file_name)
            .and_then(|_claim| self.reconcile(file_name));
        match recovered {
            Ok(outcome) => notice_for(outcome),
            Err(error) => {
                tracing::error!(extension = %file_name, %error, "could not recover the plugin's files; it is not loaded");
                let reason = error.to_string();
                self.hold_back(file_name, reason.clone());
                Some(RecoveryNotice::Failed { reason })
            }
        }
    }

    fn files_to_reconcile(&self, records: &[InstalledExtension]) -> BTreeSet<String> {
        let dir = self.installer.extensions_dir();
        let disk = self.installer.disk();
        let mut names: BTreeSet<String> = records.iter().map(|r| r.file_name.clone()).collect();
        match journaled_file_names(disk.as_ref(), dir) {
            Ok(journaled) => names.extend(journaled),
            Err(error) => tracing::error!(%error, "could not list the plugin change journals"),
        }
        match disk.list_names(dir) {
            Ok(entries) => names.extend(entries.iter().filter_map(|name| leftover_of(name))),
            Err(error) => tracing::error!(%error, "could not list the plugin folder"),
        }
        names
    }

    fn note_quarantine(&self, file_name: &str, outcome: &RecoveryOutcome) {
        match outcome {
            RecoveryOutcome::Quarantined(reason) => self.hold_back(file_name, reason.to_string()),
            _ => {
                self.held_back
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .remove(file_name);
            }
        }
    }

    fn hold_back(&self, file_name: &str, reason: String) {
        self.held_back
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(file_name.to_owned(), reason);
    }
}

/// The word for a kind of change, in notices and logs.
pub(crate) fn change_word(kind: ChangeKind) -> &'static str {
    match kind {
        ChangeKind::Install => "install",
        ChangeKind::Update => "update",
        ChangeKind::Revert => "revert",
        ChangeKind::Reinstall => "reinstall",
    }
}

/// `<stem>.cs3` for a `<stem>.cs3.old` or `<stem>.cs3.part` leftover.
fn leftover_of(name: &str) -> Option<String> {
    [BACKUP_EXTENSION, STAGED_EXTENSION]
        .iter()
        .find_map(|extension| name.strip_suffix(&format!(".{extension}")))
        .map(|stem| format!("{stem}.cs3"))
}

fn notice_for(outcome: RecoveryOutcome) -> Option<RecoveryNotice> {
    match outcome {
        RecoveryOutcome::Consistent | RecoveryOutcome::NotInstalled => None,
        RecoveryOutcome::RolledBack { kind, version } => Some(RecoveryNotice::Undone {
            change: kind.map(change_word),
            version,
        }),
        RecoveryOutcome::RolledForward { kind, version } => Some(RecoveryNotice::Finished {
            change: change_word(kind),
            version,
        }),
        RecoveryOutcome::Quarantined(reason) => Some(RecoveryNotice::NeedsReinstall {
            reason: reason.to_string(),
        }),
    }
}

fn log_plan(file_name: &str, plan: &RecoveryPlan) {
    let steps = plan.steps.len();
    match &plan.outcome {
        RecoveryOutcome::Quarantined(reason) => {
            tracing::error!(extension = %file_name, %reason, "plugin quarantined: not loaded until it is installed again");
        }
        RecoveryOutcome::RolledBack { kind, version } => {
            tracing::warn!(extension = %file_name, change = kind.map_or("older app", change_word), ?version, steps, "undoing an unfinished plugin change");
        }
        RecoveryOutcome::RolledForward { kind, version } => {
            tracing::info!(extension = %file_name, change = change_word(*kind), version, steps, "finishing a recorded plugin change");
        }
        RecoveryOutcome::Consistent | RecoveryOutcome::NotInstalled if steps > 0 => {
            tracing::info!(extension = %file_name, steps, "removing leftover plugin files");
        }
        RecoveryOutcome::Consistent | RecoveryOutcome::NotInstalled => {}
    }
    if plan.record_digest.is_some() {
        tracing::info!(extension = %file_name, "recording the installed file's SHA-256 for the first time");
    }
}

#[cfg(test)]
#[path = "plugin_recovery_tests.rs"]
mod tests;

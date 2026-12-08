//! Decides, from facts only, how to bring one plugin's files back in line with SQLite.
//!
//! SQLite is the single commit point of a change: once it records the new version's digest the
//! change is finished (roll forward); until then it never happened (roll back). Files are judged
//! by their SHA-256, never by their names. The same decision serves a failure during a change and
//! a crash found at the next start, so the rollback path is the recovery path. Pure: no I/O.

use std::fmt;

use core_model::{FileDigest, InstalledExtension};

use crate::change_journal::{ChangeJournal, ChangeKind, JournalRead, RecordedFile};

/// What is on disk and in SQLite for one plugin file.
#[derive(Debug, Clone, Copy)]
pub struct RecoveryFacts<'a> {
    /// Its change journal.
    pub journal: &'a JournalRead,
    /// Its SQLite record, if it has one.
    pub recorded: Option<&'a InstalledExtension>,
    /// The SHA-256 of the installed file, if it exists.
    pub target: Option<FileDigest>,
    /// The SHA-256 of `<file>.cs3.old`, if it exists.
    pub backup: Option<FileDigest>,
    /// Whether `<file>.cs3.part` exists.
    pub has_staged: bool,
}

/// One file step of a recovery, run in order; the journal is always removed last.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecoveryStep {
    /// Put `<file>.cs3.old` back as the installed file.
    RestoreBackup,
    /// Move `<file>.cs3.old` into the "Revert" archive with this record (metadata first).
    ArchiveBackup(Box<RecordedFile>),
    /// Delete `<file>.cs3.old`.
    RemoveBackup,
    /// Delete the installed file (an install that never committed).
    RemoveTarget,
    /// Delete `<file>.cs3.part`.
    RemoveStaged,
    /// Delete the "Revert" archive entry (a revert that committed used it up).
    ForgetArchive,
    /// Delete the journal.
    RemoveJournal,
}

/// Why a plugin is not loaded until it is installed again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuarantineReason {
    /// SQLite records a plugin whose file is missing.
    MissingFile,
    /// The file on disk is not the one SQLite records.
    DigestMismatch {
        /// What SQLite records.
        recorded: FileDigest,
        /// What is on disk.
        found: FileDigest,
    },
    /// A change was interrupted and the version SQLite records is no longer on disk.
    PreviousVersionLost,
    /// A change was interrupted and SQLite records neither of its versions.
    RecordMatchesNeitherVersion,
}

impl fmt::Display for QuarantineReason {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingFile => formatter.write_str("its file is missing"),
            Self::DigestMismatch { .. } => {
                formatter.write_str("its file is not the one that was installed")
            }
            Self::PreviousVersionLost => {
                formatter.write_str("an interrupted change lost the installed version")
            }
            Self::RecordMatchesNeitherVersion => formatter
                .write_str("an interrupted change left a record that matches neither version"),
        }
    }
}

/// Where the plugin stands once the steps ran.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecoveryOutcome {
    /// Nothing was pending; the file matches SQLite (leftovers, if any, are removed).
    Consistent,
    /// No record and no pending change: only leftovers were removed.
    NotInstalled,
    /// A change that had not committed was undone: back to `version` (`None`: an install undone).
    RolledBack {
        /// The kind of change undone (`None`: a leftover from an older app version).
        kind: Option<ChangeKind>,
        /// The version in place again.
        version: Option<i64>,
    },
    /// A committed change was finished.
    RolledForward {
        /// The kind of change finished.
        kind: ChangeKind,
        /// The version now in place.
        version: i64,
    },
    /// Nothing is touched and the plugin must not run until it is installed again.
    Quarantined(QuarantineReason),
}

/// The steps to run and where they leave the plugin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveryPlan {
    /// File steps, in order.
    pub steps: Vec<RecoveryStep>,
    /// Where the plugin stands afterwards.
    pub outcome: RecoveryOutcome,
    /// A digest SQLite should record once the steps ran (a row from before digests existed).
    pub record_digest: Option<FileDigest>,
}

impl RecoveryPlan {
    fn new(steps: Vec<RecoveryStep>, outcome: RecoveryOutcome) -> Self {
        Self {
            steps,
            outcome,
            record_digest: None,
        }
    }

    fn quarantine(reason: QuarantineReason) -> Self {
        Self::new(Vec::new(), RecoveryOutcome::Quarantined(reason))
    }
}

/// Decides how to bring one plugin's files back in line with SQLite.
pub fn plan_recovery(facts: &RecoveryFacts<'_>) -> RecoveryPlan {
    match facts.journal {
        JournalRead::Found(journal) => plan_with_journal(journal, facts),
        JournalRead::Missing => plan_without_journal(facts),
        JournalRead::Unreadable(_) => {
            let mut plan = plan_without_journal(facts);
            if !matches!(plan.outcome, RecoveryOutcome::Quarantined(_)) {
                plan.steps.push(RecoveryStep::RemoveJournal);
            }
            plan
        }
    }
}

fn plan_with_journal(journal: &ChangeJournal, facts: &RecoveryFacts<'_>) -> RecoveryPlan {
    let recorded_digest = facts.recorded.map(|record| record.file_sha256);
    let previous_digest = journal.previous.as_ref().map(|previous| previous.digest);
    match recorded_digest {
        Some(Some(digest)) if digest == journal.next.digest => roll_forward(journal, facts),
        Some(Some(digest)) if Some(digest) == previous_digest => roll_back(journal, facts),
        None if journal.previous.is_none() => undo_install(journal, facts),
        _ => RecoveryPlan::quarantine(QuarantineReason::RecordMatchesNeitherVersion),
    }
}

/// SQLite committed the new version: finish the change.
fn roll_forward(journal: &ChangeJournal, facts: &RecoveryFacts<'_>) -> RecoveryPlan {
    let next = journal.next.digest;
    let Some(target) = facts.target else {
        return RecoveryPlan::quarantine(QuarantineReason::MissingFile);
    };
    if target != next {
        return RecoveryPlan::quarantine(QuarantineReason::DigestMismatch {
            recorded: next,
            found: target,
        });
    }
    let mut steps = backup_steps_after_commit(journal, facts.backup);
    if journal.kind == ChangeKind::Revert {
        steps.push(RecoveryStep::ForgetArchive);
    }
    finish(&mut steps, facts.has_staged);
    RecoveryPlan::new(
        steps,
        RecoveryOutcome::RolledForward {
            kind: journal.kind,
            version: journal.next.record.version,
        },
    )
}

/// After a commit, the replaced version is kept for "Revert" when it is the one the journal names
/// and the change was an update or reinstall; otherwise it is deleted.
fn backup_steps_after_commit(
    journal: &ChangeJournal,
    backup: Option<FileDigest>,
) -> Vec<RecoveryStep> {
    let Some(backup) = backup else {
        return Vec::new();
    };
    let keeps_previous = matches!(journal.kind, ChangeKind::Update | ChangeKind::Reinstall);
    match &journal.previous {
        Some(previous) if keeps_previous && previous.digest == backup => {
            vec![RecoveryStep::ArchiveBackup(Box::new(previous.clone()))]
        }
        _ => vec![RecoveryStep::RemoveBackup],
    }
}

/// SQLite still records the previous version: undo the change.
fn roll_back(journal: &ChangeJournal, facts: &RecoveryFacts<'_>) -> RecoveryPlan {
    let Some(previous) = &journal.previous else {
        return RecoveryPlan::quarantine(QuarantineReason::RecordMatchesNeitherVersion);
    };
    let mut steps = if facts.target == Some(previous.digest) {
        facts
            .backup
            .map(|_| RecoveryStep::RemoveBackup)
            .into_iter()
            .collect()
    } else if facts.backup == Some(previous.digest) {
        vec![RecoveryStep::RestoreBackup]
    } else {
        return RecoveryPlan::quarantine(QuarantineReason::PreviousVersionLost);
    };
    finish(&mut steps, facts.has_staged);
    RecoveryPlan::new(
        steps,
        RecoveryOutcome::RolledBack {
            kind: Some(journal.kind),
            version: Some(previous.record.version),
        },
    )
}

/// An install SQLite never recorded: remove what it put down.
fn undo_install(journal: &ChangeJournal, facts: &RecoveryFacts<'_>) -> RecoveryPlan {
    let mut steps = Vec::new();
    if facts.target == Some(journal.next.digest) {
        steps.push(RecoveryStep::RemoveTarget);
    }
    if facts.backup.is_some() {
        steps.push(RecoveryStep::RemoveBackup);
    }
    finish(&mut steps, facts.has_staged);
    RecoveryPlan::new(
        steps,
        RecoveryOutcome::RolledBack {
            kind: Some(ChangeKind::Install),
            version: None,
        },
    )
}

fn finish(steps: &mut Vec<RecoveryStep>, has_staged: bool) {
    if has_staged {
        steps.push(RecoveryStep::RemoveStaged);
    }
    steps.push(RecoveryStep::RemoveJournal);
}

/// No usable journal: the file must be the one SQLite records.
fn plan_without_journal(facts: &RecoveryFacts<'_>) -> RecoveryPlan {
    let Some(recorded) = facts.recorded else {
        return leftovers_only(facts, RecoveryOutcome::NotInstalled);
    };
    match recorded.file_sha256 {
        Some(digest) => check_recorded_digest(recorded, digest, facts),
        None => first_digest(recorded, facts),
    }
}

fn check_recorded_digest(
    recorded: &InstalledExtension,
    digest: FileDigest,
    facts: &RecoveryFacts<'_>,
) -> RecoveryPlan {
    if facts.target == Some(digest) {
        return leftovers_only(facts, RecoveryOutcome::Consistent);
    }
    if facts.backup == Some(digest) {
        let mut steps = vec![RecoveryStep::RestoreBackup];
        steps.extend(facts.has_staged.then_some(RecoveryStep::RemoveStaged));
        return RecoveryPlan::new(
            steps,
            RecoveryOutcome::RolledBack {
                kind: None,
                version: Some(recorded.version),
            },
        );
    }
    match facts.target {
        None => RecoveryPlan::quarantine(QuarantineReason::MissingFile),
        Some(found) => RecoveryPlan::quarantine(QuarantineReason::DigestMismatch {
            recorded: digest,
            found,
        }),
    }
}

/// A row from before digests were recorded. A `.cs3.old` left by an older app version is put back
/// as that version did; then whatever file is installed is recorded, once.
fn first_digest(recorded: &InstalledExtension, facts: &RecoveryFacts<'_>) -> RecoveryPlan {
    if let Some(backup) = facts.backup {
        let mut steps = vec![RecoveryStep::RestoreBackup];
        steps.extend(facts.has_staged.then_some(RecoveryStep::RemoveStaged));
        let mut plan = RecoveryPlan::new(
            steps,
            RecoveryOutcome::RolledBack {
                kind: None,
                version: Some(recorded.version),
            },
        );
        plan.record_digest = Some(backup);
        return plan;
    }
    let Some(target) = facts.target else {
        return RecoveryPlan::quarantine(QuarantineReason::MissingFile);
    };
    let mut plan = leftovers_only(facts, RecoveryOutcome::Consistent);
    plan.record_digest = Some(target);
    plan
}

fn leftovers_only(facts: &RecoveryFacts<'_>, outcome: RecoveryOutcome) -> RecoveryPlan {
    let mut steps = Vec::new();
    if facts.backup.is_some() {
        steps.push(RecoveryStep::RemoveBackup);
    }
    if facts.has_staged {
        steps.push(RecoveryStep::RemoveStaged);
    }
    RecoveryPlan::new(steps, outcome)
}

#[cfg(test)]
#[path = "recovery_plan_tests.rs"]
mod tests;

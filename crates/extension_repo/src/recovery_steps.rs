//! Reads one plugin's files for [`crate::plan_recovery`] and runs the steps it chose.
//!
//! Every step is idempotent and the journal is removed last, so a run cut short (an error, a
//! crash) is simply planned and run again from the files as they are.

use core_model::FileDigest;

use crate::change_journal::{read_journal, remove_journal, JournalRead};
use crate::plugin_disk::PluginDisk;
use crate::plugin_paths::PluginPaths;
use crate::recovery_plan::RecoveryStep;
use crate::{RepoError, RollbackStore};

/// What is on disk for one plugin file: everything [`crate::RecoveryFacts`] needs except the
/// SQLite record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiskFacts {
    /// Its change journal.
    pub journal: JournalRead,
    /// The SHA-256 of the installed file, if it exists.
    pub target: Option<FileDigest>,
    /// The SHA-256 of `<file>.cs3.old`, if it exists.
    pub backup: Option<FileDigest>,
    /// Whether `<file>.cs3.part` exists.
    pub has_staged: bool,
}

/// Reads the journal and hashes the installed file and its backup.
///
/// # Errors
/// [`RepoError::Disk`] when a file exists and cannot be read.
pub fn read_disk_facts(disk: &dyn PluginDisk, paths: &PluginPaths) -> Result<DiskFacts, RepoError> {
    Ok(DiskFacts {
        journal: read_journal(disk, paths)?,
        target: disk.digest_of(paths.target())?,
        backup: disk.digest_of(&paths.backup())?,
        has_staged: paths.staged().is_file(),
    })
}

/// Runs `steps` in order, stopping at the first that fails.
///
/// # Errors
/// The failing step's [`RepoError`]; the journal is still there, so the next recovery resumes.
pub fn run_recovery_steps(
    disk: &dyn PluginDisk,
    paths: &PluginPaths,
    archive: &RollbackStore,
    steps: &[RecoveryStep],
) -> Result<(), RepoError> {
    for step in steps {
        run_step(disk, paths, archive, step)?;
    }
    Ok(())
}

fn run_step(
    disk: &dyn PluginDisk,
    paths: &PluginPaths,
    archive: &RollbackStore,
    step: &RecoveryStep,
) -> Result<(), RepoError> {
    match step {
        RecoveryStep::RestoreBackup => disk.rename_durably(&paths.backup(), paths.target()),
        RecoveryStep::ArchiveBackup(previous) => {
            archive.archive_backup(&paths.backup(), &previous.record)
        }
        RecoveryStep::RemoveBackup => disk.remove_durably(&paths.backup()),
        RecoveryStep::RemoveTarget => disk.remove_durably(paths.target()),
        RecoveryStep::RemoveStaged => disk.remove_durably(&paths.staged()),
        RecoveryStep::ForgetArchive => archive.forget(paths.file_name()),
        RecoveryStep::RemoveJournal => remove_journal(disk, paths),
    }
}

#[cfg(test)]
#[path = "recovery_steps_tests.rs"]
mod tests;

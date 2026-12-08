//! The write-ahead record of one plugin change (`.journal/<file>.cs3.json`).
//!
//! It is written, durably, before the change touches the installed file, and removed only after
//! the files agree with SQLite again. It names both versions and their SHA-256, so recovery after
//! a crash decides from facts which version stays (see [`crate::plan_recovery`]).

use core_model::{FileDigest, InstalledExtension};
use serde::{Deserialize, Serialize};

use crate::plugin_disk::PluginDisk;
use crate::plugin_paths::{file_name_of_journal, PluginPaths};
use crate::safe_file_name::validate_installed_file_name;
use crate::RepoError;

/// The journal format this app writes and reads.
pub const JOURNAL_SCHEMA: u32 = 1;

/// Largest journal read: two records and two digests are far below this.
pub const MAX_JOURNAL_BYTES: u64 = 64 * 1024;

/// What kind of change a journal records.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ChangeKind {
    /// A plugin that was not installed is installed.
    Install,
    /// An installed plugin is replaced by a newer version from its repository.
    Update,
    /// An installed plugin goes back to the version saved for "Revert".
    Revert,
    /// An installed plugin is installed again over itself (same or another version).
    Reinstall,
}

/// One version of a plugin: its record as SQLite holds it and the SHA-256 of its file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordedFile {
    /// The record (its `file_sha256` equals `digest`).
    pub record: InstalledExtension,
    /// The SHA-256 of the file.
    pub digest: FileDigest,
}

impl RecordedFile {
    /// `record` with `digest` written into it, so the two can never disagree.
    pub fn new(record: &InstalledExtension, digest: FileDigest) -> Self {
        Self {
            record: InstalledExtension {
                file_sha256: Some(digest),
                ..record.clone()
            },
            digest,
        }
    }
}

/// The write-ahead record of one change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangeJournal {
    schema: u32,
    /// What the change does.
    pub kind: ChangeKind,
    /// The version being replaced; `None` for an install.
    pub previous: Option<RecordedFile>,
    /// The version being put in place.
    pub next: RecordedFile,
}

impl ChangeJournal {
    /// A journal of the current schema.
    pub fn new(kind: ChangeKind, previous: Option<RecordedFile>, next: RecordedFile) -> Self {
        Self {
            schema: JOURNAL_SCHEMA,
            kind,
            previous,
            next,
        }
    }

    /// Why this journal cannot be trusted for `file_name`, if it cannot.
    fn problem_for(&self, file_name: &str) -> Option<&'static str> {
        if self.schema != JOURNAL_SCHEMA {
            return Some("written by another version of the app");
        }
        let versions = std::iter::once(&self.next).chain(self.previous.as_ref());
        for version in versions {
            if version.record.file_name != file_name {
                return Some("names another plugin file");
            }
            if version.record.file_sha256 != Some(version.digest) {
                return Some("its record and digest disagree");
            }
        }
        (self.previous.is_none() != (self.kind == ChangeKind::Install))
            .then_some("its kind and versions disagree")
    }
}

/// What reading a plugin's journal found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JournalRead {
    /// No change is pending.
    Missing,
    /// A change is pending.
    Found(Box<ChangeJournal>),
    /// A journal exists but cannot be used (damaged, or from another format); the reason.
    Unreadable(String),
}

/// Writes `journal` durably for the plugin at `paths`.
///
/// # Errors
/// [`RepoError::Disk`] when it cannot be written; then no change may start.
pub fn write_journal(
    disk: &dyn PluginDisk,
    paths: &PluginPaths,
    journal: &ChangeJournal,
) -> Result<(), RepoError> {
    let text = serde_json::to_vec_pretty(journal).map_err(|error| RepoError::Invalid {
        url: paths.journal().display().to_string(),
        reason: error.to_string(),
    })?;
    disk.create_dir_all(&paths.journal_dir())?;
    disk.write_durably(&paths.journal(), &text)
}

/// Reads the journal of the plugin at `paths`.
///
/// # Errors
/// [`RepoError::Disk`] when the file exists and cannot be read (a damaged one is
/// [`JournalRead::Unreadable`], not an error).
pub fn read_journal(disk: &dyn PluginDisk, paths: &PluginPaths) -> Result<JournalRead, RepoError> {
    let bytes = match disk.read_bounded(&paths.journal(), MAX_JOURNAL_BYTES) {
        Ok(Some(bytes)) => bytes,
        Ok(None) => return Ok(JournalRead::Missing),
        Err(RepoError::Disk { source, .. }) if source.kind() == std::io::ErrorKind::InvalidData => {
            return Ok(JournalRead::Unreadable(source.to_string()));
        }
        Err(error) => return Err(error),
    };
    let journal: ChangeJournal = match serde_json::from_slice(&bytes) {
        Ok(journal) => journal,
        Err(error) => return Ok(JournalRead::Unreadable(error.to_string())),
    };
    Ok(match journal.problem_for(paths.file_name()) {
        Some(problem) => JournalRead::Unreadable(problem.to_owned()),
        None => JournalRead::Found(Box::new(journal)),
    })
}

/// Removes the journal of the plugin at `paths`; the last step of finishing or undoing a change.
///
/// # Errors
/// [`RepoError::Disk`] when it exists and cannot be removed.
pub fn remove_journal(disk: &dyn PluginDisk, paths: &PluginPaths) -> Result<(), RepoError> {
    disk.remove_durably(&paths.journal())
}

/// The installed file names that have a journal in `extensions_dir` (safe names only).
///
/// # Errors
/// [`RepoError::Disk`] when the journal folder exists and cannot be listed.
pub fn journaled_file_names(
    disk: &dyn PluginDisk,
    extensions_dir: &std::path::Path,
) -> Result<Vec<String>, RepoError> {
    let dir = extensions_dir.join(crate::plugin_paths::JOURNAL_DIR);
    Ok(disk
        .list_names(&dir)?
        .iter()
        .filter_map(|name| file_name_of_journal(name))
        .filter(|name| validate_installed_file_name(name).is_ok())
        .map(str::to_owned)
        .collect())
}

#[cfg(test)]
#[path = "change_journal_tests.rs"]
mod tests;

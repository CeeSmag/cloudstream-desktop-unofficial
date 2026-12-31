//! Reads extension repositories and downloads plugin files.
#![forbid(unsafe_code)]

mod change_journal;
mod extension_installer;
#[cfg(any(test, feature = "test-support"))]
mod faulty_disk;
mod http_fetcher;
mod http_probe;
mod plugin_disk;
mod plugin_download_guard;
mod plugin_paths;
mod plugin_replacement;
mod published_digest;
mod recovery_plan;
mod recovery_steps;
mod repo_error;
mod repository_client;
mod repository_manifest;
mod rollback_store;
mod safe_file_name;

pub use change_journal::{
    journaled_file_names, read_journal, remove_journal, write_journal, ChangeJournal, ChangeKind,
    JournalRead, RecordedFile, JOURNAL_SCHEMA, MAX_JOURNAL_BYTES,
};
pub use extension_installer::ExtensionInstaller;
#[cfg(any(test, feature = "test-support"))]
pub use faulty_disk::{DiskFault, FaultyDisk};
pub use http_fetcher::{HttpFetcher, UreqFetcher};
pub use http_probe::{
    names_byte_ranges, HttpProbe, ProbeResponse, RangeAnswer, UreqProbe, PROBE_BYTES,
};
pub use plugin_disk::{digest_of_bytes, PluginDisk, RealDisk, MAX_PLUGIN_FILE_BYTES};
pub use plugin_paths::{PluginPaths, BACKUP_EXTENSION, JOURNAL_DIR, STAGED_EXTENSION};
pub use plugin_replacement::StagedPlugin;
pub use published_digest::listed_digest;
pub use recovery_plan::{
    plan_recovery, QuarantineReason, RecoveryFacts, RecoveryOutcome, RecoveryPlan, RecoveryStep,
};
pub use recovery_steps::{read_disk_facts, run_recovery_steps, DiskFacts};
pub use repo_error::RepoError;
pub use repository_client::{OfferedPlugins, RepositoryClient};
pub use repository_manifest::RepositoryManifest;
pub use rollback_store::RollbackStore;
pub use safe_file_name::{plugin_file_name, plugin_path_in};

//! Reads extension repositories and downloads plugin files.
#![forbid(unsafe_code)]

mod extension_installer;
mod http_fetcher;
mod http_probe;
mod plugin_download_guard;
mod plugin_replacement;
mod published_digest;
mod repo_error;
mod repository_client;
mod repository_manifest;
mod rollback_store;
mod safe_file_name;

pub use extension_installer::ExtensionInstaller;
pub use http_fetcher::{HttpFetcher, UreqFetcher};
pub use http_probe::{names_byte_ranges, HttpProbe, ProbeResponse, RangeAnswer, UreqProbe};
pub use plugin_replacement::{
    recover_interrupted_backups, PluginBackup, RecoveredBackup, StagedPlugin, BACKUP_EXTENSION,
};
pub use repo_error::RepoError;
pub use repository_client::RepositoryClient;
pub use repository_manifest::RepositoryManifest;
pub use rollback_store::RollbackStore;
pub use safe_file_name::{plugin_file_name, plugin_path_in};

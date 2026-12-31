use std::path::PathBuf;

use core_model::FileDigest;

/// Why a repository or download operation failed.
#[derive(Debug, thiserror::Error)]
pub enum RepoError {
    /// An HTTP request failed or returned an error status.
    #[error("cannot download {url}: {reason}")]
    Download {
        /// URL that failed.
        url: String,
        /// Short reason.
        reason: String,
    },
    /// A repository file was not valid JSON of the expected shape.
    #[error("invalid repository data from {url}: {reason}")]
    Invalid {
        /// URL the data came from.
        url: String,
        /// What was wrong.
        reason: String,
    },
    /// A plugin file could not be written or removed.
    #[error("cannot write {path}: {source}")]
    Disk {
        /// Path that failed.
        path: PathBuf,
        /// Underlying I/O failure.
        source: std::io::Error,
    },
    /// The plugin's internal name cannot be turned into a safe file name.
    #[error("unsafe plugin name '{0}'")]
    UnsafeName(String),
    /// The download URL or payload failed an install security check.
    #[error("rejected plugin download from {url}: {reason}")]
    Rejected {
        /// URL that was refused (download URL, or repository URL when the repo itself is invalid).
        url: String,
        /// Short reason.
        reason: String,
    },
    /// The downloaded file is not the one the listing names: its SHA-256 is another one. The list
    /// may be older than the file (its author published a new version since it was read).
    #[error("rejected plugin download from {url}: downloaded file's SHA-256 {downloaded} differs from the listing's {listed}")]
    NotTheListedFile {
        /// Download URL.
        url: String,
        /// The SHA-256 the listing publishes.
        listed: FileDigest,
        /// The SHA-256 of what was downloaded.
        downloaded: FileDigest,
    },
}

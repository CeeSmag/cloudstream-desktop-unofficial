//! Durable file operations for plugin changes, behind a trait so tests can break any one of them.
//!
//! "Durable" means the change survives a power cut once the call returns: data is flushed before
//! a rename makes it visible, and on Unix the folder is flushed after a rename or removal so the
//! new name itself is on disk. Windows offers no way to flush a folder through the standard
//! library; there the file data is flushed and NTFS's own metadata journal keeps renames.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use core_model::{FileDigest, FILE_DIGEST_BYTES};
use sha2::{Digest, Sha256};

use crate::plugin_replacement::{remove_if_present, rename_retrying};
use crate::RepoError;

/// Largest plugin file read for a digest or a copy: the same cap as a download.
pub const MAX_PLUGIN_FILE_BYTES: u64 = 64 * 1024 * 1024;

/// Suffix of the temporary file [`PluginDisk::write_durably`] writes before renaming it.
const WRITE_TEMP_SUFFIX: &str = "tmp";

/// Bytes read per step while hashing a file.
const DIGEST_READ_CHUNK: usize = 64 * 1024;

/// The file operations a plugin change makes. Every mutating call is durable when it returns.
pub trait PluginDisk: Send + Sync {
    /// Writes `bytes` to `path` through a flushed temporary file and a rename, so `path` holds
    /// either its old content or all of `bytes`.
    ///
    /// # Errors
    /// [`RepoError::Disk`] when any step fails; the temporary file is removed.
    fn write_durably(&self, path: &Path, bytes: &[u8]) -> Result<(), RepoError>;

    /// Renames `from` to `to`, replacing `to`, and flushes the folders involved.
    ///
    /// # Errors
    /// [`RepoError::Disk`] when the rename fails (after the Windows file-lock retries).
    fn rename_durably(&self, from: &Path, to: &Path) -> Result<(), RepoError>;

    /// Removes `path`; a missing file counts as removed.
    ///
    /// # Errors
    /// [`RepoError::Disk`] when the file exists and cannot be removed.
    fn remove_durably(&self, path: &Path) -> Result<(), RepoError>;

    /// Creates `path` and its parents.
    ///
    /// # Errors
    /// [`RepoError::Disk`] when the folder cannot be created.
    fn create_dir_all(&self, path: &Path) -> Result<(), RepoError>;

    /// Reads `path` whole, refusing more than `limit` bytes; `None` when it does not exist.
    ///
    /// # Errors
    /// [`RepoError::Disk`] when it cannot be read or is larger than `limit`.
    fn read_bounded(&self, path: &Path, limit: u64) -> Result<Option<Vec<u8>>, RepoError>;

    /// The SHA-256 of `path`, read in steps (at most [`MAX_PLUGIN_FILE_BYTES`]); `None` when it
    /// does not exist.
    ///
    /// # Errors
    /// [`RepoError::Disk`] when it cannot be read or is too large.
    fn digest_of(&self, path: &Path) -> Result<Option<FileDigest>, RepoError>;

    /// Names of the entries in `dir`; an empty list when `dir` does not exist.
    ///
    /// # Errors
    /// [`RepoError::Disk`] when the folder exists and cannot be listed.
    fn list_names(&self, dir: &Path) -> Result<Vec<String>, RepoError>;

    /// Copies `from` to `to` durably; `false` when `from` does not exist.
    ///
    /// # Errors
    /// [`RepoError::Disk`] when reading or writing fails.
    fn copy_durably(&self, from: &Path, to: &Path) -> Result<bool, RepoError> {
        let Some(bytes) = self.read_bounded(from, MAX_PLUGIN_FILE_BYTES)? else {
            return Ok(false);
        };
        self.write_durably(to, &bytes)?;
        Ok(true)
    }
}

/// The real file system.
#[derive(Debug, Clone, Copy, Default)]
pub struct RealDisk;

impl PluginDisk for RealDisk {
    fn write_durably(&self, path: &Path, bytes: &[u8]) -> Result<(), RepoError> {
        let temp = temp_path_for(path);
        let written = write_flushed(&temp, bytes).and_then(|()| rename_retrying(&temp, path));
        if let Err(error) = written {
            // The temporary file holds nothing anyone needs; a leftover is cleared by the next write.
            let _ = remove_if_present(&temp);
            return Err(error);
        }
        sync_parent_dir(path)
    }

    fn rename_durably(&self, from: &Path, to: &Path) -> Result<(), RepoError> {
        rename_retrying(from, to)?;
        sync_parent_dir(to)?;
        if from.parent() != to.parent() {
            sync_parent_dir(from)?;
        }
        Ok(())
    }

    fn remove_durably(&self, path: &Path) -> Result<(), RepoError> {
        remove_if_present(path)?;
        sync_parent_dir(path)
    }

    fn create_dir_all(&self, path: &Path) -> Result<(), RepoError> {
        fs::create_dir_all(path).map_err(disk_error(path))?;
        sync_parent_dir(path)
    }

    fn read_bounded(&self, path: &Path, limit: u64) -> Result<Option<Vec<u8>>, RepoError> {
        let Some(file) = open_if_present(path)? else {
            return Ok(None);
        };
        let mut bytes = Vec::new();
        file.take(limit.saturating_add(1))
            .read_to_end(&mut bytes)
            .map_err(disk_error(path))?;
        if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > limit {
            return Err(too_large(path, limit));
        }
        Ok(Some(bytes))
    }

    fn digest_of(&self, path: &Path) -> Result<Option<FileDigest>, RepoError> {
        let Some(file) = open_if_present(path)? else {
            return Ok(None);
        };
        hash_bounded(file, path).map(Some)
    }

    fn list_names(&self, dir: &Path) -> Result<Vec<String>, RepoError> {
        let entries = match fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(source) if source.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(source) => return Err(disk_error(dir)(source)),
        };
        Ok(entries
            .flatten()
            .filter_map(|entry| entry.file_name().into_string().ok())
            .collect())
    }
}

/// `<file>.tmp` beside `path`.
fn temp_path_for(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".");
    name.push(WRITE_TEMP_SUFFIX);
    path.with_file_name(name)
}

fn write_flushed(path: &Path, bytes: &[u8]) -> Result<(), RepoError> {
    let mut file = File::create(path).map_err(disk_error(path))?;
    file.write_all(bytes).map_err(disk_error(path))?;
    file.sync_all().map_err(disk_error(path))
}

fn open_if_present(path: &Path) -> Result<Option<File>, RepoError> {
    match File::open(path) {
        Ok(file) => Ok(Some(file)),
        Err(source) if source.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(disk_error(path)(source)),
    }
}

fn hash_bounded(file: File, path: &Path) -> Result<FileDigest, RepoError> {
    let mut reader = file.take(MAX_PLUGIN_FILE_BYTES.saturating_add(1));
    let mut hasher = Sha256::new();
    let mut chunk = vec![0_u8; DIGEST_READ_CHUNK];
    let mut total: u64 = 0;
    loop {
        let read = reader.read(&mut chunk).map_err(disk_error(path))?;
        let Some(bytes) = chunk.get(..read).filter(|bytes| !bytes.is_empty()) else {
            break;
        };
        total = total.saturating_add(u64::try_from(read).unwrap_or(u64::MAX));
        hasher.update(bytes);
    }
    if total > MAX_PLUGIN_FILE_BYTES {
        return Err(too_large(path, MAX_PLUGIN_FILE_BYTES));
    }
    let digest: [u8; FILE_DIGEST_BYTES] = hasher.finalize().into();
    Ok(FileDigest::from_bytes(digest))
}

/// The SHA-256 of `bytes` as a [`FileDigest`].
pub fn digest_of_bytes(bytes: &[u8]) -> FileDigest {
    FileDigest::from_bytes(Sha256::digest(bytes).into())
}

/// Flushes the folder holding `path`, so a rename or removal in it is on disk.
#[cfg(unix)]
fn sync_parent_dir(path: &Path) -> Result<(), RepoError> {
    let Some(dir) = path.parent().filter(|dir| !dir.as_os_str().is_empty()) else {
        return Ok(());
    };
    File::open(dir)
        .and_then(|folder| folder.sync_all())
        .map_err(disk_error(dir))
}

/// Windows cannot open a folder for flushing through the standard library; NTFS journals its own
/// metadata, and the file data was flushed before the rename.
#[cfg(not(unix))]
fn sync_parent_dir(_path: &Path) -> Result<(), RepoError> {
    Ok(())
}

fn disk_error(path: &Path) -> impl FnOnce(io::Error) -> RepoError {
    let path = path.to_path_buf();
    move |source| RepoError::Disk { path, source }
}

fn too_large(path: &Path, limit: u64) -> RepoError {
    RepoError::Disk {
        path: path.to_path_buf(),
        source: io::Error::new(
            io::ErrorKind::InvalidData,
            format!("larger than {limit} bytes"),
        ),
    }
}

#[cfg(test)]
#[path = "plugin_disk_tests.rs"]
mod tests;

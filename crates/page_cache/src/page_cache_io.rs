//! Versioned JSON envelope and atomic file I/O for [`crate::PageCache`].

use std::fs;
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::{PageCacheError, PageId};

/// Current on-disk snapshot envelope schema version.
pub(crate) const SCHEMA_VERSION: u32 = 1;

#[derive(Serialize)]
struct EnvelopeRef<'a, T: Serialize> {
    version: u32,
    payload: &'a T,
}

#[derive(Deserialize)]
struct EnvelopeOwned<T> {
    version: u32,
    payload: T,
}

/// Encodes `payload` into a versioned JSON byte vector, enforcing `max_bytes`.
pub(crate) fn encode_snapshot<T: Serialize>(
    page: PageId,
    payload: &T,
    max_bytes: usize,
) -> Result<Vec<u8>, PageCacheError> {
    let bytes = serde_json::to_vec(&EnvelopeRef {
        version: SCHEMA_VERSION,
        payload,
    })
    .map_err(|source| PageCacheError::Encode { page, source })?;
    if bytes.len() > max_bytes {
        return Err(PageCacheError::TooLarge {
            page,
            bytes: bytes.len(),
            max_bytes,
        });
    }
    Ok(bytes)
}

/// Decodes a versioned JSON snapshot from `bytes`; returns `None` on mismatch or corruption.
pub(crate) fn decode_snapshot<T: DeserializeOwned>(bytes: &[u8], max_bytes: usize) -> Option<T> {
    if bytes.is_empty() || bytes.len() > max_bytes {
        return None;
    }
    let envelope: EnvelopeOwned<T> = serde_json::from_slice(bytes).ok()?;
    (envelope.version == SCHEMA_VERSION).then_some(envelope.payload)
}

/// Returns the on-disk path for `page` inside `dir`.
pub(crate) fn page_path(dir: &Path, page: PageId) -> PathBuf {
    dir.join(page.file_name())
}

/// Atomically writes `bytes` to `<dir>/<page>.json` via a unique temporary file and rename.
pub(crate) fn write_atomic(dir: &Path, page: PageId, generation: u64, bytes: &[u8]) {
    let target = page_path(dir, page);
    let temp = dir.join(format!(
        "{}.tmp-{}-{generation}",
        page.file_name(),
        std::process::id()
    ));
    let written = fs::create_dir_all(dir)
        .and_then(|()| fs::write(&temp, bytes))
        .and_then(|()| replace_file(&temp, &target));
    if let Err(error) = written {
        tracing::warn!(?page, %error, "could not write page snapshot to disk");
        let _ignored = fs::remove_file(&temp);
    }
}

/// Replaces `target` with `temp`, handling Windows where renaming over an existing file can fail.
fn replace_file(temp: &Path, target: &Path) -> std::io::Result<()> {
    match fs::rename(temp, target) {
        Ok(()) => Ok(()),
        Err(_) => {
            let _ignored = fs::remove_file(target);
            fs::rename(temp, target)
        }
    }
}

/// Reads and decodes `<dir>/<page>.json`, removing unreadable/corrupt/outdated files cleanly.
pub(crate) fn read_snapshot<T: DeserializeOwned>(
    dir: &Path,
    page: PageId,
    max_bytes: usize,
) -> Option<T> {
    let path = page_path(dir, page);
    let meta = fs::metadata(&path).ok()?;
    if !meta.is_file() || meta.len() > max_bytes as u64 {
        let _ignored = fs::remove_file(&path);
        return None;
    }
    let bytes = fs::read(&path).ok()?;
    let decoded = decode_snapshot(&bytes, max_bytes);
    if decoded.is_none() {
        tracing::debug!(?page, "discarding corrupt or outdated page snapshot");
        let _ignored = fs::remove_file(&path);
    }
    decoded
}

/// Removes `<dir>/<page>.json` if present.
pub(crate) fn remove_page_file(dir: &Path, page: PageId) {
    let path = page_path(dir, page);
    if let Err(error) = fs::remove_file(&path) {
        if error.kind() != std::io::ErrorKind::NotFound {
            tracing::debug!(?page, %error, "could not remove page snapshot");
        }
    }
}

/// Removes every regular file inside `dir` but the one named `kept` (never following symlinks).
/// Returns count removed.
pub(crate) fn remove_files_except(dir: &Path, kept: Option<&str>) -> usize {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .filter(|entry| kept.is_none_or(|kept| entry.file_name() != kept))
        .map(|entry| entry.path())
        .filter(|path| fs::symlink_metadata(path).is_ok_and(|meta| meta.is_file()))
        .filter(|path| fs::remove_file(path).is_ok())
        .count()
}

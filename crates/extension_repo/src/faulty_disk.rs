//! A [`PluginDisk`] for tests that fails one chosen write, or "loses power" at it.
//!
//! Only mutating calls (write, rename, remove, create folder) are counted, because they are what a
//! crash or a disk error can leave half done; reads always go to the real disk.

use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

use core_model::FileDigest;

use crate::plugin_disk::{PluginDisk, RealDisk};
use crate::RepoError;

/// Which mutating call goes wrong, counted from 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiskFault {
    /// Nothing goes wrong.
    Never,
    /// Call `n` fails and changes nothing; later calls work again (a disk error).
    FailAt(usize),
    /// Call `n` and every later one fail and change nothing (the power was cut at call `n`).
    DieAt(usize),
}

/// The real disk with one injected fault.
#[derive(Debug)]
pub struct FaultyDisk {
    fault: DiskFault,
    calls: AtomicUsize,
}

impl FaultyDisk {
    /// A disk that goes wrong as `fault` says.
    pub fn new(fault: DiskFault) -> Self {
        Self {
            fault,
            calls: AtomicUsize::new(0),
        }
    }

    /// How many mutating calls were made so far (failed ones included).
    pub fn mutating_calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    /// Whether the injected power cut has happened.
    pub fn is_dead(&self) -> bool {
        matches!(self.fault, DiskFault::DieAt(at) if self.mutating_calls() > at)
    }

    fn check(&self, path: &Path) -> Result<(), RepoError> {
        let call = self.calls.fetch_add(1, Ordering::SeqCst);
        let fails = match self.fault {
            DiskFault::Never => false,
            DiskFault::FailAt(at) => call == at,
            DiskFault::DieAt(at) => call >= at,
        };
        if fails {
            return Err(RepoError::Disk {
                path: path.to_path_buf(),
                source: io::Error::other(format!("injected disk fault at call {call}")),
            });
        }
        Ok(())
    }
}

impl PluginDisk for FaultyDisk {
    fn write_durably(&self, path: &Path, bytes: &[u8]) -> Result<(), RepoError> {
        self.check(path)?;
        RealDisk.write_durably(path, bytes)
    }

    fn rename_durably(&self, from: &Path, to: &Path) -> Result<(), RepoError> {
        self.check(to)?;
        RealDisk.rename_durably(from, to)
    }

    fn remove_durably(&self, path: &Path) -> Result<(), RepoError> {
        self.check(path)?;
        RealDisk.remove_durably(path)
    }

    fn create_dir_all(&self, path: &Path) -> Result<(), RepoError> {
        self.check(path)?;
        RealDisk.create_dir_all(path)
    }

    fn read_bounded(&self, path: &Path, limit: u64) -> Result<Option<Vec<u8>>, RepoError> {
        RealDisk.read_bounded(path, limit)
    }

    fn digest_of(&self, path: &Path) -> Result<Option<FileDigest>, RepoError> {
        RealDisk.digest_of(path)
    }

    fn list_names(&self, dir: &Path) -> Result<Vec<String>, RepoError> {
        RealDisk.list_names(dir)
    }
}

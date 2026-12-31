//! Where plugins' processes and the app leave files for each other.
//!
//! Untrusted plugins can read and write everything in their folder, so trusted ones have another. The app and
//! its helper serve both at once: a request from the trusted plugins' folder is known by its id with
//! [`TRUSTED`] in front, and its answer goes back there and nowhere else.

use std::collections::HashSet;
use std::fs::{self, DirEntry};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Begins the ids of requests from the trusted plugins' folder. No request of the other folder may have it.
const TRUSTED: &str = "trusted-";

/// Requests older than this were left by a sidecar that is gone.
const REQUEST_MAX_AGE: Duration = Duration::from_secs(10 * 60);

/// The folders requests come from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExchangeFolders {
    untrusted: PathBuf,
    trusted: Option<PathBuf>,
}

/// One folder alone, as the untrusted plugins'.
impl From<PathBuf> for ExchangeFolders {
    fn from(folder: PathBuf) -> Self {
        Self {
            untrusted: folder,
            trusted: None,
        }
    }
}

/// A file a sidecar left.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct FreshFile {
    pub(crate) text: String,
    /// The id in its name, as the sidecar gave it.
    pub(crate) named: String,
    /// The id the app knows it by.
    pub(crate) id: String,
}

impl FreshFile {
    /// Gives a request read from this file the id the app knows it by; false when the text names another
    /// request than the file does.
    pub(crate) fn hand_over(&self, id: &mut String) -> bool {
        if *id != self.named {
            return false;
        }
        id.clone_from(&self.id);
        true
    }
}

impl ExchangeFolders {
    /// `trusted`: the folder of trusted plugins, if they have one of their own.
    pub fn new(untrusted: PathBuf, trusted: Option<PathBuf>) -> Self {
        Self { untrusted, trusted }
    }

    /// Every folder, with what goes in front of the ids of its requests.
    fn all(&self) -> impl Iterator<Item = (&Path, &'static str)> {
        let trusted = self
            .trusted
            .iter()
            .map(|folder| (folder.as_path(), TRUSTED));
        std::iter::once((self.untrusted.as_path(), "")).chain(trusted)
    }

    /// The folder the request `id` came from, and its id there.
    fn place<'a>(&'a self, id: &'a str) -> (&'a Path, &'a str) {
        match (&self.trusted, id.strip_prefix(TRUSTED)) {
            (Some(trusted), Some(named)) => (trusted, named),
            _ => (&self.untrusted, id),
        }
    }

    /// The file `<kind><id>.txt`, in the folder the request `id` came from.
    pub fn file(&self, kind: &str, id: &str) -> PathBuf {
        let (folder, named) = self.place(id);
        folder.join(format!("{kind}{named}.txt"))
    }

    /// Whether that file is there.
    pub(crate) fn has(&self, kind: &str, id: &str) -> bool {
        self.file(kind, id).is_file()
    }

    /// The request `<kind><id>.txt`, if it is still there.
    pub(crate) fn read(&self, kind: &str, id: &str) -> Option<FreshFile> {
        Some(FreshFile {
            text: fs::read_to_string(self.file(kind, id)).ok()?,
            named: self.place(id).1.to_owned(),
            id: id.to_owned(),
        })
    }

    /// Makes the folders that are missing.
    pub(crate) fn create(&self) -> io::Result<()> {
        self.all()
            .try_for_each(|(folder, _)| fs::create_dir_all(folder))
    }

    /// Empties the folders at start-up: whatever is in them belongs to a sidecar that no longer runs.
    pub fn clear(&self) {
        for entry in self.all().flat_map(|(folder, _)| entries(folder)) {
            let _gone = fs::remove_file(entry.path());
        }
    }

    /// Hands an answer to the sidecar: written whole, then renamed, so the sidecar never reads half of it.
    pub(crate) fn write(&self, kind: &str, id: &str, text: &str) -> io::Result<PathBuf> {
        let done = self.file(kind, id);
        if let Some(folder) = done.parent() {
            fs::create_dir_all(folder)?;
        }
        let partial = done.with_extension("tmp");
        fs::write(&partial, text)?;
        fs::rename(&partial, &done)?;
        Ok(done)
    }

    /// Recent files named `<kind><id>.txt` whose id is not in `seen`, oldest first.
    ///
    /// The folders are looked at many times a second and also hold whole pages on their way to the sidecar,
    /// so a file is opened only when its name says that it is wanted.
    pub(crate) fn fresh_files(&self, kind: &str, seen: &HashSet<String>) -> Vec<FreshFile> {
        let mut found: Vec<(SystemTime, FreshFile)> = self
            .all()
            .flat_map(|(folder, before)| {
                entries(folder).filter_map(move |entry| fresh_file(&entry, kind, before, seen))
            })
            .collect();
        found.sort_by_key(|(modified, _)| *modified);
        found.into_iter().map(|(_, file)| file).collect()
    }

    /// The age of the newest file whose name begins with one of `kinds`.
    pub(crate) fn newest_age(&self, kinds: &[&str]) -> Option<Duration> {
        let now = SystemTime::now();
        self.all()
            .flat_map(|(folder, _)| entries(folder))
            .filter(|entry| {
                let name = entry.file_name();
                let name = name.to_string_lossy();
                kinds.iter().any(|kind| name.starts_with(kind))
            })
            .filter_map(|entry| entry.metadata().ok()?.modified().ok())
            .filter_map(|modified| now.duration_since(modified).ok())
            .min()
    }
}

/// What is in `folder`; nothing when it is missing.
fn entries(folder: &Path) -> impl Iterator<Item = DirEntry> {
    fs::read_dir(folder).into_iter().flatten().flatten()
}

fn fresh_file(
    entry: &DirEntry,
    kind: &str,
    before: &str,
    seen: &HashSet<String>,
) -> Option<(SystemTime, FreshFile)> {
    let name = entry.file_name().to_string_lossy().into_owned();
    let named = name.strip_prefix(kind)?.strip_suffix(".txt")?;
    let id = format!("{before}{named}");
    // An untrusted plugin that calls itself trusted would get its answer put into the other folder.
    if (before.is_empty() && named.starts_with(TRUSTED)) || seen.contains(&id) {
        return None;
    }
    let modified = entry.metadata().and_then(|meta| meta.modified()).ok()?;
    if !modified.elapsed().is_ok_and(|age| age < REQUEST_MAX_AGE) {
        return None;
    }
    let text = fs::read_to_string(entry.path()).ok()?;
    let named = named.to_owned();
    Some((modified, FreshFile { text, named, id }))
}

#[cfg(test)]
#[path = "exchange_folders_tests.rs"]
mod tests;

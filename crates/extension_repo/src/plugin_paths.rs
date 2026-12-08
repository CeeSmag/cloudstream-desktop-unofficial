//! Where one installed plugin's files live during a change: the installed file, the staged
//! download, the backup of the version being replaced, and the change journal.

use std::path::{Path, PathBuf};

use crate::safe_file_name::plugin_path_in;
use crate::RepoError;

/// Hidden subfolder of the extensions folder holding change journals (never loaded as plugins).
pub const JOURNAL_DIR: &str = ".journal";

/// Extension of a staged download beside the installed file.
pub const STAGED_EXTENSION: &str = "cs3.part";

/// Extension of the version being replaced while a change runs.
pub const BACKUP_EXTENSION: &str = "cs3.old";

/// Extension of a change journal (`<file>.cs3.json` in [`JOURNAL_DIR`]).
const JOURNAL_EXTENSION: &str = "json";

/// The paths of one installed plugin, validated against the extensions-folder path jail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginPaths {
    extensions_dir: PathBuf,
    file_name: String,
    target: PathBuf,
}

impl PluginPaths {
    /// The paths of `file_name` inside `extensions_dir`.
    ///
    /// # Errors
    /// [`RepoError::UnsafeName`] when `file_name` is not a safe `<name>.cs3`.
    pub fn new(extensions_dir: &Path, file_name: &str) -> Result<Self, RepoError> {
        let target = plugin_path_in(extensions_dir, file_name)?;
        Ok(Self {
            extensions_dir: extensions_dir.to_path_buf(),
            file_name: file_name.to_owned(),
            target,
        })
    }

    /// The installed file name (`<name>.cs3`).
    pub fn file_name(&self) -> &str {
        &self.file_name
    }

    /// The extensions folder.
    pub fn extensions_dir(&self) -> &Path {
        &self.extensions_dir
    }

    /// The installed file the plugin runs from.
    pub fn target(&self) -> &Path {
        &self.target
    }

    /// The staged download (`<name>.cs3.part`).
    pub fn staged(&self) -> PathBuf {
        self.target.with_extension(STAGED_EXTENSION)
    }

    /// The version being replaced while a change runs (`<name>.cs3.old`).
    pub fn backup(&self) -> PathBuf {
        self.target.with_extension(BACKUP_EXTENSION)
    }

    /// The folder holding change journals.
    pub fn journal_dir(&self) -> PathBuf {
        self.extensions_dir.join(JOURNAL_DIR)
    }

    /// This plugin's change journal (`.journal/<name>.cs3.json`).
    pub fn journal(&self) -> PathBuf {
        self.journal_dir()
            .join(format!("{}.{JOURNAL_EXTENSION}", self.file_name))
    }
}

/// The installed file name a journal file in [`JOURNAL_DIR`] belongs to, if it is one.
pub(crate) fn file_name_of_journal(journal_file: &str) -> Option<&str> {
    journal_file.strip_suffix(&format!(".{JOURNAL_EXTENSION}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_sit_beside_the_installed_file_and_in_the_journal_folder() {
        let dir = Path::new("/data/extensions");
        let paths = PluginPaths::new(dir, "ExamplePlugin.cs3").unwrap();
        assert_eq!(paths.target(), dir.join("ExamplePlugin.cs3"));
        assert_eq!(paths.staged(), dir.join("ExamplePlugin.cs3.part"));
        assert_eq!(paths.backup(), dir.join("ExamplePlugin.cs3.old"));
        assert_eq!(
            paths.journal(),
            dir.join(".journal").join("ExamplePlugin.cs3.json")
        );
        assert_eq!(
            file_name_of_journal("ExamplePlugin.cs3.json"),
            Some("ExamplePlugin.cs3")
        );
    }

    #[test]
    fn unsafe_names_are_refused() {
        for name in ["../escape.cs3", "/abs.cs3", "a/b.cs3", "notes.txt"] {
            assert!(
                PluginPaths::new(Path::new("/data/extensions"), name).is_err(),
                "{name}"
            );
        }
    }
}

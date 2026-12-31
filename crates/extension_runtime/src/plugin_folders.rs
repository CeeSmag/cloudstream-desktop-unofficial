//! Where the processes of plugins keep what they load, write and read, inside the app's data folder.
//!
//! | Folder | Who can write there |
//! |---|---|
//! | `sidecar` | untrusted plugins (their sandbox allows nothing else) |
//! | `sidecar_trusted` | trusted plugins, which run with the viewer's rights; the sandbox cannot even read it |
//! | `extensions` | the app alone: the installed plugins, for both kinds to read |

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

const UNTRUSTED: &str = "sidecar";
const TRUSTED: &str = "sidecar_trusted";
const HOMES: &str = "plugin_homes";

/// Which of the two kinds a plugin is of, and so which folder its data lies in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Side {
    /// In the sandbox.
    Untrusted,
    /// Outside of it, with the viewer's rights.
    Trusted,
}

impl Side {
    pub(crate) fn of(trusted: bool) -> Self {
        if trusted {
            Self::Trusted
        } else {
            Self::Untrusted
        }
    }

    pub(crate) fn other(self) -> Self {
        Self::of(self == Self::Untrusted)
    }
}

/// The folders of plugin processes in one data folder of the app.
#[derive(Debug, Clone)]
pub struct PluginFolders {
    app_data: PathBuf,
}

impl PluginFolders {
    /// The folders inside the app's data folder `app_data`.
    pub fn new(app_data: &Path) -> Self {
        Self {
            app_data: app_data.to_path_buf(),
        }
    }

    /// Where untrusted plugins keep their data. Nothing in it may be run, loaded or believed by anybody else.
    pub fn untrusted(&self) -> PathBuf {
        self.app_data.join(UNTRUSTED)
    }

    /// Where trusted plugins keep theirs.
    pub fn trusted(&self) -> PathBuf {
        self.app_data.join(TRUSTED)
    }

    /// Where it is written down which of the two folders each plugin's data lies in.
    pub(crate) fn homes(&self) -> PathBuf {
        self.trusted().join(HOMES)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_folder_lies_inside_the_one_untrusted_plugins_can_write_to() {
        let folders = PluginFolders::new(Path::new("/data"));
        for folder in [folders.trusted(), folders.homes()] {
            assert!(!folder.starts_with(folders.untrusted()), "{folder:?}");
            assert!(folder.starts_with("/data"), "{folder:?}");
        }
    }

    #[test]
    fn the_other_side_of_the_other_side_is_the_same() {
        for side in [Side::of(false), Side::of(true)] {
            assert_ne!(side.other(), side);
            assert_eq!(side.other().other(), side);
        }
    }
}

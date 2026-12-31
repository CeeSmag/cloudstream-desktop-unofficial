//! Removes the copy of Java and the sidecar (some 330 MB) that older versions made for the sandbox inside the
//! folder untrusted plugins write to. Nothing runs from there any more: any plugin could have changed it.

use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;

use crate::PluginFolders;

/// The old copy's name in the untrusted plugins' folder.
const OLD_NAME: &str = "appcontainer";
/// Where it is moved to first, out of the plugins' reach.
const DOOMED_NAME: &str = "sidecar_runtime_old";

impl PluginFolders {
    fn doomed_runtime_copy(&self) -> PathBuf {
        self.untrusted().with_file_name(DOOMED_NAME)
    }

    /// Deletes the old copy. While another window of an older version still runs Java from it, it stays and the
    /// next start tries again. Takes a moment; not for the UI thread.
    pub fn remove_old_runtime_copy(&self) {
        let (old, doomed) = (self.untrusted().join(OLD_NAME), self.doomed_runtime_copy());
        for step in [
            // What an earlier start could not finish.
            fs::remove_dir_all(&doomed),
            // Windows does not move a folder while a file in it is in use.
            fs::rename(&old, &doomed),
            fs::remove_dir_all(&doomed),
        ] {
            match step {
                Ok(()) => tracing::info!("cleared away an old copy of Java and the sidecar"),
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                Err(error) => {
                    tracing::info!(%error, "an old copy of Java and the sidecar stays for now")
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_old_copy_goes_and_everything_else_stays() {
        let app = std::env::temp_dir().join(format!("cs_old_copy_{}", std::process::id()));
        let _ = fs::remove_dir_all(&app);
        let folders = PluginFolders::new(&app);
        let old = folders.untrusted().join(OLD_NAME).join("jre/bin");
        let settings = folders.untrusted().join("data/cloudstream.db");
        for file in [
            old.join("java.exe"),
            settings.clone(),
            folders.runtime_copy().join("jre/release"),
            folders.doomed_runtime_copy().join("jre/half deleted"),
        ] {
            fs::create_dir_all(file.parent().expect("folder")).expect("folder");
            fs::write(file, "x").expect("file");
        }
        for _start in 0..2 {
            folders.remove_old_runtime_copy();
            assert!(!folders.untrusted().join(OLD_NAME).exists());
            assert!(!folders.doomed_runtime_copy().exists());
            assert!(settings.is_file());
            assert!(folders.runtime_copy().join("jre/release").is_file());
        }
        let _ = fs::remove_dir_all(&app);
    }

    #[test]
    #[cfg(windows)]
    fn a_copy_that_is_in_use_stays_whole() {
        let app = std::env::temp_dir().join(format!("cs_old_copy_used_{}", std::process::id()));
        let _ = fs::remove_dir_all(&app);
        let folders = PluginFolders::new(&app);
        let old = folders.untrusted().join(OLD_NAME);
        fs::create_dir_all(&old).expect("folder");
        fs::write(old.join("other"), "x").expect("file");
        fs::write(old.join("java.exe"), "x").expect("file");
        let in_use = fs::File::open(old.join("java.exe")).expect("open");
        folders.remove_old_runtime_copy();
        assert!(old.join("java.exe").is_file() && old.join("other").is_file());
        drop(in_use);
        folders.remove_old_runtime_copy();
        assert!(!old.exists());
        let _ = fs::remove_dir_all(&app);
    }
}

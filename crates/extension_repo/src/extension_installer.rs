use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use core_model::PluginListing;

use crate::plugin_disk::{digest_of_bytes, PluginDisk, RealDisk};
use crate::plugin_download_guard::{check_download_bytes, check_download_url};
use crate::plugin_paths::STAGED_EXTENSION;
use crate::plugin_replacement::StagedPlugin;
use crate::safe_file_name::plugin_file_name;
use crate::{HttpFetcher, RepoError};

/// Downloads plugin files into an extensions folder and removes them again.
pub struct ExtensionInstaller<F: HttpFetcher> {
    fetcher: F,
    extensions_dir: PathBuf,
    disk: Arc<dyn PluginDisk>,
}

impl<F: HttpFetcher> ExtensionInstaller<F> {
    /// Creates an installer that writes into `extensions_dir`.
    pub fn new(fetcher: F, extensions_dir: PathBuf) -> Self {
        Self {
            fetcher,
            extensions_dir,
            disk: Arc::new(RealDisk),
        }
    }

    /// Uses `disk` for every file it writes (tests inject faults through it).
    #[must_use]
    pub fn with_disk(mut self, disk: Arc<dyn PluginDisk>) -> Self {
        self.disk = disk;
        self
    }

    /// The disk this installer writes through; plugin changes share it.
    pub fn disk(&self) -> &Arc<dyn PluginDisk> {
        &self.disk
    }

    /// Folder the plugins are stored in.
    #[tracing::instrument(level = "debug", skip_all)]
    pub fn extensions_dir(&self) -> &Path {
        &self.extensions_dir
    }

    /// Downloads a plugin and returns the path of the installed file.
    ///
    /// The file is written to a temporary name first so a failed download never leaves a
    /// half-written plugin behind. The download URL must be HTTPS and hosted with
    /// `repository_url`; the bytes must look like a ZIP and match any published size.
    #[tracing::instrument(level = "debug", skip_all, fields(repository_url = ?repository_url), err)]
    pub fn install(
        &self,
        listing: &PluginListing,
        repository_url: &str,
    ) -> Result<PathBuf, RepoError> {
        let staged = self.download_staged(listing, repository_url)?;
        let path = staged.target().to_path_buf();
        // A plain install keeps no copy of what it replaced.
        staged.put_in_place()?;
        tracing::info!(plugin = %listing.internal_name, path = %path.display(), "installed plugin");
        Ok(path)
    }

    /// Downloads a plugin next to the installed one (`<name>.cs3.part`) without touching the
    /// installed file, after the same checks as [`Self::install`]. The caller unloads the running
    /// plugin and swaps it in (the change engine in `app_services`, which first hands the download to
    /// its journal with [`StagedPlugin::hand_over`]); a failed download changes nothing.
    #[tracing::instrument(level = "debug", skip_all, fields(repository_url = ?repository_url), err)]
    pub fn download_staged(
        &self,
        listing: &PluginListing,
        repository_url: &str,
    ) -> Result<StagedPlugin, RepoError> {
        let file_name = plugin_file_name(&listing.internal_name)?;
        check_download_url(&listing.url, repository_url).map_err(|reject| RepoError::Rejected {
            url: listing.url.clone(),
            reason: reject.reason(),
        })?;
        let bytes = self.fetcher.get_bytes(&listing.url)?;
        check_download_bytes(&bytes, listing).map_err(|reject| RepoError::Rejected {
            url: listing.url.clone(),
            reason: reject.reason(),
        })?;
        self.write_staged_file(&file_name, &bytes)
    }

    /// Deletes an installed plugin file by `internal_name`; a missing file counts as success.
    #[tracing::instrument(level = "debug", skip_all, fields(internal_name = ?internal_name), err)]
    pub fn uninstall(&self, internal_name: &str) -> Result<(), RepoError> {
        let file_name = plugin_file_name(internal_name)?;
        self.uninstall_file(&file_name)
    }

    /// Deletes an installed plugin file by its stored safe `file_name`; a missing file counts as success.
    #[tracing::instrument(level = "debug", skip_all, fields(file_name = ?file_name), err)]
    pub fn uninstall_file(&self, file_name: &str) -> Result<(), RepoError> {
        let path = crate::safe_file_name::plugin_path_in(&self.extensions_dir, file_name)?;
        match fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(source) if source.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(source) => Err(RepoError::Disk { path, source }),
        }
    }

    /// Writes the download durably to `<name>.cs3.part`, recording its SHA-256.
    fn write_staged_file(&self, file_name: &str, bytes: &[u8]) -> Result<StagedPlugin, RepoError> {
        self.disk.create_dir_all(&self.extensions_dir)?;
        let final_path = self.extensions_dir.join(file_name);
        let temp_path = final_path.with_extension(STAGED_EXTENSION);
        // Owned before the write, so a half-written file is removed too.
        let staged = StagedPlugin::new(
            temp_path.clone(),
            final_path,
            digest_of_bytes(bytes),
            Arc::clone(&self.disk),
        );
        self.disk.write_durably(&temp_path, bytes)?;
        Ok(staged)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct StaticFetcher(Result<Vec<u8>, ()>);

    impl HttpFetcher for StaticFetcher {
        fn get_bytes(&self, url: &str) -> Result<Vec<u8>, RepoError> {
            self.0.clone().map_err(|()| RepoError::Download {
                url: url.to_owned(),
                reason: "boom".into(),
            })
        }
    }

    fn listing(name: &str) -> PluginListing {
        PluginListing {
            internal_name: name.to_owned(),
            url: "https://cdn.example/x.cs3".to_owned(),
            ..PluginListing::default()
        }
    }

    const REPO: &str = "https://cdn.example/repo.json";

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("cs_repo_test_{label}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn install_writes_the_downloaded_bytes_and_leaves_no_temp_file() {
        let dir = temp_dir("install");
        let installer = ExtensionInstaller::new(StaticFetcher(Ok(b"PK".to_vec())), dir.clone());
        let path = installer.install(&listing("Good"), REPO).expect("installs");
        assert_eq!(fs::read(&path).expect("read"), b"PK");
        assert!(!dir.join("Good.cs3.part").exists());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn failed_download_leaves_nothing_behind() {
        let dir = temp_dir("fail");
        let installer = ExtensionInstaller::new(StaticFetcher(Err(())), dir.clone());
        assert!(installer.install(&listing("Bad"), REPO).is_err());
        assert!(!dir.join("Bad.cs3").exists());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn install_refuses_unsafe_names_before_downloading() {
        let installer =
            ExtensionInstaller::new(StaticFetcher(Ok(b"PK".to_vec())), temp_dir("unsafe"));
        assert!(matches!(
            installer.install(&listing("../x"), REPO),
            Err(RepoError::UnsafeName(_))
        ));
    }

    #[test]
    fn install_rejects_foreign_download_host_before_fetch() {
        let installer =
            ExtensionInstaller::new(StaticFetcher(Ok(b"PK".to_vec())), temp_dir("foreign"));
        let mut listing = listing("Evil");
        listing.url = "https://evil.example/x.cs3".into();
        assert!(matches!(
            installer.install(&listing, REPO),
            Err(RepoError::Rejected { .. })
        ));
    }

    #[test]
    fn install_size_differing_from_listing_installs() {
        let dir = temp_dir("stale-size");
        let mut sized = listing("Sized");
        sized.file_size = Some(99);
        let installer = ExtensionInstaller::new(StaticFetcher(Ok(b"PK".to_vec())), dir.clone());
        let path = installer
            .install(&sized, REPO)
            .expect("a stale size is only a hint");
        assert_eq!(fs::read(path).expect("written"), b"PK");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn install_hash_mismatch_and_non_zip_are_rejected() {
        let dir = temp_dir("payload");
        let mut hashed = listing("Hashed");
        hashed.file_hash = Some(format!("sha256:{}", "00".repeat(32)));
        let installer = ExtensionInstaller::new(StaticFetcher(Ok(b"PK".to_vec())), dir.clone());
        assert!(matches!(
            installer.install(&hashed, REPO),
            Err(RepoError::Rejected { .. })
        ));
        let installer = ExtensionInstaller::new(StaticFetcher(Ok(b"MZ".to_vec())), dir.clone());
        assert!(matches!(
            installer.install(&listing("BadZip"), REPO),
            Err(RepoError::Rejected { .. })
        ));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn uninstall_removes_file_and_tolerates_missing_file() {
        let dir = temp_dir("uninstall");
        let installer = ExtensionInstaller::new(StaticFetcher(Ok(b"PK".to_vec())), dir.clone());
        let path = installer.install(&listing("Gone"), REPO).expect("installs");
        assert!(path.exists());
        installer.uninstall("Gone").expect("removes");
        assert!(!path.exists(), "uninstall must delete the installed file");
        installer.uninstall("Gone").expect("already gone is fine");

        let plus_path = installer
            .install(&listing("18+"), REPO)
            .expect("installs 18+");
        let plus_name = plus_path
            .file_name()
            .and_then(|n| n.to_str())
            .expect("utf-8 filename")
            .to_owned();
        assert!(plus_path.exists());
        installer
            .uninstall_file(&plus_name)
            .expect("removes by file_name");
        assert!(!plus_path.exists(), "uninstall_file must delete the file");
        assert!(matches!(
            installer.uninstall_file("../escape.cs3"),
            Err(RepoError::UnsafeName(_))
        ));
        let _ = fs::remove_dir_all(dir);
    }
}

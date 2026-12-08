use super::*;
use crate::{ExtensionInstaller, HttpFetcher};
use core_model::PluginListing;

const REPOSITORY: &str = "https://plugins.example.test/repo.json";

struct StaticFetcher(Result<Vec<u8>, ()>);

impl HttpFetcher for StaticFetcher {
    fn get_bytes(&self, url: &str) -> Result<Vec<u8>, RepoError> {
        self.0.clone().map_err(|()| RepoError::Download {
            url: url.to_owned(),
            reason: "offline".into(),
        })
    }
}

fn listing() -> PluginListing {
    PluginListing {
        internal_name: "SampleLive".to_owned(),
        url: "https://plugins.example.test/SampleLive.cs3".to_owned(),
        ..PluginListing::default()
    }
}

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("cs_replace_test_{label}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("temp dir");
    dir
}

/// An installer whose downloads are `bytes`, with `old` already installed as SampleLive.cs3.
fn installer_with_old(label: &str, bytes: &[u8]) -> (ExtensionInstaller<StaticFetcher>, PathBuf) {
    let dir = temp_dir(label);
    fs::write(dir.join("SampleLive.cs3"), b"PK old").expect("old plugin");
    (
        ExtensionInstaller::new(StaticFetcher(Ok(bytes.to_vec())), dir.clone()),
        dir,
    )
}

#[test]
fn download_staged_leaves_the_installed_file_until_replaced() {
    let (installer, dir) = installer_with_old("staged", b"PK new");
    let staged = installer
        .download_staged(&listing(), REPOSITORY)
        .expect("downloads");
    assert_eq!(
        fs::read(dir.join("SampleLive.cs3")).expect("old"),
        b"PK old"
    );
    assert!(dir.join("SampleLive.cs3.part").exists());
    assert_eq!(staged.target(), dir.join("SampleLive.cs3"));
    assert_eq!(staged.digest(), crate::digest_of_bytes(b"PK new"));
    drop(staged);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn put_in_place_replaces_the_installed_file_and_keeps_nothing() {
    let (installer, dir) = installer_with_old("in_place", b"PK new");
    let staged = installer
        .download_staged(&listing(), REPOSITORY)
        .expect("downloads");
    let digest = staged.put_in_place().expect("moves in");
    assert_eq!(digest, crate::digest_of_bytes(b"PK new"));
    assert_eq!(
        fs::read(dir.join("SampleLive.cs3")).expect("new"),
        b"PK new"
    );
    assert!(!dir.join("SampleLive.cs3.part").exists());
    assert!(!dir.join("SampleLive.cs3.old").exists());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_handed_over_stage_is_left_for_recovery() {
    let (installer, dir) = installer_with_old("handed_over", b"PK new");
    let staged = installer
        .download_staged(&listing(), REPOSITORY)
        .expect("downloads");
    assert_eq!(staged.hand_over(), crate::digest_of_bytes(b"PK new"));
    assert_eq!(
        fs::read(dir.join("SampleLive.cs3.part")).expect("staged"),
        b"PK new"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn failed_download_leaves_the_installed_file_untouched() {
    let dir = temp_dir("offline");
    fs::write(dir.join("SampleLive.cs3"), b"PK old").expect("old plugin");
    let installer = ExtensionInstaller::new(StaticFetcher(Err(())), dir.clone());
    assert!(installer.download_staged(&listing(), REPOSITORY).is_err());
    assert_eq!(
        fs::read(dir.join("SampleLive.cs3")).expect("old"),
        b"PK old"
    );
    assert!(!dir.join("SampleLive.cs3.part").exists());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn dropped_stage_leaves_no_part_file() {
    let (installer, dir) = installer_with_old("dropped", b"PK new");
    drop(
        installer
            .download_staged(&listing(), REPOSITORY)
            .expect("downloads"),
    );
    assert!(!dir.join("SampleLive.cs3.part").exists());
    assert_eq!(
        fs::read(dir.join("SampleLive.cs3")).expect("old"),
        b"PK old"
    );
    let _ = fs::remove_dir_all(dir);
}

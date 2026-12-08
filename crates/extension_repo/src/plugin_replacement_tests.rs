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
fn replace_keeps_the_old_file_as_backup() {
    let (installer, dir) = installer_with_old("replace", b"PK new");
    let staged = installer
        .download_staged(&listing(), REPOSITORY)
        .expect("downloads");
    let backup = staged.replace().expect("replaces");
    assert_eq!(
        fs::read(dir.join("SampleLive.cs3")).expect("new"),
        b"PK new"
    );
    assert_eq!(
        fs::read(dir.join("SampleLive.cs3.old")).expect("backup"),
        b"PK old"
    );
    assert!(!dir.join("SampleLive.cs3.part").exists());
    backup.discard().expect("discards");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn restore_puts_the_old_file_back() {
    let (installer, dir) = installer_with_old("restore", b"PK new");
    let staged = installer
        .download_staged(&listing(), REPOSITORY)
        .expect("downloads");
    staged
        .replace()
        .expect("replaces")
        .restore()
        .expect("restores");
    assert_eq!(
        fs::read(dir.join("SampleLive.cs3")).expect("old"),
        b"PK old"
    );
    assert!(!dir.join("SampleLive.cs3.old").exists());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn discard_removes_the_backup() {
    let (installer, dir) = installer_with_old("discard", b"PK new");
    let staged = installer
        .download_staged(&listing(), REPOSITORY)
        .expect("downloads");
    staged
        .replace()
        .expect("replaces")
        .discard()
        .expect("discards");
    assert!(!dir.join("SampleLive.cs3.old").exists());
    assert_eq!(
        fs::read(dir.join("SampleLive.cs3")).expect("new"),
        b"PK new"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn restore_without_an_old_file_removes_the_new_one() {
    let dir = temp_dir("fresh");
    let installer = ExtensionInstaller::new(StaticFetcher(Ok(b"PK new".to_vec())), dir.clone());
    let staged = installer
        .download_staged(&listing(), REPOSITORY)
        .expect("downloads");
    staged
        .replace()
        .expect("replaces")
        .restore()
        .expect("restores");
    assert!(!dir.join("SampleLive.cs3").exists());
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

#[test]
fn replace_overwrites_a_leftover_backup() {
    let (installer, dir) = installer_with_old("leftover", b"PK new");
    fs::write(dir.join("SampleLive.cs3.old"), b"PK older").expect("leftover");
    let staged = installer
        .download_staged(&listing(), REPOSITORY)
        .expect("downloads");
    let backup = staged.replace().expect("replaces");
    assert_eq!(
        fs::read(dir.join("SampleLive.cs3.old")).expect("backup"),
        b"PK old"
    );
    backup.discard().expect("discards");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn dropping_unfinished_backup_automatically_restores_the_old_file() {
    let (installer, dir) = installer_with_old("drop_restore", b"PK new");
    let staged = installer
        .download_staged(&listing(), REPOSITORY)
        .expect("downloads");
    let backup = staged.replace().expect("replaces");
    assert_eq!(
        fs::read(dir.join("SampleLive.cs3")).expect("new"),
        b"PK new"
    );
    drop(backup);
    assert_eq!(
        fs::read(dir.join("SampleLive.cs3")).expect("restored"),
        b"PK old"
    );
    assert!(!dir.join("SampleLive.cs3.old").exists());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn recover_interrupted_backups_restores_old_and_cleans_part_files() {
    let dir = temp_dir("recover");
    fs::write(dir.join("SampleLive.cs3"), b"PK broken_v8").expect("v8");
    fs::write(dir.join("SampleLive.cs3.old"), b"PK working_v7").expect("v7");
    fs::write(dir.join("Other.cs3.part"), b"PK partial").expect("part");
    fs::write(dir.join("Untouched.cs3"), b"PK ok").expect("untouched");

    let recovered = recover_interrupted_backups(&dir);
    assert_eq!(
        recovered,
        vec![RecoveredBackup {
            file_name: "SampleLive.cs3".into()
        }]
    );
    assert_eq!(
        fs::read(dir.join("SampleLive.cs3")).expect("restored"),
        b"PK working_v7"
    );
    assert!(!dir.join("SampleLive.cs3.old").exists());
    assert!(!dir.join("Other.cs3.part").exists());
    assert_eq!(
        fs::read(dir.join("Untouched.cs3")).expect("untouched"),
        b"PK ok"
    );
    let _ = fs::remove_dir_all(dir);
}

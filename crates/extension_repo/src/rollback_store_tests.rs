use std::fs;
use std::path::PathBuf;

use core_model::InstalledExtension;

use super::*;

fn temp_dir(label: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("cs_rollback_store_{label}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("dir");
    dir
}

fn sample_record(version: i64) -> InstalledExtension {
    InstalledExtension {
        file_name: "DemoPlugin.cs3".into(),
        internal_name: "DemoPlugin".into(),
        repository_url: Some("https://plugins.example.test/repo.json".into()),
        version,
        trusted: true,
        icon_url: Some("https://plugins.example.test/icon.png".into()),
        installed_at_ms: 1234,
        declared_types: Some(vec!["Movie".into()]),
        file_sha256: None,
    }
}

#[test]
fn archive_peek_list_stage_copy_and_remove_round_trip() {
    let dir = temp_dir("round_trip");
    let store = RollbackStore::new(dir.clone());
    let paths = PluginPaths::new(&dir, "DemoPlugin.cs3").expect("paths");
    fs::write(paths.backup(), b"PK v7").expect("old");
    let saved = InstalledExtension {
        file_sha256: Some(crate::digest_of_bytes(b"PK v7")),
        ..sample_record(7)
    };
    store
        .archive_backup(&paths.backup(), &saved)
        .expect("archive");

    assert_eq!(store.peek("DemoPlugin.cs3"), Some(saved.clone()));
    assert_eq!(store.list_versions().get("DemoPlugin.cs3"), Some(&7));
    assert!(!paths.backup().exists());

    let (record, staged) = store.stage_copy(&paths).expect("stage copy");
    assert_eq!(record, saved);
    assert_eq!(staged.digest(), crate::digest_of_bytes(b"PK v7"));
    assert_eq!(fs::read(paths.staged()).expect("staged"), b"PK v7");
    drop(staged);
    assert!(!paths.staged().exists(), "an unused copy is removed");

    store.remove("DemoPlugin.cs3");
    assert_eq!(store.peek("DemoPlugin.cs3"), None);
    assert!(store.list_versions().is_empty());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn rejects_unsafe_file_names_and_corrupt_metadata() {
    let dir = temp_dir("unsafe");
    let store = RollbackStore::new(dir.clone());
    assert_eq!(store.peek("../escape.cs3"), None);

    let rb = dir.join(".rollback");
    fs::create_dir_all(&rb).expect("mkdir");
    fs::write(rb.join("DemoPlugin.cs3"), b"PK v7").expect("file");
    fs::write(rb.join("DemoPlugin.cs3.json"), b"{not-json").expect("bad json");
    assert_eq!(store.peek("DemoPlugin.cs3"), None);
    assert!(store.list_versions().is_empty());
    let _ = fs::remove_dir_all(dir);
}

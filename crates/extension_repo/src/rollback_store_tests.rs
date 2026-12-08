use std::fs;
use std::path::PathBuf;

use core_model::InstalledExtension;

use super::*;
use crate::plugin_replacement::StagedPlugin;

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
fn save_peek_list_stage_restore_and_remove_round_trip() {
    let dir = temp_dir("round_trip");
    let store = RollbackStore::new(dir.clone());
    let target = dir.join("DemoPlugin.cs3");
    let part = dir.join("DemoPlugin.cs3.part");
    fs::write(&target, b"PK v7").expect("old");
    fs::write(&part, b"PK v8").expect("new");

    let backup = StagedPlugin::new(
        part,
        target.clone(),
        crate::digest_of_bytes(b"PK v8"),
        std::sync::Arc::new(crate::RealDisk),
    )
    .replace()
    .expect("replace");
    store
        .save_from_backup(backup, &sample_record(7))
        .expect("save rollback");

    assert_eq!(store.peek("DemoPlugin.cs3"), Some(sample_record(7)));
    assert_eq!(store.list_versions().get("DemoPlugin.cs3"), Some(&7));
    assert!(!dir.join("DemoPlugin.cs3.old").exists());

    let (staged, saved) = store
        .stage_restore("DemoPlugin.cs3")
        .expect("stage restore");
    assert_eq!(saved.version, 7);
    let swap_backup = staged.replace().expect("swap back");
    assert_eq!(fs::read(&target).expect("read"), b"PK v7");
    swap_backup.discard().expect("discard");

    store.remove("DemoPlugin.cs3");
    assert_eq!(store.peek("DemoPlugin.cs3"), None);
    assert!(store.list_versions().is_empty());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn rejects_unsafe_file_names_and_corrupt_metadata() {
    let dir = temp_dir("unsafe");
    let store = RollbackStore::new(dir.clone());
    assert!(store.stage_restore("../escape.cs3").is_err());
    assert_eq!(store.peek("../escape.cs3"), None);

    let rb = dir.join(".rollback");
    fs::create_dir_all(&rb).expect("mkdir");
    fs::write(rb.join("DemoPlugin.cs3"), b"PK v7").expect("file");
    fs::write(rb.join("DemoPlugin.cs3.json"), b"{not-json").expect("bad json");
    assert_eq!(store.peek("DemoPlugin.cs3"), None);
    assert!(store.list_versions().is_empty());
    let _ = fs::remove_dir_all(dir);
}

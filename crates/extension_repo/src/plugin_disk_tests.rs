use super::*;
use crate::faulty_disk::{DiskFault, FaultyDisk};

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("cs_plugin_disk_{label}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn write_durably_replaces_the_file_and_leaves_no_temp_file() {
    let dir = temp_dir("write");
    let path = dir.join("ExamplePlugin.cs3");
    fs::write(&path, b"old").unwrap();
    RealDisk.write_durably(&path, b"new bytes").unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"new bytes");
    assert_eq!(
        RealDisk.list_names(&dir).unwrap(),
        vec!["ExamplePlugin.cs3"]
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn rename_and_remove_durably_move_and_delete() {
    let dir = temp_dir("rename");
    let from = dir.join("a.cs3.part");
    let to = dir.join("a.cs3");
    fs::write(&from, b"x").unwrap();
    fs::write(&to, b"y").unwrap();
    RealDisk.rename_durably(&from, &to).unwrap();
    assert_eq!(fs::read(&to).unwrap(), b"x");
    assert!(!from.exists());
    RealDisk.remove_durably(&to).unwrap();
    RealDisk.remove_durably(&to).unwrap();
    assert!(!to.exists());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn copy_durably_copies_and_reports_a_missing_source() {
    let dir = temp_dir("copy");
    let from = dir.join("a.cs3");
    let to = dir.join("nested").join("a.cs3");
    fs::write(&from, b"PK abc").unwrap();
    RealDisk.create_dir_all(&dir.join("nested")).unwrap();
    assert!(RealDisk.copy_durably(&from, &to).unwrap());
    assert_eq!(fs::read(&to).unwrap(), b"PK abc");
    assert!(!RealDisk
        .copy_durably(&dir.join("missing.cs3"), &to)
        .unwrap());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn digest_of_matches_digest_of_bytes_and_is_none_when_missing() {
    let dir = temp_dir("digest");
    let path = dir.join("a.cs3");
    let bytes: Vec<u8> = (0..200_000_u32).map(|i| (i % 251) as u8).collect();
    fs::write(&path, &bytes).unwrap();
    assert_eq!(
        RealDisk.digest_of(&path).unwrap(),
        Some(digest_of_bytes(&bytes))
    );
    assert_eq!(RealDisk.digest_of(&dir.join("missing")).unwrap(), None);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn read_bounded_refuses_a_file_over_the_limit() {
    let dir = temp_dir("bounded");
    let path = dir.join("journal.json");
    fs::write(&path, b"0123456789").unwrap();
    assert_eq!(
        RealDisk.read_bounded(&path, 10).unwrap(),
        Some(b"0123456789".to_vec())
    );
    assert!(RealDisk.read_bounded(&path, 9).is_err());
    assert_eq!(
        RealDisk.read_bounded(&dir.join("missing"), 9).unwrap(),
        None
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn list_names_of_a_missing_folder_is_empty() {
    assert!(RealDisk
        .list_names(Path::new("/definitely/not/a/folder/for/plugins"))
        .unwrap()
        .is_empty());
}

#[test]
fn faulty_disk_fail_at_breaks_one_call_and_changes_nothing() {
    let dir = temp_dir("fail_at");
    let disk = FaultyDisk::new(DiskFault::FailAt(1));
    disk.write_durably(&dir.join("a"), b"1").unwrap();
    assert!(disk.write_durably(&dir.join("b"), b"2").is_err());
    disk.write_durably(&dir.join("c"), b"3").unwrap();
    assert!(!dir.join("b").exists());
    assert_eq!(disk.mutating_calls(), 3);
    assert!(!disk.is_dead());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn faulty_disk_die_at_breaks_every_later_call() {
    let dir = temp_dir("die_at");
    let disk = FaultyDisk::new(DiskFault::DieAt(1));
    disk.write_durably(&dir.join("a"), b"1").unwrap();
    assert!(disk.rename_durably(&dir.join("a"), &dir.join("b")).is_err());
    assert!(disk.remove_durably(&dir.join("a")).is_err());
    assert!(disk.is_dead());
    assert!(dir.join("a").exists());
    assert_eq!(
        disk.read_bounded(&dir.join("a"), 10).unwrap(),
        Some(b"1".to_vec())
    );
    let _ = fs::remove_dir_all(dir);
}

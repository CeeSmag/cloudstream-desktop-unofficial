use std::fs;
use std::path::PathBuf;

use super::*;
use crate::plugin_disk::RealDisk;

fn temp_dir(label: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("cs_change_journal_{label}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn version(version: i64, byte: u8) -> RecordedFile {
    RecordedFile::new(
        &InstalledExtension {
            file_name: "ExamplePlugin.cs3".into(),
            internal_name: "ExamplePlugin".into(),
            version,
            ..InstalledExtension::default()
        },
        FileDigest::from_bytes([byte; 32]),
    )
}

fn update_journal() -> ChangeJournal {
    ChangeJournal::new(ChangeKind::Update, Some(version(7, 7)), version(8, 8))
}

#[test]
fn recorded_file_writes_its_digest_into_the_record() {
    let file = version(7, 7);
    assert_eq!(file.record.file_sha256, Some(file.digest));
}

#[test]
fn write_then_read_round_trips_and_remove_clears_it() {
    let dir = temp_dir("round_trip");
    let paths = PluginPaths::new(&dir, "ExamplePlugin.cs3").unwrap();
    write_journal(&RealDisk, &paths, &update_journal()).unwrap();
    assert_eq!(
        read_journal(&RealDisk, &paths).unwrap(),
        JournalRead::Found(Box::new(update_journal()))
    );
    assert_eq!(
        journaled_file_names(&RealDisk, &dir).unwrap(),
        vec!["ExamplePlugin.cs3"]
    );
    remove_journal(&RealDisk, &paths).unwrap();
    assert_eq!(
        read_journal(&RealDisk, &paths).unwrap(),
        JournalRead::Missing
    );
    assert!(journaled_file_names(&RealDisk, &dir).unwrap().is_empty());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn damaged_foreign_or_inconsistent_journals_are_unreadable() {
    let dir = temp_dir("unreadable");
    let paths = PluginPaths::new(&dir, "ExamplePlugin.cs3").unwrap();
    fs::create_dir_all(paths.journal_dir()).unwrap();
    let mut other_schema = serde_json::to_value(update_journal()).unwrap();
    other_schema["schema"] = 99.into();
    let mut other_file = update_journal();
    other_file.next.record.file_name = "OtherPlugin.cs3".into();
    let mut wrong_digest = update_journal();
    wrong_digest.next.record.file_sha256 = Some(FileDigest::from_bytes([1; 32]));
    let mut install_with_previous = update_journal();
    install_with_previous.kind = ChangeKind::Install;
    let cases: Vec<Vec<u8>> = vec![
        b"{ not json".to_vec(),
        serde_json::to_vec(&other_schema).unwrap(),
        serde_json::to_vec(&other_file).unwrap(),
        serde_json::to_vec(&wrong_digest).unwrap(),
        serde_json::to_vec(&install_with_previous).unwrap(),
        vec![b' '; usize::try_from(MAX_JOURNAL_BYTES).unwrap() + 1],
    ];
    for (index, bytes) in cases.iter().enumerate() {
        fs::write(paths.journal(), bytes).unwrap();
        assert!(
            matches!(
                read_journal(&RealDisk, &paths).unwrap(),
                JournalRead::Unreadable(_)
            ),
            "case {index}"
        );
    }
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn journaled_file_names_skips_files_that_are_not_safe_plugin_journals() {
    let dir = temp_dir("names");
    let journals = dir.join(crate::plugin_paths::JOURNAL_DIR);
    fs::create_dir_all(&journals).unwrap();
    for name in [
        "ExamplePlugin.cs3.json",
        "notes.txt",
        "..cs3.json",
        "a b.cs3.json",
    ] {
        fs::write(journals.join(name), b"{}").unwrap();
    }
    assert_eq!(
        journaled_file_names(&RealDisk, &dir).unwrap(),
        vec!["ExamplePlugin.cs3"]
    );
    let _ = fs::remove_dir_all(dir);
}

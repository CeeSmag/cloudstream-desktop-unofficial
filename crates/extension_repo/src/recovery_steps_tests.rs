use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use core_model::InstalledExtension;

use super::*;
use crate::change_journal::{write_journal, ChangeJournal, ChangeKind, RecordedFile};
use crate::faulty_disk::{DiskFault, FaultyDisk};
use crate::plugin_disk::{digest_of_bytes, RealDisk};
use crate::recovery_plan::{plan_recovery, RecoveryFacts, RecoveryOutcome};

const OLD: &[u8] = b"PK version 7";
const NEW: &[u8] = b"PK version 8";

struct Folder {
    dir: PathBuf,
    paths: PluginPaths,
}

impl Folder {
    fn new(label: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("cs_recovery_steps_{label}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let paths = PluginPaths::new(&dir, "ExamplePlugin.cs3").unwrap();
        Self { dir, paths }
    }

    fn archive(&self, disk: Arc<dyn PluginDisk>) -> RollbackStore {
        RollbackStore::with_disk(self.dir.clone(), disk)
    }

    /// Recovers with `disk` against SQLite holding `recorded`.
    fn recover(&self, disk: Arc<dyn PluginDisk>, recorded: &InstalledExtension) -> RecoveryOutcome {
        let facts = read_disk_facts(disk.as_ref(), &self.paths).unwrap();
        let plan = plan_recovery(&RecoveryFacts {
            journal: &facts.journal,
            recorded: Some(recorded),
            target: facts.target,
            backup: facts.backup,
            has_staged: facts.has_staged,
        });
        let archive = self.archive(Arc::clone(&disk));
        // A failing disk may stop part way; that is the point of these tests.
        let _ = run_recovery_steps(disk.as_ref(), &self.paths, &archive, &plan.steps);
        plan.outcome
    }

    fn leftovers(&self) -> Vec<PathBuf> {
        [
            self.paths.backup(),
            self.paths.staged(),
            self.paths.journal(),
        ]
        .into_iter()
        .filter(|path| path.exists())
        .collect()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn version(number: i64, bytes: &[u8]) -> RecordedFile {
    RecordedFile::new(
        &InstalledExtension {
            file_name: "ExamplePlugin.cs3".into(),
            internal_name: "ExamplePlugin".into(),
            version: number,
            ..InstalledExtension::default()
        },
        digest_of_bytes(bytes),
    )
}

/// The files of an update caught right after the swap: new file in place, old one as backup.
fn swapped_update(folder: &Folder) {
    let journal = ChangeJournal::new(ChangeKind::Update, Some(version(7, OLD)), version(8, NEW));
    write_journal(&RealDisk, &folder.paths, &journal).unwrap();
    fs::write(folder.paths.target(), NEW).unwrap();
    fs::write(folder.paths.backup(), OLD).unwrap();
    fs::write(folder.paths.staged(), b"PK half").unwrap();
}

#[test]
fn committed_update_rolls_forward_from_a_crash_at_every_step() {
    for crash_at in 0..8 {
        let folder = Folder::new(&format!("forward_{crash_at}"));
        swapped_update(&folder);
        let committed = version(8, NEW).record;
        let dying: Arc<dyn PluginDisk> = Arc::new(FaultyDisk::new(DiskFault::DieAt(crash_at)));
        folder.recover(dying, &committed);
        let outcome = folder.recover(Arc::new(RealDisk), &committed);
        assert!(
            matches!(outcome, RecoveryOutcome::RolledForward { version: 8, .. })
                || outcome == RecoveryOutcome::Consistent,
            "crash at {crash_at}: {outcome:?}"
        );
        assert_eq!(fs::read(folder.paths.target()).unwrap(), NEW);
        assert!(folder.leftovers().is_empty(), "crash at {crash_at}");
        let saved = folder.archive(Arc::new(RealDisk)).peek("ExamplePlugin.cs3");
        assert_eq!(
            saved.map(|record| record.version),
            Some(7),
            "crash at {crash_at}"
        );
        let archived = folder.dir.join(".rollback").join("ExamplePlugin.cs3");
        assert_eq!(fs::read(archived).unwrap(), OLD);
    }
}

#[test]
fn uncommitted_update_rolls_back_from_a_crash_at_every_step() {
    for crash_at in 0..6 {
        let folder = Folder::new(&format!("back_{crash_at}"));
        swapped_update(&folder);
        let previous = version(7, OLD).record;
        let dying: Arc<dyn PluginDisk> = Arc::new(FaultyDisk::new(DiskFault::DieAt(crash_at)));
        folder.recover(dying, &previous);
        folder.recover(Arc::new(RealDisk), &previous);
        assert_eq!(
            fs::read(folder.paths.target()).unwrap(),
            OLD,
            "crash at {crash_at}"
        );
        assert!(folder.leftovers().is_empty(), "crash at {crash_at}");
        assert!(folder
            .archive(Arc::new(RealDisk))
            .peek("ExamplePlugin.cs3")
            .is_none());
    }
}

#[test]
fn archive_backup_cut_after_the_metadata_is_never_offered_and_finishes_later() {
    let folder = Folder::new("archive_cut");
    fs::write(folder.paths.backup(), OLD).unwrap();
    let previous = version(7, OLD).record;
    // Call 0 creates the folder, 1 writes the metadata, 2 would move the file.
    let cut = folder.archive(Arc::new(FaultyDisk::new(DiskFault::DieAt(2))));
    assert!(cut
        .archive_backup(&folder.paths.backup(), &previous)
        .is_err());
    let real = folder.archive(Arc::new(RealDisk));
    assert!(real.peek("ExamplePlugin.cs3").is_none());
    assert!(folder.paths.backup().exists());
    real.archive_backup(&folder.paths.backup(), &previous)
        .unwrap();
    assert_eq!(real.peek("ExamplePlugin.cs3").unwrap().version, 7);
}

#[test]
fn stage_copy_copies_the_saved_version_and_refuses_a_damaged_one() {
    let folder = Folder::new("stage_copy");
    fs::write(folder.paths.backup(), OLD).unwrap();
    let archive = folder.archive(Arc::new(RealDisk));
    archive
        .archive_backup(&folder.paths.backup(), &version(7, OLD).record)
        .unwrap();
    let (saved, digest) = archive
        .stage_copy("ExamplePlugin.cs3", &folder.paths.staged())
        .unwrap();
    assert_eq!((saved.version, digest), (7, digest_of_bytes(OLD)));
    assert_eq!(fs::read(folder.paths.staged()).unwrap(), OLD);

    fs::write(
        folder.dir.join(".rollback").join("ExamplePlugin.cs3"),
        b"PK tampered",
    )
    .unwrap();
    assert!(archive
        .stage_copy("ExamplePlugin.cs3", &folder.paths.staged())
        .is_err());
    assert!(
        !folder.paths.staged().exists(),
        "a damaged copy is not left staged"
    );
}

#[test]
fn forget_removes_the_saved_version_and_tolerates_none() {
    let folder = Folder::new("forget");
    fs::write(folder.paths.backup(), OLD).unwrap();
    let archive = folder.archive(Arc::new(RealDisk));
    archive
        .archive_backup(&folder.paths.backup(), &version(7, OLD).record)
        .unwrap();
    archive.forget("ExamplePlugin.cs3").unwrap();
    archive.forget("ExamplePlugin.cs3").unwrap();
    assert!(archive.peek("ExamplePlugin.cs3").is_none());
    assert!(archive.list_versions().is_empty());
}

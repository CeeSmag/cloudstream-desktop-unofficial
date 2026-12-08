//! Every change (install, update, reinstall, revert) is broken at every disk write: once as a disk
//! error (the app goes on), once as a power cut (the app starts again). Afterwards the plugin is
//! wholly the old version or wholly the new one, and the new one only if the change said it
//! succeeded (invariants I1-I5 of `docs/PLUGIN_UPDATES.md`).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use core_model::{FileDigest, PluginListing};
use extension_api::ProviderGateway;
use extension_repo::{
    digest_of_bytes, DiskFault, ExtensionInstaller, FaultyDisk, HttpFetcher, PluginDisk, RealDisk,
    RepoError,
};
use storage::{Database, InstalledExtensionStore};

use super::*;
use crate::test_support::{FakeGateway, FixedClock};
use crate::{Clock, PluginHit};

const REPOSITORY: &str = "https://plugins.example.test/repo.json";
const FILE: &str = "SampleLive.cs3";
/// More disk writes than any change makes; a loop that reaches it never ran a change unbroken.
const MAX_WRITES: usize = 40;

/// Serves `PK v<n>` for `…/SampleLive-v<n>.cs3`.
struct VersionedFetcher;

impl HttpFetcher for VersionedFetcher {
    fn get_bytes(&self, url: &str) -> Result<Vec<u8>, RepoError> {
        let version = url
            .rsplit("-v")
            .next()
            .and_then(|tail| tail.strip_suffix(".cs3"))
            .unwrap_or("?");
        Ok(format!("PK v{version}").into_bytes())
    }
}

fn hit(version: i64) -> PluginHit {
    PluginHit {
        repository_url: REPOSITORY.to_owned(),
        repository_name: "Example videos".to_owned(),
        repository_icon_url: None,
        plugin: PluginListing {
            internal_name: "SampleLive".to_owned(),
            url: format!("https://plugins.example.test/SampleLive-v{version}.cs3"),
            version,
            tv_types: vec!["Live".into()],
            ..PluginListing::default()
        },
    }
}

fn bytes_of(version: i64) -> Vec<u8> {
    format!("PK v{version}").into_bytes()
}

/// One app data folder and database, shared by the "runs" of the app that use it.
struct Folder {
    dir: PathBuf,
    database: Arc<Database>,
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

/// One run of the app: a service and the plugin runtime it talks to.
struct Run {
    service: ExtensionService,
    gateway: Arc<FakeGateway>,
}

impl Folder {
    fn new(label: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let unique = NEXT.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!(
            "cs_plugin_change_{label}_{}_{unique}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        Self {
            dir,
            database: Arc::new(Database::open_in_memory().expect("db")),
        }
    }

    /// Starts the app on this folder: recovery runs and installed plugins load.
    fn start(&self, disk: Arc<dyn PluginDisk>) -> Run {
        let gateway = Arc::new(FakeGateway::default());
        let installer = ExtensionInstaller::new(
            Arc::new(VersionedFetcher) as Arc<dyn HttpFetcher>,
            self.dir.clone(),
        )
        .with_disk(disk);
        let service = ExtensionService::new(
            Arc::clone(&gateway) as Arc<dyn ProviderGateway>,
            installer,
            InstalledExtensionStore::new(Arc::clone(&self.database)),
            Arc::new(FixedClock::at(5_000)) as Arc<dyn Clock>,
        );
        service.load_installed().expect("loads installed plugins");
        Run { service, gateway }
    }

    fn file(&self, name: &str) -> Option<Vec<u8>> {
        fs::read(self.dir.join(name)).ok()
    }
}

/// Where the plugin should stand: its recorded version and the version kept for "Revert".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct State {
    version: Option<i64>,
    archived: Option<i64>,
}

#[derive(Debug, Clone, Copy)]
enum Change {
    Install,
    Update,
    Reinstall,
    Revert,
}

impl Change {
    const ALL: [Self; 4] = [Self::Install, Self::Update, Self::Reinstall, Self::Revert];

    /// Puts the folder in the state the change starts from.
    fn prepare(self, folder: &Folder) {
        let run = folder.start(Arc::new(RealDisk));
        match self {
            Self::Install => {}
            Self::Update | Self::Reinstall => install(&run, 7),
            Self::Revert => {
                install(&run, 7);
                let record = run.service.recorded(FILE).expect("recorded");
                run.service.update(&record, &hit(8)).expect("updates");
            }
        }
    }

    fn before(self) -> State {
        match self {
            Self::Install => State {
                version: None,
                archived: None,
            },
            Self::Update | Self::Reinstall => State {
                version: Some(7),
                archived: None,
            },
            Self::Revert => State {
                version: Some(8),
                archived: Some(7),
            },
        }
    }

    fn after(self) -> State {
        match self {
            Self::Install => State {
                version: Some(7),
                archived: None,
            },
            Self::Update | Self::Reinstall => State {
                version: Some(8),
                archived: Some(7),
            },
            Self::Revert => State {
                version: Some(7),
                archived: None,
            },
        }
    }

    /// Runs the change; `Err` carries where the previous version stands, when the change says.
    fn run(self, service: &ExtensionService) -> Result<(), Option<RollbackOutcome>> {
        match self {
            Self::Install => service
                .install(&hit(7).plugin, REPOSITORY)
                .map(drop)
                .map_err(|_| None),
            Self::Reinstall => service
                .install(&hit(8).plugin, REPOSITORY)
                .map(drop)
                .map_err(|_| None),
            Self::Update => {
                let record = service.recorded(FILE).map_err(|_| None)?;
                service
                    .update_checked(&record, &hit(8))
                    .map(drop)
                    .map_err(|rollback| Some(rollback.rollback))
            }
            Self::Revert => service.rollback_version(FILE).map(drop).map_err(|_| None),
        }
    }
}

fn install(run: &Run, version: i64) {
    run.service
        .install(&hit(version).plugin, REPOSITORY)
        .expect("installs");
}

/// Everything I1-I5 says about a plugin that has settled in `expected`.
fn assert_settled(folder: &Folder, run: &Run, expected: State, context: &str) {
    let record = run.service.recorded_if_any(FILE).expect("reads records");
    assert_eq!(
        record.as_ref().map(|r| r.version),
        expected.version,
        "{context}: recorded version"
    );
    match &record {
        Some(record) => assert_installed(folder, run, record, context),
        None => {
            assert_eq!(
                folder.file(FILE),
                None,
                "{context}: no file without a record"
            );
            assert!(
                run.service.providers().is_empty(),
                "{context}: no providers without a record"
            );
        }
    }
    assert_no_leftovers(folder, context);
    assert_eq!(
        run.service.rollback_versions().get(FILE).copied(),
        expected.archived,
        "{context}: I4 revert copy"
    );
    assert!(
        run.service.held_back_plugins().is_empty(),
        "{context}: nothing quarantined"
    );
}

/// I1 and I5: the file is the recorded version and that is what the runtime loaded.
fn assert_installed(folder: &Folder, run: &Run, record: &InstalledExtension, context: &str) {
    let bytes = bytes_of(record.version);
    assert_eq!(
        folder.file(FILE).as_deref(),
        Some(bytes.as_slice()),
        "{context}: I1 file is the recorded version"
    );
    assert_eq!(
        record.file_sha256,
        Some(digest_of_bytes(&bytes)),
        "{context}: I1 digest recorded"
    );
    let providers: Vec<String> = run
        .service
        .providers()
        .into_iter()
        .map(|p| p.name)
        .collect();
    assert_eq!(providers, ["SampleLive"], "{context}: I5 offered once");
    assert_eq!(
        loaded_bytes(run, &folder.dir),
        Some(bytes),
        "{context}: I5 runtime loaded the recorded file"
    );
}

/// I3: no download, backup or journal is left.
fn assert_no_leftovers(folder: &Folder, context: &str) {
    for leftover in [
        "SampleLive.cs3.part",
        "SampleLive.cs3.old",
        ".journal/SampleLive.cs3.json",
    ] {
        assert_eq!(
            folder.file(leftover),
            None,
            "{context}: I3 {leftover} left behind"
        );
    }
}

fn loaded_bytes(run: &Run, dir: &Path) -> Option<Vec<u8>> {
    let path = dir.join(FILE).to_string_lossy().into_owned();
    run.gateway.loaded_bytes.lock().ok()?.get(&path).cloned()
}

/// Runs `change` on a disk that goes wrong as `fault`; the number of writes it made.
fn broken_run(change: Change, fault: DiskFault, label: &str) -> usize {
    let folder = Folder::new(label);
    change.prepare(&folder);
    let disk = Arc::new(FaultyDisk::new(fault));
    let run = folder.start(Arc::clone(&disk) as Arc<dyn PluginDisk>);
    assert_eq!(
        disk.mutating_calls(),
        0,
        "{label}: a clean start writes nothing"
    );
    let result = change.run(&run.service);
    let writes = disk.mutating_calls();
    let context = format!("{label} {change:?} {fault:?} -> {result:?}");
    match fault {
        DiskFault::FailAt(_) => after_disk_error(&folder, &run, change, &result, &context),
        DiskFault::DieAt(_) | DiskFault::Never => {}
    }
    // Start again on a healthy disk: recovery must settle on what the change reported.
    drop(run);
    let restarted = folder.start(Arc::new(RealDisk));
    let expected = if result.is_ok() {
        change.after()
    } else {
        change.before()
    };
    assert_settled(
        &folder,
        &restarted,
        expected,
        &format!("{context}, after a restart"),
    );
    writes
}

fn after_disk_error(
    folder: &Folder,
    run: &Run,
    change: Change,
    result: &Result<(), Option<RollbackOutcome>>,
    context: &str,
) {
    match result {
        // One write failed and the rest worked: the old version is back at once, nothing left.
        Err(rollback) => {
            assert!(
                matches!(rollback, None | Some(RollbackOutcome::Restored)),
                "{context}: rollback must be verified"
            );
            assert_settled(folder, run, change.before(), context);
        }
        // Committed; a failed finishing step is only cleaned at the next start.
        Ok(()) => {
            let record = run.service.recorded_if_any(FILE).expect("reads");
            assert_eq!(
                record.map(|r| r.version),
                change.after().version,
                "{context}"
            );
        }
    }
}

/// Breaks `change` at write 0, 1, 2, ... until a run makes fewer writes than the fault waits for.
fn break_at_every_write(change: Change, fault: fn(usize) -> DiskFault, label: &str) {
    for at in 0..MAX_WRITES {
        let writes = broken_run(change, fault(at), &format!("{label}_{at}"));
        if writes <= at {
            assert!(at > 2, "{label}: {change:?} made only {writes} writes");
            return;
        }
    }
    panic!("{label}: {change:?} still writing after {MAX_WRITES} writes");
}

#[test]
fn every_change_survives_a_disk_error_at_every_write() {
    for change in Change::ALL {
        break_at_every_write(change, DiskFault::FailAt, &format!("fail_{change:?}"));
    }
}

#[test]
fn every_change_survives_a_power_cut_at_every_write() {
    for change in Change::ALL {
        break_at_every_write(change, DiskFault::DieAt, &format!("die_{change:?}"));
    }
}

#[test]
fn an_unbroken_change_settles_at_once() {
    for change in Change::ALL {
        let folder = Folder::new(&format!("clean_{change:?}"));
        change.prepare(&folder);
        let run = folder.start(Arc::new(RealDisk));
        assert_settled(
            &folder,
            &run,
            change.before(),
            &format!("{change:?} before"),
        );
        change.run(&run.service).expect("changes");
        assert_settled(&folder, &run, change.after(), &format!("{change:?} after"));
    }
}

/// Fails every write into the "Revert" archive: what the old app did after SQLite had committed.
struct NoArchiveDisk;

impl PluginDisk for NoArchiveDisk {
    fn write_durably(&self, path: &Path, bytes: &[u8]) -> Result<(), RepoError> {
        if path
            .components()
            .any(|part| part.as_os_str() == ".rollback")
        {
            return Err(RepoError::Disk {
                path: path.to_path_buf(),
                source: std::io::Error::other("archive unavailable"),
            });
        }
        RealDisk.write_durably(path, bytes)
    }
    fn rename_durably(&self, from: &Path, to: &Path) -> Result<(), RepoError> {
        RealDisk.rename_durably(from, to)
    }
    fn remove_durably(&self, path: &Path) -> Result<(), RepoError> {
        RealDisk.remove_durably(path)
    }
    fn create_dir_all(&self, path: &Path) -> Result<(), RepoError> {
        RealDisk.create_dir_all(path)
    }
    fn read_bounded(&self, path: &Path, limit: u64) -> Result<Option<Vec<u8>>, RepoError> {
        RealDisk.read_bounded(path, limit)
    }
    fn digest_of(&self, path: &Path) -> Result<Option<FileDigest>, RepoError> {
        RealDisk.digest_of(path)
    }
    fn list_names(&self, dir: &Path) -> Result<Vec<String>, RepoError> {
        RealDisk.list_names(dir)
    }
}

#[test]
fn an_update_whose_old_version_cannot_be_archived_is_never_undone_at_the_next_start() {
    let folder = Folder::new("no_archive");
    Change::Update.prepare(&folder);
    let run = folder.start(Arc::new(NoArchiveDisk));
    Change::Update
        .run(&run.service)
        .expect("the update is recorded");
    assert_eq!(folder.file(FILE), Some(bytes_of(8)));
    drop(run);

    let restarted = folder.start(Arc::new(RealDisk));
    assert_settled(
        &folder,
        &restarted,
        Change::Update.after(),
        "after a restart",
    );
}

/// A quarantined plugin is neither updated nor loaded by a trust change.
fn assert_changes_refused(run: &Run) {
    let record = run.service.recorded(FILE).expect("record kept");
    let refused = run.service.update(&record, &hit(9)).expect_err("refused");
    assert!(
        matches!(refused, ServiceError::NeedsReinstall { .. }),
        "{refused}"
    );
    let trust = run
        .service
        .set_trusted(&record, true)
        .expect_err("not loaded");
    assert!(
        matches!(trust, ServiceError::NeedsReinstall { .. }),
        "{trust}"
    );
    assert!(
        run.service.providers().is_empty(),
        "trusting it does not load it"
    );
}

#[test]
fn a_file_changed_behind_the_apps_back_is_quarantined_not_loaded() {
    let folder = Folder::new("tampered");
    Change::Update.prepare(&folder);
    fs::write(folder.dir.join(FILE), b"PK something else").expect("tamper");

    let run = folder.start(Arc::new(RealDisk));
    assert!(
        run.service.providers().is_empty(),
        "a mismatched file is not loaded"
    );
    assert!(run.service.held_back_plugins().contains_key(FILE));
    assert!(
        matches!(
            support_of_file(&run),
            Some(crate::Support::NeedsReinstall(_))
        ),
        "its row says it needs reinstalling"
    );
    assert_changes_refused(&run);

    // Installing it again is the way out.
    run.service
        .install(&hit(9).plugin, REPOSITORY)
        .expect("reinstalls");
    assert_eq!(folder.file(FILE), Some(bytes_of(9)));
    assert!(run.service.held_back_plugins().is_empty());
    assert!(!matches!(
        support_of_file(&run),
        Some(crate::Support::NeedsReinstall(_))
    ));
    assert_eq!(run.service.recorded(FILE).expect("record").version, 9);
}

/// What the Extensions row would show for `FILE`.
fn support_of_file(run: &Run) -> Option<crate::Support> {
    run.service
        .installed_with_status()
        .expect("statuses")
        .into_iter()
        .find(|status| status.extension.file_name == FILE)
        .map(|status| status.support)
}

#[test]
fn a_dropped_unfinished_change_is_undone() {
    let folder = Folder::new("dropped");
    Change::Update.prepare(&folder);
    let run = folder.start(Arc::new(RealDisk));
    let current = run.service.prepare_change(FILE).expect("prepared");
    let staged = run
        .service
        .installer
        .download_staged(&hit(8).plugin, REPOSITORY)
        .expect("staged");
    let plan = ChangePlan {
        kind: extension_repo::ChangeKind::Update,
        label: "SampleLive".into(),
        next: InstalledExtension {
            version: 8,
            ..current.clone()
        },
        previous: Some(current),
        verdict: None,
    };
    let swapped = run
        .service
        .journal_change(plan, staged)
        .ok()
        .expect("journaled")
        .swap()
        .ok()
        .expect("swapped");
    drop(swapped);
    assert_settled(&folder, &run, Change::Update.before(), "after the drop");
}

// ---- Races (invariant I6: one change per plugin at a time, across threads and windows) ----

/// Longest a race test may take before it counts as a deadlock.
const JOIN_LIMIT: std::time::Duration = std::time::Duration::from_secs(20);

/// Runs `jobs` on their own threads and waits for all of them, failing on a deadlock.
fn run_all(jobs: Vec<Box<dyn FnOnce() + Send>>) {
    let (done, finished) = std::sync::mpsc::channel();
    let count = jobs.len();
    for job in jobs {
        let done = done.clone();
        std::thread::spawn(move || {
            job();
            let _ = done.send(());
        });
    }
    for _ in 0..count {
        finished.recv_timeout(JOIN_LIMIT).expect("no deadlock");
    }
}

/// Whatever version won, the plugin settled on it: I1, I3, nothing quarantined.
fn assert_settled_on_any_version(folder: &Folder, context: &str) {
    let run = folder.start(Arc::new(RealDisk));
    let record = run.service.recorded(FILE).expect("still installed");
    assert_installed(folder, &run, &record, context);
    assert_no_leftovers(folder, context);
    assert!(run.service.held_back_plugins().is_empty(), "{context}");
}

#[test]
fn a_stale_record_never_undoes_a_committed_update() {
    let folder = Folder::new("stale_trust");
    Change::Update.prepare(&folder);
    let run = folder.start(Arc::new(RealDisk));
    let stale = run.service.recorded(FILE).expect("v7");
    Change::Update.run(&run.service).expect("updates to v8");

    // The Extensions page still shows the v7 row when the viewer flips "trusted".
    run.service.set_trusted(&stale, true).expect("trusts");
    let record = run.service.recorded(FILE).expect("record");
    assert!(record.trusted);
    assert_settled(
        &folder,
        &run,
        Change::Update.after(),
        "after trusting a stale row",
    );
}

#[test]
fn two_windows_updating_one_plugin_settle_on_one_version() {
    for round in 0..10 {
        let folder = Folder::new(&format!("two_windows_{round}"));
        Change::Update.prepare(&folder);
        let windows = [
            folder.start(Arc::new(RealDisk)),
            folder.start(Arc::new(RealDisk)),
        ];
        let jobs: Vec<Box<dyn FnOnce() + Send>> = windows
            .iter()
            .zip([8, 9])
            .map(|(window, version)| {
                let service = window.service.clone();
                Box::new(move || {
                    let record = service.recorded(FILE).expect("record");
                    if let Err(failure) = service.update_checked(&record, &hit(version)) {
                        assert!(
                            matches!(*failure.cause, ServiceError::Busy(_)),
                            "only a busy refusal is expected: {}",
                            failure.cause
                        );
                    }
                }) as Box<dyn FnOnce() + Send>
            })
            .collect();
        run_all(jobs);
        drop(windows);
        assert_settled_on_any_version(&folder, &format!("round {round}"));
    }
}

#[test]
fn startup_loading_while_updates_run_stays_consistent() {
    let folder = Folder::new("load_vs_update");
    Change::Update.prepare(&folder);
    let run = folder.start(Arc::new(RealDisk));
    let loader = run.service.clone();
    let updater = run.service.clone();
    run_all(vec![
        Box::new(move || {
            for _ in 0..30 {
                loader.load_installed().expect("loads");
            }
        }),
        Box::new(move || {
            for version in 8..38 {
                let record = updater.recorded(FILE).expect("record");
                updater.update(&record, &hit(version)).expect("updates");
            }
        }),
    ]);
    let record = run.service.recorded(FILE).expect("record");
    assert_eq!(record.version, 37);
    assert_installed(&folder, &run, &record, "after the race");
    assert_no_leftovers(&folder, "after the race");
}

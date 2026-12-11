use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

use extension_api::ProviderGateway;
use extension_repo::{ExtensionInstaller, HttpFetcher, RepoError};
use storage::{Database, InstalledExtensionStore};

use super::*;
use crate::test_support::{FakeGateway, FixedClock};
use crate::Clock;

const REPOSITORY: &str = "https://plugins.example.test/repo.json";
/// Longest a race test may take before it counts as a deadlock. Generous: every round of the
/// stress test writes and syncs real files (and on Linux their folder too), so its time follows the
/// disk: 5 s on Windows, 5 to 17 s on WSL 2's virtual disk, where 20 s timed out one run in six.
/// A deadlock never finishes, so a longer limit only makes it slower to report.
const JOIN_LIMIT: Duration = Duration::from_secs(60);

/// Serves `PK v<n>` for `…/SampleLive-v<n>.cs3`, so a file's bytes tell which version it is;
/// fails every download while `offline` is set.
#[derive(Default)]
struct VersionedFetcher {
    offline: AtomicBool,
}

impl HttpFetcher for VersionedFetcher {
    fn get_bytes(&self, url: &str) -> Result<Vec<u8>, RepoError> {
        if self.offline.load(Ordering::SeqCst) {
            return Err(RepoError::Download {
                url: url.to_owned(),
                reason: "offline".into(),
            });
        }
        let version = url
            .rsplit("-v")
            .next()
            .and_then(|tail| tail.strip_suffix(".cs3"))
            .unwrap_or("?");
        Ok(format!("PK v{version}").into_bytes())
    }
}

struct Setup {
    service: ExtensionService,
    gateway: Arc<FakeGateway>,
    fetcher: Arc<VersionedFetcher>,
    dir: PathBuf,
}

impl Drop for Setup {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn setup(label: &str) -> Setup {
    let dir = std::env::temp_dir().join(format!("cs_ext_update_{label}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let gateway = Arc::new(FakeGateway::default());
    let fetcher = Arc::new(VersionedFetcher::default());
    let store = InstalledExtensionStore::new(Arc::new(Database::open_in_memory().expect("db")));
    let service = ExtensionService::new(
        Arc::clone(&gateway) as Arc<dyn ProviderGateway>,
        ExtensionInstaller::new(Arc::clone(&fetcher) as Arc<dyn HttpFetcher>, dir.clone()),
        store,
        Arc::new(FixedClock::at(5_000)) as Arc<dyn Clock>,
    );
    Setup {
        service,
        gateway,
        fetcher,
        dir,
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

impl Setup {
    fn install(&self, version: i64) -> InstalledExtension {
        self.service
            .install(&hit(version).plugin, REPOSITORY)
            .expect("installs");
        self.record().expect("recorded")
    }

    fn record(&self) -> Option<InstalledExtension> {
        self.service.installed().expect("list").into_iter().next()
    }

    fn file(&self, extension: &str) -> Option<Vec<u8>> {
        fs::read(self.dir.join(format!("SampleLive.{extension}"))).ok()
    }

    fn provider_names(&self) -> Vec<String> {
        self.service
            .providers()
            .into_iter()
            .map(|p| p.name)
            .collect()
    }
}

#[test]
fn update_records_the_new_version() {
    let setup = setup("version");
    let record = setup.install(2);
    let providers = setup.service.update(&record, &hit(4)).expect("updates");
    assert_eq!(providers.len(), 1);
    assert_eq!(setup.record().map(|r| r.version), Some(4));
    assert_eq!(setup.file("cs3").as_deref(), Some(&b"PK v4"[..]));
    assert_eq!(setup.file("cs3.old"), None, "the backup is deleted");
    assert_eq!(setup.provider_names(), ["SampleLive"]);
}

#[test]
fn update_keeps_the_plugin_trusted() {
    let setup = setup("trusted");
    setup
        .service
        .install_trusted(&hit(2).plugin, REPOSITORY)
        .expect("installs trusted");
    let record = setup.record().expect("recorded");
    setup.service.update(&record, &hit(3)).expect("updates");
    let updated = setup.record().expect("recorded");
    assert!(updated.trusted);
    assert_eq!(updated.installed_at_ms, record.installed_at_ms);
    let loads = setup.gateway.loaded_paths.lock().expect("lock");
    assert!(loads.last().is_some_and(|(_, trusted)| *trusted));
}

#[test]
fn update_unloads_before_replacing() {
    let setup = setup("unload_first");
    let record = setup.install(2);
    let bytes_at_unload = Arc::new(Mutex::new(None));
    let seen = Arc::clone(&bytes_at_unload);
    let file = setup.dir.join("SampleLive.cs3");
    *setup.gateway.on_unload.lock().expect("lock") = Some(Box::new(move || {
        *seen.lock().expect("lock") = fs::read(&file).ok();
    }));
    setup.service.update(&record, &hit(3)).expect("updates");
    assert_eq!(
        bytes_at_unload.lock().expect("lock").as_deref(),
        Some(&b"PK v2"[..]),
        "the old file is still in place while the runtime unloads it"
    );
}

#[test]
fn update_refused_restores_the_old_file_record_and_providers() {
    let setup = setup("refused");
    let record = setup.install(2);
    *setup.gateway.refused_contents.lock().expect("lock") = Some(b"PK v3".to_vec());
    let error = setup.service.update(&record, &hit(3)).expect_err("refused");
    assert!(matches!(error, ServiceError::SecurityBlocked(_)), "{error}");
    assert_eq!(setup.record().map(|r| r.version), Some(2));
    assert_eq!(setup.file("cs3").as_deref(), Some(&b"PK v2"[..]));
    assert_eq!(setup.file("cs3.old"), None);
    assert_eq!(setup.provider_names(), ["SampleLive"]);
}

#[test]
fn update_failed_download_changes_nothing() {
    let setup = setup("offline");
    let record = setup.install(2);
    setup.gateway.unloaded_paths.lock().expect("lock").clear();
    setup.fetcher.offline.store(true, Ordering::SeqCst);
    assert!(setup.service.update(&record, &hit(3)).is_err());
    assert!(setup
        .gateway
        .unloaded_paths
        .lock()
        .expect("lock")
        .is_empty());
    assert_eq!(setup.record().map(|r| r.version), Some(2));
    assert_eq!(setup.file("cs3").as_deref(), Some(&b"PK v2"[..]));
    assert_eq!(setup.file("cs3.part"), None);
    assert_eq!(setup.provider_names(), ["SampleLive"]);
}

#[test]
fn update_other_repository_returns_not_found() {
    let setup = setup("other_repo");
    let record = setup.install(2);
    let mut other = hit(3);
    other.repository_url = "https://other.example.test/repo.json".to_owned();
    assert!(matches!(
        setup.service.update(&record, &other),
        Err(ServiceError::NotFound(_))
    ));
    assert_eq!(setup.record().map(|r| r.version), Some(2));
}

#[test]
fn update_removed_plugin_returns_not_found() {
    let setup = setup("removed");
    let record = setup.install(2);
    setup.service.uninstall(&record).expect("uninstalls");
    assert!(matches!(
        setup.service.update(&record, &hit(3)),
        Err(ServiceError::NotFound(_))
    ));
    assert_eq!(setup.file("cs3"), None);
}

/// Runs `jobs` on their own threads and waits for all of them, failing (instead of hanging) when
/// they do not finish in [`JOIN_LIMIT`].
fn run_all(jobs: Vec<Job>) {
    let (done, finished) = mpsc::channel();
    let count = jobs.len();
    for job in jobs {
        let done = done.clone();
        std::thread::spawn(move || {
            job();
            let _ = done.send(());
        });
    }
    for _ in 0..count {
        finished
            .recv_timeout(JOIN_LIMIT)
            .expect("every thread finishes (no deadlock)");
    }
}

/// What is wrong with the plugin's state, if anything: the record, the file and the offered
/// providers must agree, the file must be the recorded version, and no download or backup may be
/// left behind.
fn consistency_problem(service: &ExtensionService, dir: &Path) -> Option<String> {
    let file = |extension: &str| fs::read(dir.join(format!("SampleLive.{extension}"))).ok();
    let record = service.installed().ok()?.into_iter().next();
    let providers: Vec<String> = service.providers().into_iter().map(|p| p.name).collect();
    let problem = match &record {
        Some(record) if file("cs3") != Some(format!("PK v{}", record.version).into_bytes()) => {
            "the file is not the recorded version"
        }
        Some(_) if providers != ["SampleLive"] => "a recorded plugin is not offered once",
        None if file("cs3").is_some() => "a file without a record",
        None if !providers.is_empty() => "providers without a record",
        _ if file("cs3.part").is_some() => "a download left behind",
        _ if file("cs3.old").is_some() => "a backup left behind",
        _ if fs::metadata(dir.join(".journal").join("SampleLive.cs3.json")).is_ok() => {
            "a change journal left behind"
        }
        _ => return None,
    };
    Some(problem.to_owned())
}

fn assert_consistent(setup: &Setup) {
    assert_eq!(consistency_problem(&setup.service, &setup.dir), None);
}

type Job = Box<dyn FnOnce() + Send>;

/// Looks at the plugin `rounds` times the way a backfill does (under the plugin's claim),
/// counting every half-done change it sees.
fn checker_job(setup: &Setup, rounds: i64, seen: Arc<AtomicUsize>) -> Job {
    let service = setup.service.clone();
    let dir = setup.dir.clone();
    Box::new(move || {
        for _ in 0..rounds {
            let Ok(_claim) = service.claim("SampleLive.cs3") else {
                continue;
            };
            if consistency_problem(&service, &dir).is_some() {
                seen.fetch_add(1, Ordering::SeqCst);
            }
        }
    })
}

fn first_record(service: &ExtensionService) -> Option<InstalledExtension> {
    service
        .installed()
        .ok()
        .and_then(|list| list.into_iter().next())
}

fn updater_job(service: ExtensionService, rounds: i64) -> Job {
    Box::new(move || {
        for version in 2..rounds {
            if let Some(record) = first_record(&service) {
                let _ = service.update(&record, &hit(version));
            }
        }
    })
}

fn remover_job(service: ExtensionService, rounds: i64) -> Job {
    Box::new(move || {
        for _ in 0..rounds {
            if let Some(record) = first_record(&service) {
                let _ = service.uninstall(&record);
            }
            let _ = service.install(&hit(1).plugin, REPOSITORY);
        }
    })
}

fn backfill_job(service: ExtensionService, rounds: i64) -> Job {
    let catalog = vec![hit(1)];
    Box::new(move || {
        for _ in 0..rounds {
            service.backfill_declared_types(&catalog);
        }
    })
}

/// Stress: updates, uninstall/reinstall cycles and launch backfills from several threads, while a
/// checker looks at the plugin the way a backfill does (waiting for the change lock first). It must
/// never see a half-done change, and the end state must be consistent.
#[test]
fn update_racing_uninstall_and_backfill_stays_consistent() {
    const ROUNDS: i64 = 300;
    let setup = setup("stress");
    setup.install(1);
    let half_done_seen = Arc::new(AtomicUsize::new(0));
    run_all(vec![
        checker_job(&setup, ROUNDS * 3, Arc::clone(&half_done_seen)),
        updater_job(setup.service.clone(), ROUNDS),
        remover_job(setup.service.clone(), ROUNDS),
        backfill_job(setup.service.clone(), ROUNDS),
    ]);
    assert_eq!(
        half_done_seen.load(Ordering::SeqCst),
        0,
        "a change was seen half-done"
    );
    assert_consistent(&setup);
}

/// Interleaving: the viewer removes the plugin while its update is between unloading and loading
/// the new version. The removal waits for the update and then wins: nothing comes back.
#[test]
fn update_uninstall_during_the_update_waits_and_then_removes() {
    let setup = setup("uninstall_mid_update");
    let record = setup.install(2);
    let fired = Arc::new(AtomicBool::new(false));
    let (removed_tx, removed) = mpsc::channel::<()>();
    let removal_threads = Arc::new(Mutex::new(Vec::new()));
    {
        let service = setup.service.clone();
        let record = record.clone();
        let fired = Arc::clone(&fired);
        let threads = Arc::clone(&removal_threads);
        *setup.gateway.on_unload.lock().expect("lock") = Some(Box::new(move || {
            if fired.swap(true, Ordering::SeqCst) {
                return;
            }
            let remover = service.clone();
            let record = record.clone();
            let removed_tx = removed_tx.clone();
            let handle = std::thread::spawn(move || {
                remover.uninstall(&record).expect("uninstalls");
                let _ = removed_tx.send(());
            });
            threads.lock().expect("lock").push(handle);
            // Give the removal its chance to run mid-update: without the lock it does, and the
            // update then brings the plugin back.
            let _ = removed.recv_timeout(Duration::from_millis(200));
        }));
    }
    setup.service.update(&record, &hit(3)).expect("updates");
    for handle in removal_threads.lock().expect("lock").drain(..) {
        handle.join().expect("removal thread");
    }
    assert_eq!(setup.record(), None);
    assert_consistent(&setup);
}

#[test]
fn update_checked_rolls_back_on_zero_provider_regression_and_reports_versions() {
    let setup = setup("zero_providers");
    let record = setup.install(7);
    setup
        .gateway
        .providers_by_contents
        .lock()
        .expect("lock")
        .insert(b"PK v8".to_vec(), Vec::new());

    let rollback = setup
        .service
        .update_checked(&record, &hit(8))
        .expect_err("zero providers must roll back");
    assert_eq!(rollback.from_version, 7);
    assert_eq!(rollback.to_version, 8);
    assert_eq!(rollback.rollback, crate::RollbackOutcome::Restored);
    assert_eq!(setup.record().map(|r| r.version), Some(7));
    assert_eq!(setup.file("cs3").as_deref(), Some(&b"PK v7"[..]));
    assert_eq!(setup.file("cs3.old"), None);
}

#[test]
fn manual_rollback_restores_previous_version_and_uninstall_clears_archive() {
    let setup = setup("manual_rollback");
    let v7 = setup.install(7);
    setup.service.update(&v7, &hit(8)).expect("updates to v8");
    assert_eq!(setup.record().map(|r| r.version), Some(8));
    assert_eq!(
        setup.service.rollback_versions().get("SampleLive.cs3"),
        Some(&7)
    );

    let reverted = setup
        .service
        .rollback_version("SampleLive.cs3")
        .expect("reverts to v7");
    assert_eq!(reverted.version, 7);
    assert_eq!(setup.record().map(|r| r.version), Some(7));
    assert_eq!(setup.file("cs3").as_deref(), Some(&b"PK v7"[..]));
    assert!(setup.service.rollback_versions().is_empty());
    assert_eq!(setup.provider_names(), ["SampleLive"]);

    let v7_now = setup.record().expect("record");
    setup
        .service
        .update(&v7_now, &hit(8))
        .expect("updates again");
    assert_eq!(
        setup.service.rollback_versions().get("SampleLive.cs3"),
        Some(&7)
    );
    let v8_now = setup.record().expect("record");
    setup.service.uninstall(&v8_now).expect("uninstalls");
    assert!(setup.service.rollback_versions().is_empty());
}

#[test]
fn load_installed_recovers_interrupted_update_backup_before_loading() {
    let setup = setup("crash_recovery");
    setup.install(7);
    // Simulate an older app version that crashed after swapping the files and before SQLite
    // recorded the new version (it kept no journal):
    // SQLite still says v7, live .cs3 has unverified v8, and .cs3.old holds working v7.
    fs::write(setup.dir.join("SampleLive.cs3"), b"PK v8").expect("v8");
    fs::write(setup.dir.join("SampleLive.cs3.old"), b"PK v7").expect("v7");
    fs::write(setup.dir.join("SampleLive.cs3.part"), b"PK stray").expect("part");

    let report = setup.service.load_installed().expect("loads");
    assert!(report.failures.is_empty());
    assert_eq!(
        report
            .recovered
            .iter()
            .map(crate::RecoveredChange::message)
            .collect::<Vec<_>>(),
        ["Restored SampleLive v7 after an interrupted update"]
    );
    assert_eq!(setup.record().map(|r| r.version), Some(7));
    assert_eq!(setup.file("cs3").as_deref(), Some(&b"PK v7"[..]));
    assert_eq!(setup.file("cs3.old"), None);
    assert_eq!(setup.file("cs3.part"), None);
}

#[test]
fn install_over_existing_plugin_restores_previous_version_on_failure() {
    let setup = setup("reinstall_rollback");
    setup.install(7);
    *setup.gateway.refused_contents.lock().expect("lock") = Some(b"PK v8".to_vec());

    let error = setup
        .service
        .install(&hit(8).plugin, REPOSITORY)
        .expect_err("refused");
    assert!(matches!(error, ServiceError::SecurityBlocked(_)), "{error}");
    assert_eq!(setup.record().map(|r| r.version), Some(7));
    assert_eq!(setup.file("cs3").as_deref(), Some(&b"PK v7"[..]));
    assert_eq!(setup.provider_names(), ["SampleLive"]);
}

//! Plugins offered from their saved providers: what is offered without a load, what is not, and
//! what happens to the saved list when the plugin starts, changes or leaves.

use std::fs;
use std::path::PathBuf;
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::Duration;

use core_model::{InstalledExtension, PluginListing, ProviderInfo};
use extension_api::ProviderGateway;
use extension_repo::{ExtensionInstaller, HttpFetcher, RepoError};
use storage::{Database, InstalledExtensionStore};

use crate::test_support::{FakeGateway, FixedClock};
use crate::{Clock, ExtensionService};

const REPO: &str = "https://cdn.example/repo.json";

/// The file of a plugin's second version.
const NEW_FILE: &[u8] = b"PK v2";

struct BytesFetcher;

impl HttpFetcher for BytesFetcher {
    fn get_bytes(&self, url: &str) -> Result<Vec<u8>, RepoError> {
        Ok(if url.contains("v2") { NEW_FILE } else { b"PK" }.to_vec())
    }
}

/// One data folder and database that outlive the app started on them.
struct Pc {
    dir: PathBuf,
    store: InstalledExtensionStore,
}

/// One run of the app on a [`Pc`].
struct App {
    service: ExtensionService,
    gateway: Arc<FakeGateway>,
}

impl Drop for Pc {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

impl Pc {
    fn new(label: &str) -> Self {
        let name = format!("cs_ext_demand_{label}_{}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        let _ = fs::remove_dir_all(&dir);
        let database = Arc::new(Database::open_in_memory().expect("memory db"));
        Self {
            dir,
            store: InstalledExtensionStore::new(database),
        }
    }

    /// Starts the app; `scripted` is what each plugin registers (its own name when left out).
    fn start(&self, scripted: &[(&str, &[&str])]) -> App {
        let gateway = Arc::new(FakeGateway::default());
        for (file, providers) in scripted {
            let list = providers
                .iter()
                .map(|name| ((*name).to_owned(), vec!["Movie".to_owned()]))
                .collect();
            gateway
                .providers_by_file
                .lock()
                .expect("lock")
                .insert((*file).to_owned(), list);
        }
        let fetcher: Arc<dyn HttpFetcher> = Arc::new(BytesFetcher);
        let service = ExtensionService::new(
            Arc::clone(&gateway) as Arc<dyn ProviderGateway>,
            ExtensionInstaller::new(fetcher, self.dir.clone()),
            self.store.clone(),
            Arc::new(FixedClock::at(5_000)) as Arc<dyn Clock>,
        );
        App { service, gateway }
    }

    fn record(&self, name: &str) -> InstalledExtension {
        let list = self.store.list().expect("list");
        list.into_iter()
            .find(|record| record.internal_name == name)
            .expect("installed")
    }
}

impl App {
    fn loads(&self) -> usize {
        self.gateway.loaded_paths.lock().expect("lock").len()
    }

    fn offered(&self) -> Vec<String> {
        let providers = self.service.providers();
        providers.into_iter().map(|info| info.name).collect()
    }

    /// The plugin of `file` starts on first use and registers `providers`.
    fn starts(&self, pc: &Pc, file: &str, providers: Vec<ProviderInfo>) {
        let mut reports = self.gateway.reports.lock().expect("lock");
        reports.insert(pc.dir.join(format!("{file}.cs3")), providers);
    }
}

fn listing(name: &str) -> PluginListing {
    PluginListing {
        internal_name: name.into(),
        url: format!("https://cdn.example/{name}.cs3"),
        version: 1,
        tv_types: vec!["Movie".into()],
        ..PluginListing::default()
    }
}

fn info(name: &str, main_url: &str) -> ProviderInfo {
    ProviderInfo {
        name: name.to_owned(),
        main_url: main_url.to_owned(),
        types: vec!["Movie".into()],
        ..ProviderInfo::default()
    }
}

#[test]
fn a_known_plugin_is_offered_without_running_it() {
    let pc = Pc::new("known");
    let scripted: &[(&str, &[&str])] = &[("SampleCine", &["SampleCine", "SampleCine-Anime"])];
    let first = pc.start(scripted);
    first
        .service
        .install(&listing("SampleCine"), REPO)
        .expect("installs");

    let second = pc.start(scripted);
    let known = second.service.register_known().expect("registers");
    assert!(!known.may_offer_more());
    assert_eq!(second.offered(), ["SampleCine", "SampleCine-Anime"]);
    let report = second.service.load_pending(known, true, &|_| {});
    assert_eq!(report.providers.len(), 2);
    assert_eq!(second.loads(), 0, "nothing had to run");
    let parked = second.gateway.registered_parked.lock().expect("lock");
    assert_eq!(parked[0].1, ["SampleCine", "SampleCine-Anime"]);
}

#[test]
fn a_repository_only_plugin_still_loads_beside_home_until_released() {
    let pc = Pc::new("repo_only");
    let scripted: &[(&str, &[&str])] = &[("AggregatorProvider", &[])];
    let first = pc.start(scripted);
    for name in ["AggregatorProvider", "SampleCine"] {
        first
            .service
            .install(&listing(name), REPO)
            .expect("installs");
    }

    let second = pc.start(scripted);
    let known = second.service.register_known().expect("registers");
    assert!(!known.may_offer_more(), "it registered nothing last time");
    assert_eq!(second.offered(), ["SampleCine"]);
    second.service.load_pending(known, true, &|_| {});
    assert_eq!(second.loads(), 1);
    second.service.release_background_plugin();
    second.service.release_background_plugin();
    assert_eq!(
        *second.gateway.controls.lock().expect("lock"),
        ["aside AggregatorProvider", "release AggregatorProvider"]
    );
}

#[test]
fn plugins_that_may_not_be_offered_wait_for_the_load() {
    let pc = Pc::new("refused");
    let first = pc.start(&[]);
    for name in ["Changed", "Game", "Unjudged", "Fine"] {
        first
            .service
            .install(&listing(name), REPO)
            .expect("installs");
    }
    fs::write(pc.dir.join("Changed.cs3"), b"PK other bytes").expect("another file");
    let game = InstalledExtension {
        declared_types: Some(vec!["Audio".into()]),
        ..pc.record("Game")
    };
    pc.store.upsert(&game).expect("upsert");

    let second = pc.start(&[]);
    let known = second.service.register_known().expect("registers");
    let offered = second.offered();
    assert!(
        offered.contains(&"Fine".to_owned()) && offered.contains(&"Unjudged".to_owned()),
        "{offered:?}"
    );
    assert_eq!(offered.len(), 2, "{offered:?}");
    let report = second.service.load_pending(known, true, &|_| {});
    assert_eq!(second.loads(), 0, "neither may run");
    assert_eq!(report.not_video.len(), 1);
    assert!(second
        .service
        .held_back_plugins()
        .contains_key("Changed.cs3"));
}

#[test]
fn a_plugin_that_failed_to_load_is_loaded_again_at_the_next_start() {
    let pc = Pc::new("failed");
    let first = pc.start(&[]);
    first
        .service
        .install(&listing("SampleCine"), REPO)
        .expect("installs");
    let second = pc.start(&[]);
    second.gateway.load_errors.lock().expect("lock").insert(
        ("SampleCine".into(), false),
        extension_api::GatewayError::Unavailable("no Java".into()),
    );
    assert_eq!(
        second
            .service
            .load_installed()
            .expect("runs")
            .failures
            .len(),
        1
    );

    let third = pc.start(&[]);
    let known = third.service.register_known().expect("registers");
    assert!(known.may_offer_more());
    assert!(third.offered().is_empty());
}

#[test]
fn a_started_plugin_updates_its_providers_in_place() {
    let pc = Pc::new("refresh");
    let scripted: &[(&str, &[&str])] = &[("SampleCine", &["A", "B"])];
    let first = pc.start(scripted);
    first
        .service
        .install(&listing("SampleCine"), REPO)
        .expect("installs");
    let second = pc.start(scripted);
    second.service.register_known().expect("registers");
    let now = vec![info("B", "https://b.test"), info("A", "https://a.test")];
    second.starts(&pc, "SampleCine", now);
    let running = second.service.running_provider("A").expect("offered");
    assert_eq!(running.main_url, "https://a.test");
    assert_eq!(second.offered(), ["A", "B"], "the order stays");

    let third = pc.start(scripted);
    third.service.register_known().expect("registers");
    let saved = third.service.providers();
    assert!(saved.iter().all(|info| !info.main_url.is_empty()));
}

#[test]
fn a_started_plugin_with_other_providers_loads_in_full_next_time() {
    let pc = Pc::new("renamed");
    let first = pc.start(&[]);
    first
        .service
        .install(&listing("SampleCine"), REPO)
        .expect("installs");
    let second = pc.start(&[]);
    second.service.register_known().expect("registers");
    second.starts(&pc, "SampleCine", vec![info("Renamed", "https://r.test")]);
    second.service.remember_started_plugins();
    assert_eq!(
        second.offered(),
        ["SampleCine"],
        "the runtime still answers to the old name"
    );
    let third = pc.start(&[]);
    assert!(third
        .service
        .register_known()
        .expect("registers")
        .may_offer_more());
}

#[test]
fn an_uninstalled_plugin_leaves_no_saved_providers() {
    let pc = Pc::new("uninstall");
    let app = pc.start(&[]);
    app.service
        .install(&listing("SampleCine"), REPO)
        .expect("installs");
    let record = pc.record("SampleCine");
    app.service.uninstall(&record).expect("uninstalls");
    // A report that arrives late belongs to nothing any more.
    app.starts(&pc, "SampleCine", vec![info("SampleCine", "")]);
    app.service.remember_started_plugins();
    let digest = record.file_sha256.expect("recorded");
    let saved = pc.store.providers();
    let left = saved.get("SampleCine.cs3", &digest, env!("CARGO_PKG_VERSION"));
    assert_eq!(left.expect("reads"), None);
}

/// A plugin is updated between reading what its old version registered and saving it: the old list
/// must not be saved for the new file (RULES.md section 9).
#[test]
fn a_report_of_the_old_version_is_never_saved_for_the_new_one() {
    let pc = Pc::new("late_report");
    let app = pc.start(&[]);
    app.service
        .install(&listing("SampleCine"), REPO)
        .expect("installs");
    let new_types = vec![("SampleCine".to_owned(), vec!["TvSeries".to_owned()])];
    let mut by_contents = app.gateway.providers_by_contents.lock().expect("lock");
    by_contents.insert(NEW_FILE.to_vec(), new_types);
    drop(by_contents);

    app.starts(
        &pc,
        "SampleCine",
        vec![info("SampleCine", "https://old.test")],
    );
    let (done, update_done) = mpsc::channel();
    let service = app.service.clone();
    *app.gateway.on_report_taken.lock().expect("lock") = Some(Box::new(move || {
        thread::spawn(move || {
            let update = PluginListing {
                url: "https://cdn.example/v2.cs3".into(),
                version: 2,
                ..listing("SampleCine")
            };
            // The receiver may have given up; the test then fails on what was saved.
            let _ = done.send(service.install(&update, REPO).is_ok());
        });
        // Long enough for an update nothing holds back to finish first.
        thread::sleep(Duration::from_millis(300));
    }));
    app.service.remember_started_plugins();
    let updated = update_done.recv_timeout(Duration::from_secs(10));
    assert_eq!(updated, Ok(true));

    let next = pc.start(&[]);
    next.service.register_known().expect("registers");
    assert_eq!(next.service.providers()[0].types, ["TvSeries"]);
}

/// Many threads save reports while the plugin is installed and removed: nothing hangs, and
/// nothing is offered or kept for a plugin that is gone.
#[test]
fn stress_reports_against_reinstalls_keep_no_list_for_a_plugin_that_is_gone() {
    let pc = Pc::new("stress");
    let app = pc.start(&[]);
    app.service
        .install(&listing("SampleCine"), REPO)
        .expect("installs");
    let digest = pc.record("SampleCine").file_sha256.expect("recorded");
    app.service
        .uninstall(&pc.record("SampleCine"))
        .expect("uninstalls");
    thread::scope(|scope| {
        scope.spawn(|| {
            for _ in 0..40 {
                app.service
                    .install(&listing("SampleCine"), REPO)
                    .expect("installs");
                // The plugin was started on first use and nobody has saved its list yet.
                app.starts(
                    &pc,
                    "SampleCine",
                    vec![info("SampleCine", "https://s.test")],
                );
                app.service
                    .uninstall(&pc.record("SampleCine"))
                    .expect("uninstalls");
                let saved = pc.store.providers();
                let left = saved.get("SampleCine.cs3", &digest, env!("CARGO_PKG_VERSION"));
                assert_eq!(
                    left.expect("reads"),
                    None,
                    "saved for a plugin that is gone"
                );
            }
        });
        for _ in 0..2 {
            scope.spawn(|| {
                for _ in 0..200 {
                    app.service.remember_started_plugins();
                    thread::yield_now();
                }
            });
        }
    });
    assert!(app.offered().is_empty());
}

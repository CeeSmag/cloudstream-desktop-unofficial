//! A plugin whose author publishes a new build while the app runs.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;
use std::{fs, thread};

use core_model::PluginListing;
use extension_api::ProviderGateway;
use extension_repo::{ExtensionInstaller, HttpFetcher};
use storage::{Database, InstalledExtensionStore, RepositoryStore};

use super::*;
use crate::test_support::{listed, plugin_file, repository_url, FakeGateway, FakeSite, FixedClock};
use crate::{format_update_failure, format_update_row_note, outdated_plugins, STATUS_DOWN};

const OWNER: &str = "example-owner";
const TUBE: &str = "ExampleTube";
const CINE: &str = "SampleCine";
/// Longest a race test may take before it counts as a deadlock (it writes and syncs real files).
const JOIN_LIMIT: Duration = Duration::from_secs(60);

struct Rig {
    site: Arc<FakeSite>,
    gateway: Arc<FakeGateway>,
    extensions: ExtensionService,
    repositories: RepositoryService,
    folder: PathBuf,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

fn entry(plugin: &str, version: i64) -> PluginListing {
    listed(OWNER, plugin, version)
}

/// An app whose list names `ExampleTube` and `SampleCine` at version 2, and whose site has exactly
/// those files.
fn rig(label: &str) -> Rig {
    let folder = std::env::temp_dir().join(format!("cs_change_run_{label}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    let site = Arc::new(FakeSite::default());
    site.open_repository(OWNER, &[entry(TUBE, 2), entry(CINE, 2)]);
    site.publish_file(OWNER, TUBE, 2);
    site.publish_file(OWNER, CINE, 2);
    let gateway = Arc::new(FakeGateway::default());
    let database = Arc::new(Database::open_in_memory().expect("memory db"));
    let clock = Arc::new(FixedClock::at(1));
    let fetcher = || Arc::clone(&site) as Arc<dyn HttpFetcher>;
    let repositories = RepositoryService::new(
        fetcher(),
        RepositoryStore::new(Arc::clone(&database)),
        clock.clone(),
    );
    repositories.add(&repository_url(OWNER)).expect("adds");
    repositories.all_plugins().expect("the list is read");
    let extensions = ExtensionService::new(
        Arc::clone(&gateway) as Arc<dyn ProviderGateway>,
        ExtensionInstaller::new(fetcher(), folder.clone()),
        InstalledExtensionStore::new(database),
        clock,
    );
    Rig {
        site,
        gateway,
        extensions,
        repositories,
        folder,
    }
}

impl Rig {
    fn run(&self) -> PluginChangeRun<'_> {
        PluginChangeRun::new(&self.extensions, &self.repositories)
    }

    /// The entry the app shows for `plugin`.
    fn shown(&self, plugin: &str) -> PluginHit {
        let hits = self.repositories.all_plugins().expect("lists");
        hits.into_iter()
            .find(|hit| hit.plugin.internal_name == plugin)
            .expect("listed")
    }

    /// `plugin` installed at version 1, before the list named version 2.
    fn with_version_one(&self, plugin: &str) -> InstalledExtension {
        let old = PluginListing {
            file_hash: None,
            ..entry(plugin, 1)
        };
        self.site.publish_file(OWNER, plugin, 1);
        self.extensions
            .install(&old, &repository_url(OWNER))
            .expect("installs");
        self.site.publish_file(OWNER, plugin, 2);
        self.record(plugin).expect("recorded")
    }

    fn record(&self, plugin: &str) -> Option<InstalledExtension> {
        let installed = self.extensions.installed().expect("list");
        installed
            .into_iter()
            .find(|extension| extension.internal_name == plugin)
    }

    /// Checks that `plugin` is recorded at `version` and that its file is that version's.
    fn assert_installed(&self, plugin: &str, version: i64) {
        assert_eq!(self.record(plugin).map(|r| r.version), Some(version));
        let file = fs::read(self.folder.join(format!("{plugin}.cs3"))).expect("its file");
        assert_eq!(file, plugin_file(plugin, version));
        assert!(!self.folder.join(format!("{plugin}.cs3.part")).exists());
    }

    fn downloads(&self, plugin: &str) -> usize {
        self.site.requests_for(&format!("/{plugin}.cs3"))
    }

    /// How often the list was read since the app read it first.
    fn list_read_again(&self) -> usize {
        self.site.requests_for("/plugins.json") - 1
    }

    /// `ExampleTube` at version 1, an author who has just published `list` and the file of
    /// `file_version`, and the viewer pressing Update.
    fn update_after(
        &self,
        list: &[PluginListing],
        file_version: i64,
    ) -> Result<i64, UpdateRollback> {
        let installed = self.with_version_one(TUBE);
        let offered = self.shown(TUBE);
        self.site.publish_list(OWNER, list);
        self.site.publish_file(OWNER, TUBE, file_version);
        self.run().update(&installed, &offered)
    }
}

fn reason_of(failure: &UpdateRollback) -> StaleListing {
    match &*failure.cause {
        ServiceError::StaleListing(reason) => *reason,
        other => panic!("another failure: {other}"),
    }
}

/// What the viewer reads must not name fingerprints or addresses.
fn assert_plain(text: &str) {
    for technical in ["SHA", "sha256", "https", ".cs3", "example.test"] {
        assert!(!text.contains(technical), "{technical} in: {text}");
    }
}

#[test]
fn update_to_a_build_published_since_installs_it_and_shows_its_version() {
    let rig = rig("newer_build");
    let (updated, logged) =
        log_capture::captured(|| rig.update_after(&[entry(TUBE, 3), entry(CINE, 2)], 3));
    assert_eq!(updated.expect("updates"), 3);
    rig.assert_installed(TUBE, 3);
    assert_eq!(rig.shown(TUBE).plugin.version, 3, "the list on screen");
    assert_eq!(rig.list_read_again(), 1);
    let told = logged.text.matches("the list was read again").count();
    assert_eq!(told, 1, "one line says so: {}", logged.text);
}

#[test]
fn update_whose_file_still_differs_keeps_the_old_version_and_stops() {
    let rig = rig("still_differs");
    let failure = rig
        .update_after(&[entry(TUBE, 3)], 4)
        .expect_err("the list is a build behind");
    assert_eq!(reason_of(&failure), StaleListing::NotMatchingYet);
    rig.assert_installed(TUBE, 1);
    assert_eq!(rig.downloads(TUBE), 3, "version 1, then two tries");
    assert_eq!(rig.list_read_again(), 1);
    let notice = format_update_failure(TUBE, &failure);
    assert_eq!(
        notice,
        "ExampleTube was not updated and stays at v1: the file in its repository does not match \
         the list yet. Its author has probably just published a new version; try again in a few \
         minutes"
    );
    assert_plain(&notice);
    assert_plain(&format_update_row_note(&failure).expect("a note"));
}

#[test]
fn update_with_the_same_fingerprint_in_the_new_list_downloads_nothing_more() {
    let rig = rig("same_fingerprint");
    let same_file = PluginListing {
        version: 3,
        file_hash: entry(TUBE, 2).file_hash.map(|hash| hash.to_uppercase()),
        ..entry(TUBE, 3)
    };
    let failure = rig.update_after(&[same_file], 4).expect_err("no new file");
    assert_eq!(reason_of(&failure), StaleListing::NotMatchingYet);
    rig.assert_installed(TUBE, 1);
    assert_eq!(rig.downloads(TUBE), 2, "version 1, then one try");
}

/// Without a fingerprint nothing would show that the file refused a moment ago is right now.
#[test]
fn update_whose_new_entry_has_no_fingerprint_is_not_tried() {
    let rig = rig("no_fingerprint");
    let unchecked = PluginListing {
        file_hash: None,
        ..entry(TUBE, 3)
    };
    let failure = rig.update_after(&[unchecked], 3).expect_err("not vouched");
    assert_eq!(reason_of(&failure), StaleListing::NotMatchingYet);
    rig.assert_installed(TUBE, 1);
    assert_eq!(rig.downloads(TUBE), 2);
}

#[test]
fn update_of_a_plugin_that_left_the_list_says_so() {
    let rig = rig("gone");
    let failure = rig.update_after(&[entry(CINE, 2)], 3).expect_err("gone");
    assert_eq!(reason_of(&failure), StaleListing::Gone);
    rig.assert_installed(TUBE, 1);
    assert_eq!(
        format_update_failure(TUBE, &failure),
        "ExampleTube was not updated and stays at v1: its repository no longer offers it"
    );
    assert_eq!(format_update_row_note(&failure), None);
}

#[test]
fn update_that_is_no_longer_newer_or_is_down_says_so() {
    let withdrawn = entry(TUBE, 1);
    let down = PluginListing {
        status: Some(STATUS_DOWN),
        ..entry(TUBE, 3)
    };
    for (label, now) in [("withdrawn", withdrawn), ("down", down)] {
        let rig = rig(label);
        let failure = rig.update_after(&[now], 3).expect_err(label);
        assert_eq!(reason_of(&failure), StaleListing::NotNewer, "{label}");
        rig.assert_installed(TUBE, 1);
        assert_eq!(rig.downloads(TUBE), 2, "{label}");
        assert_eq!(
            format_update_failure(TUBE, &failure),
            "ExampleTube was not updated and stays at v1: its repository no longer offers a newer \
             version"
        );
    }
}

#[test]
fn update_to_what_is_no_longer_a_video_plugin_is_refused() {
    let rig = rig("not_video");
    let game = PluginListing {
        tv_types: vec!["Others".to_owned()],
        ..entry(TUBE, 3)
    };
    let failure = rig.update_after(&[game], 3).expect_err("refused");
    assert!(matches!(*failure.cause, ServiceError::NotVideo { .. }));
    rig.assert_installed(TUBE, 1);
    assert_eq!(rig.downloads(TUBE), 2);
    assert_plain(&format_update_failure(TUBE, &failure));
}

#[test]
fn update_with_a_list_that_cannot_be_read_again_keeps_the_list_and_the_plugin() {
    let manifest = repository_url(OWNER);
    for (label, address) in [
        ("no_manifest", manifest.as_str()),
        ("no_list", "https://example-owner.example.test/plugins.json"),
    ] {
        let rig = rig(label);
        let installed = rig.with_version_one(TUBE);
        let offered = rig.shown(TUBE);
        rig.site.publish_file(OWNER, TUBE, 3);
        rig.site.take_down(address);
        let failure = rig.run().update(&installed, &offered).expect_err(label);
        assert_eq!(reason_of(&failure), StaleListing::Unreadable, "{label}");
        rig.assert_installed(TUBE, 1);
        assert_eq!(rig.shown(TUBE).plugin.version, 2, "{label}");
        assert_eq!(rig.shown(CINE).plugin.version, 2, "{label}");
        assert_plain(&format_update_failure(TUBE, &failure));
    }
}

#[test]
fn update_of_several_plugins_reads_their_list_again_once() {
    let rig = rig("several");
    let pending = [TUBE, CINE].map(|name| (rig.with_version_one(name), rig.shown(name)));
    rig.site
        .publish_list(OWNER, &[entry(TUBE, 3), entry(CINE, 4)]);
    rig.site.publish_file(OWNER, TUBE, 3);
    rig.site.publish_file(OWNER, CINE, 4);

    let mut run = rig.run();
    let versions = pending.map(|(installed, hit)| run.update(&installed, &hit).expect("updates"));
    assert_eq!(versions, [3, 4]);
    assert_eq!(rig.list_read_again(), 1);
    assert_eq!(
        rig.downloads(CINE),
        2,
        "version 1, then the new entry at once"
    );
}

/// However many of its plugins do not fit, and also when it cannot be read.
#[test]
fn update_of_several_plugins_asks_for_their_list_at_most_once() {
    for (label, is_down) in [("all_behind", false), ("all_unreadable", true)] {
        let rig = rig(label);
        let pending = [TUBE, CINE].map(|name| (rig.with_version_one(name), rig.shown(name)));
        rig.site
            .publish_list(OWNER, &[entry(TUBE, 3), entry(CINE, 3)]);
        rig.site.publish_file(OWNER, TUBE, 4);
        rig.site.publish_file(OWNER, CINE, 4);
        if is_down {
            rig.site.take_down(&repository_url(OWNER));
        }
        let mut run = rig.run();
        for (installed, hit) in &pending {
            run.update(installed, hit).expect_err(label);
            rig.assert_installed(&installed.internal_name, 1);
        }
        assert_eq!(
            rig.site.requests_for("/repo.json"),
            3,
            "{label}: add, first reading, once more"
        );
    }
}

#[test]
fn install_of_a_build_published_since_installs_it() {
    let rig = rig("install");
    let offered = rig.shown(TUBE);
    rig.site.publish_list(OWNER, &[entry(TUBE, 3)]);
    rig.site.publish_file(OWNER, TUBE, 3);
    let attempt = rig.run().install(&offered);
    assert_eq!(attempt.result.expect("installs").len(), 1);
    assert_eq!(attempt.hit.plugin.version, 3);
    rig.assert_installed(TUBE, 3);
}

#[test]
fn install_whose_file_still_differs_installs_nothing() {
    let rig = rig("install_differs");
    let offered = rig.shown(TUBE);
    rig.site.publish_file(OWNER, TUBE, 3);
    let error = rig.run().install(&offered).result.expect_err("refused");
    assert!(matches!(
        error,
        ServiceError::StaleListing(StaleListing::NotMatchingYet)
    ));
    assert_plain(&error.to_string());
    assert_eq!(rig.record(TUBE), None);
    assert_eq!(rig.downloads(TUBE), 1, "the list names the same file");
}

/// The sandbox refuses the newer build: what the viewer is asked to trust is that build.
#[test]
fn install_refused_by_the_sandbox_after_a_new_list_names_the_new_entry() {
    let rig = rig("install_blocked");
    let offered = rig.shown(TUBE);
    rig.site.publish_list(OWNER, &[entry(TUBE, 3)]);
    rig.site.publish_file(OWNER, TUBE, 3);
    *rig.gateway.refused_contents.lock().expect("lock") = Some(plugin_file(TUBE, 3));
    let attempt = rig.run().install(&offered);
    assert!(matches!(
        attempt.result,
        Err(ServiceError::SecurityBlocked(_))
    ));
    assert_eq!(attempt.hit.plugin.version, 3);
}

#[test]
fn install_trusted_never_takes_another_file_than_the_viewer_agreed_to() {
    let rig = rig("trusted");
    let agreed = rig.shown(TUBE);
    rig.site.publish_list(OWNER, &[entry(TUBE, 3)]);
    rig.site.publish_file(OWNER, TUBE, 3);
    let error = rig.run().install_trusted(&agreed).expect_err("asks again");
    assert!(matches!(
        error,
        ServiceError::StaleListing(StaleListing::ChangedSinceWarning)
    ));
    assert_plain(&error.to_string());
    assert_eq!(rig.record(TUBE), None);
    assert_eq!(rig.downloads(TUBE), 1);

    let now = rig.shown(TUBE);
    assert_eq!(now.plugin.version, 3, "the list is new");
    rig.run().install_trusted(&now).expect("agreed to this one");
    assert!(rig.record(TUBE).expect("installed").trusted);
}

#[test]
fn every_other_refusal_is_not_tried_again() {
    type Break = fn(&Rig, &mut PluginHit);
    let breaks: [(&str, Break); 4] = [
        ("foreign_host", |_, hit| {
            hit.plugin.url = "https://elsewhere.test/ExampleTube.cs3".to_owned();
        }),
        ("not_a_zip", |rig, hit| {
            hit.plugin.file_hash = None;
            rig.site.put(&hit.plugin.url, b"<html>".to_vec());
        }),
        ("no_answer", |rig, hit| rig.site.take_down(&hit.plugin.url)),
        ("sandbox", |rig, _| {
            *rig.gateway.refused_contents.lock().expect("lock") = Some(plugin_file(TUBE, 2));
        }),
    ];
    for (label, break_it) in breaks {
        let rig = rig(label);
        let installed = rig.with_version_one(TUBE);
        let mut offered = rig.shown(TUBE);
        break_it(&rig, &mut offered);
        let before = rig.downloads(TUBE);
        let failure = rig.run().update(&installed, &offered).expect_err(label);
        assert!(
            !matches!(*failure.cause, ServiceError::StaleListing(_)),
            "{label}: {}",
            failure.cause
        );
        assert!(rig.downloads(TUBE) <= before + 1, "{label}: one try");
        assert_eq!(rig.list_read_again(), 0, "{label}");
        rig.assert_installed(TUBE, 1);
    }
}

type Job = Box<dyn FnOnce() + Send>;

/// Runs `jobs` side by side; one that does not end in time counts as a deadlock.
fn run_all(jobs: Vec<Job>) {
    let (done, ended) = mpsc::channel();
    let count = jobs.len();
    for job in jobs {
        let done = done.clone();
        thread::spawn(move || {
            job();
            let _ = done.send(());
        });
    }
    // The threads hold the only senders left: one that fails ends the wait at once.
    drop(done);
    for _ in 0..count {
        ended
            .recv_timeout(JOIN_LIMIT)
            .expect("every thread ends, and none failed");
    }
}

/// Publishes the versions up to `last`, the file and the list never at the same moment.
fn author_job(rig: &Rig, last: i64, is_over: &Arc<AtomicBool>) -> Job {
    let (site, is_over) = (Arc::clone(&rig.site), Arc::clone(is_over));
    Box::new(move || {
        for version in 3..=last {
            if version % 2 == 0 {
                site.publish_file(OWNER, TUBE, version);
                thread::sleep(Duration::from_millis(2));
                site.publish_list(OWNER, &[entry(TUBE, version)]);
            } else {
                site.publish_list(OWNER, &[entry(TUBE, version)]);
                thread::sleep(Duration::from_millis(2));
                site.publish_file(OWNER, TUBE, version);
            }
            thread::sleep(Duration::from_millis(5));
        }
        is_over.store(true, Ordering::SeqCst);
    })
}

/// Presses Update over and over, each time with what the list on screen offers.
fn updater_job(rig: &Rig, is_over: &Arc<AtomicBool>) -> Job {
    let (extensions, repositories) = (rig.extensions.clone(), rig.repositories.clone());
    let is_over = Arc::clone(is_over);
    Box::new(move || {
        while !is_over.load(Ordering::SeqCst) {
            let installed = extensions.installed().expect("list");
            let catalog = repositories.all_plugins().expect("lists");
            for (extension, hit) in outdated_plugins(&installed, &catalog) {
                let outcome = PluginChangeRun::new(&extensions, &repositories)
                    .update(extension, &hit)
                    .map_err(|failure| failure.cause);
                if let Err(cause) = outcome {
                    assert!(matches!(*cause, ServiceError::StaleListing(_)), "{cause}");
                }
            }
        }
    })
}

/// Looks at the list on screen and at the installed plugin, as the pages of the app do.
fn viewer_job(rig: &Rig, is_over: &Arc<AtomicBool>) -> Job {
    let (extensions, repositories) = (rig.extensions.clone(), rig.repositories.clone());
    let (file, is_over) = (rig.folder.join("ExampleTube.cs3"), Arc::clone(is_over));
    Box::new(move || {
        let mut highest = 0;
        while !is_over.load(Ordering::SeqCst) {
            let hits = repositories.all_plugins().expect("lists");
            let listed = hits.first().expect("listed").plugin.version;
            assert!(
                listed >= highest,
                "the list went from {highest} to {listed}"
            );
            highest = listed;
            // Between two changes the file is the recorded version's.
            let _claim = extensions.claim("ExampleTube.cs3").expect("its turn comes");
            let recorded = extensions.installed().expect("list")[0].version;
            assert_eq!(fs::read(&file).expect("file"), plugin_file(TUBE, recorded));
        }
    })
}

/// Stress: an author who keeps publishing, the file and the list never at the same moment, while
/// two windows' worth of Update presses read the list again and others look at it. The list never
/// goes back, and the plugin is always one whole published version.
#[test]
fn updates_while_the_author_keeps_publishing_stay_consistent() {
    const LAST: i64 = 60;
    let rig = rig("stress");
    rig.with_version_one(TUBE);
    let is_over = Arc::new(AtomicBool::new(false));
    run_all(vec![
        author_job(&rig, LAST, &is_over),
        updater_job(&rig, &is_over),
        updater_job(&rig, &is_over),
        viewer_job(&rig, &is_over),
        viewer_job(&rig, &is_over),
    ]);

    let installed = rig.record(TUBE).expect("recorded");
    rig.assert_installed(TUBE, installed.version);
    // All is published now, so one more press ends at the last version, whatever the list says.
    if installed.version < LAST {
        rig.run()
            .update(&installed, &rig.shown(TUBE))
            .expect("updates");
    }
    rig.assert_installed(TUBE, LAST);
}

/// The list is replaced (by another plugin's update, say) while this update downloads its file:
/// the update goes on with the entry it began with, checked against that entry.
#[test]
fn update_goes_on_while_the_list_is_replaced() {
    let rig = rig("list_replaced");
    let installed = rig.with_version_one(TUBE);
    let offered = rig.shown(TUBE);
    let repositories = rig.repositories.clone();
    let site = Arc::clone(&rig.site);
    rig.site.on_answer(move |url| {
        if url.ends_with("/ExampleTube.cs3") {
            site.publish_list(OWNER, &[entry(TUBE, 3)]);
            repositories
                .read_again(&repository_url(OWNER))
                .expect("no lock is held during a download");
        }
    });
    assert_eq!(rig.run().update(&installed, &offered).expect("updates"), 2);
    rig.assert_installed(TUBE, 2);
    assert_eq!(rig.shown(TUBE).plugin.version, 3, "and 3 is offered next");
}

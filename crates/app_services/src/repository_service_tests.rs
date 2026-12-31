use std::collections::HashMap;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use extension_repo::RepoError;
use storage::Database;

use super::*;
use crate::test_support::{listed, repository_url, FakeSite, FixedClock};

/// Longest a step of a test may take before it counts as a deadlock.
const WAIT: Duration = Duration::from_secs(20);

struct MapFetcher(HashMap<String, Vec<u8>>);

impl HttpFetcher for MapFetcher {
    fn get_bytes(&self, url: &str) -> Result<Vec<u8>, RepoError> {
        self.0.get(url).cloned().ok_or(RepoError::Download {
            url: url.into(),
            reason: "404".into(),
        })
    }
}

fn service() -> RepositoryService {
    let files = HashMap::from([
        (
            "https://r/repo.json".to_owned(),
            br#"{"name":"R","pluginLists":["https://r/plugins.json"]}"#.to_vec(),
        ),
        (
            "https://r/plugins.json".to_owned(),
            br#"[{"internalName":"A","url":"https://r/A.cs3","tvTypes":["Movie"]}]"#.to_vec(),
        ),
    ]);
    let store = RepositoryStore::new(Arc::new(Database::open_in_memory().expect("memory db")));
    RepositoryService::new(
        Arc::new(MapFetcher(files)),
        store,
        Arc::new(FixedClock::at(42)),
    )
}

#[test]
fn add_validates_stores_and_stamps_the_time() {
    let service = service();
    let entry = service.add("  https://r/repo.json ").expect("adds");
    assert_eq!((entry.name.as_str(), entry.added_at_ms), ("R", 42));
    assert_eq!(service.list().expect("list").len(), 1);
}

#[test]
fn add_rejects_an_unreachable_repository_and_stores_nothing() {
    let service = service();
    assert!(service.add("https://nope/repo.json").is_err());
    assert!(service.list().expect("list").is_empty());
}

fn discovered(name: &str, url: &str) -> DiscoveredRepository {
    DiscoveredRepository {
        name: name.into(),
        url: url.into(),
        icon_url: None,
    }
}

#[test]
fn import_discovered_adds_new_repositories_without_downloading_anything() {
    let service = service();
    service.add("https://r/repo.json").expect("adds");
    let added = service
        .import_discovered(&[
            discovered("Known", "https://r/repo.json"),
            discovered("New", "https://n/repo.json"),
            discovered("", "https://unnamed/repo.json"),
            discovered("No url", "  "),
            discovered("Again", "https://n/repo.json"),
        ])
        .expect("imports");
    assert_eq!(added, 2);
    let names: Vec<String> = service
        .list()
        .expect("list")
        .into_iter()
        .map(|e| e.name)
        .collect();
    assert_eq!(names, ["R", "New", "https://unnamed/repo.json"]);
}

#[test]
fn the_icon_of_a_repository_is_saved_when_it_is_added() {
    let files = HashMap::from([(
        "https://i/repo.json".to_owned(),
        br#"{"name":"I","iconUrl":"https://i/icon.png","pluginLists":[]}"#.to_vec(),
    )]);
    let store = RepositoryStore::new(Arc::new(Database::open_in_memory().expect("memory db")));
    let service = RepositoryService::new(
        Arc::new(MapFetcher(files)),
        store,
        Arc::new(FixedClock::at(1)),
    );
    let added = service.add("https://i/repo.json").expect("adds");
    assert_eq!(added.icon_url.as_deref(), Some("https://i/icon.png"));
    let icons: Vec<Option<String>> = service
        .list()
        .expect("list")
        .into_iter()
        .map(|e| e.icon_url)
        .collect();
    assert_eq!(icons, [Some("https://i/icon.png".to_owned())]);
}

#[test]
fn the_catalog_lists_extensions_of_all_repositories_and_follows_added_repositories() {
    let files = HashMap::from([
        (
            "https://a/repo.json".to_owned(),
            br#"{"name":"A","pluginLists":["https://a/plugins.json"]}"#.to_vec(),
        ),
        (
            "https://a/plugins.json".to_owned(),
            br#"[{"internalName":"MovieHub","name":"Movie Hub","url":"u","tvTypes":["Movie"]}]"#
                .to_vec(),
        ),
        (
            "https://b/repo.json".to_owned(),
            br#"{"name":"B","pluginLists":["https://b/plugins.json"]}"#.to_vec(),
        ),
        (
            "https://b/plugins.json".to_owned(),
            br#"[{"internalName":"AnimeLand","name":"Anime Land","url":"u","tvTypes":["Anime"]}]"#
                .to_vec(),
        ),
    ]);
    let store = RepositoryStore::new(Arc::new(Database::open_in_memory().expect("memory db")));
    let service = RepositoryService::new(
        Arc::new(MapFetcher(files)),
        store,
        Arc::new(FixedClock::at(1)),
    );
    service.add("https://a/repo.json").expect("adds");

    assert_eq!(service.prepare_plugin_catalog().expect("prepares"), 1);
    assert_eq!(service.all_plugins().expect("lists").len(), 1);

    service.add("https://b/repo.json").expect("adds");
    let hits = service.all_plugins().expect("lists");
    let names: Vec<&str> = hits.iter().map(|hit| hit.plugin.name.as_str()).collect();
    assert_eq!(
        names,
        ["Movie Hub", "Anime Land"],
        "the new repository is listed at once"
    );
    assert_eq!(hits[1].repository_name, "B");

    service.remove("https://b/repo.json").expect("removes");
    assert_eq!(service.all_plugins().expect("lists").len(), 1);
}

#[test]
fn plugins_lists_what_the_repository_offers() {
    let plugins = service().plugins("https://r/repo.json").expect("lists");
    assert_eq!(plugins[0].internal_name, "A");
}

/// A repository with a video plugin, a game and a tool whose types are `null`.
fn mixed_repository() -> RepositoryService {
    let files = HashMap::from([
        (
            "https://g/repo.json".to_owned(),
            br#"{"name":"G","pluginLists":["https://g/plugins.json"]}"#.to_vec(),
        ),
        (
            "https://g/plugins.json".to_owned(),
            br#"[{"internalName":"Hub","url":"u","tvTypes":["Movies"]},
                 {"internalName":"ExampleGame","url":"u","tvTypes":["Others"]},
                 {"internalName":"Sync","url":"u","tvTypes":null}]"#
                .to_vec(),
        ),
    ]);
    let store = RepositoryStore::new(Arc::new(Database::open_in_memory().expect("memory db")));
    let service = RepositoryService::new(
        Arc::new(MapFetcher(files)),
        store,
        Arc::new(FixedClock::at(1)),
    );
    service.add("https://g/repo.json").expect("adds");
    service
}

fn internal_names(hits: Vec<PluginHit>) -> Vec<String> {
    hits.into_iter()
        .map(|hit| hit.plugin.internal_name)
        .collect()
}

#[test]
fn plugins_that_are_not_video_are_kept_out_of_the_catalog_but_remembered() {
    let service = mixed_repository();
    assert_eq!(
        internal_names(service.all_plugins().expect("lists")),
        ["Hub"],
        "Movies is read as Movie"
    );
    assert_eq!(
        internal_names(service.refused_plugins().expect("lists")),
        ["ExampleGame", "Sync"]
    );
}

#[test]
fn one_repository_list_follows_the_same_rule() {
    let single: Vec<String> = mixed_repository()
        .plugins("https://g/repo.json")
        .expect("lists")
        .into_iter()
        .map(|listing| listing.internal_name)
        .collect();
    assert_eq!(single, ["Hub"]);
}

/// A site with the repositories `example-owner` and `sample-owner`, both saved.
fn two_saved_repositories() -> (Arc<FakeSite>, RepositoryService) {
    let site = Arc::new(FakeSite::default());
    site.open_repository(
        "example-owner",
        &[listed("example-owner", "ExampleTube", 1)],
    );
    site.open_repository("sample-owner", &[listed("sample-owner", "SampleCine", 1)]);
    let service = RepositoryService::new(
        Arc::clone(&site) as Arc<dyn HttpFetcher>,
        RepositoryStore::new(Arc::new(Database::open_in_memory().expect("memory db"))),
        Arc::new(FixedClock::at(1)),
    );
    for name in ["example-owner", "sample-owner"] {
        service.add(&repository_url(name)).expect("adds");
    }
    (site, service)
}

fn offered_versions(service: &RepositoryService) -> Vec<(String, i64)> {
    let hits = service.all_plugins().expect("lists").into_iter();
    hits.map(|hit| (hit.plugin.internal_name, hit.plugin.version))
        .collect()
}

fn tube_and_cine(tube: i64, cine: i64) -> [(String, i64); 2] {
    [
        ("ExampleTube".to_owned(), tube),
        ("SampleCine".to_owned(), cine),
    ]
}

#[test]
fn read_again_reads_only_that_repository() {
    let (site, service) = two_saved_repositories();
    assert_eq!(offered_versions(&service), tube_and_cine(1, 1));
    site.publish_list(
        "example-owner",
        &[listed("example-owner", "ExampleTube", 2)],
    );
    site.publish_list("sample-owner", &[listed("sample-owner", "SampleCine", 2)]);
    service
        .read_again(&repository_url("example-owner"))
        .expect("reads");
    assert_eq!(offered_versions(&service), tube_and_cine(2, 1));
    assert_eq!(
        site.requests_for("sample-owner.example.test/plugins.json"),
        1
    );
}

#[test]
fn read_again_of_an_unreachable_repository_keeps_the_list() {
    let (site, service) = two_saved_repositories();
    assert_eq!(offered_versions(&service), tube_and_cine(1, 1));
    let url = repository_url("example-owner");

    site.take_down("https://example-owner.example.test/plugins.json");
    let without_list = service.read_again(&url).expect("its manifest is there");
    assert!(!without_list.is_complete);
    assert_eq!(offered_versions(&service), tube_and_cine(1, 1));

    site.take_down(&url);
    assert!(service.read_again(&url).is_err());
    assert_eq!(offered_versions(&service), tube_and_cine(1, 1));
}

#[test]
fn read_again_of_a_removed_repository_does_not_bring_it_back() {
    let (_site, service) = two_saved_repositories();
    let url = repository_url("example-owner");
    service.remove(&url).expect("removes");
    assert!(matches!(
        service.read_again(&url),
        Err(ServiceError::NotFound(_))
    ));
    assert_eq!(offered_versions(&service), [("SampleCine".to_owned(), 1)]);
}

/// Everything is being read, slowly, when something newer happens: the slow reading, which knows
/// nothing of it, must not be the list that stays.
fn list_after(change: impl FnOnce(&FakeSite, &RepositoryService)) -> Vec<(String, i64)> {
    let (site, service) = two_saved_repositories();
    let (reached, is_reached) = mpsc::channel();
    let (go_on, may_go_on) = mpsc::channel::<()>();
    let held = Mutex::new(Some((reached, may_go_on)));
    // The first answer of the list is held back until the change is through.
    site.on_answer(move |url| {
        if !url.ends_with("example-owner.example.test/plugins.json") {
            return;
        }
        let first = held.lock().expect("held").take();
        if let Some((reached, may_go_on)) = first {
            reached.send(()).expect("the test waits");
            may_go_on.recv_timeout(WAIT).expect("the change ends");
        }
    });
    let slow = {
        let service = service.clone();
        thread::spawn(move || service.all_plugins())
    };
    is_reached.recv_timeout(WAIT).expect("the reading begins");
    change(&site, &service);
    go_on.send(()).expect("the reading waits");
    slow.join().expect("ends").expect("lists");
    offered_versions(&service)
}

#[test]
fn a_slow_reading_of_everything_does_not_undo_a_later_reading_of_one_repository() {
    let after = list_after(|site, service| {
        site.publish_list(
            "example-owner",
            &[listed("example-owner", "ExampleTube", 2)],
        );
        service
            .read_again(&repository_url("example-owner"))
            .expect("reads");
    });
    assert_eq!(after, tube_and_cine(2, 1));
}

#[test]
fn a_repository_removed_while_everything_is_read_stays_away() {
    let after = list_after(|_, service| {
        service
            .remove(&repository_url("example-owner"))
            .expect("removes");
    });
    assert_eq!(after, [("SampleCine".to_owned(), 1)]);
}

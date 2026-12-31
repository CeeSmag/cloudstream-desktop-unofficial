use super::*;
use crate::exchange::{pending_requests, write_result, Outcome, REQUEST, RESULT};
use crate::fetch_exchange::pending_fetches;
use crate::resolve_exchange::{
    pending_resolves, read_resolve_reply, read_resolve_request, write_resolve_open, ResolveReply,
};

/// The exchange folders of one test, removed when it ends.
struct Folders {
    root: PathBuf,
    exchange: ExchangeFolders,
}

impl Folders {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("cs_exf_{name}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let exchange = ExchangeFolders::new(root.join("sidecar"), Some(root.join("trusted")));
        exchange.create().expect("folders");
        Self { root, exchange }
    }

    fn leave(&self, folder: &str, name: &str, text: &str) {
        fs::write(self.root.join(folder).join(name), text).expect("file");
    }

    fn names(&self, folder: &str) -> Vec<String> {
        let mut names: Vec<String> = entries(&self.root.join(folder))
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }
}

impl Drop for Folders {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn request(id: &str) -> String {
    format!("id={id}\nhost=site.test\nurl=https://site.test/{id}\nmethod=GET\n")
}

#[test]
fn an_answer_goes_only_to_the_folder_the_request_came_from() {
    let folders = Folders::new("answers");
    // The same id in both, as if one plugin copied the other's.
    folders.leave("sidecar", "request-abc.txt", &request("abc"));
    folders.leave("trusted", "request-abc.txt", &request("abc"));
    let mut seen = HashSet::new();
    let mut ids: Vec<String> = pending_requests(&folders.exchange, &mut seen)
        .into_iter()
        .map(|request| request.id)
        .collect();
    ids.sort();
    assert_eq!(ids, ["abc", "trusted-abc"]);
    assert!(pending_requests(&folders.exchange, &mut seen).is_empty());

    let secret = Outcome::Declined("for the trusted plugin".into());
    write_result(&folders.exchange, "trusted-abc", &secret).expect("answer");
    assert_eq!(folders.names("sidecar"), ["request-abc.txt"]);
    assert_eq!(
        folders.names("trusted"),
        ["request-abc.txt", "result-abc.txt"]
    );
    assert!(folders.exchange.has(RESULT, "trusted-abc"));
    assert!(!folders.exchange.has(RESULT, "abc"));
    assert!(folders.exchange.has(REQUEST, "abc"));
}

#[test]
fn an_untrusted_plugin_cannot_pass_for_a_trusted_one() {
    let folders = Folders::new("claims");
    let web = "host=site.test\nmethod=GET\nurl=https://site.test/\ninterceptUrl=a\n";
    for kind in ["request", "fetch", "resolve"] {
        let named_so = format!("{kind}-trusted-abc.txt");
        folders.leave("sidecar", &named_so, &format!("id=trusted-abc\n{web}"));
        let says_so = format!("{kind}-plain.txt");
        folders.leave("sidecar", &says_so, &format!("id=trusted-plain\n{web}"));
    }
    let (exchange, mut seen) = (&folders.exchange, HashSet::new());
    assert_eq!(pending_requests(exchange, &mut seen), []);
    assert_eq!(pending_fetches(exchange, &mut seen), []);
    assert_eq!(pending_resolves(exchange, &mut seen), []);
    assert_eq!(read_resolve_request(exchange, "trusted-abc"), None);
}

#[test]
fn a_hidden_page_of_a_trusted_plugin_is_answered_in_its_folder() {
    let folders = Folders::new("pages");
    let text = "id=p1\nurl=https://site.test/\ninterceptUrl=a\n";
    folders.leave("trusted", "resolve-p1.txt", text);
    folders.leave("trusted", "resolvereply-p1-2.txt", "action=stop\n");
    let exchange = &folders.exchange;
    let found = pending_resolves(exchange, &mut HashSet::new());
    let id = found.first().map(|page| page.id.clone()).expect("a page");
    assert_eq!(id, "trusted-p1");
    assert_eq!(read_resolve_request(exchange, &id), found.first().cloned());
    write_resolve_open(exchange, &id).expect("open");
    assert!(folders.root.join("trusted/resolveopen-p1.txt").is_file());
    assert_eq!(
        read_resolve_reply(exchange, &id, 2),
        Some(ResolveReply::Stop)
    );
    assert!(folders.names("sidecar").is_empty());
}

#[test]
fn only_new_files_of_the_wanted_kind_are_read_oldest_first() {
    let folders = Folders::new("fresh");
    for name in [
        "fetch-a.txt",
        "fetchresult-c.txt",
        "request-d.txt",
        "fetch-e.tmp",
    ] {
        folders.leave("sidecar", name, "x");
    }
    let old = fs::File::create(folders.root.join("trusted/fetch-b.txt")).expect("file");
    let minutes = |count: u64| SystemTime::now() - Duration::from_secs(60 * count);
    old.set_modified(minutes(5)).expect("older");
    let gone = fs::File::create(folders.root.join("sidecar/fetch-f.txt")).expect("file");
    gone.set_modified(minutes(11))
        .expect("left by a sidecar that is gone");
    let ids = |seen: &[&str]| -> Vec<String> {
        let seen = seen.iter().map(|id| (*id).to_owned()).collect();
        let found = folders.exchange.fresh_files("fetch-", &seen);
        found.into_iter().map(|file| file.id).collect()
    };
    assert_eq!(ids(&[]), ["trusted-b", "a"]);
    assert_eq!(ids(&["a", "b"]), ["trusted-b"]);
    let age = folders.exchange.newest_age(&["fetch-b"]).expect("an age");
    assert!(age >= Duration::from_secs(299), "{age:?}");
    assert_eq!(folders.exchange.newest_age(&["resolve"]), None);
}

#[test]
fn both_folders_are_emptied_when_the_app_starts() {
    let folders = Folders::new("clear");
    folders.leave("sidecar", "result-a.txt", "x");
    folders.leave("trusted", "result-b.txt", "x");
    folders.exchange.clear();
    assert!(folders.names("sidecar").is_empty() && folders.names("trusted").is_empty());
}

#[test]
fn one_folder_alone_serves_any_id() {
    let exchange = ExchangeFolders::from(PathBuf::from("/x"));
    assert_eq!(
        exchange.file(RESULT, "trusted-a"),
        Path::new("/x").join("result-trusted-a.txt")
    );
}

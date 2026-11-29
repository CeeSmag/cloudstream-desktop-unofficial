use super::*;

fn id(url: &str) -> String {
    RepositoryId::of(url).as_str().to_owned()
}

#[test]
fn every_spelling_of_a_github_repository_is_one_identity() {
    let spellings = [
        "https://raw.githubusercontent.com/Example-Owner/Example-Videos/refs/heads/builds/repo.json",
        "https://raw.githubusercontent.com/Example-Owner/Example-Videos/builds/repo.json",
        "https://github.com/Example-Owner/Example-Videos/raw/builds/repo.json",
        "https://cdn.jsdelivr.net/gh/Example-Owner/Example-Videos@builds/repo.json",
        "http://RAW.githubusercontent.com/example-owner/example-videos/builds/repo.json?x=1#y",
    ];
    for url in spellings {
        assert_eq!(id(url), "github.com/example-owner/example-videos", "{url}");
    }
}

#[test]
fn gitlab_repositories_are_owner_and_name() {
    assert_eq!(
        id("https://gitlab.com/example-owner/example-plugins/-/raw/main/repo.json"),
        "gitlab.com/example-owner/example-plugins"
    );
}

#[test]
fn other_hosts_keep_their_path() {
    assert_eq!(
        id("https://cs.example-host.org/repo.json"),
        "cs.example-host.org/repo.json"
    );
    assert_eq!(id("example.org"), "example.org");
}

#[test]
fn different_repositories_stay_different() {
    assert_ne!(
        id("https://raw.githubusercontent.com/example-owner/extensions/master/repo.json"),
        id("https://raw.githubusercontent.com/Other-Owner/Other-Extensions/master/repo.json")
    );
    // A fork is another repository.
    assert_ne!(
        id("https://raw.githubusercontent.com/a/extensions/master/repo.json"),
        id("https://raw.githubusercontent.com/b/extensions/master/repo.json")
    );
}

#[test]
fn malformed_addresses_do_not_panic() {
    for url in [
        "",
        "://",
        "https://",
        "https://raw.githubusercontent.com/",
        "https://cdn.jsdelivr.net/gh/x",
    ] {
        let _ = RepositoryId::of(url);
    }
}

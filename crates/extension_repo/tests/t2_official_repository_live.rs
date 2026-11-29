//! T2 against the real official repository (network). Run with `-- --ignored` and
//! `CS_TEST_OFFICIAL_REPO_URL=<repo.json> CS_TEST_OFFICIAL_PLUGIN=<an internal name it lists>`.
//! Real repository and plugin names come from the environment, never from this file (RULES.md,
//! "No plugin or repository names"; docs/LOCAL_DATA.md).
#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::panic)] // test code: failing fast is the point

use extension_repo::{RepositoryClient, UreqFetcher};

fn real(variable: &str) -> String {
    std::env::var(variable).unwrap_or_else(|_| panic!("{variable} must be set (see file header)"))
}

#[test]
#[ignore = "needs network access and the real repository (see file header)"]
fn official_repository_lists_installable_plugins() {
    let wanted = real("CS_TEST_OFFICIAL_PLUGIN");
    let client = RepositoryClient::new(UreqFetcher::default());
    let manifest = client
        .fetch_manifest(&real("CS_TEST_OFFICIAL_REPO_URL"))
        .expect("manifest downloads and parses");
    let plugins = client.fetch_plugins(&manifest);
    assert!(
        plugins.iter().any(|plugin| plugin.internal_name == wanted),
        "got {:?}",
        plugins
            .iter()
            .map(|plugin| &plugin.internal_name)
            .collect::<Vec<_>>()
    );
}

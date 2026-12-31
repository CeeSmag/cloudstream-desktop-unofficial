use core_model::PluginListing;

use crate::{HttpFetcher, RepoError, RepositoryManifest};

/// The plugins a repository offers, from all of its lists.
#[derive(Debug, Default)]
pub struct OfferedPlugins {
    /// The plugins, list by list.
    pub plugins: Vec<PluginListing>,
    /// False when one of its lists could not be read, so plugins may be missing.
    pub is_complete: bool,
}

/// Reads repository manifests and plugin lists.
pub struct RepositoryClient<F: HttpFetcher> {
    fetcher: F,
}

impl<F: HttpFetcher> RepositoryClient<F> {
    /// Wraps a fetcher.
    pub fn new(fetcher: F) -> Self {
        Self { fetcher }
    }

    /// Downloads and parses a repository's `repo.json`.
    #[tracing::instrument(level = "debug", skip_all, fields(repo_url = ?repo_url), err)]
    pub fn fetch_manifest(&self, repo_url: &str) -> Result<RepositoryManifest, RepoError> {
        let bytes = self.fetcher.get_bytes(repo_url)?;
        serde_json::from_slice(&bytes).map_err(|error| RepoError::Invalid {
            url: repo_url.to_owned(),
            reason: error.to_string(),
        })
    }

    /// Lists every plugin of a repository.
    ///
    /// A plugin list that cannot be fetched or parsed is logged and skipped, so one broken
    /// list does not hide the plugins of the others.
    #[tracing::instrument(level = "debug", skip_all)]
    pub fn fetch_plugins(&self, manifest: &RepositoryManifest) -> OfferedPlugins {
        let mut offered = OfferedPlugins {
            is_complete: true,
            ..OfferedPlugins::default()
        };
        for list_url in &manifest.plugin_lists {
            match self.fetch_plugin_list(list_url) {
                Ok(listings) => offered.plugins.extend(listings),
                Err(error) => {
                    tracing::warn!(%error, list_url, "skipping unreadable plugin list");
                    offered.is_complete = false;
                }
            }
        }
        offered
    }

    #[tracing::instrument(level = "debug", skip_all, fields(list_url = ?list_url), err)]
    fn fetch_plugin_list(&self, list_url: &str) -> Result<Vec<PluginListing>, RepoError> {
        let bytes = self.fetcher.get_bytes(list_url)?;
        serde_json::from_slice(&bytes).map_err(|error| RepoError::Invalid {
            url: list_url.to_owned(),
            reason: error.to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    struct FakeFetcher(HashMap<String, Vec<u8>>);

    impl HttpFetcher for FakeFetcher {
        fn get_bytes(&self, url: &str) -> Result<Vec<u8>, RepoError> {
            self.0.get(url).cloned().ok_or_else(|| RepoError::Download {
                url: url.to_owned(),
                reason: "404".to_owned(),
            })
        }
    }

    fn client(files: &[(&str, &str)]) -> RepositoryClient<FakeFetcher> {
        let map = files
            .iter()
            .map(|(u, b)| ((*u).to_owned(), b.as_bytes().to_vec()))
            .collect();
        RepositoryClient::new(FakeFetcher(map))
    }

    #[test]
    fn fetch_plugins_merges_lists_and_skips_broken_ones() {
        let client = client(&[
            ("good", r#"[{"internalName":"A","url":"u1"}]"#),
            ("garbage", "not json"),
        ]);
        let manifest = RepositoryManifest {
            name: "r".into(),
            plugin_lists: vec!["good".into(), "garbage".into(), "missing".into()],
            ..RepositoryManifest::default()
        };
        let offered = client.fetch_plugins(&manifest);
        assert_eq!(offered.plugins.len(), 1);
        assert_eq!(offered.plugins[0].internal_name, "A");
        assert!(!offered.is_complete);

        let only_good = RepositoryManifest {
            plugin_lists: vec!["good".into()],
            ..manifest
        };
        assert!(client.fetch_plugins(&only_good).is_complete);
    }

    #[test]
    fn fetch_manifest_rejects_invalid_json_with_url_in_error() {
        let error = client(&[("repo", "[]")])
            .fetch_manifest("repo")
            .expect_err("not a manifest");
        assert!(matches!(error, RepoError::Invalid { url, .. } if url == "repo"));
    }

    #[test]
    fn fetch_manifest_reports_download_failures() {
        let error = client(&[]).fetch_manifest("gone").expect_err("missing");
        assert!(matches!(error, RepoError::Download { .. }));
    }
}

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use core_model::PluginListing;
use extension_repo::{digest_of_bytes, HttpFetcher, RepoError};
use serde_json::json;

/// Runs after an answer is settled and before it arrives, like a slow network does.
type OnAnswer = Arc<dyn Fn(&str) + Send + Sync>;

/// A website with plugin repositories, whose authors publish while the app runs: the list and the
/// files change one by one, and every request is counted.
#[derive(Default)]
pub(crate) struct FakeSite {
    files: Mutex<HashMap<String, Vec<u8>>>,
    requests: Mutex<Vec<String>>,
    on_answer: Mutex<Option<OnAnswer>>,
}

/// The address of the repository called `name`.
pub(crate) fn repository_url(name: &str) -> String {
    format!("https://{name}.example.test/repo.json")
}

/// The bytes of `plugin`'s file at `version`.
pub(crate) fn plugin_file(plugin: &str, version: i64) -> Vec<u8> {
    format!("PK {plugin} v{version}").into_bytes()
}

/// An entry for `plugin` at `version`, naming that version's file. The address is the same for every
/// version, as in real repositories.
pub(crate) fn listed(repository: &str, plugin: &str, version: i64) -> PluginListing {
    PluginListing {
        name: plugin.to_owned(),
        internal_name: plugin.to_owned(),
        url: format!("https://{repository}.example.test/{plugin}.cs3"),
        version,
        file_hash: Some(format!(
            "sha256-{}",
            digest_of_bytes(&plugin_file(plugin, version))
        )),
        tv_types: vec!["Movie".to_owned()],
        ..PluginListing::default()
    }
}

impl FakeSite {
    /// Puts up a repository with one list.
    pub(crate) fn open_repository(&self, name: &str, plugins: &[PluginListing]) {
        let list = format!("https://{name}.example.test/plugins.json");
        let manifest = json!({ "name": name, "pluginLists": [list] });
        self.put(&repository_url(name), manifest.to_string().into_bytes());
        self.publish_list(name, plugins);
    }

    /// Replaces a repository's list; the files stay as they are.
    pub(crate) fn publish_list(&self, name: &str, plugins: &[PluginListing]) {
        self.put(
            &format!("https://{name}.example.test/plugins.json"),
            serde_json::to_vec(plugins).expect("a list"),
        );
    }

    /// Replaces the file of `plugin` with that of `version`; the list stays as it is.
    pub(crate) fn publish_file(&self, repository: &str, plugin: &str, version: i64) {
        self.put(
            &format!("https://{repository}.example.test/{plugin}.cs3"),
            plugin_file(plugin, version),
        );
    }

    pub(crate) fn put(&self, url: &str, bytes: Vec<u8>) {
        lock(&self.files).insert(url.to_owned(), bytes);
    }

    /// From now on nothing answers at `url`.
    pub(crate) fn take_down(&self, url: &str) {
        lock(&self.files).remove(url);
    }

    /// How often an address ending in `ending` was asked for.
    pub(crate) fn requests_for(&self, ending: &str) -> usize {
        let requests = lock(&self.requests);
        requests.iter().filter(|url| url.ends_with(ending)).count()
    }

    pub(crate) fn on_answer(&self, hook: impl Fn(&str) + Send + Sync + 'static) {
        *lock(&self.on_answer) = Some(Arc::new(hook));
    }
}

impl HttpFetcher for FakeSite {
    fn get_bytes(&self, url: &str) -> Result<Vec<u8>, RepoError> {
        lock(&self.requests).push(url.to_owned());
        let answer = lock(&self.files).get(url).cloned();
        let hook = lock(&self.on_answer).clone();
        if let Some(hook) = hook {
            hook(url);
        }
        answer.ok_or_else(|| RepoError::Download {
            url: url.to_owned(),
            reason: "404".to_owned(),
        })
    }
}

fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
}

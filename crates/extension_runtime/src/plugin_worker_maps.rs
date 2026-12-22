//! Path / provider / link-search routing tables for [`crate::PluginWorkerPool`].

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use core_model::ProviderInfo;
use extension_api::{GatewayError, ProviderGateway};

use crate::plugin_worker_starts::PluginStarts;

/// One loaded plugin's gateway (its own JVM process in production).
pub(crate) type Worker = Arc<dyn ProviderGateway>;

/// Metadata kept after a worker is parked so it can be revived without rediscovery.
#[derive(Debug, Clone)]
pub(crate) struct PluginRecord {
    pub(crate) trusted: bool,
    pub(crate) providers: Vec<String>,
}

/// Maps that route provider and link-search ids to the worker that owns them.
#[derive(Default)]
pub(crate) struct WorkerMaps {
    by_path: HashMap<PathBuf, Worker>,
    provider_to_path: HashMap<String, PathBuf>,
    search_to_path: HashMap<String, PathBuf>,
    interceptor_to_path: HashMap<String, PathBuf>,
    body_to_path: HashMap<String, PathBuf>,
    body_to_interceptor: HashMap<String, String>,
    verifier_to_path: HashMap<String, PathBuf>,
    settings_ui_to_path: HashMap<String, PathBuf>,
    /// Every loaded plugin (live or parked).
    records: HashMap<PathBuf, PluginRecord>,
    /// Live workers oldest-first for LRU eviction.
    live_order: Vec<PathBuf>,
    /// Calls in progress per plugin; a plugin with any is never parked (see `WorkerLease`).
    in_flight: HashMap<PathBuf, usize>,
    /// Workers loaded beside the resident ones for a short job: not counted against the limit and
    /// not parked until released.
    aside: HashSet<PathBuf>,
    /// What each plugin registered at its latest load, until someone takes it.
    reported: HashMap<PathBuf, Vec<ProviderInfo>>,
    /// Parked plugins being started right now.
    pub(crate) starts: PluginStarts,
}

impl WorkerMaps {
    /// Registers a freshly loaded worker and the providers it reported.
    pub(crate) fn insert(&mut self, path: PathBuf, worker: Worker, record: PluginRecord) {
        self.clear_path_routes(&path);
        for name in &record.providers {
            self.provider_to_path.insert(name.clone(), path.clone());
        }
        self.records.insert(path.clone(), record);
        self.touch_live(&path);
        self.by_path.insert(path, worker);
    }

    /// Registers a plugin without starting it, exactly as if it had been loaded and parked.
    pub(crate) fn insert_parked(&mut self, path: PathBuf, record: PluginRecord) {
        self.clear_path_routes(&path);
        for name in &record.providers {
            self.provider_to_path.insert(name.clone(), path.clone());
        }
        self.records.insert(path, record);
    }

    /// Like [`Self::insert`], for a worker that must not push a resident one out: it is not
    /// counted against the limit until [`Self::release_aside`], and is then the first to park.
    pub(crate) fn insert_aside(&mut self, path: PathBuf, worker: Worker, record: PluginRecord) {
        self.insert(path.clone(), worker, record);
        self.live_order.retain(|entry| entry != &path);
        self.live_order.insert(0, path.clone());
        self.aside.insert(path);
    }

    /// The short job of the worker at `path` is over: it counts like any other again.
    pub(crate) fn release_aside(&mut self, path: &Path) {
        self.aside.remove(path);
    }

    /// Keeps what the plugin at `path` registered at its latest load.
    pub(crate) fn report_providers(&mut self, path: &Path, providers: Vec<ProviderInfo>) {
        self.reported.insert(path.to_path_buf(), providers);
    }

    /// Plugins with a report nobody took yet.
    pub(crate) fn reporting_paths(&self) -> Vec<PathBuf> {
        self.reported.keys().cloned().collect()
    }

    pub(crate) fn take_report(&mut self, path: &Path) -> Option<Vec<ProviderInfo>> {
        self.reported.remove(path)
    }

    /// Like [`Self::insert`], and counts one call in progress, in the same step: nobody can park
    /// the worker between "it is live" and "its first caller is protected".
    pub(crate) fn insert_leased(&mut self, path: PathBuf, worker: Worker, record: PluginRecord) {
        self.insert(path.clone(), worker, record);
        *self.in_flight.entry(path).or_default() += 1;
    }

    /// The live worker of `provider` with one call in progress counted, or `None` when it is
    /// parked. Looking it up and protecting it are one step.
    pub(crate) fn lease_provider(
        &mut self,
        provider: &str,
    ) -> Result<Option<(Worker, PathBuf)>, GatewayError> {
        let path = self.path_for_provider(provider)?;
        Ok(self.lease_path(&path).map(|worker| (worker, path)))
    }

    /// The live worker of the plugin loaded from `path` with one call in progress counted, or
    /// `None` when it is parked or not loaded. Looking it up and protecting it are one step.
    pub(crate) fn lease_path(&mut self, path: &Path) -> Option<Worker> {
        let worker = self.by_path.get(path).cloned()?;
        self.touch_live(path);
        *self.in_flight.entry(path.to_path_buf()).or_default() += 1;
        Some(worker)
    }

    /// The most recently used live worker with one call in progress counted, or `None` when no
    /// worker is currently live (never revives parked workers).
    pub(crate) fn lease_any_live(&mut self) -> Option<(Worker, PathBuf)> {
        let path = self.live_order.last().cloned()?;
        let worker = self.lease_path(&path)?;
        Some((worker, path))
    }

    /// A call on `path` ended.
    pub(crate) fn release(&mut self, path: &Path) {
        if let Some(count) = self.in_flight.get_mut(path) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                self.in_flight.remove(path);
            }
        }
    }

    fn is_leased(&self, path: &Path) -> bool {
        self.in_flight.get(path).is_some_and(|count| *count > 0)
    }

    /// Parks the oldest live plugin that is not `keep`, has no call in progress and no open link
    /// search, choosing and parking in one step: a call that starts a moment later cannot find its
    /// worker already chosen. Returns it with its path.
    pub(crate) fn park_oldest_idle(&mut self, keep: &Path) -> Option<(PathBuf, Worker)> {
        let path = self.oldest_live_except(keep)?;
        let worker = self.park(&path)?;
        Some((path, worker))
    }

    /// Drops the live worker but keeps provider routes and the record (for later revive).
    pub(crate) fn park(&mut self, path: &Path) -> Option<Worker> {
        // Always drop LRU / ephemeral routes even when already parked, or enforce loops forever.
        self.live_order.retain(|entry| entry != path);
        self.clear_ephemeral_routes(path);
        self.by_path.remove(path)
    }

    /// Drops the worker for `path` and every route that pointed at it.
    pub(crate) fn remove(&mut self, path: &Path) -> Option<Worker> {
        let worker = self.by_path.remove(path);
        self.live_order.retain(|entry| entry != path);
        self.records.remove(path);
        self.aside.remove(path);
        self.reported.remove(path);
        self.clear_path_routes(path);
        worker
    }

    pub(crate) fn record(&self, path: &Path) -> Option<&PluginRecord> {
        self.records.get(path)
    }

    pub(crate) fn has_provider(&self, provider: &str) -> bool {
        self.provider_to_path.contains_key(provider)
    }

    pub(crate) fn path_for_provider(&self, provider: &str) -> Result<PathBuf, GatewayError> {
        self.provider_to_path.get(provider).cloned().ok_or_else(|| {
            GatewayError::Unavailable(format!("no worker loaded for provider '{provider}'"))
        })
    }

    /// Live workers that count against the resident limit.
    pub(crate) fn live_count(&self) -> usize {
        self.by_path.len().saturating_sub(self.aside.len())
    }

    pub(crate) fn by_path_contains(&self, path: &Path) -> bool {
        self.by_path.contains_key(path)
    }

    /// Oldest live path that is not `keep` or aside, has no call in progress, no open link search,
    /// and no open video interceptor, response body, or extractor verifier job.
    pub(crate) fn oldest_live_except(&self, keep: &Path) -> Option<PathBuf> {
        self.live_order
            .iter()
            .find(|path| {
                path.as_path() != keep
                    && !self.aside.contains(path.as_path())
                    && !self.is_leased(path)
                    && !self.has_open_search(path)
                    && !self.has_open_hook(path)
            })
            .cloned()
    }

    fn has_open_search(&self, path: &Path) -> bool {
        self.search_to_path
            .values()
            .any(|mapped| mapped.as_path() == path)
    }

    fn has_open_hook(&self, path: &Path) -> bool {
        self.interceptor_to_path.values().any(|p| p == path)
            || self.body_to_path.values().any(|p| p == path)
            || self.verifier_to_path.values().any(|p| p == path)
            || self.settings_ui_to_path.values().any(|p| p == path)
    }

    /// Marks `path` as the most recently used live worker (LRU).
    pub(crate) fn touch_live(&mut self, path: &Path) {
        self.live_order.retain(|entry| entry != path);
        self.live_order.push(path.to_path_buf());
    }

    /// Takes every worker, those still starting included, and clears all routes (app shutdown).
    pub(crate) fn take_all(&mut self) -> Vec<Worker> {
        let mut workers: Vec<Worker> = self.by_path.drain().map(|(_, worker)| worker).collect();
        workers.extend(self.starts.cancel_all());
        self.aside.clear();
        self.reported.clear();
        self.provider_to_path.clear();
        self.search_to_path.clear();
        self.interceptor_to_path.clear();
        self.body_to_path.clear();
        self.body_to_interceptor.clear();
        self.verifier_to_path.clear();
        self.settings_ui_to_path.clear();
        self.records.clear();
        self.live_order.clear();
        self.in_flight.clear();
        workers
    }

    /// Every live worker in path order (stable fan-out for `extract` and broadcasts).
    pub(crate) fn all_workers(&self) -> Vec<Worker> {
        let mut entries: Vec<(&PathBuf, &Worker)> = self.by_path.iter().collect();
        entries.sort_by(|left, right| left.0.cmp(right.0));
        entries
            .into_iter()
            .map(|(_, worker)| Arc::clone(worker))
            .collect()
    }

    pub(crate) fn worker_for_search(&self, id: &str) -> Result<Worker, GatewayError> {
        let path = self.search_to_path.get(id).ok_or_else(|| {
            GatewayError::Unavailable(format!("no worker owns link search '{id}'"))
        })?;
        self.by_path.get(path).cloned().ok_or_else(|| {
            GatewayError::Unavailable(format!("worker for link search '{id}' is gone"))
        })
    }

    /// Remembers which worker started search `id`.
    pub(crate) fn remember_search(&mut self, id: String, path: PathBuf) {
        self.search_to_path.insert(id, path);
    }

    pub(crate) fn forget_search(&mut self, id: &str) {
        self.search_to_path.remove(id);
    }

    pub(crate) fn remember_interceptor(&mut self, id: String, path: PathBuf) {
        self.interceptor_to_path.insert(id, path);
    }

    pub(crate) fn forget_interceptor(&mut self, id: &str) {
        self.interceptor_to_path.remove(id);
        let owned_bodies: Vec<String> = self
            .body_to_interceptor
            .iter()
            .filter(|(_, parent)| parent.as_str() == id)
            .map(|(body, _)| body.clone())
            .collect();
        for body in owned_bodies {
            self.body_to_interceptor.remove(&body);
            self.body_to_path.remove(&body);
        }
    }

    pub(crate) fn lease_interceptor(
        &mut self,
        id: &str,
    ) -> Result<(Worker, PathBuf), GatewayError> {
        let path = self.interceptor_to_path.get(id).cloned().ok_or_else(|| {
            GatewayError::Unavailable(format!("no worker owns video interceptor '{id}'"))
        })?;
        let worker = self.lease_path(&path).ok_or_else(|| {
            GatewayError::Transport(format!("worker for video interceptor '{id}' is gone"))
        })?;
        Ok((worker, path))
    }

    pub(crate) fn worker_for_interceptor(&self, id: &str) -> Option<Worker> {
        let path = self.interceptor_to_path.get(id)?;
        self.by_path.get(path).cloned()
    }

    pub(crate) fn remember_body(&mut self, body_id: String, interceptor_id: String, path: PathBuf) {
        self.body_to_path.insert(body_id.clone(), path);
        self.body_to_interceptor.insert(body_id, interceptor_id);
    }

    pub(crate) fn forget_body(&mut self, body_id: &str) {
        self.body_to_path.remove(body_id);
        self.body_to_interceptor.remove(body_id);
    }

    pub(crate) fn lease_body(&mut self, body_id: &str) -> Result<(Worker, PathBuf), GatewayError> {
        let path = self.body_to_path.get(body_id).cloned().ok_or_else(|| {
            GatewayError::Unavailable(format!("no worker owns intercepted body '{body_id}'"))
        })?;
        let worker = self.lease_path(&path).ok_or_else(|| {
            GatewayError::Transport(format!("worker for intercepted body '{body_id}' is gone"))
        })?;
        Ok((worker, path))
    }

    pub(crate) fn worker_for_body(&self, body_id: &str) -> Option<Worker> {
        let path = self.body_to_path.get(body_id)?;
        self.by_path.get(path).cloned()
    }

    pub(crate) fn remember_verifier(&mut self, id: String, path: PathBuf) {
        self.verifier_to_path.insert(id, path);
    }

    pub(crate) fn forget_verifier(&mut self, id: &str) {
        self.verifier_to_path.remove(id);
    }

    pub(crate) fn worker_for_verifier(&self, id: &str) -> Option<Worker> {
        let path = self.verifier_to_path.get(id)?;
        self.by_path.get(path).cloned()
    }

    pub(crate) fn remember_settings_ui(&mut self, id: String, path: PathBuf) {
        self.settings_ui_to_path.insert(id, path);
    }

    pub(crate) fn forget_settings_ui(&mut self, id: &str) {
        self.settings_ui_to_path.remove(id);
    }

    pub(crate) fn lease_settings_ui(
        &mut self,
        id: &str,
    ) -> Result<(Worker, PathBuf), GatewayError> {
        let path = self.settings_ui_to_path.get(id).cloned().ok_or_else(|| {
            GatewayError::Unavailable(format!("no worker owns settings UI session '{id}'"))
        })?;
        let worker = self.lease_path(&path).ok_or_else(|| {
            GatewayError::Transport(format!("worker for settings UI session '{id}' is gone"))
        })?;
        Ok((worker, path))
    }

    pub(crate) fn worker_for_settings_ui(&self, id: &str) -> Option<Worker> {
        let path = self.settings_ui_to_path.get(id)?;
        self.by_path.get(path).cloned()
    }

    fn clear_path_routes(&mut self, path: &Path) {
        self.provider_to_path.retain(|_, mapped| mapped != path);
        self.clear_ephemeral_routes(path);
    }

    fn clear_ephemeral_routes(&mut self, path: &Path) {
        self.search_to_path.retain(|_, mapped| mapped != path);
        self.interceptor_to_path.retain(|_, mapped| mapped != path);
        let dropped_bodies: Vec<String> = self
            .body_to_path
            .iter()
            .filter(|(_, mapped)| mapped.as_path() == path)
            .map(|(body, _)| body.clone())
            .collect();
        for body in dropped_bodies {
            self.body_to_path.remove(&body);
            self.body_to_interceptor.remove(&body);
        }
        self.verifier_to_path.retain(|_, mapped| mapped != path);
        self.settings_ui_to_path.retain(|_, mapped| mapped != path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    use core_model::{
        HomePage, LoadDetails, MainPageEntry, PlayableLinks, ProviderInfo, SearchPage,
    };

    struct EmptyWorker;

    impl ProviderGateway for EmptyWorker {
        fn load_extension(&self, _: &Path, _: bool) -> Result<Vec<ProviderInfo>, GatewayError> {
            Ok(Vec::new())
        }
        fn search(&self, _: &str, _: &str, _: u32) -> Result<SearchPage, GatewayError> {
            Ok(SearchPage::default())
        }
        fn main_page(
            &self,
            _: &str,
            _: u32,
            _: &MainPageEntry,
        ) -> Result<Option<HomePage>, GatewayError> {
            Ok(None)
        }
        fn load(&self, _: &str, _: &str) -> Result<Option<LoadDetails>, GatewayError> {
            Ok(None)
        }
        fn load_links(&self, _: &str, _: &str) -> Result<PlayableLinks, GatewayError> {
            Ok(PlayableLinks::default())
        }
        fn extract(&self, _: &str, _: Option<&str>) -> Result<PlayableLinks, GatewayError> {
            Ok(PlayableLinks::default())
        }
    }

    #[test]
    fn insert_routes_providers_and_remove_clears_them() {
        let path = PathBuf::from("/ext/A.cs3");
        let mut maps = WorkerMaps::default();
        maps.insert(
            path.clone(),
            Arc::new(EmptyWorker),
            PluginRecord {
                trusted: false,
                providers: vec!["Alpha".to_owned()],
            },
        );
        assert!(matches!(maps.lease_provider("Alpha"), Ok(Some(_))));
        assert!(maps.remove(&path).is_some());
        assert!(
            maps.lease_provider("Alpha").is_err(),
            "the route went with the plugin"
        );
        assert!(maps.all_workers().is_empty());
    }

    #[test]
    fn park_keeps_provider_route_without_a_live_worker() {
        let path = PathBuf::from("/ext/A.cs3");
        let mut maps = WorkerMaps::default();
        maps.insert(
            path.clone(),
            Arc::new(EmptyWorker),
            PluginRecord {
                trusted: true,
                providers: vec!["Alpha".to_owned()],
            },
        );
        assert!(maps.park(&path).is_some());
        assert!(maps.by_path.is_empty());
        assert_eq!(maps.path_for_provider("Alpha").expect("path"), path);
        assert!(maps.record(&path).is_some_and(|r| r.trusted));
        assert!(
            matches!(maps.lease_provider("Alpha"), Ok(None)),
            "parked: the route stays, there is no worker to lease"
        );
    }

    #[test]
    fn a_leased_plugin_is_never_the_one_chosen_to_park() {
        let (old, new) = (PathBuf::from("/ext/old.cs3"), PathBuf::from("/ext/new.cs3"));
        let mut maps = WorkerMaps::default();
        for (path, name) in [(&old, "Old"), (&new, "New")] {
            let record = PluginRecord {
                trusted: false,
                providers: vec![name.to_owned()],
            };
            maps.insert(path.clone(), Arc::new(EmptyWorker), record);
        }
        assert!(matches!(maps.lease_provider("Old"), Ok(Some(_))));
        // Leasing counts as use, so make the leased plugin the oldest again to test the skip.
        maps.touch_live(&new);
        assert_eq!(
            maps.oldest_live_except(Path::new("")),
            Some(new.clone()),
            "the oldest plugin has a call in progress, so the next one is chosen"
        );
        maps.release(&old);
        assert_eq!(maps.oldest_live_except(Path::new("")), Some(old));
    }

    #[test]
    fn remember_search_routes_poll_to_the_provider_worker() {
        let path = PathBuf::from("/ext/B.cs3");
        let mut maps = WorkerMaps::default();
        maps.insert(
            path.clone(),
            Arc::new(EmptyWorker),
            PluginRecord {
                trusted: false,
                providers: vec!["Beta".to_owned()],
            },
        );
        maps.remember_search("s1".to_owned(), path);
        assert!(maps.worker_for_search("s1").is_ok());
        maps.forget_search("s1");
        assert!(maps.worker_for_search("s1").is_err());
    }
}

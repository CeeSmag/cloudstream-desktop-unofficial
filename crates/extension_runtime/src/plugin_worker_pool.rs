//! One JVM sidecar process per loaded `.cs3`, routed by provider / search id.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Duration;

use core_model::{
    DiscoveredRepository, HomePage, LinkSearchCursor, LinkSearchUpdate, LoadDetails, MainPageEntry,
    PlayableLink, PlayableLinks, PluginSetting, PluginSettingChange, ProviderInfo, SearchPage,
    SettingsUiInput, SettingsUiOpenSpec, SettingsUiUpdate,
};
use extension_api::{
    GatewayError, InterceptedBodyChunk, InterceptedBodyId, InterceptedRequest,
    InterceptedResponseHead, ProviderGateway, VerifierJobId, VideoInterceptorId,
};

use crate::plugin_worker_maps::{PluginRecord, Worker, WorkerMaps};
use crate::{RpcProviderGateway, SidecarLaunchConfig, SidecarProcessTransport};

/// Spawns a fresh worker gateway (one sidecar process). `trusted` selects OS FS jail off/on.
type SpawnFn = Arc<dyn Fn(bool) -> Worker + Send + Sync>;

/// `ProviderGateway` that keeps a separate sidecar JVM for each loaded plugin file.
pub struct PluginWorkerPool {
    pub(crate) spawn: SpawnFn,
    maps: Mutex<WorkerMaps>,
    pub(crate) debug_logging: AtomicBool,
    /// 0 = unlimited resident workers; otherwise the max live JVMs.
    pub(crate) resident_limit: AtomicUsize,
    /// Signalled (with the maps lock) whenever the start of a parked plugin ends.
    pub(crate) start_ended: Condvar,
}

/// Where a loaded worker lives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WorkerPlace {
    /// One of the resident workers, under the limit.
    Resident,
    /// Beside them for a short job, until released.
    Aside,
}

impl PluginWorkerPool {
    /// Production pool: each worker is a new [`SidecarProcessTransport`] with `config`.
    /// Trusted plugins skip AppContainer / Landlock via [`SidecarLaunchConfig::without_os_fs_sandbox`].
    /// Starts with a resident limit of 1 (low-end); Settings can raise it.
    /// Every worker of the pool is forked on one spawner thread that lives as long as the pool.
    pub fn new(config: SidecarLaunchConfig) -> Self {
        let config = with_own_spawner(config);
        let pool = Self::with_spawn(Arc::new(move |trusted| {
            let launch = if trusted {
                config.clone().without_os_fs_sandbox()
            } else {
                config.clone()
            };
            Arc::new(RpcProviderGateway::new(SidecarProcessTransport::new(
                launch,
            )))
        }));
        pool.resident_limit.store(1, Ordering::SeqCst);
        pool
    }

    /// Test / custom pool: `spawn` builds each worker (no real JVM required).
    pub fn with_spawn(spawn: SpawnFn) -> Self {
        Self {
            spawn,
            maps: Mutex::new(WorkerMaps::default()),
            debug_logging: AtomicBool::new(false),
            // Production [`Self::new`] sets 1; tests leave unlimited until they opt in.
            resident_limit: AtomicUsize::new(0),
            start_ended: Condvar::new(),
        }
    }

    pub(crate) fn lock_maps(&self) -> std::sync::MutexGuard<'_, WorkerMaps> {
        self.maps.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn worker_for_search(&self, id: &str) -> Result<Worker, GatewayError> {
        self.lock_maps().worker_for_search(id)
    }

    fn all_workers(&self) -> Vec<Worker> {
        self.lock_maps().all_workers()
    }

    fn drop_existing(&self, path: &Path) {
        if let Some(worker) = self.take_out(path) {
            worker.shutdown();
        }
    }

    /// Starts a worker for the plugin at `path` and makes it live, beside the resident ones or as
    /// one of them.
    fn load_worker(
        &self,
        path: &Path,
        trusted: bool,
        place: WorkerPlace,
    ) -> Result<Vec<ProviderInfo>, GatewayError> {
        let worker = (self.spawn)(trusted);
        if self.debug_logging.load(Ordering::SeqCst) {
            let _ = worker.set_debug_logging(true);
        }
        let providers = match worker.load_extension(path, trusted) {
            Ok(list) => list,
            Err(error) => {
                worker.shutdown();
                return Err(error);
            }
        };
        let record = PluginRecord {
            trusted,
            providers: providers.iter().map(|info| info.name.clone()).collect(),
        };
        {
            let mut maps = self.lock_maps();
            match place {
                WorkerPlace::Resident => maps.insert(path.to_path_buf(), worker, record),
                WorkerPlace::Aside => maps.insert_aside(path.to_path_buf(), worker, record),
            }
            maps.report_providers(path, providers.clone());
        }
        tracing::info!(
            path = %path.display(),
            providers = providers.len(),
            trusted,
            os_fs_sandbox = !trusted,
            ?place,
            "plugin worker loaded"
        );
        Ok(providers)
    }
}

/// Gives `config` a spawner thread unless it has one; without a thread the workers are forked on
/// the calling thread, which on Linux kills them when that thread ends (logged, still usable).
fn with_own_spawner(config: SidecarLaunchConfig) -> SidecarLaunchConfig {
    if config.spawner.is_some() {
        return config;
    }
    match crate::SidecarSpawner::start() {
        Ok(spawner) => config.with_spawner(Arc::new(spawner)),
        Err(error) => {
            tracing::warn!(%error, "no sidecar spawner thread; sidecars start on the calling thread");
            config
        }
    }
}

impl ProviderGateway for PluginWorkerPool {
    fn load_extension(
        &self,
        path: &Path,
        trusted: bool,
    ) -> Result<Vec<ProviderInfo>, GatewayError> {
        self.drop_existing(path);
        // The oldest idle plugin stops before this one starts, so the limit holds while loading.
        self.make_room();
        let providers = self.load_worker(path, trusted, WorkerPlace::Resident)?;
        self.enforce_resident_limit(path);
        Ok(providers)
    }

    fn load_extension_aside(
        &self,
        path: &Path,
        trusted: bool,
    ) -> Result<Vec<ProviderInfo>, GatewayError> {
        self.drop_existing(path);
        self.load_worker(path, trusted, WorkerPlace::Aside)
    }

    fn release_aside(&self, path: &Path) {
        self.lock_maps().release_aside(path);
        self.enforce_resident_limit(Path::new(""));
    }

    fn register_parked(
        &self,
        path: &Path,
        trusted: bool,
        providers: &[String],
    ) -> Result<(), GatewayError> {
        self.drop_existing(path);
        let record = PluginRecord {
            trusted,
            providers: providers.to_vec(),
        };
        self.lock_maps().insert_parked(path.to_path_buf(), record);
        tracing::info!(path = %path.display(), providers = providers.len(), "plugin known from its last load; it starts on first use");
        Ok(())
    }

    fn start_provider(&self, provider: &str) -> Result<(), GatewayError> {
        self.live_worker_for_provider(provider).map(drop)
    }

    fn plugins_with_reports(&self) -> Vec<PathBuf> {
        self.lock_maps().reporting_paths()
    }

    fn take_reported_providers(&self, path: &Path) -> Option<Vec<ProviderInfo>> {
        self.lock_maps().take_report(path)
    }

    fn unload_extension(&self, path: &Path) -> Result<(), GatewayError> {
        match self.take_out(path) {
            Some(worker) => {
                let outcome = worker.unload_extension(path);
                worker.shutdown();
                outcome
            }
            None => Ok(()),
        }
    }

    fn plugin_settings(&self, path: &Path) -> Result<Vec<PluginSetting>, GatewayError> {
        let lease = self.live_worker_for_path(path)?;
        lease.worker().plugin_settings(path)
    }

    fn save_plugin_settings(
        &self,
        path: &Path,
        changes: &[PluginSettingChange],
    ) -> Result<(), GatewayError> {
        let lease = self.live_worker_for_path(path)?;
        lease.worker().save_plugin_settings(path, changes)
    }

    fn open_settings_ui(
        &self,
        path: &Path,
        spec: SettingsUiOpenSpec,
    ) -> Result<SettingsUiUpdate, GatewayError> {
        self.open_settings_ui_for(path, spec)
    }

    fn input_settings_ui(
        &self,
        session_id: &str,
        input: &SettingsUiInput,
    ) -> Result<SettingsUiUpdate, GatewayError> {
        self.input_settings_ui_for(session_id, input)
    }

    fn poll_settings_ui(&self, session_id: &str) -> Result<SettingsUiUpdate, GatewayError> {
        self.poll_settings_ui_for(session_id)
    }

    fn close_settings_ui(&self, session_id: &str) -> Result<SettingsUiUpdate, GatewayError> {
        self.close_settings_ui_for(session_id)
    }

    fn search(&self, provider: &str, query: &str, page: u32) -> Result<SearchPage, GatewayError> {
        let lease = self.live_worker_for_provider(provider)?;
        lease.worker().search(provider, query, page)
    }

    fn main_page(
        &self,
        provider: &str,
        page: u32,
        entry: &MainPageEntry,
    ) -> Result<Option<HomePage>, GatewayError> {
        let lease = self.live_worker_for_provider(provider)?;
        lease.worker().main_page(provider, page, entry)
    }

    fn load(&self, provider: &str, url: &str) -> Result<Option<LoadDetails>, GatewayError> {
        let lease = self.live_worker_for_provider(provider)?;
        lease.worker().load(provider, url)
    }

    fn load_links(&self, provider: &str, data: &str) -> Result<PlayableLinks, GatewayError> {
        let lease = self.live_worker_for_provider(provider)?;
        lease.worker().load_links(provider, data)
    }

    fn start_link_search(&self, provider: &str, data: &str) -> Result<String, GatewayError> {
        let lease = self.live_worker_for_provider(provider)?;
        let id = lease.worker().start_link_search(provider, data)?;
        // From here the open search protects the worker, as the lease did until now.
        self.lock_maps()
            .remember_search(id.clone(), lease.path().to_path_buf());
        Ok(id)
    }

    fn poll_link_search(
        &self,
        id: &str,
        cursor: LinkSearchCursor,
        wait: Duration,
    ) -> Result<LinkSearchUpdate, GatewayError> {
        let worker = self.worker_for_search(id)?;
        let update = worker.poll_link_search(id, cursor, wait)?;
        if update.done {
            self.lock_maps().forget_search(id);
        }
        Ok(update)
    }

    fn cancel_link_search(&self, id: &str) -> Result<(), GatewayError> {
        let worker = self.worker_for_search(id);
        self.lock_maps().forget_search(id);
        match worker {
            Ok(worker) => worker.cancel_link_search(id),
            Err(_) => Ok(()),
        }
    }

    fn extract(&self, url: &str, referer: Option<&str>) -> Result<PlayableLinks, GatewayError> {
        let workers = self.all_workers();
        if workers.is_empty() {
            return Err(GatewayError::Unavailable(
                "no plugin workers loaded for extract".to_owned(),
            ));
        }
        fan_out_extract(&workers, url, referer)
    }

    fn take_added_repositories(&self) -> Result<Vec<DiscoveredRepository>, GatewayError> {
        let mut all = Vec::new();
        for worker in self.all_workers() {
            match worker.take_added_repositories() {
                Ok(found) => all.extend(found),
                Err(error) => {
                    tracing::warn!(
                        %error,
                        "skipping a plugin worker that failed take_added_repositories"
                    );
                }
            }
        }
        Ok(all)
    }

    fn extend_call_deadline(&self, extra: Duration) {
        for worker in self.all_workers() {
            worker.extend_call_deadline(extra);
        }
    }

    fn shutdown(&self) {
        let workers = self.lock_maps().take_all();
        for worker in workers {
            worker.shutdown();
        }
    }

    fn set_debug_logging(&self, enabled: bool) -> Result<(), GatewayError> {
        if self.debug_logging.swap(enabled, Ordering::SeqCst) == enabled {
            return Ok(());
        }
        let mut last_error = None;
        for worker in self.all_workers() {
            if let Err(error) = worker.set_debug_logging(enabled) {
                last_error = Some(error);
            }
        }
        last_error.map_or(Ok(()), Err)
    }

    fn set_resident_worker_limit(&self, limit: Option<usize>) {
        self.apply_resident_worker_limit(limit);
    }

    fn park_idle_workers(&self) -> usize {
        self.park_all_idle_workers()
    }

    fn open_video_interceptor(
        &self,
        link: &PlayableLink,
    ) -> Result<Option<VideoInterceptorId>, GatewayError> {
        self.open_video_interceptor_for(link)
    }

    fn open_direct_tls_client(&self) -> Result<Option<VideoInterceptorId>, GatewayError> {
        self.open_direct_tls_client_for()
    }

    fn intercepted_fetch(
        &self,
        id: &VideoInterceptorId,
        request: &InterceptedRequest,
    ) -> Result<InterceptedResponseHead, GatewayError> {
        self.intercepted_fetch_for(id, request)
    }

    fn read_intercepted_body(
        &self,
        body_id: &InterceptedBodyId,
        max_bytes: usize,
    ) -> Result<InterceptedBodyChunk, GatewayError> {
        self.read_intercepted_body_for(body_id, max_bytes)
    }

    fn close_intercepted_body(&self, body_id: &InterceptedBodyId) -> Result<(), GatewayError> {
        self.close_intercepted_body_for(body_id)
    }

    fn close_video_interceptor(&self, id: &VideoInterceptorId) -> Result<(), GatewayError> {
        self.close_video_interceptor_for(id)
    }

    fn start_verifier_job(
        &self,
        link: &PlayableLink,
    ) -> Result<Option<VerifierJobId>, GatewayError> {
        self.start_verifier_job_for(link)
    }

    fn cancel_verifier_job(&self, id: &VerifierJobId) -> Result<(), GatewayError> {
        self.cancel_verifier_job_for(id)
    }
}

/// First useful extract reply wins; otherwise the last error or empty success.
fn fan_out_extract(
    workers: &[Worker],
    url: &str,
    referer: Option<&str>,
) -> Result<PlayableLinks, GatewayError> {
    let mut last_ok = None;
    let mut last_err = None;
    for worker in workers {
        match worker.extract(url, referer) {
            Ok(links) if extract_useful(&links) => return Ok(links),
            Ok(links) => last_ok = Some(links),
            Err(error) => last_err = Some(error),
        }
    }
    if let Some(links) = last_ok {
        return Ok(links);
    }
    Err(last_err
        .unwrap_or_else(|| GatewayError::Unavailable("extract found no workers".to_owned())))
}

fn extract_useful(links: &PlayableLinks) -> bool {
    links.success || !links.links.is_empty()
}

#[cfg(test)]
#[path = "plugin_worker_pool_tests.rs"]
mod tests;

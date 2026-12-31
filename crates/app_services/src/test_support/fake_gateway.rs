use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use core_model::{
    DiscoveredRepository, HomePage, LinkSearchCursor, LinkSearchUpdate, LoadDetails, MainPageEntry,
    PlayableLinks, PluginSetting, PluginSettingChange, ProviderInfo, SearchPage, SearchResult,
};
use extension_api::{GatewayError, ProviderGateway};

/// A provider a scripted plugin registers: its name and the types it reports.
pub(crate) type ScriptedProvider = (String, Vec<String>);

/// A gateway with scripted answers and call counters.
#[derive(Default)]
pub(crate) struct FakeGateway {
    pub(crate) link_replies: Mutex<VecDeque<Result<PlayableLinks, GatewayError>>>,
    pub(crate) extract_reply: Mutex<Option<PlayableLinks>>,
    /// Answers to `extract` for one address; wins over `extract_reply`.
    pub(crate) extract_by_url: Mutex<HashMap<String, Result<PlayableLinks, GatewayError>>>,
    /// Every `extract` call, as (address, referer).
    pub(crate) extracted: Mutex<Vec<(String, Option<String>)>>,
    pub(crate) search_replies: Mutex<Vec<(String, Result<SearchPage, GatewayError>)>>,
    pub(crate) loaded_paths: Mutex<Vec<(String, bool)>>,
    pub(crate) unloaded_paths: Mutex<Vec<String>>,
    /// Every `forget_extension` call: whether the plugin was unloaded and its file still there.
    pub(crate) forgotten: Mutex<Vec<(bool, bool)>>,
    pub(crate) load_links_calls: Mutex<u32>,
    pub(crate) searched: Mutex<Vec<String>>,
    pub(crate) load_reply: Mutex<Option<Result<Option<LoadDetails>, GatewayError>>>,
    pub(crate) main_page_calls: Mutex<Vec<(String, u32, String)>>,
    pub(crate) main_page_reply: Mutex<Option<Result<Option<HomePage>, GatewayError>>>,
    /// Answers to link-search polls; `None` means the runtime cannot stream links.
    pub(crate) search_updates: Mutex<Option<VecDeque<Result<LinkSearchUpdate, GatewayError>>>>,
    pub(crate) searches_started: Mutex<u32>,
    pub(crate) searches_cancelled: Mutex<u32>,
    /// Repositories the plugins asked for; handed out once.
    pub(crate) added_repositories: Mutex<Vec<DiscoveredRepository>>,
    /// Runtime controls, in order, as `debug true` / `extend 30s` / `shutdown`.
    pub(crate) controls: Mutex<Vec<String>>,
    /// When true, the runtime refuses the debug-logging choice.
    pub(crate) refuses_debug_logging: std::sync::atomic::AtomicBool,
    /// Providers (name, types) a plugin file registers, by file stem; otherwise one provider named
    /// after the file with no types.
    pub(crate) providers_by_file: Mutex<HashMap<String, Vec<ScriptedProvider>>>,
    /// Providers a plugin file whose bytes are the key registers; wins over `providers_by_file`
    /// (one version of a plugin that registers nothing, say).
    pub(crate) providers_by_contents: Mutex<HashMap<Vec<u8>, Vec<ScriptedProvider>>>,
    /// Scripted load failures keyed by `(file_stem, trusted)`.
    pub(crate) load_errors: Mutex<HashMap<(String, bool), GatewayError>>,
    /// Runs inside `unload_extension`, before it returns (to look at the service mid-call).
    pub(crate) on_unload: Mutex<Option<Box<dyn Fn() + Send>>>,
    /// What `plugin_settings` lists for every plugin.
    pub(crate) settings: Mutex<Vec<PluginSetting>>,
    /// Every `save_plugin_settings` call: the file name and the changes.
    pub(crate) saved_settings: Mutex<Vec<(String, Vec<PluginSettingChange>)>>,
    /// A plugin file whose bytes are these is refused by the sandbox (a new version that needs
    /// more than the old one, say).
    pub(crate) refused_contents: Mutex<Option<Vec<u8>>>,
    /// The bytes of every plugin file loaded now, by path (read at load, dropped at unload).
    pub(crate) loaded_bytes: Mutex<HashMap<String, Vec<u8>>>,
    /// Plugins registered without loading them: the path and the provider names.
    pub(crate) registered_parked: Mutex<Vec<(String, Vec<String>)>>,
    /// What each load registered, until taken; dropped by an unload.
    pub(crate) reports: Mutex<HashMap<PathBuf, Vec<ProviderInfo>>>,
    /// Runs once inside `take_reported_providers`, after the report was taken.
    pub(crate) on_report_taken: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    /// How long each `search` takes (a slow site), so tests can see searches overlap.
    pub(crate) search_delay: Mutex<Option<Duration>>,
    /// Searches running right now, and the most that ever ran at once.
    pub(crate) searches_in_flight: std::sync::atomic::AtomicUsize,
    pub(crate) most_searches_at_once: std::sync::atomic::AtomicUsize,
}

impl FakeGateway {
    fn control(&self, call: String) {
        self.controls
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(call);
    }
}

fn unavailable<T>() -> Result<T, GatewayError> {
    Err(GatewayError::Unavailable("not scripted".to_owned()))
}

impl FakeGateway {
    pub(crate) fn with_search(provider: &str, names: &[&str]) -> Self {
        let page = SearchPage {
            items: names
                .iter()
                .map(|name| SearchResult {
                    name: (*name).to_owned(),
                    api_name: provider.to_owned(),
                    ..SearchResult::default()
                })
                .collect(),
            has_next: false,
        };
        let gateway = Self::default();
        gateway
            .search_replies
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((provider.to_owned(), Ok(page)));
        gateway
    }
    /// A scripted failure for this load, if any: by name and trust, or by the file's bytes.
    fn load_refusal(&self, path: &Path, name: &str, trusted: bool) -> Option<GatewayError> {
        if let Some(err) = self.scripted_load_error(name, trusted) {
            return Some(err);
        }
        self.is_refused_file(path)
            .then(|| GatewayError::SecurityBlocked {
                bypassable: true,
                violations: vec!["java.lang.reflect".into()],
                message: name.to_owned(),
            })
    }

    fn is_refused_file(&self, path: &Path) -> bool {
        let refused = self
            .refused_contents
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        refused
            .as_deref()
            .is_some_and(|bytes| std::fs::read(path).is_ok_and(|on_disk| on_disk == bytes))
    }

    fn scripted_load_error(&self, name: &str, trusted: bool) -> Option<GatewayError> {
        self.load_errors
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&(name.to_owned(), trusted))
            .cloned()
    }
}

fn stem_of(path: &Path) -> String {
    path.file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default()
}

impl FakeGateway {
    fn scripted_load(&self, path: &Path, trusted: bool) -> Result<Vec<ProviderInfo>, GatewayError> {
        self.loaded_paths
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((path.to_string_lossy().into_owned(), trusted));
        self.loaded_bytes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(
                path.to_string_lossy().into_owned(),
                std::fs::read(path).unwrap_or_default(),
            );
        let name = stem_of(path);
        if let Some(err) = self.load_refusal(path, &name, trusted) {
            return Err(err);
        }
        if name.starts_with("Broken") {
            return Err(GatewayError::Remote {
                kind: "ClassNotFoundException".into(),
                message: name,
            });
        }
        let by_contents = std::fs::read(path).ok().and_then(|bytes| {
            self.providers_by_contents
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .get(&bytes)
                .cloned()
        });
        let by_file = || {
            self.providers_by_file
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .get(&name)
                .cloned()
        };
        if let Some(scripted) = by_contents.or_else(by_file) {
            return Ok(scripted
                .iter()
                .map(|(provider, types)| ProviderInfo {
                    name: provider.clone(),
                    types: types.clone(),
                    ..ProviderInfo::default()
                })
                .collect());
        }
        Ok(vec![ProviderInfo {
            name,
            ..ProviderInfo::default()
        }])
    }
}

impl ProviderGateway for FakeGateway {
    fn plugin_settings(&self, _path: &Path) -> Result<Vec<PluginSetting>, GatewayError> {
        Ok(self
            .settings
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone())
    }

    fn save_plugin_settings(
        &self,
        path: &Path,
        changes: &[PluginSettingChange],
    ) -> Result<(), GatewayError> {
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.saved_settings
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((name, changes.to_vec()));
        Ok(())
    }

    fn load_extension(
        &self,
        path: &Path,
        trusted: bool,
    ) -> Result<Vec<ProviderInfo>, GatewayError> {
        let providers = self.scripted_load(path, trusted)?;
        self.reports
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(path.to_path_buf(), providers.clone());
        Ok(providers)
    }

    fn load_extension_aside(
        &self,
        path: &Path,
        trusted: bool,
    ) -> Result<Vec<ProviderInfo>, GatewayError> {
        self.control(format!("aside {}", stem_of(path)));
        self.load_extension(path, trusted)
    }

    fn release_aside(&self, path: &Path) {
        self.control(format!("release {}", stem_of(path)));
    }

    fn register_parked(
        &self,
        path: &Path,
        _trusted: bool,
        providers: &[String],
    ) -> Result<(), GatewayError> {
        self.registered_parked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((path.to_string_lossy().into_owned(), providers.to_vec()));
        Ok(())
    }

    fn plugins_with_reports(&self) -> Vec<PathBuf> {
        let reports = self.reports.lock().unwrap_or_else(PoisonError::into_inner);
        reports.keys().cloned().collect()
    }

    fn take_reported_providers(&self, path: &Path) -> Option<Vec<ProviderInfo>> {
        let report = self
            .reports
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(path);
        let hook = self
            .on_report_taken
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(hook) = hook {
            hook();
        }
        report
    }

    fn forget_extension(&self, path: &Path) {
        let name = path.to_string_lossy();
        let loaded = self
            .loaded_bytes
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        self.forgotten
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((!loaded.contains_key(name.as_ref()), path.is_file()));
    }

    fn unload_extension(&self, path: &Path) -> Result<(), GatewayError> {
        self.unloaded_paths
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(path.to_string_lossy().into_owned());
        self.loaded_bytes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(path.to_string_lossy().as_ref());
        self.reports
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(path);
        if let Some(hook) = self
            .on_unload
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
        {
            hook();
        }
        Ok(())
    }

    fn search(&self, provider: &str, _query: &str, _page: u32) -> Result<SearchPage, GatewayError> {
        use std::sync::atomic::Ordering;
        self.searched
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(provider.to_owned());
        let running = self.searches_in_flight.fetch_add(1, Ordering::SeqCst) + 1;
        self.most_searches_at_once
            .fetch_max(running, Ordering::SeqCst);
        let delay = *self
            .search_delay
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(delay) = delay {
            std::thread::sleep(delay);
        }
        self.searches_in_flight.fetch_sub(1, Ordering::SeqCst);
        let replies = self
            .search_replies
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        replies
            .iter()
            .find(|(name, _)| name == provider)
            .map_or_else(unavailable, |(_, reply)| reply.clone())
    }

    fn main_page(
        &self,
        provider: &str,
        page: u32,
        entry: &MainPageEntry,
    ) -> Result<Option<HomePage>, GatewayError> {
        self.main_page_calls
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((provider.to_owned(), page, entry.name.clone()));
        self.main_page_reply
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .unwrap_or_else(unavailable)
    }

    fn load(&self, _provider: &str, _url: &str) -> Result<Option<LoadDetails>, GatewayError> {
        self.load_reply
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .unwrap_or_else(unavailable)
    }

    fn load_links(&self, _provider: &str, _data: &str) -> Result<PlayableLinks, GatewayError> {
        *self
            .load_links_calls
            .lock()
            .unwrap_or_else(PoisonError::into_inner) += 1;
        self.link_replies
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pop_front()
            .unwrap_or_else(unavailable)
    }

    fn start_link_search(&self, _provider: &str, _data: &str) -> Result<String, GatewayError> {
        let scripted = self
            .search_updates
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some();
        if !scripted {
            return unavailable();
        }
        let mut started = self
            .searches_started
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        *started += 1;
        Ok(format!("search-{started}"))
    }

    fn poll_link_search(
        &self,
        _id: &str,
        _cursor: LinkSearchCursor,
        _wait: Duration,
    ) -> Result<LinkSearchUpdate, GatewayError> {
        self.search_updates
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_mut()
            .and_then(VecDeque::pop_front)
            .unwrap_or_else(unavailable)
    }

    fn cancel_link_search(&self, _id: &str) -> Result<(), GatewayError> {
        *self
            .searches_cancelled
            .lock()
            .unwrap_or_else(PoisonError::into_inner) += 1;
        Ok(())
    }

    fn extract(&self, url: &str, referer: Option<&str>) -> Result<PlayableLinks, GatewayError> {
        self.extracted
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((url.to_owned(), referer.map(str::to_owned)));
        let scripted = self
            .extract_by_url
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(url)
            .cloned();
        if let Some(answer) = scripted {
            return answer;
        }
        self.extract_reply
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .map_or_else(unavailable, Ok)
    }

    fn take_added_repositories(&self) -> Result<Vec<DiscoveredRepository>, GatewayError> {
        Ok(std::mem::take(
            &mut *self
                .added_repositories
                .lock()
                .unwrap_or_else(PoisonError::into_inner),
        ))
    }

    fn extend_call_deadline(&self, extra: Duration) {
        self.control(format!("extend {}s", extra.as_secs()));
    }

    fn shutdown(&self) {
        self.control("shutdown".to_owned());
    }

    fn set_debug_logging(&self, enabled: bool) -> Result<(), GatewayError> {
        self.control(format!("debug {enabled}"));
        if self
            .refuses_debug_logging
            .load(std::sync::atomic::Ordering::SeqCst)
        {
            return Err(GatewayError::Unavailable("not started".to_owned()));
        }
        Ok(())
    }
}

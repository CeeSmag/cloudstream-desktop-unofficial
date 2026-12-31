use std::path::{Path, PathBuf};
use std::time::Duration;

use core_model::{
    DiscoveredRepository, HomePage, LinkSearchCursor, LinkSearchUpdate, LoadDetails, MainPageEntry,
    PlayableLink, PlayableLinks, PluginSetting, PluginSettingChange, ProviderInfo, SearchPage,
    SettingsUiInput, SettingsUiOpenSpec, SettingsUiUpdate,
};

use crate::{
    GatewayError, InterceptedBodyChunk, InterceptedBodyId, InterceptedRequest,
    InterceptedResponseHead, VerifierJobId, VideoInterceptorId,
};

/// The app's only view of extensions: load them, then query their providers.
///
/// Implementations decide how extensions actually run (JVM sidecar, Wasm, ...).
pub trait ProviderGateway: Send + Sync {
    /// Loads an extension file and returns the providers it registered.
    fn load_extension(&self, path: &Path, trusted: bool)
        -> Result<Vec<ProviderInfo>, GatewayError>;

    /// Registers an extension that was loaded in an earlier run, with the names of the providers it
    /// had then, without starting it: the first call to one of them does.
    ///
    /// # Errors
    /// `Unavailable` from runtimes that cannot start an extension later; load it instead.
    fn register_parked(
        &self,
        path: &Path,
        trusted: bool,
        providers: &[String],
    ) -> Result<(), GatewayError> {
        let _ = (path, trusted, providers);
        Err(GatewayError::Unavailable(
            "this runtime cannot start extensions on first use".to_owned(),
        ))
    }

    /// Starts the extension behind `provider` if it is not running, before calls that depend on
    /// what it registers now. Runtimes that never stop an extension ignore it.
    ///
    /// # Errors
    /// The runtime's error when the extension cannot start.
    fn start_provider(&self, provider: &str) -> Result<(), GatewayError> {
        let _ = provider;
        Ok(())
    }

    /// Like [`Self::load_extension`], without stopping another extension to make room, until
    /// [`Self::release_aside`]. Runtimes without a process limit just load it.
    fn load_extension_aside(
        &self,
        path: &Path,
        trusted: bool,
    ) -> Result<Vec<ProviderInfo>, GatewayError> {
        self.load_extension(path, trusted)
    }

    /// The extension loaded aside from `path` has done its job; the process limit applies to it.
    fn release_aside(&self, path: &Path) {
        let _ = path;
    }

    /// The extensions that loaded since their report was last taken.
    fn plugins_with_reports(&self) -> Vec<PathBuf> {
        Vec::new()
    }

    /// What the extension at `path` registered at its latest load, once. Gone after an unload, so
    /// a report always belongs to the file that is installed now.
    fn take_reported_providers(&self, path: &Path) -> Option<Vec<ProviderInfo>> {
        let _ = path;
        None
    }

    /// Unloads an extension that was loaded earlier so a later install of the same file can
    /// register its providers again. Runtimes that cannot unload ignore it.
    fn unload_extension(&self, path: &Path) -> Result<(), GatewayError> {
        let _ = path;
        Ok(())
    }

    /// The unloaded extension at `path` is about to be deleted for good: clears away what was made from it.
    /// Its settings stay, for when it is installed again. Runtimes that keep nothing ignore it.
    fn forget_extension(&self, path: &Path) {
        let _ = path;
    }

    /// The settings of the extension loaded from `path`: what its code reads and what it read while
    /// running, with the stored values (see `docs/PLUGIN_SETTINGS.md`). Runtimes that cannot tell
    /// return `Unavailable`.
    fn plugin_settings(&self, path: &Path) -> Result<Vec<PluginSetting>, GatewayError> {
        let _ = path;
        Err(GatewayError::Unavailable(
            "this runtime cannot show plugin settings".to_owned(),
        ))
    }

    /// Stores settings of the extension loaded from `path` where it reads them. The runtime refuses
    /// the whole list when one change is not a listed setting or not of its kind.
    fn save_plugin_settings(
        &self,
        path: &Path,
        changes: &[PluginSettingChange],
    ) -> Result<(), GatewayError> {
        let _ = (path, changes);
        Err(GatewayError::Unavailable(
            "this runtime cannot save plugin settings".to_owned(),
        ))
    }

    /// Invokes `Plugin.openSettings(context)` for the plugin loaded from `path` and renders its
    /// live UI offscreen. Runtimes without an offscreen UI host return `Unavailable`.
    fn open_settings_ui(
        &self,
        path: &Path,
        spec: SettingsUiOpenSpec,
    ) -> Result<SettingsUiUpdate, GatewayError> {
        let _ = (path, spec);
        Err(GatewayError::Unavailable(
            "this runtime cannot render live plugin settings".to_owned(),
        ))
    }

    /// Sends one pointer, scroll, key, paste, back, or resize event to an open settings UI session.
    fn input_settings_ui(
        &self,
        session_id: &str,
        input: &SettingsUiInput,
    ) -> Result<SettingsUiUpdate, GatewayError> {
        let _ = (session_id, input);
        Err(GatewayError::Unavailable(
            "this runtime has no open plugin settings UI".to_owned(),
        ))
    }

    /// Polls an open settings UI session for animation frames, toasts, URLs, or self-dismiss.
    fn poll_settings_ui(&self, session_id: &str) -> Result<SettingsUiUpdate, GatewayError> {
        let _ = session_id;
        Err(GatewayError::Unavailable(
            "this runtime has no open plugin settings UI".to_owned(),
        ))
    }

    /// Closes an open settings UI session and synchronously flushes any modified preferences.
    fn close_settings_ui(&self, session_id: &str) -> Result<SettingsUiUpdate, GatewayError> {
        let _ = session_id;
        Ok(SettingsUiUpdate::default())
    }

    /// Searches one provider; pages start at 1.
    fn search(&self, provider: &str, query: &str, page: u32) -> Result<SearchPage, GatewayError>;

    /// Loads one home page category of a provider.
    fn main_page(
        &self,
        provider: &str,
        page: u32,
        entry: &MainPageEntry,
    ) -> Result<Option<HomePage>, GatewayError>;

    /// Loads the details of a title; `None` when the provider returns nothing.
    fn load(&self, provider: &str, url: &str) -> Result<Option<LoadDetails>, GatewayError>;

    /// Resolves the playable streams for a movie/episode payload.
    fn load_links(&self, provider: &str, data: &str) -> Result<PlayableLinks, GatewayError>;

    /// Starts looking for the streams of a movie or episode and returns the id of the search at
    /// once; [`ProviderGateway::poll_link_search`] then reports what it finds while it runs.
    /// Runtimes that can only answer when the whole search is over return an error here, and the
    /// caller falls back to [`ProviderGateway::load_links`].
    fn start_link_search(&self, provider: &str, data: &str) -> Result<String, GatewayError> {
        let _ = (provider, data);
        Err(GatewayError::Unavailable(
            "this runtime cannot report streams while it is still searching".to_owned(),
        ))
    }

    /// What search `id` found after `cursor`, waiting up to `wait` for news when there is none yet.
    fn poll_link_search(
        &self,
        id: &str,
        cursor: LinkSearchCursor,
        wait: Duration,
    ) -> Result<LinkSearchUpdate, GatewayError> {
        let _ = (id, cursor, wait);
        Err(GatewayError::Unavailable(
            "this runtime has no running link searches".to_owned(),
        ))
    }

    /// Stops search `id`, which is no longer wanted.
    fn cancel_link_search(&self, id: &str) -> Result<(), GatewayError> {
        let _ = id;
        Ok(())
    }

    /// Resolves a hoster URL through the extractor registry.
    fn extract(&self, url: &str, referer: Option<&str>) -> Result<PlayableLinks, GatewayError>;

    /// Hands over, and forgets, the repositories extensions asked the app to add since the last
    /// call. Runtimes that cannot report any return an empty list.
    fn take_added_repositories(&self) -> Result<Vec<DiscoveredRepository>, GatewayError> {
        Ok(Vec::new())
    }

    /// Lets calls in flight run until at least `extra` from now, past their own timeout: the viewer
    /// is busy with something a call waits for (passing a Cloudflare check in a browser window).
    /// Runtimes whose calls do not time out ignore it.
    fn extend_call_deadline(&self, extra: Duration) {
        let _ = extra;
    }

    /// The app is closing: stops the runtime and everything it started. Runtimes without a process
    /// ignore it.
    fn shutdown(&self) {}

    /// Tells the runtime whether debug logging is on; while it is off the runtime and its
    /// plugins keep their detailed output to themselves. Runtimes without such a switch ignore it.
    fn set_debug_logging(&self, enabled: bool) -> Result<(), GatewayError> {
        let _ = enabled;
        Ok(())
    }

    /// Caps how many plugin processes may stay alive (`None` = unlimited). Pools that cannot
    /// park workers ignore it.
    fn set_resident_worker_limit(&self, limit: Option<usize>) {
        let _ = limit;
    }

    /// Parks every live plugin process that has no active call, link search, video interceptor,
    /// verifier job, or live settings UI session. Returns how many workers were parked; runtimes
    /// that cannot park ignore it.
    fn park_idle_workers(&self) -> usize {
        0
    }

    /// Opens the provider's `MainAPI.getVideoInterceptor(link)` hook if the provider returned one.
    /// Returns `Ok(None)` when the provider has no interceptor for this link.
    fn open_video_interceptor(
        &self,
        link: &PlayableLink,
    ) -> Result<Option<VideoInterceptorId>, GatewayError> {
        let _ = link;
        Err(GatewayError::Unavailable(
            "this runtime does not support video interceptors".to_owned(),
        ))
    }

    /// Opens a provider-agnostic streaming HTTP client backed by the runtime's browser-like TLS
    /// stack (Conscrypt/OkHttp) without attaching a provider interceptor. Returns `Ok(None)` when
    /// no live worker or browser-TLS backend is available.
    fn open_direct_tls_client(&self) -> Result<Option<VideoInterceptorId>, GatewayError> {
        Ok(None)
    }

    /// Executes one HTTP GET request through an open video interceptor handle.
    fn intercepted_fetch(
        &self,
        id: &VideoInterceptorId,
        request: &InterceptedRequest,
    ) -> Result<InterceptedResponseHead, GatewayError> {
        let _ = (id, request);
        Err(GatewayError::Unavailable(
            "this runtime does not support video interceptors".to_owned(),
        ))
    }

    /// Reads the next chunk (up to `max_bytes`) from an open intercepted response body.
    fn read_intercepted_body(
        &self,
        body_id: &InterceptedBodyId,
        max_bytes: usize,
    ) -> Result<InterceptedBodyChunk, GatewayError> {
        let _ = (body_id, max_bytes);
        Err(GatewayError::Unavailable(
            "this runtime does not support video interceptors".to_owned(),
        ))
    }

    /// Closes an open intercepted response body handle.
    fn close_intercepted_body(&self, body_id: &InterceptedBodyId) -> Result<(), GatewayError> {
        let _ = body_id;
        Ok(())
    }

    /// Closes an open video interceptor handle and any of its open response bodies.
    fn close_video_interceptor(&self, id: &VideoInterceptorId) -> Result<(), GatewayError> {
        let _ = id;
        Ok(())
    }

    /// Starts `MainAPI.extractorVerifierJob(link.extractor_data)` when `extractor_data` is set.
    fn start_verifier_job(
        &self,
        link: &PlayableLink,
    ) -> Result<Option<VerifierJobId>, GatewayError> {
        let _ = link;
        Err(GatewayError::Unavailable(
            "this runtime does not support extractor verifier jobs".to_owned(),
        ))
    }

    /// Cancels a running extractor verifier job.
    fn cancel_verifier_job(&self, id: &VerifierJobId) -> Result<(), GatewayError> {
        let _ = id;
        Ok(())
    }
}

#[cfg(test)]
#[path = "provider_gateway_tests.rs"]
mod tests;

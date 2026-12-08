use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use content_policy::{ContentPolicy, Verdict};
use core_model::{DiscoveredRepository, InstalledExtension, PluginListing, ProviderInfo};
use extension_api::{GatewayError, ProviderGateway};
use extension_repo::{plugin_file_name, plugin_path_in, ExtensionInstaller, HttpFetcher};
use storage::InstalledExtensionStore;

use crate::clock::Clock;
use crate::content_support::{judge_by_providers, judge_installed, judge_listing, listing_label};
use crate::extension_load_report::{ExtensionLoadReport, LoadProgress};
use crate::extension_update::build_install_record;
use crate::plugin_recovery::RecoveredChange;
use crate::security_block::{SecurityBlock, SecurityRefusal};
use crate::ServiceError;

/// Installs, removes and loads extension files. Only video plugins ([`ContentPolicy`]) are
/// installed, loaded and offered; see `content_support`.
#[derive(Clone)]
pub struct ExtensionService {
    pub(crate) gateway: Arc<dyn ProviderGateway>,
    pub(crate) installer: Arc<ExtensionInstaller<Arc<dyn HttpFetcher>>>,
    pub(crate) installed: InstalledExtensionStore,
    clock: Arc<dyn Clock>,
    pub(crate) policy: ContentPolicy,
    providers: Arc<Mutex<Vec<ProviderInfo>>>,
    /// Provider names each extension file registered, so uninstalling can hide exactly those.
    pub(crate) provided_by: Arc<Mutex<HashMap<String, Vec<String>>>>,
    /// Held by every change to an installed plugin (install, update, uninstall, trust, settings
    /// reload, a refused plugin's unload), so two changes never interleave on one file: an update
    /// is never half-way when a launch backfill unloads or an uninstall deletes.
    changes: Arc<Mutex<()>>,
    /// Installed files kept from loading, with why: quarantined (`plugin_recovery`) or their
    /// recovery failed.
    pub(crate) held_back: Arc<Mutex<HashMap<String, String>>>,
}

impl ExtensionService {
    /// Creates the service.
    pub fn new(
        gateway: Arc<dyn ProviderGateway>,
        installer: ExtensionInstaller<Arc<dyn HttpFetcher>>,
        installed: InstalledExtensionStore,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            gateway,
            installer: Arc::new(installer),
            installed,
            clock,
            policy: ContentPolicy::standard(),
            providers: Arc::default(),
            provided_by: Arc::default(),
            changes: Arc::default(),
            held_back: Arc::default(),
        }
    }

    /// Uses `policy` instead of the app's standard content policy (tests).
    #[must_use]
    pub fn with_content_policy(mut self, policy: ContentPolicy) -> Self {
        self.policy = policy;
        self
    }

    /// Waits until no other change to an installed plugin is running; the change runs while the
    /// guard lives. Not re-entrant: never take it twice on one thread.
    pub(crate) fn lock_changes(&self) -> MutexGuard<'_, ()> {
        self.changes.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Providers loaded so far.
    pub fn providers(&self) -> Vec<ProviderInfo> {
        self.providers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Extensions recorded as installed.
    #[tracing::instrument(level = "debug", skip_all, err)]
    pub fn installed(&self) -> Result<Vec<InstalledExtension>, ServiceError> {
        Ok(self.installed.list()?)
    }

    /// Downloads a plugin, records it and loads it sandboxed (`trusted = false`).
    ///
    /// A plugin that is not a video plugin is refused before anything is downloaded. If the
    /// security sandbox refuses the plugin, the downloaded file and database entry are rolled back
    /// cleanly and [`ServiceError::SecurityBlocked`] is returned.
    #[tracing::instrument(level = "debug", skip_all, fields(repository_url = ?repository_url), err)]
    pub fn install(
        &self,
        listing: &PluginListing,
        repository_url: &str,
    ) -> Result<Vec<ProviderInfo>, ServiceError> {
        self.install_with_trust(listing, repository_url, false)
    }

    /// Installs and loads a plugin as explicitly **trusted** after the user acknowledges the
    /// security warning. Still enforces [`ContentPolicy`] and path-jail invariants.
    #[tracing::instrument(level = "debug", skip_all, fields(repository_url = ?repository_url), err)]
    pub fn install_trusted(
        &self,
        listing: &PluginListing,
        repository_url: &str,
    ) -> Result<Vec<ProviderInfo>, ServiceError> {
        self.install_with_trust(listing, repository_url, true)
    }

    fn install_with_trust(
        &self,
        listing: &PluginListing,
        repository_url: &str,
        trusted: bool,
    ) -> Result<Vec<ProviderInfo>, ServiceError> {
        let _changes = self.lock_changes();
        let verdict = judge_listing(&self.policy, repository_url, listing);
        if let Verdict::NotVideo(refusal) = &verdict {
            tracing::info!(plugin = %listing.internal_name, %refusal, "install refused");
            return Err(ServiceError::NotVideo {
                plugin: listing_label(listing).to_owned(),
                reason: refusal.to_string(),
            });
        }
        let file_name = plugin_file_name(&listing.internal_name)?;
        let path = plugin_path_in(self.installer.extensions_dir(), &file_name)?;
        let mut record = build_install_record(listing, repository_url, &path, trusted);
        record.installed_at_ms = self.clock.now_ms();
        // Recovery runs before the download: it removes any download it cannot account for.
        let plan = self.install_plan(record, listing, verdict)?;
        let staged = self.installer.download_staged(listing, repository_url)?;
        match self.apply_change(plan, staged) {
            Ok(done) => done.load_error.map_or(Ok(done.providers), Err),
            Err(failure) => Err(failure.cause),
        }
    }

    /// Unloads the extension in the runtime, deletes the file and the record, and stops offering
    /// its providers. Unloading first means a later install of the same plugin can register again
    /// without restarting the app.
    #[tracing::instrument(level = "debug", skip_all, err)]
    pub fn uninstall(&self, extension: &InstalledExtension) -> Result<(), ServiceError> {
        let _changes = self.lock_changes();
        let path = plugin_path_in(self.installer.extensions_dir(), &extension.file_name)?;
        if let Err(error) = self.gateway.unload_extension(&path) {
            tracing::warn!(
                extension = %extension.file_name,
                %error,
                "the extension runtime did not unload the plugin; a reinstall may need an app restart"
            );
        }
        self.installer.uninstall_file(&extension.file_name)?;
        self.rollback_store().remove(&extension.file_name);
        self.installed.remove(&extension.file_name)?;
        self.unregister(&extension.file_name);
        // Leftovers of an interrupted change (a quarantined plugin keeps them) go with it.
        if let Err(error) = self.forget_change_files(&extension.file_name) {
            tracing::warn!(extension = %extension.file_name, %error, "could not remove the plugin's leftover files");
        }
        Ok(())
    }

    /// Stops offering the providers an extension file registered.
    pub(crate) fn unregister(&self, file_name: &str) {
        let names = self
            .provided_by
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(file_name)
            .unwrap_or_default();
        self.providers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|provider| !names.contains(&provider.name));
    }

    /// Names of the providers an installed extension file registered.
    #[tracing::instrument(level = "debug", skip_all, fields(file_name = ?file_name))]
    pub fn providers_of(&self, file_name: &str) -> Vec<String> {
        self.provided_by
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(file_name)
            .cloned()
            .unwrap_or_default()
    }

    /// Repositories that extensions asked the app to add since the last call (an aggregator plugin
    /// does this on every start).
    #[tracing::instrument(level = "debug", skip_all, err)]
    pub fn take_added_repositories(&self) -> Result<Vec<DiscoveredRepository>, ServiceError> {
        Ok(self.gateway.take_added_repositories()?)
    }

    /// Gives installed extensions that have no icon yet the icon their repository lists for them.
    #[tracing::instrument(level = "debug", skip_all)]
    pub fn remember_icons(&self, offered: &[PluginListing]) {
        let Ok(installed) = self.installed.list() else {
            return;
        };
        for extension in installed.iter().filter(|e| e.icon_url.is_none()) {
            let icon = offered
                .iter()
                .find(|plugin| plugin.internal_name == extension.internal_name)
                .and_then(|plugin| plugin.icon_url.as_deref())
                .filter(|icon| !icon.trim().is_empty());
            if let Some(icon) = icon {
                if let Err(error) = self
                    .installed
                    .set_icon_if_missing(&extension.internal_name, icon)
                {
                    tracing::warn!(%error, "could not save the extension icon");
                }
            }
        }
    }

    /// Keeps extension calls in flight from timing out for the next `extra` while the viewer passes a
    /// check in a browser window; call it again to keep them waiting.
    pub fn extend_call_deadline(&self, extra: Duration) {
        self.gateway.extend_call_deadline(extra);
    }

    /// The app is closing: ends the extension runtime and every process it started.
    pub fn shutdown(&self) {
        self.gateway.shutdown();
    }

    /// Parks every idle plugin worker process (no call, search, interceptor, verifier job, or live
    /// settings UI active) to reclaim RAM during fullscreen video playback.
    pub fn park_idle_workers(&self) -> usize {
        self.gateway.park_idle_workers()
    }

    /// Tells the extension runtime whether debug logging is on. A runtime that cannot be
    /// reached is not an error here: it picks the choice up when it starts.
    pub fn set_debug_logging(&self, enabled: bool) {
        if let Err(error) = self.gateway.set_debug_logging(enabled) {
            tracing::warn!(%error, enabled, "the extension runtime did not take the debug logging choice");
        }
    }

    /// Changes whether an extension is trusted and reloads it so the new sandbox mode applies now.
    /// Refused for an extension that is not a video plugin (it is never loaded).
    #[tracing::instrument(level = "debug", skip_all, fields(trusted = ?trusted), err)]
    pub fn set_trusted(
        &self,
        extension: &InstalledExtension,
        trusted: bool,
    ) -> Result<(), ServiceError> {
        let _changes = self.lock_changes();
        let verdict = judge_installed(&self.policy, extension);
        if let Some(Verdict::NotVideo(refusal)) = &verdict {
            return Err(ServiceError::NotVideo {
                plugin: extension.internal_name.clone(),
                reason: refusal.to_string(),
            });
        }
        let updated = InstalledExtension {
            trusted,
            ..extension.clone()
        };
        self.installed.upsert(&updated)?;
        let path = plugin_path_in(self.installer.extensions_dir(), &updated.file_name)?;
        if let Err(error) = self.gateway.unload_extension(&path) {
            tracing::warn!(
                extension = %updated.file_name,
                %error,
                "the extension runtime did not unload before the trust reload"
            );
        }
        self.unregister(&updated.file_name);
        let outcome = self.reload_after_trust(&updated, &path, verdict);
        outcome.map_err(|error| self.revert_trust_if_blocked(extension, trusted, error))
    }

    /// Loads `updated` again after it was unloaded (a trust change, saved settings).
    pub(crate) fn reload_after_trust(
        &self,
        updated: &InstalledExtension,
        path: &Path,
        verdict: Option<Verdict>,
    ) -> Result<(), ServiceError> {
        if let Some(reason) = self.held_back_plugins().remove(&updated.file_name) {
            return Err(ServiceError::NeedsReinstall {
                plugin: updated.internal_name.clone(),
                reason,
            });
        }
        self.load_record(updated, path, verdict.as_ref()).map(drop)
    }

    /// Loads `record` from `path`: judged by `verdict`, or by its providers' types when `None`.
    pub(crate) fn load_record(
        &self,
        record: &InstalledExtension,
        path: &Path,
        verdict: Option<&Verdict>,
    ) -> Result<Vec<ProviderInfo>, ServiceError> {
        match verdict {
            Some(verdict) => self.load_judged(path, record.trusted, verdict),
            None => match self.load_unjudged(record, path) {
                LoadOutcome::Loaded(providers) => Ok(providers),
                LoadOutcome::Failed(error) => Err(error),
                LoadOutcome::NotVideo(reason) => Err(ServiceError::NotVideo {
                    plugin: record.internal_name.clone(),
                    reason,
                }),
            },
        }
    }

    fn revert_trust_if_blocked(
        &self,
        previous: &InstalledExtension,
        attempted_trust: bool,
        error: ServiceError,
    ) -> ServiceError {
        let mapped = map_security_error(
            error,
            &previous.internal_name,
            &previous.file_name,
            attempted_trust,
        );
        if matches!(mapped, ServiceError::SecurityBlocked(_)) {
            if let Err(revert_err) = self.installed.upsert(previous) {
                tracing::warn!(
                    extension = %previous.file_name,
                    %revert_err,
                    "could not revert trust state after security refusal"
                );
            }
        }
        mapped
    }

    /// Loads every installed extension; one failing extension never blocks the others.
    #[tracing::instrument(level = "debug", skip_all, err)]
    pub fn load_installed(&self) -> Result<ExtensionLoadReport, ServiceError> {
        self.load_installed_reporting(&|_| {})
    }

    /// Like [`Self::load_installed`], telling `on_progress` before each extension starts and
    /// once more when all are done. Extensions that are not video plugins are not loaded
    /// ([`ExtensionLoadReport::not_video`]).
    #[tracing::instrument(level = "debug", skip_all, err)]
    pub fn load_installed_reporting(
        &self,
        on_progress: &dyn Fn(&LoadProgress),
    ) -> Result<ExtensionLoadReport, ServiceError> {
        let mut report = ExtensionLoadReport {
            recovered: self.recover_at_start(),
            ..ExtensionLoadReport::default()
        };
        let installed = self.installed.list()?;
        let total = installed.len();
        for (finished, extension) in installed.into_iter().enumerate() {
            on_progress(&LoadProgress {
                finished,
                total,
                current: extension.internal_name.clone(),
            });
            if self.is_held_back(&extension.file_name) {
                tracing::warn!(extension = %extension.file_name, "plugin not loaded: it needs reinstalling");
                continue;
            }
            self.load_recorded(extension, &mut report);
        }
        on_progress(&LoadProgress {
            finished: total,
            total,
            current: String::new(),
        });
        Ok(report)
    }

    fn recover_at_start(&self) -> Vec<RecoveredChange> {
        let _changes = self.lock_changes();
        self.recover_all()
    }

    /// Loads one installed extension into `report`: judged by its recorded types, or by its
    /// providers' types when those are unknown.
    fn load_recorded(&self, extension: InstalledExtension, report: &mut ExtensionLoadReport) {
        let path = match plugin_path_in(self.installer.extensions_dir(), &extension.file_name) {
            Ok(path) => path,
            Err(error) => {
                tracing::warn!(extension = %extension.file_name, %error, "extension file name failed the path jail");
                report
                    .failures
                    .push((extension.file_name, error.to_string()));
                return;
            }
        };
        let outcome = match judge_installed(&self.policy, &extension) {
            Some(Verdict::NotVideo(refusal)) => LoadOutcome::NotVideo(refusal.to_string()),
            Some(verdict) => self.load_judged(&path, extension.trusted, &verdict).into(),
            None => self.load_unjudged(&extension, &path),
        };
        match outcome {
            LoadOutcome::Loaded(mut providers) => report.providers.append(&mut providers),
            LoadOutcome::Failed(error) => {
                let reason = format_startup_failure(&extension, error);
                report.failures.push((extension.file_name, reason));
            }
            LoadOutcome::NotVideo(reason) => {
                tracing::info!(extension = %extension.file_name, %reason, "extension not loaded");
                report.not_video.push((extension.file_name, reason));
            }
        }
    }

    /// Loads an extension whose verdict is known and offers the providers the policy shows.
    pub(crate) fn load_judged(
        &self,
        path: &Path,
        trusted: bool,
        verdict: &Verdict,
    ) -> Result<Vec<ProviderInfo>, ServiceError> {
        let loaded = self.load_raw(path, trusted)?;
        let (shown, hidden): (Vec<ProviderInfo>, Vec<ProviderInfo>) = loaded
            .into_iter()
            .partition(|provider| self.policy.shows_provider(verdict, &provider.types));
        if !hidden.is_empty() {
            let names: Vec<&str> = hidden.iter().map(|p| p.name.as_str()).collect();
            tracing::info!(extension = %file_name_of(path), hidden = ?names, "providers that are not video are not offered");
        }
        self.register(path, &shown);
        Ok(shown)
    }

    /// Loads an extension recorded before content types were (`declared_types` unknown). Its
    /// providers' types decide and are recorded; a refused extension is unloaded again before
    /// any of its providers is offered.
    fn load_unjudged(&self, extension: &InstalledExtension, path: &Path) -> LoadOutcome {
        let loaded = match self.load_raw(path, extension.trusted) {
            Ok(loaded) => loaded,
            Err(error) => return LoadOutcome::Failed(error),
        };
        let (verdict, types) = judge_by_providers(&self.policy, extension, &loaded);
        // Providers that report no types tell nothing: stay unknown, so the listing can still decide.
        if !types.is_empty() {
            if let Err(error) = self
                .installed
                .set_declared_types_if_missing(&extension.file_name, &types)
            {
                tracing::warn!(extension = %extension.file_name, %error, "could not record the content types");
            }
        }
        if let Verdict::NotVideo(refusal) = &verdict {
            if let Err(error) = self.gateway.unload_extension(path) {
                tracing::warn!(extension = %extension.file_name, %error, "could not unload a refused extension");
            }
            return LoadOutcome::NotVideo(refusal.to_string());
        }
        let shown: Vec<ProviderInfo> = loaded
            .into_iter()
            .filter(|provider| self.policy.shows_provider(&verdict, &provider.types))
            .collect();
        self.register(path, &shown);
        LoadOutcome::Loaded(shown)
    }

    /// Loads the file into the runtime; nothing is offered yet.
    fn load_raw(&self, path: &Path, trusted: bool) -> Result<Vec<ProviderInfo>, ServiceError> {
        let extension = file_name_of(path);
        let started = Instant::now();
        tracing::info!(%extension, trusted, "loading extension");
        let loaded = self.gateway.load_extension(path, trusted)?;
        let names: Vec<&str> = loaded
            .iter()
            .map(|provider| provider.name.as_str())
            .collect();
        if names.is_empty() {
            // Normal for a plugin that only adds repositories or link extractors; a plugin that
            // fails to start reports an error instead.
            tracing::info!(
                %extension,
                "extension registered no providers (it may only add repositories or extractors)"
            );
        }
        tracing::info!(
            %extension,
            providers = ?names,
            elapsed_ms = started.elapsed().as_millis(),
            "extension loaded"
        );
        Ok(loaded)
    }

    /// Offers `providers` as the ones the file at `path` registered.
    fn register(&self, path: &Path, providers: &[ProviderInfo]) {
        self.provided_by
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(
                file_name_of(path),
                providers
                    .iter()
                    .map(|provider| provider.name.clone())
                    .collect(),
            );
        let mut known = self
            .providers
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        for provider in providers {
            known.retain(|existing| existing.name != provider.name);
            known.push(provider.clone());
        }
    }
}

/// What loading one installed extension came to.
enum LoadOutcome {
    /// Loaded; these providers are offered.
    Loaded(Vec<ProviderInfo>),
    /// It could not be loaded.
    Failed(ServiceError),
    /// Not loaded: not a video plugin (why).
    NotVideo(String),
}

impl From<Result<Vec<ProviderInfo>, ServiceError>> for LoadOutcome {
    fn from(result: Result<Vec<ProviderInfo>, ServiceError>) -> Self {
        result.map_or_else(Self::Failed, Self::Loaded)
    }
}

fn format_startup_failure(extension: &InstalledExtension, error: ServiceError) -> String {
    let mapped = map_security_error(
        error,
        &extension.internal_name,
        &extension.file_name,
        extension.trusted,
    );
    tracing::warn!(extension = %extension.file_name, error = %mapped, "extension failed to load");
    match mapped {
        ServiceError::SecurityBlocked(block) => format!(
            "{} was blocked for security reasons. Open Settings → Extensions to trust or remove it.",
            block.plugin
        ),
        other => other.to_string(),
    }
}

pub(crate) fn map_security_error(
    error: ServiceError,
    plugin: &str,
    file_name: &str,
    trusted: bool,
) -> ServiceError {
    match error {
        ServiceError::Gateway(GatewayError::SecurityBlocked {
            bypassable,
            violations,
            message,
        }) => ServiceError::SecurityBlocked(Box::new(SecurityBlock::from_refusal(
            plugin.to_owned(),
            file_name.to_owned(),
            trusted,
            SecurityRefusal {
                bypassable,
                violations,
                message,
            },
        ))),
        other => other,
    }
}

pub(crate) fn file_name_of(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}
#[cfg(test)]
#[path = "extension_service_tests.rs"]
mod tests;

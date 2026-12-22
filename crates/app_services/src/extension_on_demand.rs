//! Offering plugins without running them: what each plugin registered at its latest load is saved
//! (`storage::PluginProviderStore`) and offered at the next start; the plugin starts on first use.
//!
//! A saved list counts only for the exact installed file and app version. The content policy, the
//! quarantine and the sandbox still decide each time: the policy and quarantine before a plugin is
//! offered, the sandbox when it starts.

use std::path::Path;
use std::sync::PoisonError;

use content_policy::Verdict;
use core_model::{InstalledExtension, ProviderInfo};
use extension_repo::plugin_path_in;

use crate::content_support::judge_installed;
use crate::extension_load_report::{ExtensionLoadReport, LoadProgress};
use crate::extension_service::file_name_of;
use crate::{ExtensionService, ServiceError};

/// Saved lists count for this app version only: a new one may bring a new plugin runtime.
const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Where a plugin is loaded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LoadPlace {
    /// As one of the running plugins, under the viewer's limit.
    Resident,
    /// Beside them, so the plugin Home uses keeps running.
    Aside,
}

/// The installed plugins right after launch: which are offered already, which must load first.
#[derive(Debug, Default)]
pub struct KnownPlugins {
    report: ExtensionLoadReport,
    pending: Vec<PendingPlugin>,
}

#[derive(Debug)]
struct PendingPlugin {
    record: InstalledExtension,
    /// It registered no providers last time (it adds repositories or extractors).
    offers_nothing: bool,
}

impl KnownPlugins {
    /// Whether a plugin that still has to load may offer providers nobody knows yet.
    pub fn may_offer_more(&self) -> bool {
        self.pending.iter().any(|plugin| !plugin.offers_nothing)
    }
}

impl ExtensionService {
    /// Recovers interrupted changes, then offers every plugin whose providers are known from its
    /// last load, without starting any. The rest waits for [`Self::load_pending`].
    ///
    /// # Errors
    /// [`ServiceError`] when the installed plugins cannot be read.
    #[tracing::instrument(level = "debug", skip_all, err)]
    pub fn register_known(&self) -> Result<KnownPlugins, ServiceError> {
        let mut known = KnownPlugins {
            report: ExtensionLoadReport {
                recovered: self.recover_all(),
                ..ExtensionLoadReport::default()
            },
            pending: Vec::new(),
        };
        for record in self.installed.list()? {
            match self.offer_saved(&record) {
                Ok(mut providers) if !providers.is_empty() => {
                    known.report.providers.append(&mut providers);
                }
                Ok(_) => known.pending.push(PendingPlugin {
                    record,
                    offers_nothing: true,
                }),
                Err(reason) => {
                    tracing::debug!(extension = %record.file_name, reason, "plugin has to load before it is offered");
                    let offers_nothing = reason == NOT_VIDEO;
                    known.pending.push(PendingPlugin {
                        record,
                        offers_nothing,
                    });
                }
            }
        }
        tracing::info!(
            providers = known.report.providers.len(),
            pending = known.pending.len(),
            "installed plugins registered"
        );
        Ok(known)
    }

    /// Loads the plugins [`Self::register_known`] left out, telling `on_progress` about each.
    /// `beside_home`: Home is on screen, so its plugin must keep running; the plugins load one at a
    /// time beside it, and the last stays until [`Self::release_background_plugin`].
    pub fn load_pending(
        &self,
        known: KnownPlugins,
        beside_home: bool,
        on_progress: &dyn Fn(&LoadProgress),
    ) -> ExtensionLoadReport {
        let place = if beside_home {
            LoadPlace::Aside
        } else {
            LoadPlace::Resident
        };
        let mut report = known.report;
        let records = known.pending.into_iter().map(|plugin| plugin.record);
        self.load_each(records.collect(), place, &mut report, on_progress);
        report
    }

    /// The plugin loaded last beside Home has had its time (its repositories were collected): it
    /// counts against the viewer's limit again and stops when that is full.
    pub fn release_background_plugin(&self) {
        let released = self
            .aside
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(path) = released {
            self.gateway.release_aside(&path);
        }
    }

    /// Notes that the plugin at `path` runs beside the others, releasing the one before it.
    pub(crate) fn keep_aside(&self, path: &Path) {
        self.release_background_plugin();
        *self.aside.lock().unwrap_or_else(PoisonError::into_inner) = Some(path.to_path_buf());
    }

    /// `provider` as its running plugin describes it now; starts the plugin when it is not running.
    /// Its Home rows can differ from the saved ones (rows made from today's date, say).
    #[tracing::instrument(level = "debug", skip_all, fields(provider = %provider))]
    pub fn running_provider(&self, provider: &str) -> Option<ProviderInfo> {
        if let Err(error) = self.gateway.start_provider(provider) {
            // The caller's own call fails the same way and shows it.
            tracing::warn!(provider, %error, "the provider's plugin did not start");
        }
        self.remember_started_plugins();
        self.providers()
            .into_iter()
            .find(|info| info.name == provider)
    }

    /// Saves what plugins registered when they were started on first use, and offers it. Called
    /// off the UI thread, after work that may have started a plugin.
    pub fn remember_started_plugins(&self) {
        for path in self.gateway.plugins_with_reports() {
            let file_name = file_name_of(&path);
            let remembered = self
                .claim(&file_name)
                .and_then(|_claim| self.remember_started(&file_name, &path));
            if let Err(error) = remembered {
                tracing::warn!(extension = %file_name, %error, "could not save what the plugin registered");
            }
        }
    }

    /// Offers the providers saved for exactly this file, without running it. The error says why
    /// the plugin has to go through a load.
    fn offer_saved(&self, listed: &InstalledExtension) -> Result<Vec<ProviderInfo>, &'static str> {
        let _claim = self
            .claim(&listed.file_name)
            .map_err(|_| "it is being changed")?;
        if self.is_held_back(&listed.file_name) {
            return Err("it needs reinstalling");
        }
        // Read again under the claim: a change may have run since the list was read.
        let record = match self.recorded_if_any(&listed.file_name) {
            Ok(Some(record)) => record,
            _ => return Err("it is not recorded"),
        };
        let verdict = match judge_installed(&self.policy, &record) {
            Some(Verdict::NotVideo(_)) => return Err(NOT_VIDEO),
            Some(verdict) => verdict,
            None => return Err("its content types are not known"),
        };
        let saved = self.saved_providers(&record).ok_or("nothing is saved")?;
        if saved.is_empty() {
            return Ok(saved);
        }
        let path = plugin_path_in(self.installer.extensions_dir(), &record.file_name)
            .map_err(|_| "its file name is not safe")?;
        let names: Vec<String> = saved.iter().map(|info| info.name.clone()).collect();
        self.gateway
            .register_parked(&path, record.trusted, &names)
            .map_err(|_| "the runtime cannot start it later")?;
        Ok(self.offer(&path, saved, &verdict))
    }

    fn saved_providers(&self, record: &InstalledExtension) -> Option<Vec<ProviderInfo>> {
        let digest = record.file_sha256?;
        let store = self.installed.providers();
        store
            .get(&record.file_name, &digest, APP_VERSION)
            .unwrap_or_else(|error| {
                tracing::warn!(extension = %record.file_name, %error, "could not read the saved providers");
                None
            })
    }

    /// Saves what a finished load registered. The caller holds the plugin's claim and the record
    /// in SQLite is the one that loaded.
    pub(crate) fn remember_loaded(&self, file_name: &str) {
        let Ok(path) = plugin_path_in(self.installer.extensions_dir(), file_name) else {
            return;
        };
        let Some(providers) = self.gateway.take_reported_providers(&path) else {
            return;
        };
        if let Err(error) = self.save_providers(file_name, &providers) {
            tracing::warn!(extension = %file_name, %error, "could not save the plugin's providers");
        }
    }

    fn save_providers(
        &self,
        file_name: &str,
        providers: &[ProviderInfo],
    ) -> Result<(), ServiceError> {
        let digest = self
            .recorded_if_any(file_name)?
            .and_then(|record| record.file_sha256);
        if let Some(digest) = digest {
            self.installed
                .providers()
                .save(file_name, &digest, APP_VERSION, providers)?;
        }
        Ok(())
    }

    /// Forgets the saved providers of a plugin that failed to load or left, so it loads in full
    /// (and says what is wrong) at the next start.
    pub(crate) fn forget_providers(&self, file_name: &str) {
        if let Err(error) = self.installed.providers().remove(file_name) {
            tracing::warn!(extension = %file_name, %error, "could not forget the plugin's saved providers");
        }
    }

    fn remember_started(&self, file_name: &str, path: &Path) -> Result<(), ServiceError> {
        let Some(now) = self.gateway.take_reported_providers(path) else {
            return Ok(()); // unloaded, or another caller took it
        };
        let Some(record) = self.recorded_if_any(file_name)? else {
            return Ok(());
        };
        match self.saved_providers(&record) {
            Some(saved) if saved == now => {}
            Some(saved) if !have_same_names(&saved, &now) => {
                tracing::info!(extension = %file_name, before = saved.len(), now = now.len(), "the plugin offers other providers than last time; it loads in full at the next start");
                self.forget_providers(file_name);
            }
            _ => {
                self.save_providers(file_name, &now)?;
                self.refresh_offered(&now);
            }
        }
        Ok(())
    }

    /// Replaces the details of providers that are offered already, in place.
    fn refresh_offered(&self, now: &[ProviderInfo]) {
        let mut offered = self.lock_providers();
        for known in offered.iter_mut() {
            if let Some(info) = now.iter().find(|info| info.name == known.name) {
                known.clone_from(info);
            }
        }
    }
}

/// Why a plugin that is not a video plugin is left to the load, which reports it.
const NOT_VIDEO: &str = "it is not a video plugin";

fn have_same_names(left: &[ProviderInfo], right: &[ProviderInfo]) -> bool {
    let sorted = |list: &[ProviderInfo]| {
        let mut names: Vec<String> = list.iter().map(|info| info.name.clone()).collect();
        names.sort_unstable();
        names
    };
    sorted(left) == sorted(right)
}

#[cfg(test)]
#[path = "extension_on_demand_tests.rs"]
mod tests;

//! Live plugin settings UI session routing and worker pinning for [`PluginWorkerPool`].

use std::path::Path;

use core_model::{SettingsUiInput, SettingsUiOpenSpec, SettingsUiUpdate};
use extension_api::GatewayError;

use crate::plugin_worker_pool::PluginWorkerPool;

impl PluginWorkerPool {
    pub(crate) fn open_settings_ui_for(
        &self,
        path: &Path,
        spec: SettingsUiOpenSpec,
    ) -> Result<SettingsUiUpdate, GatewayError> {
        let lease = self.live_worker_for_path(path)?;
        let update = lease.worker().open_settings_ui(path, spec)?;
        if update.open && !update.session_id.is_empty() {
            // Pin before the lease drops so idle-worker parking never evicts an open UI session.
            self.lock_maps()
                .remember_settings_ui(update.session_id.clone(), lease.path().to_path_buf());
        }
        Ok(update)
    }

    pub(crate) fn input_settings_ui_for(
        &self,
        session_id: &str,
        input: &SettingsUiInput,
    ) -> Result<SettingsUiUpdate, GatewayError> {
        let (worker, path) = self.lock_maps().lease_settings_ui(session_id)?;
        let lease = self.lease(path, worker);
        let outcome = lease.worker().input_settings_ui(session_id, input);
        self.forget_if_ended(session_id, &outcome);
        outcome
    }

    pub(crate) fn poll_settings_ui_for(
        &self,
        session_id: &str,
    ) -> Result<SettingsUiUpdate, GatewayError> {
        let (worker, path) = self.lock_maps().lease_settings_ui(session_id)?;
        let lease = self.lease(path, worker);
        let outcome = lease.worker().poll_settings_ui(session_id);
        self.forget_if_ended(session_id, &outcome);
        outcome
    }

    pub(crate) fn close_settings_ui_for(
        &self,
        session_id: &str,
    ) -> Result<SettingsUiUpdate, GatewayError> {
        let worker = {
            let mut maps = self.lock_maps();
            let found = maps.worker_for_settings_ui(session_id);
            maps.forget_settings_ui(session_id);
            found
        };
        let outcome = match worker {
            Some(worker) => worker.close_settings_ui(session_id),
            None => Ok(SettingsUiUpdate::default()),
        };
        self.enforce_resident_limit(Path::new(""));
        outcome
    }

    fn forget_if_ended(&self, session_id: &str, outcome: &Result<SettingsUiUpdate, GatewayError>) {
        match outcome {
            Ok(update) if !update.open => {
                self.lock_maps().forget_settings_ui(session_id);
            }
            Err(GatewayError::Transport(_)) => {
                self.lock_maps().forget_settings_ui(session_id);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
#[path = "plugin_worker_settings_ui_tests.rs"]
mod tests;

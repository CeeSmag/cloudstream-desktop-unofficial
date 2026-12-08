//! Plugin settings on [`ExtensionService`]: list a plugin's settings as a form, save what the
//! viewer changed and reload the plugin so it reads them (docs/PLUGIN_SETTINGS.md).

use content_policy::Verdict;
use core_model::{
    InstalledExtension, PluginSettingChange, SettingsUiInput, SettingsUiOpenSpec, SettingsUiUpdate,
};
use extension_repo::plugin_path_in;

use crate::content_support::judge_installed;
use crate::plugin_settings::{settings_form, SettingsForm};
use crate::{ExtensionService, ServiceError};

impl ExtensionService {
    /// The settings form of an installed, loaded plugin. Refused for a plugin that is not a video
    /// plugin (it is never loaded).
    ///
    /// # Errors
    /// [`ServiceError::NotVideo`], or the runtime's error (the plugin is not loaded, the runtime
    /// cannot list settings).
    #[tracing::instrument(level = "debug", skip_all, fields(extension = %extension.file_name), err)]
    pub fn plugin_settings(
        &self,
        extension: &InstalledExtension,
    ) -> Result<SettingsForm, ServiceError> {
        self.video_verdict(extension)?;
        let path = plugin_path_in(self.installer.extensions_dir(), &extension.file_name)?;
        let settings = self.gateway.plugin_settings(&path)?;
        let form = settings_form(&extension.internal_name, &settings);
        tracing::info!(
            extension = %extension.file_name,
            listed = settings.len(),
            shown = form.fields.len(),
            hidden = form.hidden,
            "plugin settings listed"
        );
        Ok(form)
    }

    /// Stores `changes` where the plugin reads them, then reloads the plugin (some read their
    /// settings only when they load). Nothing happens for an empty list. Values are never logged.
    ///
    /// # Errors
    /// [`ServiceError::NotVideo`], the runtime's refusal (a key it did not list, a value not of
    /// its kind) or the reload's error.
    #[tracing::instrument(level = "debug", skip_all, fields(extension = %extension.file_name), err)]
    pub fn save_plugin_settings(
        &self,
        extension: &InstalledExtension,
        changes: &[PluginSettingChange],
    ) -> Result<(), ServiceError> {
        if changes.is_empty() {
            return Ok(());
        }
        let _claim = self.claim(&extension.file_name)?;
        let extension = &self.recorded(&extension.file_name)?;
        let verdict = self.video_verdict(extension)?;
        let path = plugin_path_in(self.installer.extensions_dir(), &extension.file_name)?;
        self.gateway.save_plugin_settings(&path, changes)?;
        let keys: Vec<&str> = changes.iter().map(|change| change.key.as_str()).collect();
        tracing::info!(extension = %extension.file_name, ?keys, "plugin settings saved; reloading the plugin");
        if let Err(error) = self.gateway.unload_extension(&path) {
            tracing::warn!(
                extension = %extension.file_name,
                %error,
                "the extension runtime did not unload before the settings reload"
            );
        }
        self.unregister(&extension.file_name);
        self.reload_after_trust(extension, &path, verdict)
    }

    /// Opens the plugin's own live `openSettings(context)` UI offscreen.
    ///
    /// # Errors
    /// [`ServiceError::NotVideo`] or the runtime's error.
    #[tracing::instrument(level = "debug", skip_all, fields(extension = %extension.file_name), err)]
    pub fn open_plugin_settings_ui(
        &self,
        extension: &InstalledExtension,
        spec: SettingsUiOpenSpec,
    ) -> Result<SettingsUiUpdate, ServiceError> {
        self.video_verdict(extension)?;
        let path = plugin_path_in(self.installer.extensions_dir(), &extension.file_name)?;
        Ok(self.gateway.open_settings_ui(&path, spec)?)
    }

    /// Sends one user interaction to an open live settings UI session.
    ///
    /// # Errors
    /// Returns the runtime error if the session or worker failed.
    pub fn input_plugin_settings_ui(
        &self,
        session_id: &str,
        input: &SettingsUiInput,
    ) -> Result<SettingsUiUpdate, ServiceError> {
        Ok(self.gateway.input_settings_ui(session_id, input)?)
    }

    /// Polls an open live settings UI session for animations, toasts, URLs, or self-dismiss.
    ///
    /// # Errors
    /// Returns the runtime error if the session or worker failed.
    pub fn poll_plugin_settings_ui(
        &self,
        session_id: &str,
    ) -> Result<SettingsUiUpdate, ServiceError> {
        Ok(self.gateway.poll_settings_ui(session_id)?)
    }

    /// Closes an open live settings UI session and flushes any preference writes.
    ///
    /// # Errors
    /// Returns the runtime error if closing failed.
    pub fn close_plugin_settings_ui(
        &self,
        session_id: &str,
    ) -> Result<SettingsUiUpdate, ServiceError> {
        Ok(self.gateway.close_settings_ui(session_id)?)
    }

    /// Reloads an installed plugin after its live settings UI persisted preference changes.
    ///
    /// # Errors
    /// [`ServiceError::NotVideo`] or the reload error.
    #[tracing::instrument(level = "debug", skip_all, fields(extension = %extension.file_name), err)]
    pub fn reload_after_settings_ui(
        &self,
        extension: &InstalledExtension,
    ) -> Result<(), ServiceError> {
        let _claim = self.claim(&extension.file_name)?;
        let extension = &self.recorded(&extension.file_name)?;
        let verdict = self.video_verdict(extension)?;
        let path = plugin_path_in(self.installer.extensions_dir(), &extension.file_name)?;
        tracing::info!(
            extension = %extension.file_name,
            "live plugin settings modified preferences; reloading the plugin"
        );
        if let Err(error) = self.gateway.unload_extension(&path) {
            tracing::warn!(
                extension = %extension.file_name,
                %error,
                "the extension runtime did not unload before the live settings reload"
            );
        }
        self.unregister(&extension.file_name);
        self.reload_after_trust(extension, &path, verdict)
    }

    /// The plugin's content verdict, refusing one that is not a video plugin.
    fn video_verdict(
        &self,
        extension: &InstalledExtension,
    ) -> Result<Option<Verdict>, ServiceError> {
        let verdict = judge_installed(&self.policy, extension);
        if let Some(Verdict::NotVideo(refusal)) = &verdict {
            return Err(ServiceError::NotVideo {
                plugin: extension.internal_name.clone(),
                reason: refusal.to_string(),
            });
        }
        Ok(verdict)
    }
}

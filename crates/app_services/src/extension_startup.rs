//! Loading the installed plugins at startup: recovery first, then each plugin under its claim.

use content_policy::Verdict;
use core_model::InstalledExtension;
use extension_repo::plugin_path_in;

use crate::content_support::judge_installed;
use crate::extension_load_report::{ExtensionLoadReport, LoadProgress};
use crate::extension_service::{map_security_error, LoadOutcome};
use crate::plugin_recovery::RecoveredChange;
use crate::{ExtensionService, ServiceError};

impl ExtensionService {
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
            self.load_claimed(extension, &mut report);
        }
        on_progress(&LoadProgress {
            finished: total,
            total,
            current: String::new(),
        });
        Ok(report)
    }

    fn recover_at_start(&self) -> Vec<RecoveredChange> {
        self.recover_all()
    }

    /// Loads one installed extension under its claim, unless it is held back.
    fn load_claimed(&self, extension: InstalledExtension, report: &mut ExtensionLoadReport) {
        let _claim = match self.claim(&extension.file_name) {
            Ok(claim) => claim,
            Err(error) => {
                tracing::warn!(extension = %extension.file_name, %error, "plugin not loaded: it is being changed");
                report
                    .failures
                    .push((extension.file_name, error.to_string()));
                return;
            }
        };
        if self.is_held_back(&extension.file_name) {
            tracing::warn!(extension = %extension.file_name, "plugin not loaded: it needs reinstalling");
            return;
        }
        // Read again under the claim: a change may have run since the list was read.
        match self.recorded_if_any(&extension.file_name) {
            Ok(Some(current)) => self.load_recorded(current, report),
            Ok(None) => {}
            Err(error) => report
                .failures
                .push((extension.file_name, error.to_string())),
        }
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

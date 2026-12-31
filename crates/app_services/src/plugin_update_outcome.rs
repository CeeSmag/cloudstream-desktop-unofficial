//! Pure outcome, provider-regression check, and user-facing formatting for plugin updates and
//! rollbacks (`v7 -> v8 -> failed -> v7`).

use crate::plugin_updates::ALWAYS_UPDATE_VERSION;
use crate::{ServiceError, StaleListing};

/// Details of a failed plugin update and where the previous version stands.
#[derive(Debug)]
pub struct UpdateRollback {
    /// Version that was installed before the update attempt.
    pub from_version: i64,
    /// Target version that failed to install or load.
    pub to_version: i64,
    /// Why the new version could not be used.
    pub cause: Box<ServiceError>,
    /// Where the previous version stands now.
    pub rollback: RollbackOutcome,
}

impl UpdateRollback {
    /// An update that failed before anything was touched.
    pub(crate) fn untouched(from_version: i64, to_version: i64, cause: ServiceError) -> Self {
        Self {
            from_version,
            to_version,
            cause: Box::new(cause),
            rollback: RollbackOutcome::Restored,
        }
    }
}

/// Where the previous version stands after a change failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RollbackOutcome {
    /// It is back: its file matches its record and it loaded with its providers (or nothing had
    /// been touched yet).
    Restored,
    /// Its file and record are back, but loading it again failed (why).
    RestoredNotLoaded {
        /// Why it did not load.
        reason: String,
    },
    /// Putting it back failed part-way (why); the change journal is kept and the next start
    /// finishes the rollback before any plugin loads.
    RecoveryPending {
        /// What failed.
        reason: String,
    },
    /// Neither version can be vouched for; the plugin is not loaded until it is installed again.
    NeedsReinstall {
        /// Why.
        reason: String,
    },
}

impl RollbackOutcome {
    /// True when the previous version is verified back and loaded.
    pub fn is_restored(&self) -> bool {
        matches!(self, Self::Restored)
    }
}

/// Formats a plugin listing/installed version (`"latest"` for `-1`, otherwise `"v{version}"`).
pub fn format_version_tag(version: i64) -> String {
    if version == ALWAYS_UPDATE_VERSION {
        "latest".to_owned()
    } else {
        format!("v{version}")
    }
}

/// Rejects an update that drops every provider when the previous version offered at least one.
pub fn validate_updated_providers(
    previous_count: usize,
    loaded_count: usize,
) -> Result<(), &'static str> {
    if previous_count > 0 && loaded_count == 0 {
        return Err("the new version registered no video providers");
    }
    Ok(())
}

/// Notice banner message describing a failed update and its verified fallback status.
pub fn format_update_failure(plugin: &str, rollback: &UpdateRollback) -> String {
    let from = format_version_tag(rollback.from_version);
    let to = format_version_tag(rollback.to_version);
    let cause = &rollback.cause;
    if matches!(
        **cause,
        ServiceError::StaleListing(_) | ServiceError::NotVideo { .. }
    ) {
        // Refused before anything was touched: there is no version to return to.
        return format!("{plugin} was not updated and stays at {from}: {cause}");
    }
    match &rollback.rollback {
        RollbackOutcome::Restored => {
            format!("{plugin} update {from} → {to} failed ({cause}); returned to {from}")
        }
        RollbackOutcome::RestoredNotLoaded { reason } => format!(
            "{plugin} update {from} → {to} failed ({cause}); {from} is back but did not load ({reason})"
        ),
        RollbackOutcome::RecoveryPending { reason } => format!(
            "{plugin} update {from} → {to} failed ({cause}); {from} will be restored at the next start ({reason})"
        ),
        RollbackOutcome::NeedsReinstall { reason } => format!(
            "{plugin} update {from} → {to} failed ({cause}); {plugin} needs reinstalling ({reason})"
        ),
    }
}

/// Compact inline note shown on the plugin row after an update rolls back; `None` when there is
/// nothing left to update to, so nothing to note.
pub fn format_update_row_note(rollback: &UpdateRollback) -> Option<String> {
    let from = format_version_tag(rollback.from_version);
    if let ServiceError::StaleListing(reason) = &*rollback.cause {
        return stale_listing_note(*reason, &from);
    }
    let to = format_version_tag(rollback.to_version);
    Some(match &rollback.rollback {
        RollbackOutcome::Restored => format!("Update to {to} failed — kept {from}"),
        RollbackOutcome::RestoredNotLoaded { .. } => {
            format!("Update to {to} failed — reload of {from} failed")
        }
        RollbackOutcome::RecoveryPending { .. } => {
            format!("Update to {to} failed — {from} returns at the next start")
        }
        RollbackOutcome::NeedsReinstall { .. } => {
            format!("Update to {to} failed — needs reinstalling")
        }
    })
}

fn stale_listing_note(reason: StaleListing, from: &str) -> Option<String> {
    match reason {
        StaleListing::NotMatchingYet => Some(format!(
            "New version not ready yet — kept {from}, try again in a few minutes"
        )),
        StaleListing::Unreadable => Some(format!(
            "The list could not be read again — kept {from}, try again later"
        )),
        StaleListing::Gone | StaleListing::NotNewer | StaleListing::ChangedSinceWarning => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(rollback: RollbackOutcome) -> UpdateRollback {
        UpdateRollback {
            from_version: 7,
            to_version: 8,
            cause: Box::new(ServiceError::NotFound("bad archive".into())),
            rollback,
        }
    }

    #[test]
    fn version_tag_handles_normal_and_always_update_versions() {
        assert_eq!(format_version_tag(7), "v7");
        assert_eq!(format_version_tag(ALWAYS_UPDATE_VERSION), "latest");
    }

    #[test]
    fn provider_regression_guard_only_rejects_drop_to_zero() {
        assert!(validate_updated_providers(0, 0).is_ok());
        assert!(validate_updated_providers(0, 1).is_ok());
        assert!(validate_updated_providers(1, 1).is_ok());
        assert!(validate_updated_providers(2, 1).is_ok());
        assert!(validate_updated_providers(1, 0).is_err());
    }

    #[test]
    fn failure_messages_name_exact_versions_and_rollback_result() {
        let ok = sample(RollbackOutcome::Restored);
        assert_eq!(
            format_update_failure("DemoPlugin", &ok),
            "DemoPlugin update v7 → v8 failed (bad archive); returned to v7"
        );
        let row_note = |rollback| format_update_row_note(rollback).expect("a note");
        assert_eq!(row_note(&ok), "Update to v8 failed — kept v7");

        let broken = sample(RollbackOutcome::RestoredNotLoaded {
            reason: "file locked".into(),
        });
        assert!(format_update_failure("DemoPlugin", &broken)
            .contains("v7 is back but did not load (file locked)"));
        assert_eq!(
            row_note(&broken),
            "Update to v8 failed — reload of v7 failed"
        );

        let pending = sample(RollbackOutcome::RecoveryPending {
            reason: "disk full".into(),
        });
        assert!(format_update_failure("DemoPlugin", &pending)
            .contains("v7 will be restored at the next start (disk full)"));
        assert_eq!(
            row_note(&pending),
            "Update to v8 failed — v7 returns at the next start"
        );

        let lost = sample(RollbackOutcome::NeedsReinstall {
            reason: "its file is missing".into(),
        });
        assert!(format_update_failure("DemoPlugin", &lost)
            .contains("DemoPlugin needs reinstalling (its file is missing)"));
        assert_eq!(row_note(&lost), "Update to v8 failed — needs reinstalling");
    }
}

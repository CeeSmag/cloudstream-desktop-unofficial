//! Pure outcome, provider-regression check, and user-facing formatting for plugin updates and
//! rollbacks (`v7 -> v8 -> failed -> v7`).

use crate::plugin_updates::ALWAYS_UPDATE_VERSION;
use crate::ServiceError;

/// Details of a failed plugin update and whether the previous version was verified restored.
#[derive(Debug)]
pub struct UpdateRollback {
    /// Version that was installed before the update attempt.
    pub from_version: i64,
    /// Target version that failed to install or load.
    pub to_version: i64,
    /// Why the new version could not be used.
    pub cause: Box<ServiceError>,
    /// True when the previous version is verified back on disk, in SQLite, and loaded.
    pub restored: bool,
    /// Reason why restoring or reloading the previous version failed, when `restored == false`.
    pub rollback_error: Option<String>,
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
    if rollback.restored {
        format!(
            "{plugin} update {from} → {to} failed ({}); returned to {from}",
            rollback.cause
        )
    } else {
        let extra = rollback
            .rollback_error
            .as_deref()
            .unwrap_or("previous version could not be reloaded");
        format!(
            "{plugin} update {from} → {to} failed ({}); could not restore {from} ({extra})",
            rollback.cause
        )
    }
}

/// Compact inline note shown on the plugin row after an update rolls back.
pub fn format_update_row_note(rollback: &UpdateRollback) -> String {
    let from = format_version_tag(rollback.from_version);
    let to = format_version_tag(rollback.to_version);
    if rollback.restored {
        format!("Update to {to} failed — kept {from}")
    } else {
        format!("Update to {to} failed — reload of {from} failed")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(restored: bool, rollback_error: Option<&str>) -> UpdateRollback {
        UpdateRollback {
            from_version: 7,
            to_version: 8,
            cause: Box::new(ServiceError::NotFound("bad archive".into())),
            restored,
            rollback_error: rollback_error.map(str::to_owned),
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
        let ok = sample(true, None);
        assert_eq!(
            format_update_failure("DemoPlugin", &ok),
            "DemoPlugin update v7 → v8 failed (bad archive); returned to v7"
        );
        assert_eq!(
            format_update_row_note(&ok),
            "Update to v8 failed — kept v7"
        );

        let broken = sample(false, Some("file locked"));
        assert!(format_update_failure("DemoPlugin", &broken).contains("could not restore v7 (file locked)"));
        assert_eq!(
            format_update_row_note(&broken),
            "Update to v8 failed — reload of v7 failed"
        );
    }
}

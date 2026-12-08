//! What loading the installed extensions reports while it runs and after it ends.

use core_model::ProviderInfo;

use crate::plugin_recovery::RecoveredChange;

/// What happened when the installed extensions were loaded into the runtime.
#[derive(Debug, Default)]
pub struct ExtensionLoadReport {
    /// Providers that are now available.
    pub providers: Vec<ProviderInfo>,
    /// Extensions that failed to load, with a readable reason; the rest still loaded.
    pub failures: Vec<(String, String)>,
    /// Extensions not loaded because they are not video plugins (file name, why). Not failures:
    /// the viewer can uninstall them in Settings.
    pub not_video: Vec<(String, String)>,
    /// Plugins whose interrupted change startup recovery finished or undid, or that it keeps from
    /// loading (they need reinstalling); tell the viewer.
    pub recovered: Vec<RecoveredChange>,
}

impl ExtensionLoadReport {
    /// The one notice the viewer sees after start-up: what recovery did comes first (it changed
    /// or held back a plugin), then the first load failure; `None` when all went well.
    pub fn startup_notice(&self) -> Option<String> {
        let more = |count: usize| match count {
            0 | 1 => String::new(),
            count => format!(" (+{} more)", count - 1),
        };
        if let Some(first) = self.recovered.first() {
            return Some(format!("{}{}", first.message(), more(self.recovered.len())));
        }
        self.failures
            .first()
            .map(|(name, reason)| format!("{name}: {reason}{}", more(self.failures.len())))
    }
}

/// Where the loading of installed extensions stands, reported before each one starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadProgress {
    /// Extensions already done, whether they loaded or failed.
    pub finished: usize,
    /// Extensions to load in all.
    pub total: usize,
    /// Name of the extension being loaded now; empty once all are done.
    pub current: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin_recovery::RecoveryNotice;

    fn recovered(plugin: &str) -> RecoveredChange {
        RecoveredChange {
            file_name: format!("{plugin}.cs3"),
            plugin: plugin.to_owned(),
            notice: RecoveryNotice::Finished {
                change: "update",
                version: 8,
            },
        }
    }

    #[test]
    fn recovery_comes_before_failures_and_counts_the_rest() {
        let mut report = ExtensionLoadReport::default();
        assert_eq!(report.startup_notice(), None);
        report
            .failures
            .push(("SampleCine.cs3".into(), "it did not load".into()));
        assert_eq!(
            report.startup_notice().as_deref(),
            Some("SampleCine.cs3: it did not load")
        );
        report.recovered.push(recovered("ExamplePlugin"));
        report.recovered.push(recovered("SampleLive"));
        assert_eq!(
            report.startup_notice().as_deref(),
            Some("Finished the interrupted update of ExamplePlugin (v8) (+1 more)")
        );
    }
}

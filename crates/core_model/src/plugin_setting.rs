use serde::{Deserialize, Serialize};

/// What kind of value a plugin reads for a setting (the `SharedPreferences` getter it calls).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginSettingKind {
    /// `getString`.
    Text,
    /// `getBoolean`.
    Bool,
    /// `getInt`.
    Int,
    /// `getLong`.
    Long,
    /// `getFloat`.
    Float,
    /// `getStringSet`; shown one entry per line.
    TextSet,
}

/// One preference of an installed plugin, as its runtime reports it (see `docs/PLUGIN_SETTINGS.md`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginSetting {
    /// The prefix the value is stored under (`HomeMedia_`); with [`Self::key`] it names the value.
    pub file: String,
    /// The key the plugin reads (`url`).
    pub key: String,
    /// The kind of value.
    pub kind: PluginSettingKind,
    /// The stored value as text (`true`, `12`, entries one per line); `None` while the plugin's
    /// default applies.
    pub value: Option<String>,
    /// The plugin's default as text, when its code shows one.
    pub default: Option<String>,
    /// The plugin read it while running (not only found in its code).
    pub seen: bool,
}

/// A value the viewer set for a plugin setting; `value: None` removes it (the default applies).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginSettingChange {
    /// [`PluginSetting::file`] of the setting.
    pub file: String,
    /// [`PluginSetting::key`] of the setting.
    pub key: String,
    /// The new value as text, or `None` to go back to the plugin's default.
    pub value: Option<String>,
}

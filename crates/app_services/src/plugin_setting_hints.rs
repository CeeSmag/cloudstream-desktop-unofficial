//! Reviewed labels and help for plugin settings whose key names say too little. A person read
//! each plugin's code (docs/PLUGIN_SETTINGS.md, "What the plugins actually do"); a plugin without
//! an entry still gets a form from the generic rules in `plugin_settings`.

/// What a person decided about one setting of one plugin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SettingHint {
    /// The plugin's internal name.
    pub(crate) plugin: &'static str,
    /// The key it reads.
    pub(crate) key: &'static str,
    /// Shown instead of the key's own name.
    pub(crate) label: Option<&'static str>,
    /// The line under the field.
    pub(crate) help: &'static str,
    /// Shown in the empty field.
    pub(crate) placeholder: &'static str,
    /// Masked input.
    pub(crate) secret: bool,
    /// Left out of the form (state the plugin keeps for itself).
    pub(crate) hidden: bool,
}

const fn shown(
    plugin: &'static str,
    key: &'static str,
    label: &'static str,
    help: &'static str,
) -> SettingHint {
    SettingHint {
        plugin,
        key,
        label: Some(label),
        help,
        placeholder: "",
        secret: false,
        hidden: false,
    }
}

const fn secret(hint: SettingHint) -> SettingHint {
    SettingHint {
        secret: true,
        ..hint
    }
}

const fn with_placeholder(hint: SettingHint, placeholder: &'static str) -> SettingHint {
    SettingHint {
        placeholder,
        ..hint
    }
}

const fn hidden(plugin: &'static str, key: &'static str) -> SettingHint {
    SettingHint {
        plugin,
        key,
        label: None,
        help: "",
        placeholder: "",
        secret: false,
        hidden: true,
    }
}

/// Reviewed settings, in the order the form shows them.
const HINTS: &[SettingHint] = &[
    // HomeMedia 10: reads these on every call (getBaseUrl, getUsername, ...).
    with_placeholder(
        shown(
            "HomeMedia",
            "url",
            "Server address",
            "The address you open HomeMedia at, with http:// or https:// and the port.",
        ),
        "https://homemedia.example.com:8096",
    ),
    shown(
        "HomeMedia",
        "username",
        "User name",
        "Leave empty when you use an API key.",
    ),
    secret(shown("HomeMedia", "password", "Password", "")),
    secret(shown(
        "HomeMedia",
        "apiKey",
        "API key",
        "Instead of a user name and password: HomeMedia Dashboard > API Keys.",
    )),
    // Made by the plugin itself the first time it runs.
    hidden("HomeMedia", "deviceId"),
    // AddonHubA 18: `addonhub_addon`, then `addonhub_addon2` ... (more than one needs a list editor).
    with_placeholder(
        shown(
            "AddonHubA",
            "addonhub_addon",
            "Addon address",
            "The address of a AddonHub addon's manifest.json.",
        ),
        "https://addon.example.com/manifest.json",
    ),
];

/// The reviewed hint for `key` of `plugin`, if a person wrote one.
pub(crate) fn hint_for(plugin: &str, key: &str) -> Option<&'static SettingHint> {
    HINTS
        .iter()
        .find(|hint| hint.plugin == plugin && hint.key == key)
}

/// Where a reviewed setting goes in the form; `None` for settings without a hint.
pub(crate) fn hint_order(plugin: &str, key: &str) -> Option<usize> {
    HINTS
        .iter()
        .filter(|hint| hint.plugin == plugin)
        .position(|hint| hint.key == key)
}

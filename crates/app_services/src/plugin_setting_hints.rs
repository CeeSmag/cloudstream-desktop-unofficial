//! Reviewed labels and help for plugin settings whose key names say too little. A person read
//! each plugin's code (docs/PLUGIN_SETTINGS.md, "What the plugins actually do"); a plugin without
//! an entry still gets a form from the generic rules in `plugin_settings`.
//!
//! Entries recognise a plugin and its setting by fingerprint ([`content_policy::fingerprint`] of
//! the plugin's internal name, and of the name and the key), never by name (RULES.md, "No plugin
//! or repository names"). The names are kept on the reviewer's PC in the gitignored `local_data/`.

use content_policy::fingerprint;

/// What a person decided about one setting of one plugin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SettingHint {
    /// `fingerprint(&[internal name])` of the plugin.
    pub(crate) plugin: u64,
    /// `fingerprint(&[internal name, key])` of the setting it reads.
    pub(crate) setting: u64,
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

const fn shown(plugin: u64, setting: u64, label: &'static str, help: &'static str) -> SettingHint {
    SettingHint {
        plugin,
        setting,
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

const fn hidden(plugin: u64, setting: u64) -> SettingHint {
    SettingHint {
        plugin,
        setting,
        label: None,
        help: "",
        placeholder: "",
        secret: false,
        hidden: true,
    }
}

/// A media-server plugin (version 10): it reads these on every call.
const MEDIA_SERVER: u64 = 0xdbb3_7f76_351b_120c;
/// An addon plugin (version 18): its first addon address (more than one needs a list editor).
const ADDON: u64 = 0x35b9_fcf0_ac5f_c4f0;

/// Reviewed settings, in the order the form shows them.
const HINTS: &[SettingHint] = &[
    with_placeholder(
        shown(
            MEDIA_SERVER,
            0x3ef7_96cd_1c67_afdb,
            "Server address",
            "The address you open your media server at, with http:// or https:// and the port.",
        ),
        "https://media.example.com:8096",
    ),
    shown(
        MEDIA_SERVER,
        0x4bc3_f7b7_4c44_f236,
        "User name",
        "Leave empty when you use an API key.",
    ),
    secret(shown(MEDIA_SERVER, 0x52d7_3a3a_fe79_2f1f, "Password", "")),
    secret(shown(
        MEDIA_SERVER,
        0x6c45_4ced_8a43_0ead,
        "API key",
        "Instead of a user name and password: the server's Dashboard > API Keys.",
    )),
    // Made by the plugin itself the first time it runs.
    hidden(MEDIA_SERVER, 0xb4e8_04ae_3315_16d9),
    with_placeholder(
        shown(
            ADDON,
            0xa79f_43ee_860f_35da,
            "Addon address",
            "The address of an addon's manifest.json.",
        ),
        "https://addon.example.com/manifest.json",
    ),
];

/// The same entries for made-up plugins, so tests check the rules without real names:
/// `HomeMedia` (url, username, password, apiKey, deviceId) and `AddonHubA` (addon_url).
#[cfg(test)]
const SAMPLE_HINTS: &[SettingHint] = &[
    with_placeholder(
        shown(
            0x8ac2_0ed7_d0ca_c12e,
            0xece0_048f_1a12_a205,
            "Server address",
            "The address you open your media server at, with http:// or https:// and the port.",
        ),
        "https://media.example.com:8096",
    ),
    shown(
        0x8ac2_0ed7_d0ca_c12e,
        0x132e_09a8_6096_8a2c,
        "User name",
        "Leave empty when you use an API key.",
    ),
    secret(shown(
        0x8ac2_0ed7_d0ca_c12e,
        0x3423_d49b_adf4_c23d,
        "Password",
        "",
    )),
    secret(shown(
        0x8ac2_0ed7_d0ca_c12e,
        0x9571_1d4f_416a_72c3,
        "API key",
        "Instead of a user name and password: the server's Dashboard > API Keys.",
    )),
    hidden(0x8ac2_0ed7_d0ca_c12e, 0x7181_f59b_35b1_d93b),
    with_placeholder(
        shown(
            0x53f6_5bf8_a1db_a4bf,
            0x2b2b_780b_ceac_a16d,
            "Addon address",
            "The address of an addon's manifest.json.",
        ),
        "https://addon.example.com/manifest.json",
    ),
];

#[cfg(not(test))]
fn all_hints() -> impl Iterator<Item = &'static SettingHint> {
    HINTS.iter()
}

#[cfg(test)]
fn all_hints() -> impl Iterator<Item = &'static SettingHint> {
    HINTS.iter().chain(SAMPLE_HINTS)
}

/// The reviewed hint for `key` of `plugin`, if a person wrote one.
pub(crate) fn hint_for(plugin: &str, key: &str) -> Option<&'static SettingHint> {
    let setting = fingerprint(&[plugin, key]);
    all_hints().find(|hint| hint.setting == setting)
}

/// Where a reviewed setting goes in the form; `None` for settings without a hint.
pub(crate) fn hint_order(plugin: &str, key: &str) -> Option<usize> {
    let (plugin, setting) = (fingerprint(&[plugin]), fingerprint(&[plugin, key]));
    all_hints()
        .filter(|hint| hint.plugin == plugin)
        .position(|hint| hint.setting == setting)
}

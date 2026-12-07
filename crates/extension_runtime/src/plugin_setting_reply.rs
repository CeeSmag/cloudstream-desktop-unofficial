//! The sidecar's `plugin_settings` reply: values come as JSON of their kind (`true`, `12`,
//! `["a","b"]`) and are handed to the app as text.

use core_model::{PluginSetting, PluginSettingKind};
use serde::Deserialize;
use serde_json::Value;

/// One entry of the reply as the sidecar writes it.
#[derive(Debug, Deserialize)]
pub(crate) struct WirePluginSetting {
    file: String,
    key: String,
    kind: String,
    #[serde(default)]
    value: Value,
    #[serde(default)]
    default: Value,
    #[serde(default)]
    seen: bool,
}

/// Reply of `plugin_settings`.
pub(crate) type PluginSettingsReply = Vec<WirePluginSetting>;

/// The settings the app can show; entries of a kind it does not know are left out.
pub(crate) fn into_settings(reply: PluginSettingsReply) -> Vec<PluginSetting> {
    reply.into_iter().filter_map(into_setting).collect()
}

fn into_setting(wire: WirePluginSetting) -> Option<PluginSetting> {
    let Some(kind) = kind_of(&wire.kind) else {
        tracing::warn!(
            file = %wire.file,
            key = %wire.key,
            kind = %wire.kind,
            "skipping plugin setting with unknown kind"
        );
        return None;
    };
    Some(PluginSetting {
        file: wire.file,
        key: wire.key,
        kind,
        value: as_text(&wire.value),
        default: as_text(&wire.default),
        seen: wire.seen,
    })
}

fn kind_of(name: &str) -> Option<PluginSettingKind> {
    Some(match name {
        "text" => PluginSettingKind::Text,
        "bool" => PluginSettingKind::Bool,
        "int" => PluginSettingKind::Int,
        "long" => PluginSettingKind::Long,
        "float" => PluginSettingKind::Float,
        "text_set" => PluginSettingKind::TextSet,
        _ => return None,
    })
}

/// A JSON value as the form shows it: sets one entry per line.
fn as_text(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::String(text) => Some(text.clone()),
        Value::Bool(flag) => Some(flag.to_string()),
        Value::Number(number) => Some(number.to_string()),
        Value::Array(items) => Some(
            items
                .iter()
                .map(|item| {
                    item.as_str()
                        .map_or_else(|| item.to_string(), str::to_owned)
                })
                .collect::<Vec<_>>()
                .join("\n"),
        ),
        Value::Object(_) => Some(value.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn read(reply: Value) -> Vec<PluginSetting> {
        let wire: PluginSettingsReply = serde_json::from_value(reply).unwrap_or_default();
        into_settings(wire)
    }

    #[test]
    fn values_of_every_kind_become_text() {
        let settings = read(json!([
            {"file": "J_", "key": "url", "kind": "text", "value": "https://a.test", "default": "", "seen": true},
            {"file": "J_", "key": "on", "kind": "bool", "value": false, "default": true},
            {"file": "J_", "key": "n", "kind": "int", "value": 12, "default": null},
            {"file": "J_", "key": "set", "kind": "text_set", "value": ["a", "b"]},
        ]));
        let values: Vec<_> = settings.iter().map(|s| s.value.as_deref()).collect();
        assert_eq!(
            values,
            [
                Some("https://a.test"),
                Some("false"),
                Some("12"),
                Some("a\nb")
            ]
        );
        assert_eq!(
            settings.first().and_then(|s| s.default.as_deref()),
            Some("")
        );
        assert_eq!(settings.get(2).and_then(|s| s.default.clone()), None);
        assert!(settings.first().is_some_and(|s| s.seen));
        assert_eq!(
            settings.get(1).map(|s| s.kind),
            Some(PluginSettingKind::Bool)
        );
    }

    #[test]
    fn unknown_kinds_are_left_out_and_missing_fields_default() {
        let settings = read(json!([
            {"file": "J_", "key": "odd", "kind": "blob"},
            {"file": "J_", "key": "url", "kind": "text"},
        ]));
        assert_eq!(settings.len(), 1);
        assert_eq!(settings.first().map(|s| s.value.clone()), Some(None));
    }
}

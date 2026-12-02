//! The plugin settings form: which of a plugin's preferences the viewer sees, how they are named,
//! and what a save changes (see `docs/PLUGIN_SETTINGS.md`). Pure rules, no I/O.

use std::collections::HashMap;

use core_model::{PluginSetting, PluginSettingChange, PluginSettingKind};

use crate::plugin_setting_hints::{hint_for, hint_order, SettingHint};

/// How a field is edited.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldInput {
    /// One line of text.
    Text,
    /// One line of text, masked (passwords, API keys).
    Secret,
    /// An on/off switch.
    Switch,
    /// A whole number or a decimal, typed as text and checked on save.
    Number,
    /// Several entries, typed as one line separated by commas.
    List,
}

/// One field of the form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingField {
    /// [`PluginSetting::file`].
    pub file: String,
    /// [`PluginSetting::key`].
    pub key: String,
    /// The kind the plugin reads.
    pub kind: PluginSettingKind,
    /// How it is edited.
    pub input: FieldInput,
    /// "Server address".
    pub label: String,
    /// One line under the field (what it is for, or the plugin's default).
    pub help: String,
    /// Shown in an empty text field.
    pub placeholder: String,
    /// What the editor starts with: the stored value (text kinds; empty while the default
    /// applies), or the value in effect (`true`/`false` for a switch).
    pub value: String,
    /// The stored value, to tell what a save changes.
    pub stored: Option<String>,
}

/// The fields of one plugin's form.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SettingsForm {
    /// The fields, reviewed ones first in their reviewed order.
    pub fields: Vec<SettingField>,
    /// How many preferences were left out as the plugin's own state (cookies, tokens, caches).
    pub hidden: usize,
}

/// A value the viewer typed that the plugin cannot read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{label}: {reason}")]
pub struct FieldError {
    /// The field's label.
    pub label: String,
    /// What is wrong ("type a whole number").
    pub reason: String,
}

/// Parts of a key that mark state the plugin keeps for itself, not something to set.
const HIDDEN_PARTS: &[&str] = &[
    "cookie",
    "token",
    "csrf",
    "clearance",
    "session",
    "useragent",
    "user_agent",
    "deviceid",
    "device_id",
    "install_id",
    "installid",
    "private_key",
    "key_id",
    "keystore",
    "webview",
    "cache",
    "history",
    "stats",
    "timestamp",
    "domains_json",
    "_domains",
    "last_",
    "_seen",
    "_order",
    "_index",
    "__",
];

/// Parts of a key that mark a secret.
const SECRET_PARTS: &[&str] = &[
    "password", "passwd", "secret", "apikey", "api_key", "api-key",
];

/// The form for `plugin` (its internal name) from what its runtime listed.
#[must_use]
pub fn settings_form(plugin: &str, settings: &[PluginSetting]) -> SettingsForm {
    let mut form = SettingsForm::default();
    for setting in deduplicate_settings(settings) {
        let hint = hint_for(plugin, &setting.key);
        let hidden = hint.map_or_else(|| is_hidden_key(&setting.key), |hint| hint.hidden);
        if hidden {
            form.hidden += 1;
        } else {
            form.fields.push(field(setting, hint));
        }
    }
    form.fields
        .sort_by_key(|field| hint_order(plugin, &field.key).unwrap_or(usize::MAX));
    form
}

fn deduplicate_settings(settings: &[PluginSetting]) -> Vec<&PluginSetting> {
    let mut kept: Vec<&PluginSetting> = Vec::with_capacity(settings.len());
    let mut index_by_key: HashMap<String, usize> = HashMap::with_capacity(settings.len());
    for setting in settings {
        let norm_key = setting.key.to_ascii_lowercase();
        if let Some(&idx) = index_by_key.get(&norm_key) {
            if let Some(existing) = kept.get_mut(idx) {
                if is_better_setting(setting, existing) {
                    *existing = setting;
                }
            }
        } else {
            index_by_key.insert(norm_key, kept.len());
            kept.push(setting);
        }
    }
    kept
}

fn is_better_setting(candidate: &PluginSetting, existing: &PluginSetting) -> bool {
    (candidate.seen, candidate.value.is_some()) > (existing.seen, existing.value.is_some())
}

/// Whether a key is state the plugin keeps for itself (hidden from the form).
#[must_use]
pub fn is_hidden_key(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    lower.starts_with('_')
        || HIDDEN_PARTS.iter().any(|part| lower.contains(part))
        || has_version_suffix(&lower)
}

/// `cached_amount_v3`: a value the plugin versions for itself.
fn has_version_suffix(lower: &str) -> bool {
    lower
        .rsplit_once("_v")
        .is_some_and(|(_, digits)| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
}

/// Whether a key holds a secret (shown masked, its default never shown).
#[must_use]
pub fn is_secret_key(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    SECRET_PARTS.iter().any(|part| lower.contains(part))
}

fn field(setting: &PluginSetting, hint: Option<&SettingHint>) -> SettingField {
    let secret = hint.map_or_else(|| is_secret_key(&setting.key), |hint| hint.secret);
    let input = input_for(setting.kind, secret);
    let label = hint
        .and_then(|hint| hint.label)
        .map_or_else(|| label_from_key(&setting.key), str::to_owned);
    SettingField {
        file: setting.file.clone(),
        key: setting.key.clone(),
        kind: setting.kind,
        input,
        label,
        help: help_for(setting, hint, secret),
        placeholder: hint.map_or("", |hint| hint.placeholder).to_owned(),
        value: start_value(setting, input),
        stored: setting.value.clone(),
    }
}

fn input_for(kind: PluginSettingKind, secret: bool) -> FieldInput {
    match kind {
        PluginSettingKind::Text if secret => FieldInput::Secret,
        PluginSettingKind::Text => FieldInput::Text,
        PluginSettingKind::Bool => FieldInput::Switch,
        PluginSettingKind::Int | PluginSettingKind::Long | PluginSettingKind::Float => {
            FieldInput::Number
        }
        PluginSettingKind::TextSet => FieldInput::List,
    }
}

fn help_for(setting: &PluginSetting, hint: Option<&SettingHint>, secret: bool) -> String {
    if let Some(help) = hint.map(|hint| hint.help).filter(|help| !help.is_empty()) {
        return help.to_owned();
    }
    match setting.default.as_deref() {
        Some(default)
            if !secret && !default.is_empty() && setting.kind != PluginSettingKind::Bool =>
        {
            format!("Default: {}", default.replace('\n', ", "))
        }
        _ => String::new(),
    }
}

fn start_value(setting: &PluginSetting, input: FieldInput) -> String {
    match input {
        FieldInput::Switch => {
            let effective = setting.value.as_deref().or(setting.default.as_deref());
            (effective == Some("true")).to_string()
        }
        FieldInput::List => setting.value.as_deref().unwrap_or("").replace('\n', ", "),
        _ => setting.value.clone().unwrap_or_default(),
    }
}

/// "apiKey" -> "API key", "media_addon" -> "Media addon", "SITE_USER_HASH" -> "Site user hash".
#[must_use]
pub fn label_from_key(key: &str) -> String {
    let words = split_words(key);
    let mut label = String::new();
    for (index, word) in words.iter().enumerate() {
        if index > 0 {
            label.push(' ');
        }
        label.push_str(&styled_word(word, index == 0));
    }
    if label.is_empty() {
        key.to_owned()
    } else {
        label
    }
}

fn split_words(key: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut previous_lower = false;
    for ch in key.chars() {
        if ch == '_' || ch == '-' || ch == ' ' || ch == '.' {
            push_word(&mut words, &mut current);
            previous_lower = false;
            continue;
        }
        if ch.is_uppercase() && previous_lower {
            push_word(&mut words, &mut current);
        }
        previous_lower = ch.is_lowercase() || ch.is_ascii_digit();
        current.push(ch);
    }
    push_word(&mut words, &mut current);
    words
}

fn push_word(words: &mut Vec<String>, current: &mut String) {
    if !current.is_empty() {
        words.push(current.to_lowercase());
        current.clear();
    }
}

fn styled_word(word: &str, first: bool) -> String {
    const ACRONYMS: &[&str] = &[
        "api", "url", "id", "tmdb", "imdb", "ip", "tv", "iptv", "m3u", "dns",
    ];
    if ACRONYMS.contains(&word) {
        return word.to_uppercase();
    }
    let mut chars = word.chars();
    match chars.next() {
        Some(head) if first => head.to_uppercase().chain(chars).collect(),
        _ => word.to_owned(),
    }
}

/// What a save changes: one entry per field whose value the viewer changed, in field order.
/// An emptied text or number field goes back to the plugin's default.
///
/// # Errors
/// [`FieldError`] when a number field holds something that is not a number of its kind.
pub fn form_changes(
    fields: &[SettingField],
    edited: &[String],
) -> Result<Vec<PluginSettingChange>, FieldError> {
    let mut changes = Vec::new();
    for (field, typed) in fields.iter().zip(edited) {
        if let Some(value) = changed_value(field, typed)? {
            changes.push(PluginSettingChange {
                file: field.file.clone(),
                key: field.key.clone(),
                value,
            });
        }
    }
    Ok(changes)
}

/// `Some(new value)` when the field changed (`Some(None)`: back to the default).
fn changed_value(field: &SettingField, typed: &str) -> Result<Option<Option<String>>, FieldError> {
    let wanted = match field.input {
        FieldInput::Switch => {
            return Ok((typed != field.value).then(|| Some(typed.to_owned())));
        }
        FieldInput::Text | FieldInput::Secret => typed.to_owned(),
        FieldInput::Number => checked_number(field, typed.trim())?,
        FieldInput::List => list_entries(typed),
    };
    let wanted = (!wanted.is_empty()).then_some(wanted);
    Ok((wanted != field.stored).then_some(wanted))
}

fn checked_number(field: &SettingField, typed: &str) -> Result<String, FieldError> {
    if typed.is_empty() {
        return Ok(String::new());
    }
    let fits = match field.kind {
        PluginSettingKind::Int => typed.parse::<i32>().is_ok(),
        PluginSettingKind::Long => typed.parse::<i64>().is_ok(),
        _ => typed.parse::<f32>().is_ok_and(f32::is_finite),
    };
    if fits {
        Ok(typed.to_owned())
    } else {
        let reason = if field.kind == PluginSettingKind::Float {
            "type a number"
        } else {
            "type a whole number"
        };
        Err(FieldError {
            label: field.label.clone(),
            reason: reason.to_owned(),
        })
    }
}

fn list_entries(typed: &str) -> String {
    typed
        .split([',', '\n'])
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
#[path = "plugin_settings_tests.rs"]
mod tests;

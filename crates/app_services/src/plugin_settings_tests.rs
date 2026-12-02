use core_model::{PluginSetting, PluginSettingChange, PluginSettingKind};

use super::*;

fn setting(
    key: &str,
    kind: PluginSettingKind,
    value: Option<&str>,
    default: Option<&str>,
) -> PluginSetting {
    PluginSetting {
        file: "P_".into(),
        key: key.into(),
        kind,
        value: value.map(str::to_owned),
        default: default.map(str::to_owned),
        seen: false,
    }
}

fn text(key: &str, value: Option<&str>) -> PluginSetting {
    setting(key, PluginSettingKind::Text, value, Some(""))
}

/// What HomeMedia 10's code lists, in the order the scan finds it.
fn homemedia() -> Vec<PluginSetting> {
    vec![
        text("apiKey", None),
        text("url", None),
        text("deviceId", Some("generated")),
        text("password", None),
        text("username", None),
    ]
}

#[test]
fn labels_come_from_the_key() {
    assert_eq!(label_from_key("apiKey"), "API key");
    assert_eq!(label_from_key("media_addon"), "Media addon");
    assert_eq!(label_from_key("SITE_USER_HASH"), "Site user hash");
    assert_eq!(label_from_key("tmdb-api-key"), "TMDB API key");
    assert_eq!(label_from_key("url"), "URL");
    assert_eq!(label_from_key("___"), "___");
}

#[test]
fn the_plugins_own_state_is_hidden() {
    for key in [
        "auth_token",
        "cf_cookies",
        "CARTOONSITEA_CF_USER_AGENT",
        "deviceId",
        "ANIMESITED_PRIVATE_KEY",
        "cf_webview_enabled",
        "cached_api_base",
        "provider_stats_moviesitec",
        "example-a_donation_cached_amount_v3",
        "cf_timestamp",
        "example_domains_json",
        "mirror_domains",
        "_internal",
    ] {
        assert!(is_hidden_key(key), "{key} should be hidden");
    }
    for key in [
        "url",
        "username",
        "password",
        "apiKey",
        "addonhub_addon",
        "quality_v",
    ] {
        assert!(!is_hidden_key(key), "{key} should be shown");
    }
}

#[test]
fn secrets_are_masked_and_their_defaults_never_shown() {
    let form = settings_form(
        "Other",
        &[setting(
            "api_key",
            PluginSettingKind::Text,
            None,
            Some("demo"),
        )],
    );
    let field = &form.fields[0];
    assert_eq!(field.input, FieldInput::Secret);
    assert_eq!(field.help, "");
    assert!(is_secret_key("userPassword"));
    assert!(!is_secret_key("username"));
}

#[test]
fn homemedia_gets_its_reviewed_labels_in_order_and_no_device_id() {
    let form = settings_form("HomeMedia", &homemedia());
    let labels: Vec<&str> = form
        .fields
        .iter()
        .map(|field| field.label.as_str())
        .collect();
    assert_eq!(
        labels,
        ["Server address", "User name", "Password", "API key"]
    );
    assert_eq!(form.hidden, 1);
    let url = &form.fields[0];
    assert_eq!(url.input, FieldInput::Text);
    assert_eq!(url.placeholder, "https://media.example.com:8096");
    assert_eq!(form.fields[2].input, FieldInput::Secret);
    assert_eq!(form.fields[3].input, FieldInput::Secret);
}

#[test]
fn a_plugin_without_hints_gets_the_generic_form() {
    let form = settings_form(
        "Unknown",
        &[
            setting("limit", PluginSettingKind::Int, None, Some("7")),
            setting("enabled", PluginSettingKind::Bool, None, Some("true")),
            setting("hosts", PluginSettingKind::TextSet, Some("a\nb"), None),
        ],
    );
    let inputs: Vec<FieldInput> = form.fields.iter().map(|field| field.input).collect();
    assert_eq!(
        inputs,
        [FieldInput::Number, FieldInput::Switch, FieldInput::List]
    );
    assert_eq!(form.fields[0].help, "Default: 7");
    assert_eq!(
        form.fields[1].value, "true",
        "a switch starts at the default in effect"
    );
    assert_eq!(form.fields[1].help, "");
    assert_eq!(form.fields[2].value, "a, b");
}

#[test]
fn only_changed_fields_are_saved_and_an_emptied_field_goes_back_to_the_default() {
    let form = settings_form(
        "HomeMedia",
        &[
            text("url", Some("https://old.test")),
            text("username", None),
            text("password", Some("x")),
        ],
    );
    let edited = vec!["https://new.test".to_owned(), String::new(), String::new()];
    let changes = form_changes(&form.fields, &edited).expect("valid");
    assert_eq!(
        changes,
        vec![
            PluginSettingChange {
                file: "P_".into(),
                key: "url".into(),
                value: Some("https://new.test".into())
            },
            PluginSettingChange {
                file: "P_".into(),
                key: "password".into(),
                value: None
            },
        ]
    );
}

#[test]
fn nothing_changes_when_the_viewer_changed_nothing() {
    let form = settings_form("HomeMedia", &homemedia());
    let edited: Vec<String> = form
        .fields
        .iter()
        .map(|field| field.value.clone())
        .collect();
    assert_eq!(form_changes(&form.fields, &edited), Ok(Vec::new()));
}

#[test]
fn switches_save_when_flipped_from_the_value_in_effect() {
    let form = settings_form(
        "X",
        &[setting(
            "enabled",
            PluginSettingKind::Bool,
            None,
            Some("true"),
        )],
    );
    assert_eq!(
        form_changes(&form.fields, &["true".to_owned()]),
        Ok(Vec::new())
    );
    let changes = form_changes(&form.fields, &["false".to_owned()]).expect("valid");
    assert_eq!(changes[0].value.as_deref(), Some("false"));
}

#[test]
fn numbers_are_checked_and_lists_split_on_commas() {
    let form = settings_form(
        "X",
        &[
            setting("limit", PluginSettingKind::Int, None, None),
            setting("hosts", PluginSettingKind::TextSet, None, None),
        ],
    );
    let refused = form_changes(&form.fields, &["many".to_owned(), String::new()]);
    assert_eq!(
        refused,
        Err(FieldError {
            label: "Limit".into(),
            reason: "type a whole number".into()
        })
    );
    let changes =
        form_changes(&form.fields, &[" 12 ".to_owned(), "a, b ,,c".to_owned()]).expect("valid");
    assert_eq!(changes[0].value.as_deref(), Some("12"));
    assert_eq!(changes[1].value.as_deref(), Some("a\nb\nc"));
}

#[test]
fn a_float_must_be_finite() {
    let form = settings_form(
        "X",
        &[setting("speed", PluginSettingKind::Float, None, None)],
    );
    assert!(form_changes(&form.fields, &["inf".to_owned()]).is_err());
    assert!(form_changes(&form.fields, &["1.5".to_owned()]).is_ok());
}

#[test]
fn duplicate_keys_across_files_deduplicate_preferring_seen_and_stored() {
    let mut first = setting("concurrency", PluginSettingKind::Int, None, Some("4"));
    first.file = "First_".into();
    let mut second = setting("Concurrency", PluginSettingKind::Int, Some("8"), Some("4"));
    second.file = "Second_".into();
    second.seen = true;
    let form = settings_form("ExampleHub", &[first, second]);
    assert_eq!(form.fields.len(), 1);
    assert_eq!(form.fields[0].file, "Second_");
    assert_eq!(form.fields[0].value, "8");
}

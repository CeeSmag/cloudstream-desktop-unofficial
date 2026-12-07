//! Audits decoded `load` replies against the raw sidecar JSON so lenient drops never stay silent.
//!
//! `core_model::LoadDetails` intentionally drops malformed optional fields rather than failing the
//! whole title page. Comparing the raw JSON against the decoded struct here keeps `core_model`
//! zero-I/O while ensuring dropped episodes or optional metadata still appear as warnings in logs.

use core_model::LoadDetails;
use serde_json::{Map, Value};

/// Logs warnings whenever lenient deserialization dropped non-null episodes or optional fields.
pub(crate) fn audit_load_reply(provider: &str, raw: &Value, decoded: Option<&LoadDetails>) {
    let Some(details) = decoded else {
        return;
    };
    let Some(map) = raw.as_object() else {
        return;
    };
    let raw_episodes = count_raw_episodes(map.get("episodes"));
    if raw_episodes > details.episodes.len() {
        let dropped = raw_episodes - details.episodes.len();
        tracing::warn!(
            provider,
            raw = raw_episodes,
            decoded = details.episodes.len(),
            dropped,
            "load reply dropped malformed episodes during decode"
        );
    }
    let dropped_fields = dropped_optional_fields(map, details);
    if !dropped_fields.is_empty() {
        tracing::warn!(
            provider,
            fields = %dropped_fields.join(", "),
            "load reply dropped malformed optional fields during lenient decode"
        );
    }
}

fn count_raw_episodes(value: Option<&Value>) -> usize {
    match value {
        Some(Value::Array(items)) => items.iter().filter(|item| !item.is_null()).count(),
        Some(Value::Object(groups)) => groups
            .values()
            .filter_map(Value::as_array)
            .map(|items| items.iter().filter(|item| !item.is_null()).count())
            .sum(),
        _ => 0,
    }
}

fn dropped_optional_fields(map: &Map<String, Value>, details: &LoadDetails) -> Vec<&'static str> {
    let mut dropped = Vec::new();
    if is_unexpected_episodes_shape(map.get("episodes")) {
        dropped.push("episodes");
    }
    let list_checks = [
        ("seasonNames", details.season_names.len()),
        ("trailers", details.trailers.len()),
        ("recommendations", details.recommendations.len()),
        ("actors", details.actors.len()),
    ];
    for (name, decoded_len) in list_checks {
        if list_dropped(map.get(name), decoded_len) {
            dropped.push(name);
        }
    }
    if map_dropped(map.get("syncData"), details.sync_data.len()) {
        dropped.push("syncData");
    }
    let option_checks = [
        ("showStatus", details.show_status.is_some()),
        ("nextAiring", details.next_airing.is_some()),
        ("contentRating", details.content_rating.is_some()),
        ("logoUrl", details.logo_url.is_some()),
        ("posterHeaders", details.poster_headers.is_some()),
    ];
    for (name, decoded_present) in option_checks {
        if option_dropped(map.get(name), decoded_present) {
            dropped.push(name);
        }
    }
    if flag_dropped(map.get("comingSoon")) {
        dropped.push("comingSoon");
    }
    dropped
}

fn is_unexpected_episodes_shape(value: Option<&Value>) -> bool {
    matches!(
        value,
        Some(Value::Bool(_) | Value::Number(_) | Value::String(_))
    )
}

fn list_dropped(value: Option<&Value>, decoded_len: usize) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Array(items)) => {
            items.iter().filter(|item| !item.is_null()).count() > decoded_len
        }
        Some(_) => true,
    }
}

fn map_dropped(value: Option<&Value>, decoded_len: usize) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Object(entries)) => {
            entries.values().filter(|entry| !entry.is_null()).count() > decoded_len
        }
        Some(_) => true,
    }
}

fn option_dropped(value: Option<&Value>, decoded_present: bool) -> bool {
    matches!(value, Some(v) if !v.is_null()) && !decoded_present
}

fn flag_dropped(value: Option<&Value>) -> bool {
    matches!(value, Some(v) if !v.is_null() && !v.is_boolean())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn decode_and_audit(raw: Value) -> (Option<LoadDetails>, String) {
        let decoded: Option<LoadDetails> =
            serde_json::from_value(raw.clone()).expect("valid lenient LoadDetails");
        let ((), logged) = log_capture::captured(|| {
            audit_load_reply("SampleProvider", &raw, decoded.as_ref());
        });
        (decoded, logged.text)
    }

    #[test]
    fn clean_load_reply_emits_no_warnings() {
        let raw = json!({
            "name": "Example Show",
            "episodes": [{"data": "ep-1", "season": 1, "episode": 1}],
            "seasonNames": [{"season": 1, "name": "Season One"}],
            "syncData": {"imdb": "tt1234", "mal": null},
            "showStatus": "Ongoing",
            "comingSoon": false,
            "trailers": null
        });
        let (decoded, logged) = decode_and_audit(raw);
        assert!(decoded.is_some());
        assert!(logged.is_empty(), "expected no warnings, got: {logged}");
    }

    #[test]
    fn malformed_optional_fields_are_logged_as_warnings() {
        let raw = json!({
            "name": "Example Show",
            "showStatus": "UnknownStatusValue",
            "seasonNames": {"1": "WrongShape"},
            "nextAiring": {"unixTime": "not-a-number"},
            "recommendations": [{"name": "missing url"}, {"name": "Good", "url": "https://a.test"}],
            "comingSoon": "yes"
        });
        let (decoded, logged) = decode_and_audit(raw);
        assert_eq!(decoded.expect("decoded").recommendations.len(), 1);
        assert!(
            logged.contains("load reply dropped malformed optional fields"),
            "missing warning: {logged}"
        );
        for field in [
            "seasonNames",
            "recommendations",
            "showStatus",
            "nextAiring",
            "comingSoon",
        ] {
            assert!(logged.contains(field), "missing field {field} in: {logged}");
        }
    }

    #[test]
    fn dropped_sync_data_and_trailers_are_logged() {
        let raw = json!({
            "name": "Example Anime",
            "syncData": {"imdb": "tt1234", "badNum": 42},
            "trailers": [
                {"extractorUrl": "https://trailer.example.test/v1"},
                {"referer": "missing-url"}
            ]
        });
        let (decoded, logged) = decode_and_audit(raw);
        let details = decoded.expect("decoded");
        assert_eq!(details.sync_data.len(), 1);
        assert_eq!(details.trailers.len(), 1);
        assert!(logged.contains("syncData"), "missing syncData: {logged}");
        assert!(logged.contains("trailers"), "missing trailers: {logged}");
    }

    #[test]
    fn decode_reply_logs_warning_on_malformed_episodes() {
        let raw = json!({
            "name": "Example Anime",
            "episodes": ["not-an-episode-object"]
        });
        let (result, logged) = log_capture::captured(|| {
            crate::rpc_provider_gateway::decode_reply::<Option<LoadDetails>>(
                "load",
                "SampleProvider",
                raw,
            )
        });
        assert!(result.is_err());
        assert!(
            logged.text.contains("failed to decode extension reply"),
            "missing decode warning: {}",
            logged.text
        );
    }
}

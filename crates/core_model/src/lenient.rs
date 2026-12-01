//! Reading optional provider fields without letting one odd value fail a whole title.
//!
//! Providers are third-party code: a field may be `null`, missing, or of a shape a newer library
//! changed. For the extras of a title page (trailers, season names, scores…) the app would rather
//! show the title without that extra than show nothing, so these readers keep what reads and drop
//! the rest.

use serde::de::IgnoredAny;
use serde::{Deserialize, Deserializer};

/// One value as the app reads it, or anything else (ignored).
#[derive(Deserialize)]
#[serde(untagged)]
enum ValueOrOther<T> {
    Value(T),
    Other(IgnoredAny),
}

impl<T> ValueOrOther<T> {
    fn into_value(self) -> Option<T> {
        match self {
            Self::Value(value) => Some(value),
            Self::Other(_) => None,
        }
    }
}

/// `Some` when the field reads as `T`; `None` when it is missing, `null` or of another shape.
pub(crate) fn lenient_option<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    let raw = Option::<ValueOrOther<T>>::deserialize(deserializer)?;
    Ok(raw.and_then(ValueOrOther::into_value))
}

/// The entries of a list that read as `T`; a missing, `null` or non-list field is an empty list.
pub(crate) fn lenient_list<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    let raw = Option::<ValueOrOther<Vec<ValueOrOther<T>>>>::deserialize(deserializer)?;
    Ok(raw
        .and_then(ValueOrOther::into_value)
        .unwrap_or_default()
        .into_iter()
        .filter_map(ValueOrOther::into_value)
        .collect())
}

/// A flag that is `false` unless the field is literally `true`.
pub(crate) fn lenient_flag<'de, D: Deserializer<'de>>(deserializer: D) -> Result<bool, D::Error> {
    Ok(lenient_option::<D, bool>(deserializer)?.unwrap_or(false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Deserialize, Default)]
    struct Probe {
        #[serde(default, deserialize_with = "lenient_option")]
        number: Option<i32>,
        #[serde(default, deserialize_with = "lenient_list")]
        numbers: Vec<i32>,
        #[serde(default, deserialize_with = "lenient_flag")]
        flag: bool,
    }

    fn probe(json: &str) -> Probe {
        serde_json::from_str(json).expect("a probe always reads")
    }

    #[test]
    fn lenient_option_reads_a_value_and_drops_other_shapes() {
        assert_eq!(probe(r#"{"number":5}"#).number, Some(5));
        assert_eq!(probe(r#"{"number":null}"#).number, None);
        assert_eq!(probe(r#"{"number":"five"}"#).number, None);
        assert_eq!(probe("{}").number, None);
    }

    #[test]
    fn lenient_list_keeps_entries_that_read_and_drops_the_rest() {
        assert_eq!(probe(r#"{"numbers":[1,"x",3,null]}"#).numbers, [1, 3]);
        assert!(probe(r#"{"numbers":null}"#).numbers.is_empty());
        assert!(probe(r#"{"numbers":{"a":1}}"#).numbers.is_empty());
        assert!(probe("{}").numbers.is_empty());
    }

    #[test]
    fn lenient_flag_is_true_only_for_true() {
        assert!(probe(r#"{"flag":true}"#).flag);
        assert!(!probe(r#"{"flag":false}"#).flag);
        assert!(!probe(r#"{"flag":null}"#).flag);
        assert!(!probe(r#"{"flag":"yes"}"#).flag);
    }
}

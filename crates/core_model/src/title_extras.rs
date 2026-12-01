//! The extras of a title page a provider may send: trailers, the next airing, season names and
//! whether the show still runs. Shapes follow the CloudStream library's types of the same names.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

/// A trailer of a title, as the library's `TrailerData`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Trailer {
    /// The trailer's address: a hoster page to run through the extractors, or a stream when
    /// [`Trailer::is_raw`].
    pub extractor_url: String,
    /// Referer the host expects.
    #[serde(default)]
    pub referer: Option<String>,
    /// The address is a playable stream, not a page for the extractors.
    #[serde(default, rename = "raw")]
    pub is_raw: bool,
    /// Extra HTTP headers to open it.
    #[serde(default)]
    pub headers: HashMap<String, String>,
}

/// When the next episode airs, as the library's `NextAiring`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NextAiring {
    /// Number of the episode that airs.
    pub episode: i32,
    /// Air time, in seconds since the Unix epoch (UTC).
    #[serde(rename = "unixTime")]
    pub unix_time_secs: i64,
    /// Its season, when the provider says.
    #[serde(default)]
    pub season: Option<i32>,
}

/// The name a provider gives a season, as the library's `SeasonData`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeasonName {
    /// The season number its episodes carry.
    pub season: i32,
    /// Its name ("Specials", "The Final Season").
    #[serde(default)]
    pub name: Option<String>,
    /// The number to show instead of [`SeasonName::season`], when the provider numbers it
    /// differently.
    #[serde(default)]
    pub display_season: Option<i32>,
}

/// Whether a show still gets new episodes, as the library's `ShowStatus`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShowStatus {
    /// Finished.
    Completed,
    /// Still airing.
    Ongoing,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trailer_reads_the_library_shape() {
        let json = r#"{"extractorUrl":"https://t","referer":null,"raw":true,"headers":{"A":"b"}}"#;
        let trailer: Trailer = serde_json::from_str(json).expect("reads");
        assert!(trailer.is_raw);
        assert_eq!(trailer.referer, None);
        assert_eq!(trailer.headers.get("A").map(String::as_str), Some("b"));
    }

    #[test]
    fn next_airing_reads_seconds_and_an_optional_season() {
        let json = r#"{"episode":4,"unixTime":1767225600}"#;
        let airing: NextAiring = serde_json::from_str(json).expect("reads");
        assert_eq!(airing.unix_time_secs, 1_767_225_600);
        assert_eq!(airing.season, None);
    }

    #[test]
    fn season_name_reads_name_and_display_number() {
        let json = r#"{"season":0,"name":"Specials","displaySeason":null}"#;
        let name: SeasonName = serde_json::from_str(json).expect("reads");
        assert_eq!(name.name.as_deref(), Some("Specials"));
        assert_eq!(name.display_season, None);
    }

    #[test]
    fn show_status_reads_library_names_only() {
        let status: ShowStatus = serde_json::from_str(r#""Ongoing""#).expect("reads");
        assert_eq!(status, ShowStatus::Ongoing);
        assert!(serde_json::from_str::<ShowStatus>(r#""Airing""#).is_err());
    }
}

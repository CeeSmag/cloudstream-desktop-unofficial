//! Full details of a title, as a provider's `load` reply sends them.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Deserializer, Serialize};

use crate::cast_member::{cast_list, CastMember};
use crate::episode_info::EpisodeInfo;
use crate::episode_list::episodes_list_or_groups;
use crate::lenient::{lenient_flag, lenient_list, lenient_option};
use crate::search_result::SearchResult;
use crate::title_extras::{NextAiring, SeasonName, ShowStatus, Trailer};

/// The ids a provider reports for a title in other services, keyed by service. Values that are
/// not text are left out rather than failing the whole title.
fn text_map<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<BTreeMap<String, String>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Value {
        Text(String),
        Other(serde::de::IgnoredAny),
    }
    let raw = Option::<BTreeMap<String, Value>>::deserialize(deserializer)?;
    Ok(raw
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(key, value)| match value {
            Value::Text(text) => Some((key, text)),
            Value::Other(_) => None,
        })
        .collect())
}

/// Full details of a title (movie, series, ...) loaded from a provider.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoadDetails {
    /// Title.
    pub name: String,
    /// Provider URL of the title.
    #[serde(default)]
    pub url: String,
    /// Provider name.
    #[serde(default)]
    pub api_name: String,
    /// Content kind reported by the provider.
    #[serde(default, rename = "type")]
    pub media_type: Option<String>,
    /// Provider payload passed to link loading for movie-like titles.
    #[serde(default)]
    pub data_url: Option<String>,
    /// Poster image URL.
    #[serde(default)]
    pub poster_url: Option<String>,
    /// Release year.
    #[serde(default)]
    pub year: Option<i32>,
    /// Synopsis.
    #[serde(default)]
    pub plot: Option<String>,
    /// Genre tags.
    #[serde(default)]
    pub tags: Option<Vec<String>>,
    /// Episodes, for series-like titles, in the provider's order. Anime episodes of every language
    /// group are kept, each tagged with its [`DubStatus`](crate::DubStatus).
    #[serde(default, deserialize_with = "episodes_list_or_groups")]
    pub episodes: Vec<EpisodeInfo>,
    /// Wide background picture.
    #[serde(default)]
    pub background_poster_url: Option<String>,
    /// Rating from 0 to 10000 (7.5 out of 10 is 7500).
    #[serde(default)]
    pub rating: Option<i32>,
    /// Running time in minutes.
    #[serde(default)]
    pub duration: Option<i32>,
    /// The cast.
    #[serde(default, deserialize_with = "cast_list")]
    pub actors: Vec<CastMember>,
    /// Ids of the title in other services (IMDb, TMDb, MyAnimeList), as the provider sends them.
    #[serde(default, deserialize_with = "text_map")]
    pub sync_data: BTreeMap<String, String>,
    /// A JSON text identifying the title across providers, such as `{"id":"tt1","type":"movie"}`.
    #[serde(default)]
    pub unique_url: Option<String>,
    /// Trailers, in the provider's order.
    #[serde(default, deserialize_with = "lenient_list")]
    pub trailers: Vec<Trailer>,
    /// Titles the provider recommends with this one.
    #[serde(default, deserialize_with = "lenient_list")]
    pub recommendations: Vec<SearchResult>,
    /// Whether a show still gets new episodes, when the provider says.
    #[serde(default, deserialize_with = "lenient_option")]
    pub show_status: Option<ShowStatus>,
    /// When the next episode airs, when the provider says.
    #[serde(default, deserialize_with = "lenient_option")]
    pub next_airing: Option<NextAiring>,
    /// Names the provider gives its seasons.
    #[serde(default, deserialize_with = "lenient_list")]
    pub season_names: Vec<SeasonName>,
    /// The title is announced but cannot be played yet.
    #[serde(default, deserialize_with = "lenient_flag")]
    pub coming_soon: bool,
    /// Age rating label, as the provider writes it ("PG-13", "TV-MA").
    #[serde(default, deserialize_with = "lenient_option")]
    pub content_rating: Option<String>,
    /// The title's logo picture, shown instead of its name when it loads.
    #[serde(default, deserialize_with = "lenient_option")]
    pub logo_url: Option<String>,
    /// Extra HTTP headers needed to download the poster, background and logo.
    #[serde(default, deserialize_with = "lenient_option")]
    pub poster_headers: Option<HashMap<String, String>>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deserialize_movie_details_reads_data_url_and_tags() {
        let json = r#"{"name":"Apollo","url":"u","apiName":"Archive","type":"Movie",
            "dataUrl":"ID123","year":2019,"plot":"p","tags":["Space"],"score":null}"#;
        let details: LoadDetails = serde_json::from_str(json).expect("valid load JSON");
        assert_eq!(details.data_url.as_deref(), Some("ID123"));
        assert_eq!(details.tags, Some(vec!["Space".to_owned()]));
        assert!(details.episodes.is_empty());
    }

    #[test]
    fn a_series_with_grouped_episodes_nulls_and_nested_cast_is_read() {
        let json = r#"{"name":"Dead City","type":"TvSeries","rating":7000,
            "backgroundPosterUrl":"https://bg","duration":null,"recommendations":null,
            "episodes":{"Dubbed":[],"Subbed":[{"data":"d1","season":1,"episode":1},
                                              {"data":"d2","season":1,"episode":2}]},
            "actors":[{"actor":{"name":"Lauren Cohan","image":"https://p"},"role":null}]}"#;
        let details: LoadDetails = serde_json::from_str(json).expect("valid series JSON");
        assert_eq!(
            details.episodes.len(),
            2,
            "both Subbed episodes, no Dubbed ones"
        );
        assert!(details
            .episodes
            .iter()
            .all(|episode| episode.dub == crate::DubStatus::Subbed));
        assert_eq!(details.rating, Some(7000));
        assert_eq!(details.background_poster_url.as_deref(), Some("https://bg"));
        assert_eq!(details.actors[0].name, "Lauren Cohan");
        assert_eq!(details.actors[0].image.as_deref(), Some("https://p"));
    }

    #[test]
    fn the_ids_a_provider_reports_are_kept_and_odd_values_do_not_break_the_title() {
        let json = r#"{"name":"X","syncData":{"":"{\"Imdb\":\"tt18546730\"}","n":5,"z":null},
            "uniqueUrl":"{\"id\":\"tt18546730\",\"type\":\"series\"}"}"#;
        let details: LoadDetails = serde_json::from_str(json).expect("valid JSON");
        assert_eq!(details.sync_data.len(), 1);
        assert_eq!(details.sync_data[""], r#"{"Imdb":"tt18546730"}"#);
        assert!(details
            .unique_url
            .as_deref()
            .is_some_and(|u| u.contains("tt18546730")));
        let none: LoadDetails =
            serde_json::from_str(r#"{"name":"X","syncData":null}"#).expect("ok");
        assert!(none.sync_data.is_empty() && none.unique_url.is_none());
    }

    #[test]
    fn title_page_extras_are_read() {
        let json = r#"{"name":"X","comingSoon":true,"contentRating":"TV-14",
            "logoUrl":"https://logo","posterHeaders":{"Referer":"https://site/"},
            "showStatus":"Ongoing","nextAiring":{"episode":5,"unixTime":1767225600,"season":2},
            "seasonNames":[{"season":1,"name":"Arc One","displaySeason":null}],
            "trailers":[{"extractorUrl":"https://t","referer":null,"raw":false,"headers":{}}],
            "recommendations":[{"name":"Y","url":"https://y","apiName":"SampleCine"}]}"#;
        let details: LoadDetails = serde_json::from_str(json).expect("valid JSON");
        assert!(details.coming_soon);
        assert_eq!(details.content_rating.as_deref(), Some("TV-14"));
        assert_eq!(details.logo_url.as_deref(), Some("https://logo"));
        assert!(details
            .poster_headers
            .is_some_and(|h| h.contains_key("Referer")));
        assert_eq!(details.show_status, Some(ShowStatus::Ongoing));
        assert_eq!(details.next_airing.map(|n| n.episode), Some(5));
        assert_eq!(details.season_names[0].name.as_deref(), Some("Arc One"));
        assert_eq!(details.trailers[0].extractor_url, "https://t");
        assert_eq!(details.recommendations[0].name, "Y");
    }

    #[test]
    fn odd_title_page_extras_are_left_out_and_the_title_still_reads() {
        let json = r#"{"name":"X","comingSoon":null,"showStatus":"Paused",
            "nextAiring":{"unixTime":"soon"},"seasonNames":{"1":"One"},
            "trailers":[{"referer":"r"}],"recommendations":[{"name":"no url"},{"name":"Y","url":"u"}],
            "posterHeaders":["Referer"]}"#;
        let details: LoadDetails = serde_json::from_str(json).expect("valid JSON");
        assert!(!details.coming_soon);
        assert_eq!(details.show_status, None);
        assert_eq!(details.next_airing, None);
        assert!(details.season_names.is_empty() && details.trailers.is_empty());
        assert_eq!(details.recommendations.len(), 1);
        assert_eq!(details.poster_headers, None);
    }

    #[test]
    fn null_episodes_and_actors_mean_none() {
        let json = r#"{"name":"X","episodes":null,"actors":null}"#;
        let details: LoadDetails = serde_json::from_str(json).expect("valid JSON");
        assert!(details.episodes.is_empty() && details.actors.is_empty());
    }
}

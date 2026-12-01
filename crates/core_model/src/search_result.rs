use std::collections::HashMap;

use serde::de::IgnoredAny;
use serde::{Deserialize, Deserializer, Serialize};

use crate::dub_status::DubStatus;
use crate::lenient::lenient_list;

/// One entry returned by a provider search or listed on a provider home page.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResult {
    /// Display title shown in result lists.
    pub name: String,
    /// Provider-specific URL used to load the full details page.
    pub url: String,
    /// Name of the provider that produced this entry.
    #[serde(default)]
    pub api_name: String,
    /// Content kind reported by the provider (for example `Movie`, `TvSeries`).
    #[serde(default, rename = "type")]
    pub media_type: Option<String>,
    /// Poster image URL, if the provider has one.
    #[serde(default)]
    pub poster_url: Option<String>,
    /// Release year, if known.
    #[serde(default)]
    pub year: Option<i32>,
    /// Extra HTTP headers needed to download the poster.
    #[serde(default)]
    pub poster_headers: Option<HashMap<String, String>>,
    /// Language versions available for an anime result (`Subbed`, `Dubbed`).
    #[serde(default, deserialize_with = "dub_status_list")]
    pub dub_status: Vec<DubStatus>,
    /// Episode counts per language version when reported by the provider.
    #[serde(default, deserialize_with = "dub_episode_counts")]
    pub episodes: HashMap<DubStatus, i32>,
}

/// Reads `dubStatus` leniently, dropping unknown/null items and deduplicating in provider order.
fn dub_status_list<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<DubStatus>, D::Error> {
    let mut seen = Vec::new();
    for status in lenient_list::<D, DubStatus>(deserializer)? {
        if !seen.contains(&status) {
            seen.push(status);
        }
    }
    Ok(seen)
}

/// Reads `episodes` (`Map<DubStatus, Int>`) leniently, keeping only known keys with counts `> 0`.
fn dub_episode_counts<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<HashMap<DubStatus, i32>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Entry {
        Count(i32),
        Other(IgnoredAny),
    }
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum RawMap {
        Map(HashMap<String, Entry>),
        Other(IgnoredAny),
    }
    let Some(RawMap::Map(raw)) = Option::<RawMap>::deserialize(deserializer)? else {
        return Ok(HashMap::new());
    };
    Ok(raw
        .into_iter()
        .filter_map(|(key, entry)| match (DubStatus::parse_known(&key), entry) {
            (Some(status), Entry::Count(count)) if count > 0 => Some((status, count)),
            _ => None,
        })
        .collect())
}

/// One page of search results.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchPage {
    /// Results on this page.
    #[serde(default)]
    pub items: Vec<SearchResult>,
    /// Whether another page can be requested.
    #[serde(default)]
    pub has_next: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deserialize_search_page_from_sidecar_reply_keeps_known_fields() {
        let json = r#"{"items":[{"name":"Apollo","url":"https://a.test/1","apiName":"Archive",
            "type":"Movie","posterUrl":"https://a.test/p.jpg","year":null,"id":null,"score":null}],
            "hasNext":true}"#;
        let page: SearchPage = serde_json::from_str(json).expect("valid sidecar JSON");
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].media_type.as_deref(), Some("Movie"));
        assert!(page.has_next);
    }

    #[test]
    fn deserialize_search_page_tolerates_missing_optional_fields() {
        let page: SearchPage = serde_json::from_str(r#"{"items":[{"name":"x","url":"u"}]}"#)
            .expect("optional fields may be absent");
        assert_eq!(page.items[0].api_name, "");
        assert!(!page.has_next);
        assert!(page.items[0].dub_status.is_empty());
        assert!(page.items[0].episodes.is_empty());
    }

    #[test]
    fn deserialize_anime_search_result_reads_dub_status_and_episode_counts() {
        let json = r#"{"items":[{"name":"Saga","url":"https://a.test/1","apiName":"SampleCine",
            "type":"Anime","dubStatus":["Subbed","Dubbed","Subbed"],
            "episodes":{"Subbed":12,"Dubbed":8}}],"hasNext":true}"#;
        let page: SearchPage = serde_json::from_str(json).expect("valid anime search JSON");
        assert_eq!(
            page.items[0].dub_status,
            vec![DubStatus::Subbed, DubStatus::Dubbed]
        );
        assert_eq!(page.items[0].episodes.get(&DubStatus::Subbed), Some(&12));
        assert_eq!(page.items[0].episodes.get(&DubStatus::Dubbed), Some(&8));
    }

    #[test]
    fn deserialize_anime_search_result_drops_odd_dub_and_episode_shapes() {
        let json = r#"{"items":[
            {"name":"A","url":"u1","dubStatus":["Dubbed","Unknown",null,42],
             "episodes":{"Dubbed":6,"Subbed":0,"None":-3,"Bogus":9,"Weird":"ten"}},
            {"name":"B","url":"u2","dubStatus":"Dubbed","episodes":[1,2,3]}
        ]}"#;
        let page: SearchPage = serde_json::from_str(json).expect("lenient read");
        assert_eq!(page.items[0].dub_status, vec![DubStatus::Dubbed]);
        assert_eq!(page.items[0].episodes.len(), 1);
        assert_eq!(page.items[0].episodes.get(&DubStatus::Dubbed), Some(&6));
        assert!(page.items[1].dub_status.is_empty());
        assert!(page.items[1].episodes.is_empty());
    }
}

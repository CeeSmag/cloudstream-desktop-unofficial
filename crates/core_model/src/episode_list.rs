//! Reading a title's episodes, plain or grouped by language.

use std::fmt;

use serde::de::{MapAccess, SeqAccess, Visitor};
use serde::Deserializer;

use crate::dub_status::DubStatus;
use crate::episode_info::EpisodeInfo;

/// Reads `episodes` in either shape a provider sends.
///
/// A series sends one list (`[...]`); an anime sends its episodes grouped by language
/// (`{"Subbed": [...], "Dubbed": [...]}`), and the groups usually point to different streams.
/// Every group is kept, in the provider's order, and each episode is tagged with its group's
/// [`DubStatus`] so the viewer can choose. `null` or a missing field is no episodes.
pub(crate) fn episodes_list_or_groups<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<EpisodeInfo>, D::Error> {
    deserializer.deserialize_any(EpisodesVisitor)
}

struct EpisodesVisitor;

impl<'de> Visitor<'de> for EpisodesVisitor {
    type Value = Vec<EpisodeInfo>;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a list of episodes or episode lists keyed by dub status")
    }

    fn visit_unit<E>(self) -> Result<Self::Value, E> {
        Ok(Vec::new())
    }

    fn visit_none<E>(self) -> Result<Self::Value, E> {
        Ok(Vec::new())
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        let mut episodes = Vec::new();
        while let Some(episode) = seq.next_element::<EpisodeInfo>()? {
            episodes.push(episode);
        }
        Ok(episodes)
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut episodes = Vec::new();
        while let Some((key, group)) = map.next_entry::<String, Vec<EpisodeInfo>>()? {
            let dub = DubStatus::from_group_key(&key);
            episodes.extend(
                group
                    .into_iter()
                    .map(|episode| EpisodeInfo { dub, ..episode }),
            );
        }
        Ok(episodes)
    }
}

#[cfg(test)]
mod tests {
    use serde::Deserialize;

    use super::*;

    #[derive(Deserialize)]
    struct Probe {
        #[serde(default, deserialize_with = "episodes_list_or_groups")]
        episodes: Vec<EpisodeInfo>,
    }

    fn read(json: &str) -> Vec<EpisodeInfo> {
        serde_json::from_str::<Probe>(json).expect("reads").episodes
    }

    fn tags(episodes: &[EpisodeInfo]) -> Vec<(&str, DubStatus)> {
        episodes
            .iter()
            .map(|episode| (episode.data.as_str(), episode.dub))
            .collect()
    }

    #[test]
    fn episodes_grouped_keep_every_group_in_provider_order() {
        let episodes = read(
            r#"{"episodes":{"Subbed":[{"data":"s1"},{"data":"s2"}],"Dubbed":[{"data":"d1"}]}}"#,
        );
        assert_eq!(
            tags(&episodes),
            [
                ("s1", DubStatus::Subbed),
                ("s2", DubStatus::Subbed),
                ("d1", DubStatus::Dubbed)
            ]
        );
    }

    #[test]
    fn episodes_plain_list_has_no_dub_group() {
        let episodes = read(r#"{"episodes":[{"data":"e1"},{"data":"e2"}]}"#);
        assert_eq!(
            tags(&episodes),
            [("e1", DubStatus::None), ("e2", DubStatus::None)]
        );
    }

    #[test]
    fn episodes_null_missing_or_empty_groups_are_no_episodes() {
        assert!(read(r#"{"episodes":null}"#).is_empty());
        assert!(read("{}").is_empty());
        assert!(read(r#"{"episodes":{"Dubbed":[],"Subbed":[]}}"#).is_empty());
    }

    #[test]
    fn episodes_unknown_group_key_stays_playable_as_none() {
        let episodes = read(r#"{"episodes":{"Narrated":[{"data":"n1"}]}}"#);
        assert_eq!(tags(&episodes), [("n1", DubStatus::None)]);
    }

    #[test]
    fn episodes_group_tag_wins_over_a_written_dub_field() {
        let episodes = read(r#"{"episodes":{"Dubbed":[{"data":"d1","dub":"Subbed"}]}}"#);
        assert_eq!(tags(&episodes), [("d1", DubStatus::Dubbed)]);
    }
}

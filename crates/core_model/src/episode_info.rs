//! One episode of a series, as reported by a provider.

use serde::{Deserialize, Serialize};

use crate::dub_status::DubStatus;
use crate::lenient::lenient_option;
use crate::score::Score;

/// One episode of a series, as reported by a provider.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EpisodeInfo {
    /// Provider payload passed to link loading when this episode is played.
    #[serde(default)]
    pub data: String,
    /// Episode title.
    #[serde(default)]
    pub name: Option<String>,
    /// Season number.
    #[serde(default)]
    pub season: Option<i32>,
    /// Episode number within the season.
    #[serde(default)]
    pub episode: Option<i32>,
    /// Episode artwork.
    #[serde(default)]
    pub poster_url: Option<String>,
    /// Episode synopsis.
    #[serde(default)]
    pub description: Option<String>,
    /// The language group the provider listed it in; [`DubStatus::None`] for a plain list.
    #[serde(default)]
    pub dub: DubStatus,
    /// Air date, in milliseconds since the Unix epoch (UTC).
    #[serde(default, rename = "date", deserialize_with = "lenient_option")]
    pub date_ms: Option<i64>,
    /// The episode's own rating.
    #[serde(default, deserialize_with = "lenient_option")]
    pub score: Option<Score>,
    /// Running time in minutes. The library's comment says seconds, but the official app shows
    /// `runTime * 60` seconds and providers fill it in minutes, so the app reads minutes too.
    #[serde(default, rename = "runTime", deserialize_with = "lenient_option")]
    pub run_time_minutes: Option<i32>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn episode_reads_date_score_and_runtime() {
        let json = r#"{"data":"d","date":1687150800000,"score":{"data":800000000},"runTime":45}"#;
        let episode: EpisodeInfo = serde_json::from_str(json).expect("reads");
        assert_eq!(episode.date_ms, Some(1_687_150_800_000));
        assert_eq!(episode.run_time_minutes, Some(45));
        assert!(episode
            .score
            .is_some_and(|score| (score.out_of_ten() - 8.0).abs() < 1e-6));
        assert_eq!(episode.dub, DubStatus::None);
    }

    #[test]
    fn episode_odd_extras_are_left_out_not_failing() {
        let json = r#"{"data":"d","date":"yesterday","score":{"data":-4},"runTime":null}"#;
        let episode: EpisodeInfo = serde_json::from_str(json).expect("reads");
        assert_eq!(episode.date_ms, None);
        assert_eq!(episode.score, None);
        assert_eq!(episode.run_time_minutes, None);
    }
}

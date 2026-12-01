//! One episode of a series, as reported by a provider.

use serde::{Deserialize, Serialize};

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
}

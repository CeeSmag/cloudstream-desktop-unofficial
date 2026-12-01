//! Which language version of an anime an episode belongs to.

use serde::{Deserialize, Serialize};

/// The language version an episode list belongs to, as the CloudStream library's `DubStatus`.
///
/// Anime providers group their episodes by it (`{"Subbed": [...], "Dubbed": [...]}`); the groups
/// usually point to different streams, so the viewer picks one. Series that are not grouped have
/// [`DubStatus::None`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum DubStatus {
    /// Not grouped by language (a plain episode list).
    #[default]
    None,
    /// Original audio with subtitles.
    Subbed,
    /// Dubbed audio.
    Dubbed,
}

impl DubStatus {
    /// The status a provider's group key names (`"Dubbed"`, `"Subbed"`, `"None"`).
    ///
    /// A key the library does not have (a future version, a typo) is read as [`DubStatus::None`]:
    /// its episodes stay playable instead of being lost.
    ///
    /// ```
    /// use core_model::DubStatus;
    /// assert_eq!(DubStatus::from_group_key("Dubbed"), DubStatus::Dubbed);
    /// assert_eq!(DubStatus::from_group_key("Narrated"), DubStatus::None);
    /// ```
    pub fn from_group_key(key: &str) -> Self {
        Self::parse_known(key).unwrap_or(Self::None)
    }

    /// Parses an exact CloudStream `DubStatus` name (`"None"`, `"Subbed"`, `"Dubbed"`), returning
    /// `None` for any unknown string.
    pub fn parse_known(key: &str) -> Option<Self> {
        match key {
            "None" => Some(Self::None),
            "Subbed" => Some(Self::Subbed),
            "Dubbed" => Some(Self::Dubbed),
            _ => None,
        }
    }

    /// The name the library and the app's settings use for it.
    pub fn as_key(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Subbed => "Subbed",
            Self::Dubbed => "Dubbed",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_group_key_round_trips_every_known_status() {
        for status in [DubStatus::None, DubStatus::Subbed, DubStatus::Dubbed] {
            assert_eq!(DubStatus::from_group_key(status.as_key()), status);
        }
    }

    #[test]
    fn from_group_key_unknown_key_reads_as_none() {
        assert_eq!(DubStatus::from_group_key("dubbed"), DubStatus::None);
        assert_eq!(DubStatus::from_group_key(""), DubStatus::None);
    }
}

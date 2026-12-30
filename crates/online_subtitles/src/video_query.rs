//! What subtitles are looked for.

use std::fmt;

use crate::title_id::TitleId;

/// Whether a title is one film or has episodes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TitleKind {
    /// A film.
    Film,
    /// A series, anime included.
    Series,
}

/// Which part of a title is playing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Place {
    /// The film itself.
    Film,
    /// One episode of a series.
    Episode {
        /// The season, when the provider numbers them.
        season: Option<u32>,
        /// The episode within the season, or counted from the first one of all.
        episode: u32,
    },
}

impl Place {
    /// The kind of title this is a part of.
    pub fn kind(self) -> TitleKind {
        match self {
            Self::Film => TitleKind::Film,
            Self::Episode { .. } => TitleKind::Series,
        }
    }

    /// The same episode in the season the title's own name tells ("Sample Show Season 2"), for a
    /// provider that numbers every season's page from one or not at all.
    pub(crate) fn in_named_season(self, named: Option<u32>) -> Self {
        match (self, named) {
            (
                Self::Episode {
                    season: None | Some(1),
                    episode,
                },
                Some(named),
            ) => Self::Episode {
                season: Some(named),
                episode,
            },
            _ => self,
        }
    }

    /// The episode a page is about ("Sample Show S02E05") that a provider files as a film.
    pub(crate) fn or_named_episode(self, season: Option<u32>, episode: Option<u32>) -> Self {
        match (self, season, episode) {
            (Self::Film, Some(season), Some(episode)) => Self::Episode {
                season: Some(season),
                episode,
            },
            _ => self,
        }
    }

    /// The same episode whatever season it is said to be in.
    pub(crate) fn in_any_season(self) -> Self {
        match self {
            Self::Film => Self::Film,
            Self::Episode { episode, .. } => Self::Episode {
                season: None,
                episode,
            },
        }
    }

    /// The episode before this one, which a double episode may be filed under.
    pub(crate) fn before(self) -> Option<Self> {
        match self {
            Self::Episode { season, episode } if episode > 1 => Some(Self::Episode {
                season,
                episode: episode - 1,
            }),
            _ => None,
        }
    }
}

/// A film or episode to find subtitles for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoQuery {
    /// The title's ids, the one to ask by first in front.
    pub ids: Vec<TitleId>,
    /// The title's name as the provider writes it, for when no id is known.
    pub name: String,
    /// The year it came out.
    pub year: Option<i32>,
    /// The part that is playing.
    pub place: Place,
}

/// A language as its two-letter ISO 639-1 code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LanguageCode([u8; 2]);

impl LanguageCode {
    /// A code of exactly two letters, in lower case.
    pub fn new(code: &str) -> Option<Self> {
        match code.as_bytes() {
            [first, second] if first.is_ascii_lowercase() && second.is_ascii_lowercase() => {
                Some(Self([*first, *second]))
            }
            _ => None,
        }
    }

    pub(crate) fn text(&self) -> &str {
        std::str::from_utf8(&self.0).unwrap_or_default()
    }
}

impl fmt::Display for LanguageCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.text())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_code_only_two_small_letters_make_one() {
        assert_eq!(
            LanguageCode::new("ar").map(|c| c.to_string()),
            Some("ar".into())
        );
        for code in ["", "a", "ara", "AR", "a&", "عر", "a1"] {
            assert_eq!(LanguageCode::new(code), None, "{code}");
        }
    }

    #[test]
    fn place_named_season_only_replaces_a_missing_or_first_one() {
        let episode = |season| Place::Episode { season, episode: 5 };
        assert_eq!(episode(None).in_named_season(Some(2)), episode(Some(2)));
        assert_eq!(episode(Some(1)).in_named_season(Some(2)), episode(Some(2)));
        assert_eq!(episode(Some(3)).in_named_season(Some(2)), episode(Some(3)));
        assert_eq!(episode(None).in_named_season(None), episode(None));
        assert_eq!(Place::Film.in_named_season(Some(2)), Place::Film);
    }

    #[test]
    fn place_before_the_first_episode_there_is_none() {
        let episode = |episode| Place::Episode {
            season: Some(1),
            episode,
        };
        assert_eq!(episode(12).before(), Some(episode(11)));
        assert_eq!(episode(1).before(), None);
        assert_eq!(Place::Film.before(), None);
    }
}

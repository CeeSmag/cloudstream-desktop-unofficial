//! Whether a video is as long as the film or episode it is offered as.
//!
//! Sites sometimes serve another video in place of the title: a notice of a few seconds that tells
//! the viewer to download something, or one file with a whole season. The official app plays
//! whatever comes; here such a source is the last choice and never counts as watched (a deviation
//! the owner approved). Titles whose length says nothing are never judged: live channels, trailers,
//! and kinds that hold anything (`Others`, `NSFW`, `Video`, torrents).

use content_policy::MediaType;

const SECOND_MS: i64 = 1_000;
const MINUTE_MS: i64 = 60 * SECOND_MS;
const HOUR_MS: i64 = 60 * MINUTE_MS;

/// Without a known runtime, anything shorter than this is not a film or an episode.
const SHORTEST_MS: i64 = 90 * SECOND_MS;
/// Without a known runtime, one episode is never longer than this.
const LONGEST_EPISODE_MS: i64 = 4 * HOUR_MS;
/// A video under half of the runtime counts as too short only when at least this much is missing,
/// so that a rounded runtime of a very short film never condemns it.
const MISSING_AT_LEAST_MS: i64 = 5 * MINUTE_MS;
/// A video over three times the runtime counts as too long only with at least this much more.
const LONGER_BY_AT_LEAST_MS: i64 = HOUR_MS;
/// Runtimes providers give that can be true, in minutes. More is mostly a number of seconds: the
/// plugin library's documentation asks for seconds where the official app reads minutes.
const BELIEVABLE_MINUTES: std::ops::RangeInclusive<i32> = 1..=300;
/// A shorter runtime says nothing about a long file: some providers read "1 h 30 min" as 1.
const SHORTEST_RUNTIME_THAT_LIMITS_MS: i64 = 10 * MINUTE_MS;

/// The length a video should have.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExpectedLength {
    /// Nothing is known about it: every length is right.
    #[default]
    Any,
    /// A film, with its runtime in milliseconds when the provider gave one.
    Film {
        /// The film's runtime.
        runtime_ms: Option<i64>,
    },
    /// One episode, with its runtime in milliseconds when the provider gave one.
    Episode {
        /// The episode's own runtime. A series' runtime is not used: providers mean one episode,
        /// a season or the whole series by it.
        runtime_ms: Option<i64>,
    },
}

/// How a video's length is wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WrongLength {
    /// So short that it is another video, such as a notice of the site.
    TooShort,
    /// So long that it holds more than the title, such as a whole season.
    TooLong,
}

impl ExpectedLength {
    /// The length a title of the provider's kind `media_type` should have.
    pub fn of_title(media_type: &str, is_episode: bool, runtime_minutes: Option<i32>) -> Self {
        if !MediaType::from_label(media_type).is_some_and(has_usual_length) {
            return Self::Any;
        }
        let runtime_ms = runtime_minutes
            .filter(|minutes| BELIEVABLE_MINUTES.contains(minutes))
            .map(|minutes| i64::from(minutes) * MINUTE_MS);
        if is_episode {
            Self::Episode { runtime_ms }
        } else {
            Self::Film { runtime_ms }
        }
    }

    /// What is wrong with a video of `length_ms`; `None` when it fits or cannot be judged.
    pub fn judge(self, length_ms: i64) -> Option<WrongLength> {
        let (runtime, is_episode) = match self {
            Self::Any => return None,
            Self::Film { runtime_ms } => (runtime_ms, false),
            Self::Episode { runtime_ms } => (runtime_ms, true),
        };
        if length_ms <= 0 {
            return None;
        }
        if is_too_short(length_ms, runtime) {
            Some(WrongLength::TooShort)
        } else if is_too_long(length_ms, runtime, is_episode) {
            Some(WrongLength::TooLong)
        } else {
            None
        }
    }
}

/// Films and episodes, whose videos are never seconds long.
fn has_usual_length(kind: MediaType) -> bool {
    matches!(
        kind,
        MediaType::Movie
            | MediaType::AnimeMovie
            | MediaType::TvSeries
            | MediaType::Cartoon
            | MediaType::Anime
            | MediaType::Ova
            | MediaType::Documentary
            | MediaType::AsianDrama
    )
}

fn is_too_short(length_ms: i64, runtime: Option<i64>) -> bool {
    match runtime {
        Some(runtime) => {
            length_ms < runtime / 2 && runtime.saturating_sub(length_ms) >= MISSING_AT_LEAST_MS
        }
        None => length_ms < SHORTEST_MS,
    }
}

fn is_too_long(length_ms: i64, runtime: Option<i64>, is_episode: bool) -> bool {
    match runtime.filter(|runtime| *runtime >= SHORTEST_RUNTIME_THAT_LIMITS_MS) {
        Some(runtime) => {
            length_ms > runtime.saturating_mul(3)
                && length_ms.saturating_sub(runtime) >= LONGER_BY_AT_LEAST_MS
        }
        None => is_episode && length_ms > LONGEST_EPISODE_MS,
    }
}

#[cfg(test)]
#[path = "title_length_tests.rs"]
mod tests;

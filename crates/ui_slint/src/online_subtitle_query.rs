//! Turns what the app knows of the open video into a question for the online subtitle search.

use core_model::PlayableLink;
use online_subtitles::{LanguageCode, Place, PlayingVideo, TitleId, VideoQuery};
use player_api::Language;
use skip_times::ExternalIds;

/// Kinds of video whose name may be looked up without the viewer asking for it. What providers call
/// anything else is mostly not a film or series, and its name is nobody's business.
const FILMS_AND_SERIES: [&str; 10] = [
    "movie",
    "animemovie",
    "tvseries",
    "cartoon",
    "anime",
    "ova",
    "documentary",
    "asiandrama",
    "torrent",
    "",
];

/// The title and the part of it that plays.
#[derive(Debug, Clone, Default)]
pub(crate) struct OpenTitle<'a> {
    pub(crate) ids: Option<&'a ExternalIds>,
    pub(crate) name: &'a str,
    pub(crate) year: Option<i32>,
    /// The provider's kind of title ("Movie", "TvSeries").
    pub(crate) media_type: &'a str,
    /// How many episodes the title page lists; none for a film.
    pub(crate) episodes: usize,
    pub(crate) season: Option<i32>,
    pub(crate) episode: Option<i32>,
}

/// The question for `title`; `None` when nothing sensible can be asked: an episode without a number,
/// or a kind of video no subtitle site has and whose name should not leave the app.
pub(crate) fn query_for(title: &OpenTitle<'_>) -> Option<VideoQuery> {
    let kind = title.media_type.trim().to_ascii_lowercase();
    if kind == "nsfw" {
        return None;
    }
    Some(VideoQuery {
        ids: title.ids.map(title_ids).unwrap_or_default(),
        name: title.name.to_owned(),
        year: title.year.filter(|year| *year > 0),
        place: place_of(title, &kind)?,
    })
}

/// Whether `title` may be looked for although the viewer did not ask.
pub(crate) fn may_ask_unasked(title: &OpenTitle<'_>, query: &VideoQuery) -> bool {
    let kind = title.media_type.trim().to_ascii_lowercase();
    !query.ids.is_empty() || FILMS_AND_SERIES.contains(&kind.as_str())
}

/// A film listed as a single "episode" is still a film.
fn place_of(title: &OpenTitle<'_>, kind: &str) -> Option<Place> {
    let is_film = title.episodes == 0 || (kind.ends_with("movie") && title.episodes == 1);
    if is_film {
        return Some(Place::Film);
    }
    let number = |number: Option<i32>| number.and_then(|number| u32::try_from(number).ok());
    let episode = number(title.episode).filter(|episode| *episode > 0)?;
    Some(Place::Episode {
        season: number(title.season),
        episode,
    })
}

/// Anime is numbered the way providers number it only on MyAnimeList, so that id comes first.
fn title_ids(ids: &ExternalIds) -> Vec<TitleId> {
    let mal = ids.mal.as_deref().and_then(TitleId::mal);
    let imdb = ids.imdb.as_deref().and_then(TitleId::imdb);
    let tmdb = ids.tmdb.as_deref().and_then(TitleId::tmdb);
    mal.into_iter().chain(imdb).chain(tmdb).collect()
}

/// What is known of the playing source, to find the files made for it.
pub(crate) fn playing_video(link: Option<&PlayableLink>, duration_ms: i64) -> PlayingVideo {
    let length_s = u32::try_from(duration_ms / 1000).ok().filter(|s| *s > 0);
    let Some(link) = link else {
        return PlayingVideo::named(length_s, &[]);
    };
    let path = link.url.split(['?', '#']).next().unwrap_or_default();
    let file = path.rsplit('/').next().unwrap_or_default();
    // The only escapes that hide where a release name's words end.
    let file = file
        .replace("%20", " ")
        .replace("%5B", "[")
        .replace("%5D", "]");
    PlayingVideo::named(length_s, &[&link.name, &file])
}

/// The code the site knows `language` by.
pub(crate) fn language_code(language: &Language) -> Option<LanguageCode> {
    let mut codes = language.codes.iter().rev();
    codes.find_map(|code| LanguageCode::new(code))
}

#[cfg(test)]
#[path = "online_subtitle_query_tests.rs"]
mod tests;

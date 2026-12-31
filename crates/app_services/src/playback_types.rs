use std::collections::HashMap;

use core_model::{AudioTrackFile, PlayableLink, SubtitleTrack};
use player_api::{AudioSource, PlaybackRequest, Seeking, StreamKind, SubtitleSource};

use crate::clear_key::{normalize_clear_key, normalize_pipe_link};
use crate::title_length::ExpectedLength;

/// The next episode to advance to when current episode finishes.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NextEpisode {
    /// Payload identifying the next episode.
    pub media_key: String,
    /// Season number, if known.
    pub season: Option<i32>,
    /// Episode number, if known.
    pub episode: Option<i32>,
}

/// A stream to play, with the subtitles to offer and where to begin.
#[derive(Debug, Clone, Copy)]
pub struct StreamSelection<'a> {
    /// The stream.
    pub link: &'a PlayableLink,
    /// External subtitles the provider offered.
    pub subtitles: &'a [SubtitleTrack],
    /// Where to begin, in milliseconds.
    pub start_position_ms: i64,
    /// How far the player may jump in it (only within what is downloaded for a stream whose host
    /// sends it only from its start).
    pub seeking: Seeking,
    /// How long the title is: a video that is far too short for it does not count as watched.
    pub expected_length: ExpectedLength,
    /// It is the stream that just broke off, opened once more: what the viewer chose for it stays.
    pub is_reopened: bool,
}

/// What is being watched; carried into saved progress.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PlaybackItem {
    /// Provider the item belongs to.
    pub provider: String,
    /// Payload identifying the item (movie data or episode data).
    pub media_key: String,
    /// Title shown in "continue watching".
    pub title: String,
    /// Provider URL of the parent title.
    pub detail_url: String,
    /// Poster image URL.
    pub poster_url: Option<String>,
    /// Season number, if known.
    pub season: Option<i32>,
    /// Episode number, if known.
    pub episode: Option<i32>,
    /// Next episode, if this show has one.
    pub next_episode: Option<NextEpisode>,
    /// What is played, which decides what is remembered about it.
    pub kind: PlaybackKind,
}

/// What is played. Only a title (a movie or an episode) leaves progress, a resume point and a
/// Continue watching card behind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlaybackKind {
    /// A movie or an episode.
    #[default]
    Title,
    /// A live channel: no place to come back to; the player shows live controls.
    LiveChannel,
    /// A title's trailer: watched for a moment, never remembered.
    Trailer,
}

impl PlaybackKind {
    /// Whether its progress is saved and resumed.
    pub fn keeps_progress(self) -> bool {
        matches!(self, Self::Title)
    }

    /// Whether it is a live channel.
    pub fn is_live(self) -> bool {
        matches!(self, Self::LiveChannel)
    }
}

/// Converts playable link and subtitle data into an mpv playback request.
pub(crate) fn build_request(
    title: &str,
    link: &PlayableLink,
    subtitles: &[SubtitleTrack],
    start_ms: i64,
) -> PlaybackRequest {
    let link = if link.url.contains('|') {
        normalize_pipe_link(link.clone())
    } else {
        link.clone()
    };
    let headers = sorted_pairs(&link.headers);
    let clear_key = normalize_clear_key(link.kid.as_deref(), link.key.as_deref());
    PlaybackRequest {
        kind: stream_kind_of(&link.link_type),
        url: link.url,
        title: title.to_owned(),
        headers,
        referer: link.referer,
        subtitles: subtitle_sources(subtitles),
        start_position_ms: start_ms,
        clear_key,
        audio_files: audio_sources(&link.audio_tracks),
        interceptor_id: None,
        seeking: Seeking::Anywhere,
        is_reopened: false,
    }
}

/// Headers as (name, value) pairs in name order, so a request reads the same every time.
fn sorted_pairs(headers: &HashMap<String, String>) -> Vec<(String, String)> {
    let mut pairs: Vec<(String, String)> = headers
        .iter()
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect();
    pairs.sort();
    pairs
}

/// The link's separate audio files, each with only its own headers (as the official player).
fn audio_sources(tracks: &[AudioTrackFile]) -> Vec<AudioSource> {
    tracks
        .iter()
        .map(|track| AudioSource {
            url: track.url.clone(),
            headers: track.headers.as_ref().map(sorted_pairs).unwrap_or_default(),
        })
        .collect()
}

/// What a provider's link type (`VIDEO`, `M3U8`, `DASH`) says about the stream.
fn stream_kind_of(link_type: &str) -> StreamKind {
    match link_type {
        "M3U8" => StreamKind::Hls,
        "DASH" => StreamKind::Dash,
        "VIDEO" => StreamKind::Video,
        _ => StreamKind::Unknown,
    }
}

/// Maps subtitle tracks to player subtitle sources.
pub(crate) fn subtitle_sources(subtitles: &[SubtitleTrack]) -> Vec<SubtitleSource> {
    subtitles
        .iter()
        .map(|track| SubtitleSource {
            url: track.url.clone(),
            language: track.lang.clone(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind_of(link_type: &str) -> StreamKind {
        let link = PlayableLink {
            url: "https://h.test/stream".to_owned(),
            link_type: link_type.to_owned(),
            ..PlayableLink::default()
        };
        build_request("title", &link, &[], 0).kind
    }

    #[test]
    fn build_request_takes_the_stream_kind_from_the_link_type() {
        assert_eq!(kind_of("M3U8"), StreamKind::Hls);
        assert_eq!(kind_of("DASH"), StreamKind::Dash);
        assert_eq!(kind_of("VIDEO"), StreamKind::Video);
    }

    #[test]
    fn build_request_does_not_guess_the_kind_of_an_unlabelled_link() {
        assert_eq!(kind_of(""), StreamKind::Unknown);
        assert_eq!(kind_of("TORRENT"), StreamKind::Unknown);
    }

    #[test]
    fn build_request_carries_each_audio_file_with_only_its_own_headers() {
        let link = PlayableLink {
            url: "https://h.test/video.mp4".to_owned(),
            headers: HashMap::from([("X-Video".to_owned(), "v".to_owned())]),
            audio_tracks: vec![
                AudioTrackFile {
                    url: "https://h.test/en.m4a".to_owned(),
                    headers: Some(HashMap::from([("X-Audio".to_owned(), "a".to_owned())])),
                },
                AudioTrackFile {
                    url: "https://h.test/ja.m4a".to_owned(),
                    headers: None,
                },
            ],
            ..PlayableLink::default()
        };
        let request = build_request("title", &link, &[], 0);
        assert_eq!(
            request.audio_files,
            [
                AudioSource {
                    url: "https://h.test/en.m4a".to_owned(),
                    headers: vec![("X-Audio".to_owned(), "a".to_owned())],
                },
                AudioSource {
                    url: "https://h.test/ja.m4a".to_owned(),
                    headers: Vec::new(),
                },
            ]
        );
        assert_eq!(request.headers, [("X-Video".to_owned(), "v".to_owned())]);
    }
}

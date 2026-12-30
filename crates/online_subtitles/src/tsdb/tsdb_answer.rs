//! Reads the answers of TheSubtitleDB. What is odd in one title or file leaves out only that one.

use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::Value;

use crate::online_file::OnlineFile;
use crate::subtitle_site::{FileAnswer, SiteError, SiteTitle};
use crate::title_id::TitleId;
use crate::video_query::{LanguageCode, TitleKind};

use super::tsdb_address::{file_address, is_converted, region_of};

/// The most characters kept of a name; a release or title has far fewer.
const MAX_TEXT_CHARS: usize = 200;
/// The most names of a title kept for comparing.
const MAX_NAMES: usize = 120;

#[derive(Deserialize)]
struct FilesReply {
    title: Option<Value>,
    subtitles: Option<FileList>,
}

#[derive(Deserialize)]
struct FileList {
    #[serde(default)]
    items: Vec<Value>,
}

#[derive(Deserialize)]
struct TitlesReply {
    #[serde(default)]
    results: Vec<Value>,
}

#[derive(Deserialize)]
struct TitleItem {
    imdb: Option<String>,
    tmdb_id: Option<u64>,
    media_type: Option<String>,
    name: Option<String>,
    original_title: Option<String>,
    year: Option<i32>,
    subtitle_count: Option<u32>,
    translated_titles: Option<Vec<Option<String>>>,
}

#[derive(Deserialize)]
struct FileItem {
    language: String,
    format: Option<String>,
    cues: Option<u32>,
    duration_s: Option<f64>,
    release_name: Option<String>,
    hearing_impaired: Option<bool>,
    ai_transcribed: Option<bool>,
    ai: Option<Value>,
    fps: Option<f64>,
    download_url: String,
}

/// The files of one title in `language`.
pub(crate) fn read_files(body: &[u8], language: LanguageCode) -> Result<FileAnswer, SiteError> {
    let reply: FilesReply = read(body)?;
    let items = reply.subtitles.map(|list| list.items).unwrap_or_default();
    let files = items
        .into_iter()
        .filter_map(readable::<FileItem>)
        .filter_map(|item| item.into_file(language))
        .collect();
    let title = reply
        .title
        .and_then(readable::<TitleItem>)
        .and_then(TitleItem::into_title);
    Ok(FileAnswer {
        is_title_known: true,
        title,
        files,
    })
}

/// The titles found by name.
pub(crate) fn read_titles(body: &[u8]) -> Result<Vec<SiteTitle>, SiteError> {
    let reply: TitlesReply = read(body)?;
    Ok(reply
        .results
        .into_iter()
        .filter_map(readable::<TitleItem>)
        .filter_map(TitleItem::into_title)
        .collect())
}

/// Whether a "not found" answer means the episode and not the whole title is unknown.
pub(crate) fn is_only_the_episode_missing(body: &[u8]) -> bool {
    #[derive(Deserialize)]
    struct Refusal {
        message: Option<String>,
    }
    read::<Refusal>(body)
        .ok()
        .and_then(|refusal| refusal.message)
        .is_some_and(|message| {
            message.starts_with("no episode") || message.starts_with("no season")
        })
}

fn read<T: DeserializeOwned>(body: &[u8]) -> Result<T, SiteError> {
    serde_json::from_slice(body).map_err(|error| SiteError::Unreadable {
        // Where it stopped, never what stood there.
        reason: format!(
            "{:?} at line {} column {}",
            error.classify(),
            error.line(),
            error.column()
        ),
    })
}

fn readable<T: DeserializeOwned>(value: Value) -> Option<T> {
    serde_json::from_value(value).ok()
}

fn short(text: String) -> String {
    let is_short = text.len() <= MAX_TEXT_CHARS;
    let text = if is_short {
        text
    } else {
        text.chars().take(MAX_TEXT_CHARS).collect()
    };
    text.trim().to_owned()
}

impl TitleItem {
    fn into_title(self) -> Option<SiteTitle> {
        let kind = match self.media_type.as_deref() {
            Some("movie") => TitleKind::Film,
            Some("tv") => TitleKind::Series,
            _ => return None,
        };
        let tmdb = self.tmdb_id.and_then(|id| TitleId::tmdb(&id.to_string()));
        let id = tmdb.or_else(|| self.imdb.as_deref().and_then(TitleId::imdb))?;
        let translated = self.translated_titles.into_iter().flatten().flatten();
        let other_names = self.original_title.into_iter().chain(translated);
        Some(SiteTitle {
            id,
            name: short(self.name.unwrap_or_default()),
            other_names: other_names.take(MAX_NAMES).map(short).collect(),
            year: self.year,
            kind,
            file_count: self.subtitle_count.unwrap_or(0),
        })
    }
}

impl FileItem {
    fn into_file(self, language: LanguageCode) -> Option<OnlineFile> {
        let region = region_of(&self.language, language)?;
        let address = file_address(&self.download_url, self.format.as_deref().unwrap_or("srt"))?;
        Some(OnlineFile {
            is_converted: is_converted(&address),
            address,
            release: short(self.release_name.unwrap_or_default()),
            length_s: self
                .duration_s
                .and_then(whole)
                .filter(|seconds| *seconds > 0),
            lines: self.cues.unwrap_or(0),
            fps_milli: self
                .fps
                .and_then(|fps| whole(fps * 1000.0))
                .filter(|fps| *fps > 0),
            hearing_impaired: self.hearing_impaired.unwrap_or(false),
            machine_made: self.ai_transcribed.unwrap_or(false)
                || self
                    .ai
                    .is_some_and(|ai| !matches!(ai, Value::Null | Value::Bool(false))),
            region,
        })
    }
}

/// A number as a whole one, when it is one that fits.
fn whole(number: f64) -> Option<u32> {
    let is_in_range = number.is_finite() && (0.0..4_000_000_000.0).contains(&number);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    is_in_range.then(|| number.round() as u32)
}

#[cfg(test)]
#[path = "tsdb_answer_tests.rs"]
mod tests;

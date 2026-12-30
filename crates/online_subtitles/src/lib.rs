//! Subtitles from the internet, for a video whose provider has none in the viewer's languages.
//!
//! [`OnlineSubtitles::find`] asks one [`SubtitleSite`] (today [`Tsdb`], TheSubtitleDB) for the files
//! of a film or episode in one language, by the ids the provider gives or, without any, by name,
//! year and kind; a title that is not known for sure is given back as a choice, never guessed.
//! The files that suit the playing video come first. Nothing here touches the player or the disk: the files themselves go through `subtitle_store` like those of a provider.

#![forbid(unsafe_code)]

mod answer_memory;
mod download_memory;
mod file_ranking;
mod online_file;
mod online_lookup;
mod provider_words;
mod question_turn;
mod release_head;
mod release_name;
mod release_title;
mod request_spacing;
mod season_words;
mod site_address;
mod site_fetcher;
mod site_pauses;
mod spelling;
mod subtitle_site;
#[cfg(test)]
mod test_site;
mod title_id;
mod title_match;
mod title_name;
mod tsdb;
mod video_query;

pub use file_ranking::{automatic_picks, FileMarks, PlayingVideo, RankedFile};
pub use online_file::OnlineFile;
pub use online_lookup::{FindError, Found, OnlineSubtitles};
pub use site_fetcher::{SiteFetcher, SiteReply, UreqSiteFetcher};
pub use subtitle_site::{FileAnswer, FileRequest, MadeBy, SiteError, SiteTitle, SubtitleSite};
pub use title_id::TitleId;
pub use tsdb::Tsdb;
pub use video_query::{LanguageCode, Place, TitleKind, VideoQuery};

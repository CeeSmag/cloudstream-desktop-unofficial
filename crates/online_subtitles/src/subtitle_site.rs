//! What a site with subtitles has to do for the app. A second site only needs this trait.

use std::time::Duration;

use crate::online_file::OnlineFile;
use crate::title_id::TitleId;
use crate::video_query::{LanguageCode, Place, TitleKind};

/// Who wrote the files that are asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MadeBy {
    /// People.
    People,
    /// Programs: speech recognition or machine translation.
    Machines,
}

/// A question for the files of one film or episode in one language.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FileRequest {
    /// The title.
    pub title: TitleId,
    /// The part of it.
    pub place: Place,
    /// The language.
    pub language: LanguageCode,
    /// Who wrote the files.
    pub made_by: MadeBy,
}

/// A title as a site knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SiteTitle {
    /// The id to ask for its files by.
    pub id: TitleId,
    /// Its name, mostly in English.
    pub name: String,
    /// Its names in other languages, the original one first.
    pub other_names: Vec<String>,
    /// The year it came out.
    pub year: Option<i32>,
    /// Film or series.
    pub kind: TitleKind,
    /// How many files the site has for it in all languages; 0 when it does not say.
    pub file_count: u32,
}

/// The answer to a [`FileRequest`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileAnswer {
    /// Whether the site knows the title at all, so that no files means there are none.
    pub is_title_known: bool,
    /// The title the files belong to, when the answer describes it.
    pub title: Option<SiteTitle>,
    /// The files, in the site's order.
    pub files: Vec<OnlineFile>,
}

/// Why a site gave no answer.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SiteError {
    /// The site asked to be left alone for a while, or failed so often that the app does so.
    #[error("the site is left alone for another {} s", .wait.as_secs())]
    Wait {
        /// How long it still takes.
        wait: Duration,
    },
    /// The site answered with an error.
    #[error("HTTP {status}")]
    Status {
        /// The status code.
        status: u16,
    },
    /// The site could not be reached or stopped answering.
    #[error("{reason}")]
    Network {
        /// What the network layer said.
        reason: String,
    },
    /// The answer was not what the site documents.
    #[error("unreadable answer: {reason}")]
    Unreadable {
        /// What was wrong with it.
        reason: String,
    },
    /// The address is not one the app may ask.
    #[error("the address is not allowed: {reason}")]
    Forbidden {
        /// What is wrong with it.
        reason: &'static str,
    },
}

/// A site with subtitles. Every call waits for the network, so none belongs on the interface's
/// thread, and none may be made while a lock is held.
pub trait SubtitleSite: Send + Sync {
    /// The site's name for the log.
    fn name(&self) -> &'static str;

    /// Titles called `name`, the most likely one first. With `years` only those of these years.
    fn find_titles(
        &self,
        name: &str,
        kind: TitleKind,
        years: Option<(i32, i32)>,
    ) -> Result<Vec<SiteTitle>, SiteError>;

    /// The files of one film or episode. No files is an answer, not an error.
    fn find_files(&self, request: &FileRequest) -> Result<FileAnswer, SiteError>;

    /// Whether `address` is a file of this site, so that only [`Self::download`] may fetch it.
    fn owns(&self, address: &str) -> bool;

    /// Downloads one of its files.
    fn download(&self, address: &str) -> Result<Vec<u8>, SiteError>;

    /// How long downloads have to wait, when the site wants to be left alone. Asks nothing.
    fn download_wait(&self) -> Option<Duration> {
        None
    }
}

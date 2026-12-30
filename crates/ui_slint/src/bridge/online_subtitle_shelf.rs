//! The subtitle site and the hosts of [`super::online_subtitle_rig`]: what they offer, and what they
//! were asked.

use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use online_subtitles::{
    FileAnswer, FileRequest, MadeBy, OnlineFile, OnlineSubtitles, SiteError, SiteTitle,
    SubtitleSite, TitleKind,
};
use subtitle_store::{FetchError, SubtitleFetcher};

use super::online_subtitle_rig::{locked, text_of, PATIENCE};

/// What the site has and what it was asked.
#[derive(Default)]
pub(crate) struct Shelf {
    /// Files by language code, each with its body; none for one that cannot be downloaded.
    files: Vec<(&'static str, OnlineFile, Option<Vec<u8>>)>,
    pub(crate) titles: Vec<SiteTitle>,
    pub(crate) error: Option<SiteError>,
    pub(crate) searches: Vec<String>,
    pub(crate) questions: Vec<FileRequest>,
    pub(crate) downloads: Vec<String>,
}

impl Shelf {
    /// Files per language, in the order they were asked for.
    pub(crate) fn languages_asked(&self) -> Vec<String> {
        let asked = self.questions.iter();
        let asked = asked.filter(|question| question.made_by == MadeBy::People);
        asked
            .map(|question| question.language.to_string())
            .collect()
    }
}

/// What the site leaves unanswered for now.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum HeldUp {
    #[default]
    Nothing,
    Downloads,
    Everything,
}

#[derive(Default)]
pub(crate) struct ShelfSite {
    shelf: Mutex<Shelf>,
    held_up: Mutex<HeldUp>,
    goes_on: Condvar,
}

const SITE: &str = "https://online.test/get/";

impl ShelfSite {
    pub(crate) fn shelf(&self) -> MutexGuard<'_, Shelf> {
        locked(&self.shelf)
    }

    /// Offers a file that suits the video, unless `length_s` says otherwise; returns its address.
    pub(crate) fn offer(
        &self,
        code: &'static str,
        release: &str,
        length_s: u32,
        body: Option<&[u8]>,
    ) -> String {
        let mut shelf = self.shelf();
        let number = shelf.files.len();
        let address = format!("{SITE}{code}{number}");
        let file = OnlineFile {
            address: address.clone(),
            release: release.to_owned(),
            length_s: Some(length_s),
            lines: 500 + u32::try_from(number).expect("few files"),
            fps_milli: None,
            hearing_impaired: false,
            machine_made: release.contains("AI"),
            is_converted: false,
            region: None,
        };
        shelf.files.push((code, file, body.map(<[u8]>::to_vec)));
        address
    }

    /// Makes every question and download wait until [`Self::go_on`].
    pub(crate) fn hold_up(&self) {
        *locked(&self.held_up) = HeldUp::Everything;
    }

    /// Makes only the downloads wait.
    pub(crate) fn hold_up_downloads(&self) {
        *locked(&self.held_up) = HeldUp::Downloads;
    }

    pub(crate) fn go_on(&self) {
        *locked(&self.held_up) = HeldUp::Nothing;
        self.goes_on.notify_all();
    }

    fn wait_while(&self, is_held: impl Fn(HeldUp) -> bool) {
        let held = locked(&self.held_up);
        let waited = self
            .goes_on
            .wait_timeout_while(held, PATIENCE, |held| is_held(*held));
        drop(waited);
    }
}

impl SubtitleSite for ShelfSite {
    fn name(&self) -> &'static str {
        "shelf"
    }

    fn find_titles(
        &self,
        name: &str,
        kind: TitleKind,
        _: Option<(i32, i32)>,
    ) -> Result<Vec<SiteTitle>, SiteError> {
        self.shelf().searches.push(name.to_owned());
        self.wait_while(|held| held == HeldUp::Everything);
        let shelf = self.shelf();
        let titles = shelf.titles.iter().filter(|title| title.kind == kind);
        Ok(titles.cloned().collect())
    }

    fn find_files(&self, request: &FileRequest) -> Result<FileAnswer, SiteError> {
        self.shelf().questions.push(request.clone());
        self.wait_while(|held| held == HeldUp::Everything);
        let shelf = self.shelf();
        if let Some(error) = &shelf.error {
            return Err(error.clone());
        }
        let wanted = |code: &str, file: &OnlineFile| {
            code == request.language.to_string()
                && file.machine_made == (request.made_by == MadeBy::Machines)
        };
        let files = shelf.files.iter();
        let files = files.filter(|(code, file, _)| wanted(code, file));
        Ok(FileAnswer {
            is_title_known: true,
            title: None,
            files: files.map(|(_, file, _)| file.clone()).collect(),
        })
    }

    fn owns(&self, address: &str) -> bool {
        address.starts_with(SITE)
    }

    fn download(&self, address: &str) -> Result<Vec<u8>, SiteError> {
        self.shelf().downloads.push(address.to_owned());
        self.wait_while(|held| held != HeldUp::Nothing);
        let shelf = self.shelf();
        let known = shelf
            .files
            .iter()
            .find(|(_, file, _)| file.address == address);
        known
            .and_then(|(_, _, body)| body.clone())
            .ok_or(SiteError::Status { status: 500 })
    }

    fn download_wait(&self) -> Option<Duration> {
        match self.shelf().error {
            Some(SiteError::Wait { wait }) => Some(wait),
            _ => None,
        }
    }
}

/// Sends the site's files to the site like `app_shell`, and answers for the provider's hosts.
pub(crate) struct Files(pub(crate) Arc<OnlineSubtitles>);

impl SubtitleFetcher for Files {
    fn fetch(&self, url: &str, _: &[(String, String)]) -> Result<Vec<u8>, FetchError> {
        if self.0.owns(url) {
            return self.0.download(url).map_err(|error| FetchError::Network {
                reason: error.to_string(),
            });
        }
        if url.contains("dead") {
            return Err(FetchError::Status { status: 403 });
        }
        Ok(text_of(url).into_bytes())
    }
}

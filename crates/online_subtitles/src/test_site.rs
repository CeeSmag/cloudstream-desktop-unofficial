//! A site in memory for the tests, which counts what it is asked.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::online_file::OnlineFile;
use crate::subtitle_site::{FileAnswer, FileRequest, SiteError, SiteTitle, SubtitleSite};
use crate::title_id::TitleId;
use crate::video_query::{LanguageCode, TitleKind};

type FileReply = Box<dyn Fn(&FileRequest) -> Result<FileAnswer, SiteError> + Send + Sync>;

/// Answers from its lists, after `delay`.
#[derive(Default)]
pub(crate) struct TestSite {
    pub(crate) titles: Vec<SiteTitle>,
    /// Finds only titles called exactly as asked, and not every one of the kind and years.
    pub(crate) is_strict: bool,
    pub(crate) files: Option<FileReply>,
    pub(crate) bodies: HashMap<String, Vec<u8>>,
    pub(crate) delay: Duration,
    pub(crate) questions: Mutex<Vec<String>>,
}

impl TestSite {
    pub(crate) fn with_files(
        files: impl Fn(&FileRequest) -> Result<FileAnswer, SiteError> + Send + Sync + 'static,
    ) -> Self {
        Self {
            files: Some(Box::new(files)),
            ..Self::default()
        }
    }

    pub(crate) fn shared(self) -> Arc<Self> {
        Arc::new(self)
    }

    /// Every question so far, in order.
    pub(crate) fn asked(&self) -> Vec<String> {
        self.questions.lock().expect("asked").clone()
    }

    fn note(&self, question: String) {
        self.questions.lock().expect("asked").push(question);
        if !self.delay.is_zero() {
            std::thread::sleep(self.delay);
        }
    }
}

impl SubtitleSite for TestSite {
    fn name(&self) -> &'static str {
        "TestSite"
    }

    fn find_titles(
        &self,
        name: &str,
        kind: TitleKind,
        years: Option<(i32, i32)>,
    ) -> Result<Vec<SiteTitle>, SiteError> {
        self.note(format!("titles {name} {kind:?} {years:?}"));
        let is_wanted = |title: &&SiteTitle| {
            title.kind == kind
                && (!self.is_strict || title.name == name)
                && years.is_none_or(|(from, to)| {
                    title.year.is_some_and(|year| (from..=to).contains(&year))
                })
        };
        Ok(self.titles.iter().filter(is_wanted).cloned().collect())
    }

    fn find_files(&self, request: &FileRequest) -> Result<FileAnswer, SiteError> {
        let id = request.title.text();
        self.note(format!(
            "files {id} {:?} {:?} {}",
            request.place, request.made_by, request.language
        ));
        self.files
            .as_ref()
            .map_or_else(|| Ok(FileAnswer::default()), |files| files(request))
    }

    fn owns(&self, address: &str) -> bool {
        self.bodies.contains_key(address)
    }

    fn download(&self, address: &str) -> Result<Vec<u8>, SiteError> {
        self.note(format!("download {address}"));
        self.bodies
            .get(address)
            .cloned()
            .ok_or(SiteError::Status { status: 404 })
    }
}

pub(crate) fn language(code: &str) -> LanguageCode {
    LanguageCode::new(code).expect("a language")
}

pub(crate) fn tmdb(id: &str) -> TitleId {
    TitleId::tmdb(id).expect("an id")
}

pub(crate) fn title(id: &str, name: &str, year: i32, kind: TitleKind) -> SiteTitle {
    SiteTitle {
        id: tmdb(id),
        name: name.into(),
        other_names: Vec::new(),
        year: Some(year),
        kind,
        file_count: 0,
    }
}

pub(crate) fn file(release: &str, length_s: u32) -> OnlineFile {
    OnlineFile {
        address: format!("https://sub.test/get/{}", release.replace(' ', "_")),
        release: release.into(),
        length_s: Some(length_s),
        lines: 500 + u32::try_from(release.len()).unwrap_or(0),
        fps_milli: None,
        hearing_impaired: false,
        machine_made: false,
        is_converted: false,
        region: None,
    }
}

/// An answer for a known title with these files.
pub(crate) fn answer(files: Vec<OnlineFile>) -> FileAnswer {
    FileAnswer {
        is_title_known: true,
        title: None,
        files,
    }
}

//! Asks TheSubtitleDB, within what it allows.

use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::request_spacing::RequestSpacing;
use crate::site_fetcher::{SiteFetcher, SiteReply};
use crate::site_pauses::{Purpose, SitePauses};
use crate::subtitle_site::{FileAnswer, FileRequest, SiteError, SiteTitle, SubtitleSite};
use crate::video_query::TitleKind;

use super::tsdb_address::{file_address_problem, files_address, is_on_site, titles_address};
use super::tsdb_answer::{is_only_the_episode_missing, read_files, read_titles};

/// The largest answer read; a hundred files with their title are about 50 KB.
const MAX_ANSWER_BYTES: u64 = 1024 * 1024;
/// The largest subtitle file read, as for those of a provider.
const MAX_FILE_BYTES: u64 = 8 * 1024 * 1024;
/// The least time between two requests. The site is free and asks for no key, and a file that comes
/// a second later is still there long before the first words of most videos.
const REQUEST_GAP: Duration = Duration::from_secs(1);

/// TheSubtitleDB as a [`SubtitleSite`].
pub struct Tsdb {
    fetcher: Arc<dyn SiteFetcher>,
    pauses: SitePauses,
    spacing: RequestSpacing,
}

impl Tsdb {
    /// The site, asked through `fetcher`.
    pub fn new(fetcher: Arc<dyn SiteFetcher>) -> Self {
        Self::with_gap(fetcher, REQUEST_GAP)
    }

    fn with_gap(fetcher: Arc<dyn SiteFetcher>, gap: Duration) -> Self {
        Self {
            fetcher,
            pauses: SitePauses::default(),
            spacing: RequestSpacing::new(gap),
        }
    }

    /// One request, unless the site is to be left alone. A refusal comes back as an answer, except
    /// "too many requests" and "overloaded", which become a waiting time.
    fn ask(&self, purpose: Purpose, address: &str, most: u64) -> Result<SiteReply, SiteError> {
        self.check_pause(purpose)?;
        std::thread::sleep(self.spacing.take_turn(Instant::now()));
        // Another request may have been told to wait meanwhile.
        self.check_pause(purpose)?;
        let started = Instant::now();
        let reply = match self.fetcher.get(address, most) {
            Ok(reply) => reply,
            Err(error) => {
                if matches!(error, SiteError::Network { .. }) {
                    self.pauses.after_failure(Instant::now());
                }
                return Err(error);
            }
        };
        let (status, bytes) = (reply.status, reply.body.len());
        tracing::debug!(
            ?purpose,
            status,
            bytes,
            remaining = ?reply.allowance.remaining,
            elapsed_ms = started.elapsed().as_millis(),
            "TheSubtitleDB answered"
        );
        let now = Instant::now();
        self.pauses
            .after_answer(purpose, status, reply.allowance, now);
        match status {
            200..=299 | 404 | 410 => Ok(reply),
            429 | 503 => {
                self.check_pause(purpose)?;
                Err(SiteError::Status { status })
            }
            _ => Err(SiteError::Status { status }),
        }
    }

    fn check_pause(&self, purpose: Purpose) -> Result<(), SiteError> {
        self.pauses
            .wait_left(purpose, Instant::now())
            .map_or(Ok(()), |wait| Err(SiteError::Wait { wait }))
    }
}

impl SubtitleSite for Tsdb {
    fn name(&self) -> &'static str {
        "TheSubtitleDB"
    }

    fn find_titles(
        &self,
        name: &str,
        kind: TitleKind,
        years: Option<(i32, i32)>,
    ) -> Result<Vec<SiteTitle>, SiteError> {
        let address = titles_address(name, kind, years);
        let reply = self.ask(Purpose::Search, &address, MAX_ANSWER_BYTES)?;
        match reply.status {
            200..=299 => read_titles(&reply.body),
            _ => Ok(Vec::new()),
        }
    }

    fn find_files(&self, request: &FileRequest) -> Result<FileAnswer, SiteError> {
        let address = files_address(request);
        let reply = self.ask(Purpose::Files, &address, MAX_ANSWER_BYTES)?;
        if (200..=299).contains(&reply.status) {
            return read_files(&reply.body, request.language);
        }
        Ok(FileAnswer {
            is_title_known: is_only_the_episode_missing(&reply.body),
            ..FileAnswer::default()
        })
    }

    fn owns(&self, address: &str) -> bool {
        is_on_site(address)
    }

    fn download(&self, address: &str) -> Result<Vec<u8>, SiteError> {
        if let Some(reason) = file_address_problem(address) {
            return Err(SiteError::Forbidden { reason });
        }
        let reply = self.ask(Purpose::Download, address, MAX_FILE_BYTES)?;
        match reply.status {
            200..=299 => Ok(reply.body),
            status => Err(SiteError::Status { status }),
        }
    }

    fn download_wait(&self) -> Option<Duration> {
        self.pauses.wait_left(Purpose::Download, Instant::now())
    }
}

#[cfg(test)]
#[path = "tsdb_site_tests.rs"]
mod tests;

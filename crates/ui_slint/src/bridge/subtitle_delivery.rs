//! Downloads, normalizes, and delivers external subtitle files for the open video.
//!
//! Only the viewer's preferred languages are downloaded, up to
//! [`playback_session::MAX_SUBTITLE_DOWNLOADS`] files split evenly between them (see
//! [`playback_session::QueueBudget`]). Failed downloads refund their budget slot and automatically
//! promote reserve tracks from healthy hosts.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};

use core_model::SubtitleTrack;
use playback_session::{subtitle_rank, QueueBudget};
use player_api::Language;
use subtitle_store::{
    FailureCallback, PrefetchCallbacks, PrefetchConfig, PrefetchSummary, ReadySubtitle,
    SubtitleLoader, SubtitlePrefetch, SKIP_DOWNLOAD_RANK,
};

use crate::background_work::UiSender;
use crate::request_tickets::Ticket;
use crate::ui_events::{ReadySubtitleEvent, UiEvent};

/// Parallel subtitle download workers; time is spent waiting on remote subtitle hosts.
const DOWNLOADS_AT_ONCE: usize = 8;

/// One at a time, so that the best of them is there first and the site is not pressed.
const ONLINE_DOWNLOADS_AT_ONCE: usize = 1;

/// Who offered the files of a batch.
#[derive(Clone, Copy, PartialEq, Eq)]
enum OfferedBy {
    Provider,
    /// The online site; the screen that lists these files wants to know which one failed.
    OnlineSite,
}

impl OfferedBy {
    fn workers(self) -> usize {
        match self {
            Self::Provider => DOWNLOADS_AT_ONCE,
            Self::OnlineSite => ONLINE_DOWNLOADS_AT_ONCE,
        }
    }
}

/// Snapshot of background subtitle download progress for the player UI.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct SubtitleLoadSnapshot {
    pub(crate) submitted: usize,
    pub(crate) ready: usize,
    pub(crate) failed: usize,
    pub(crate) busy: bool,
}

/// Parameters to start subtitle delivery for one open or refresh ticket.
pub(crate) struct DeliveryRequest {
    pub(crate) loader: Arc<SubtitleLoader>,
    pub(crate) title_key: String,
    pub(crate) preferred: Vec<Language>,
    pub(crate) already_delivered: HashSet<String>,
    pub(crate) ticket: Ticket,
    pub(crate) sender: UiSender,
}

/// The downloads of files found online. They come when the provider's are over and their workers
/// have ended, so every batch brings its own.
#[derive(Default)]
struct OnlineBatches {
    all: Vec<Arc<SubtitlePrefetch>>,
    /// Whether downloads wait for the sources, also those that start only now.
    is_paused: bool,
}

/// Manages background subtitle downloads for the currently open video.
pub(crate) struct SubtitleDeliveryHandle {
    request: DeliveryRequest,
    active: Arc<AtomicBool>,
    prefetch: Arc<SubtitlePrefetch>,
    online: Mutex<OnlineBatches>,
    budget: Arc<Mutex<QueueBudget>>,
}

impl SubtitleDeliveryHandle {
    /// Offers cached subtitles for the title immediately and starts background prefetch workers.
    pub(crate) fn start(mut request: DeliveryRequest) -> Self {
        let mut initial_budget = QueueBudget::new(
            request.preferred.clone(),
            std::mem::take(&mut request.already_delivered),
        );
        offer_cached(&request, &mut initial_budget);

        let budget = Arc::new(Mutex::new(initial_budget));
        let active = Arc::new(AtomicBool::new(true));
        let prefetch = start_downloads(&request, &active, &budget, OfferedBy::Provider);
        Self {
            request,
            active,
            prefetch,
            online: Mutex::default(),
            budget,
        }
    }

    /// The preferred languages, the only ones downloaded.
    pub(crate) fn languages(&self) -> &[Language] {
        &self.request.preferred
    }

    /// Whether a file of `language` is on its way or ready.
    pub(crate) fn has_files_of(&self, language: &Language) -> bool {
        self.lock_budget().files_of(language) > 0
    }

    /// Leaves room for files found online in languages the provider has nothing for.
    pub(crate) fn keep_room_for_missing(&self) {
        self.lock_budget().keep_room_for_missing();
    }

    /// Downloads files found online, in this order, as far as the budget allows.
    pub(crate) fn submit_online(&self, tracks: &[SubtitleTrack]) {
        let accepted = self.lock_budget().filter_accepted(tracks);
        self.download_online(accepted, false);
    }

    /// Downloads the online file the viewer chose, whatever the budget says and at once: they wait
    /// for this one, not for the sources.
    pub(crate) fn submit_chosen(&self, track: &SubtitleTrack) {
        if self.lock_budget().accept_chosen(track) {
            self.download_online(vec![track.clone()], true);
        }
    }

    fn download_online(&self, tracks: Vec<SubtitleTrack>, is_urgent: bool) {
        // Held until the batch is noted: `stop` and `set_paused` come before all of this or find it.
        let mut online = self.lock_online();
        if !self.active.load(Ordering::SeqCst) || tracks.is_empty() {
            return;
        }
        let batch = start_downloads(
            &self.request,
            &self.active,
            &self.budget,
            OfferedBy::OnlineSite,
        );
        if online.is_paused && !is_urgent {
            // Finishing would let it go; `set_paused` does that when the wait is over.
            batch.set_paused(true);
            batch.submit(tracks);
        } else {
            batch.submit(tracks);
            batch.finish();
        }
        online.all.push(batch);
    }

    fn lock_budget(&self) -> MutexGuard<'_, QueueBudget> {
        self.budget.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn lock_online(&self) -> MutexGuard<'_, OnlineBatches> {
        self.online.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Queues newly discovered provider subtitle tracks, deduplicated and capped by budget.
    pub(crate) fn submit(&self, tracks: &[SubtitleTrack]) {
        if !self.active.load(Ordering::SeqCst) || tracks.is_empty() {
            return;
        }
        let accepted = self.lock_budget().filter_accepted(tracks);
        if !accepted.is_empty() {
            self.prefetch.submit(accepted);
        }
    }

    /// Pauses or resumes pulling new subtitle downloads (used when Sources Focus is active).
    pub(crate) fn set_paused(&self, paused: bool) {
        self.prefetch.set_paused(paused);
        let mut online = self.lock_online();
        online.is_paused = paused;
        for batch in &online.all {
            if paused {
                batch.set_paused(true);
            } else {
                batch.finish();
            }
        }
    }

    /// True once preferred languages (or any language when none configured) have enough ready files.
    pub(crate) fn is_preferred_satisfied(&self) -> bool {
        self.lock_budget().is_preferred_satisfied()
    }

    /// No more tracks will be discovered for this open/refresh: every subtitle is known, so slots a
    /// language could not fill go to the other preferred languages. They are queued before the
    /// queue is closed so the workers are still there to take them; workers exit once it drains.
    pub(crate) fn finish_discovery(&self) {
        if self.active.load(Ordering::SeqCst) {
            let leftovers = self.lock_budget().open_leftovers();
            if !leftovers.is_empty() {
                tracing::debug!(files = leftovers.len(), "sharing unused subtitle slots");
                self.prefetch.submit(leftovers);
            }
        }
        self.prefetch.finish();
    }

    /// Cancels queued downloads immediately and suppresses late deliveries.
    pub(crate) fn stop(&self) {
        self.active.store(false, Ordering::SeqCst);
        self.prefetch.stop();
        for batch in &self.lock_online().all {
            batch.stop();
        }
    }

    /// Current download progress snapshot for the loading indicator.
    pub(crate) fn snapshot(&self) -> SubtitleLoadSnapshot {
        let mut snapshot = SubtitleLoadSnapshot::default();
        snapshot.add(&self.prefetch.summary());
        for batch in &self.lock_online().all {
            snapshot.add(&batch.summary());
        }
        snapshot
    }
}

impl SubtitleLoadSnapshot {
    fn add(&mut self, summary: &PrefetchSummary) {
        self.submitted += summary.submitted;
        self.ready += summary.ready;
        self.failed += summary.failed;
        self.busy |= summary.queued > 0 || summary.in_flight > 0;
    }
}

/// Starts workers that wait for files; a slot freed by a file that failed goes to a spare one.
fn start_downloads(
    request: &DeliveryRequest,
    active: &Arc<AtomicBool>,
    budget: &Arc<Mutex<QueueBudget>>,
    offered_by: OfferedBy,
) -> Arc<SubtitlePrefetch> {
    let slot: Arc<OnceLock<Weak<SubtitlePrefetch>>> = Arc::new(OnceLock::new());
    let languages = request.preferred.clone();
    let config = PrefetchConfig {
        workers: offered_by.workers(),
        rank_of: Arc::new(move |label| download_rank(&languages, label)),
    };
    let mut callbacks = build_callbacks(
        request,
        Arc::clone(active),
        Arc::clone(budget),
        Arc::clone(&slot),
    );
    if offered_by == OfferedBy::OnlineSite {
        callbacks.on_failed = telling_failures(request, active, callbacks.on_failed);
    }
    let loader = Arc::clone(&request.loader);
    let (prefetch, _handles) = SubtitlePrefetch::start_with_callbacks(loader, &config, callbacks);
    let prefetch = Arc::new(prefetch);
    let _ = slot.set(Arc::downgrade(&prefetch));
    prefetch
}

/// The prefetch order of `label`; other languages are never queued (a second guard behind the
/// budget, which already drops them).
fn download_rank(preferred: &[Language], label: &str) -> usize {
    let rank = subtitle_rank(preferred, label);
    if rank < preferred.len() {
        rank
    } else {
        SKIP_DOWNLOAD_RANK
    }
}

fn build_callbacks(
    request: &DeliveryRequest,
    active: Arc<AtomicBool>,
    budget: Arc<Mutex<QueueBudget>>,
    prefetch_slot: Arc<OnceLock<Weak<SubtitlePrefetch>>>,
) -> PrefetchCallbacks {
    let keep_flag = Arc::clone(&active);
    let ready_budget = Arc::clone(&budget);
    let target = DeliveryTarget {
        active: Arc::clone(&active),
        loader: Arc::clone(&request.loader),
        title_key: request.title_key.clone(),
        ticket: request.ticket,
        sender: request.sender.clone(),
    };
    let on_ready = Arc::new(move |ready: ReadySubtitle| {
        if target.active.load(Ordering::SeqCst) {
            ready_budget
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .on_ready(&ready.language);
        }
        target.deliver(ready);
    });
    let on_failed = Arc::new(move |track: &SubtitleTrack, _reason: &str| {
        if !active.load(Ordering::SeqCst) {
            return;
        }
        let promoted = budget
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .on_failed(track);
        if !promoted.is_empty() {
            if let Some(prefetch) = prefetch_slot.get().and_then(Weak::upgrade) {
                prefetch.submit(promoted);
            }
        }
    });
    PrefetchCallbacks {
        on_ready,
        on_failed,
        keep_going: Arc::new(move || keep_flag.load(Ordering::SeqCst)),
    }
}

/// `on_failed`, and the interface hears which file it was.
fn telling_failures(
    request: &DeliveryRequest,
    active: &Arc<AtomicBool>,
    on_failed: FailureCallback,
) -> FailureCallback {
    let (ticket, sender, active) = (request.ticket, request.sender.clone(), Arc::clone(active));
    Arc::new(move |track, reason| {
        on_failed(track, reason);
        if active.load(Ordering::SeqCst) {
            sender.send(UiEvent::OnlineSubtitleFailed(ticket, track.url.clone()));
        }
    })
}

fn offer_cached(request: &DeliveryRequest, budget: &mut QueueBudget) {
    let mut cached = request.loader.cache().cached_for_title(&request.title_key);
    if cached.is_empty() {
        return;
    }
    cached.sort_by_key(|sub| subtitle_rank(&request.preferred, &sub.language));
    tracing::info!(
        files = cached.len(),
        "offering cached subtitles for this title immediately"
    );
    for ready in cached {
        let probe = SubtitleTrack {
            lang: ready.language.clone(),
            url: ready.url.clone(),
            headers: None,
        };
        if budget.accept_cached(&probe) {
            request
                .sender
                .send(UiEvent::SubtitleReady(request.ticket, ready_event(&ready)));
        }
    }
}

struct DeliveryTarget {
    active: Arc<AtomicBool>,
    loader: Arc<SubtitleLoader>,
    title_key: String,
    ticket: Ticket,
    sender: UiSender,
}

impl DeliveryTarget {
    fn deliver(&self, ready: ReadySubtitle) {
        if !self.active.load(Ordering::SeqCst) {
            self.loader
                .cache()
                .discard_unclaimed(&self.title_key, &ready);
            return;
        }
        if let Err(error) = self
            .loader
            .cache()
            .remember_for_title(&self.title_key, &ready)
        {
            tracing::warn!(%error, "could not record subtitle in the title's saved list");
        }
        self.sender
            .send(UiEvent::SubtitleReady(self.ticket, ready_event(&ready)));
    }
}

fn ready_event(ready: &ReadySubtitle) -> ReadySubtitleEvent {
    ReadySubtitleEvent {
        remote_url: ready.url.clone(),
        track: SubtitleTrack {
            lang: ready.language.clone(),
            url: ready.path.to_string_lossy().replace('\\', "/"),
            headers: None,
        },
    }
}

#[cfg(test)]
#[path = "subtitle_delivery_tests.rs"]
mod tests;

//! Pure subtitle download budget: an even share of [`MAX_SUBTITLE_DOWNLOADS`] per preferred
//! language, failure refunding, reserve promotion, shared leftovers once every subtitle is known, and
//! preferred-language satisfaction tracking.
//!
//! Only the viewer's preferred languages are ever downloaded. While the provider may still announce
//! subtitles, each language is held to its share (providers often list one language first and another
//! last, so lending early would starve the late one). Once [`QueueBudget::open_leftovers`] says every
//! subtitle is known, the slots a language could not fill go to the others, the language with the
//! fewest files first.

use std::collections::HashSet;

use core_model::SubtitleTrack;
use player_api::Language;
use subtitle_store::host_of;

/// Most external subtitle files (in flight + ready) downloaded for one video, over all languages.
pub const MAX_SUBTITLE_DOWNLOADS: usize = 40;
/// Most spare tracks kept per preferred language for replacing failed downloads and for leftovers.
/// Per language, so a language listed first cannot crowd out the spares of one listed last.
pub const MAX_RESERVE_PER_LANGUAGE: usize = 40;
/// Working ready subtitles required per preferred language before automatic post-Play-now subtitle
/// priority yields back to stream checking.
pub const PREFERRED_READY_PER_LANGUAGE: usize = 2;
/// Slots a language without any file keeps while the others share the leftovers, so that files found
/// for it elsewhere still fit ([`QueueBudget::keep_room_for_missing`]).
pub const ROOM_FOR_MISSING_LANGUAGE: usize = 3;

/// Tracks accepted subtitle tracks, refunds failed downloads, promotes reserve backups from healthy
/// hosts, shares unused slots once discovery ends, and reports when preferred subtitle languages
/// have enough working tracks.
pub struct QueueBudget {
    preferred: Vec<Language>,
    shares: Vec<usize>,
    seen_urls: HashSet<String>,
    active_urls: HashSet<String>,
    active_by_slot: Vec<usize>,
    reserved_by_slot: Vec<usize>,
    preferred_ready_by_slot: Vec<usize>,
    leftovers_open: bool,
    /// Slots kept for each language that has no file.
    room_for_missing: usize,
    failed_hosts: HashSet<String>,
    reserve: Vec<SubtitleTrack>,
}

impl QueueBudget {
    /// Creates a budget for one video open/refresh, skipping `already_delivered` URLs.
    pub fn new(preferred: Vec<Language>, already_delivered: HashSet<String>) -> Self {
        let slot_count = preferred.len();
        Self {
            shares: language_shares(slot_count, MAX_SUBTITLE_DOWNLOADS),
            preferred,
            seen_urls: already_delivered,
            active_urls: HashSet::new(),
            active_by_slot: vec![0; slot_count],
            reserved_by_slot: vec![0; slot_count],
            preferred_ready_by_slot: vec![0; slot_count],
            leftovers_open: false,
            room_for_missing: 0,
            failed_hosts: HashSet::new(),
            reserve: Vec::new(),
        }
    }

    /// From now on a preferred language without any file keeps [`ROOM_FOR_MISSING_LANGUAGE`] slots,
    /// because files for it may be found elsewhere once the provider has none.
    pub fn keep_room_for_missing(&mut self) {
        self.room_for_missing = ROOM_FOR_MISSING_LANGUAGE;
    }

    /// Accepts a cached ready subtitle into the budget and counts it as already ready.
    pub fn accept_cached(&mut self, track: &SubtitleTrack) -> bool {
        if !self.accept(track) {
            return false;
        }
        self.on_ready(&track.lang);
        true
    }

    /// Accepts newly discovered preferred-language tracks up to their share; overflow tracks go into
    /// the per-language reserve. Tracks in other languages are dropped.
    pub fn filter_accepted(&mut self, tracks: &[SubtitleTrack]) -> Vec<SubtitleTrack> {
        let mut ordered: Vec<&SubtitleTrack> = tracks.iter().collect();
        ordered.sort_by_key(|track| {
            (
                self.is_failed_host(&track.url),
                subtitle_rank(&self.preferred, &track.lang),
            )
        });
        let mut accepted = Vec::new();
        for track in ordered {
            if track.url.trim().is_empty() || self.seen_urls.contains(&track.url) {
                continue;
            }
            let Some(slot) = self.slot_of(&track.lang) else {
                continue;
            };
            if self.try_claim_slot(slot) {
                self.seen_urls.insert(track.url.clone());
                self.active_urls.insert(track.url.clone());
                accepted.push(track.clone());
            } else {
                self.keep_in_reserve(slot, track);
            }
        }
        accepted
    }

    /// Takes a file the viewer chose themselves, also when the budget is spent or the file failed
    /// before; it is counted like the others. `false` when it is on its way or ready already, or in
    /// a language that is not preferred.
    pub fn accept_chosen(&mut self, track: &SubtitleTrack) -> bool {
        let slot = self.slot_of(&track.lang);
        let Some(active) = slot.and_then(|slot| self.active_by_slot.get_mut(slot)) else {
            return false;
        };
        if track.url.trim().is_empty() || !self.active_urls.insert(track.url.clone()) {
            return false;
        }
        *active += 1;
        self.seen_urls.insert(track.url.clone());
        true
    }

    /// Files of `language` in flight or ready.
    pub fn files_of(&self, language: &Language) -> usize {
        let slot = self.slot_of(language.name);
        slot.and_then(|slot| self.active_by_slot.get(slot))
            .copied()
            .unwrap_or(0)
    }

    /// Every subtitle of this open is known: slots a language could not fill go to the others.
    /// Returns the reserve tracks that now fit. Calling it again only promotes what newly fits.
    pub fn open_leftovers(&mut self) -> Vec<SubtitleTrack> {
        self.leftovers_open = true;
        self.promote_from_reserve()
    }

    /// Records a working ready subtitle for preferred-language satisfaction tracking.
    pub fn on_ready(&mut self, language: &str) {
        if let Some(count) = self
            .slot_of(language)
            .and_then(|slot| self.preferred_ready_by_slot.get_mut(slot))
        {
            *count += 1;
        }
    }

    /// Refunds the budget slot of a failed subtitle download, marks its host as degraded, and
    /// promotes the best eligible reserve track (preferring healthy hosts).
    pub fn on_failed(&mut self, track: &SubtitleTrack) -> Vec<SubtitleTrack> {
        if let Some(host) = host_of(&track.url) {
            self.failed_hosts.insert(host);
        }
        if self.active_urls.remove(&track.url) {
            self.release_slot(&track.lang);
        }
        self.promote_from_reserve()
    }

    /// True once at least [`PREFERRED_READY_PER_LANGUAGE`] working subtitles are ready for every
    /// preferred language; always true without preferred languages (nothing is downloaded then).
    pub fn is_preferred_satisfied(&self) -> bool {
        self.preferred_ready_by_slot
            .iter()
            .all(|&count| count >= PREFERRED_READY_PER_LANGUAGE)
    }

    /// Files in flight or ready, over all languages.
    pub fn active_total(&self) -> usize {
        self.active_by_slot.iter().sum()
    }

    fn accept(&mut self, track: &SubtitleTrack) -> bool {
        if track.url.trim().is_empty() || self.seen_urls.contains(&track.url) {
            return false;
        }
        let Some(slot) = self.slot_of(&track.lang) else {
            return false;
        };
        if !self.try_claim_slot(slot) {
            return false;
        }
        self.seen_urls.insert(track.url.clone());
        self.active_urls.insert(track.url.clone());
        true
    }

    /// The preferred-language slot `label` belongs to, or `None` for other languages.
    fn slot_of(&self, label: &str) -> Option<usize> {
        let rank = subtitle_rank(&self.preferred, label);
        (rank < self.preferred.len()).then_some(rank)
    }

    fn keep_in_reserve(&mut self, slot: usize, track: &SubtitleTrack) {
        let Some(reserved) = self.reserved_by_slot.get_mut(slot) else {
            return;
        };
        if *reserved < MAX_RESERVE_PER_LANGUAGE {
            *reserved += 1;
            self.seen_urls.insert(track.url.clone());
            self.reserve.push(track.clone());
        }
    }

    fn can_claim_slot(&self, slot: usize) -> bool {
        let active = self.active_by_slot.get(slot).copied().unwrap_or(usize::MAX);
        let share = self.shares.get(slot).copied().unwrap_or(0);
        let spoken_for = self.active_total() + self.room_for_others(slot);
        spoken_for < MAX_SUBTITLE_DOWNLOADS && (active < share || self.leftovers_open)
    }

    /// Slots that wait for files of the other languages that have none.
    fn room_for_others(&self, slot: usize) -> usize {
        let empty = self
            .active_by_slot
            .iter()
            .enumerate()
            .filter(|(other, active)| *other != slot && **active == 0)
            .count();
        empty * self.room_for_missing
    }

    fn try_claim_slot(&mut self, slot: usize) -> bool {
        if !self.can_claim_slot(slot) {
            return false;
        }
        match self.active_by_slot.get_mut(slot) {
            Some(active) => {
                *active += 1;
                true
            }
            None => false,
        }
    }

    fn release_slot(&mut self, label: &str) {
        if let Some(active) = self
            .slot_of(label)
            .and_then(|slot| self.active_by_slot.get_mut(slot))
        {
            *active = active.saturating_sub(1);
        }
    }

    fn promote_from_reserve(&mut self) -> Vec<SubtitleTrack> {
        let mut promoted = Vec::new();
        while let Some((index, slot)) = self.pick_best_reserve() {
            let candidate = self.reserve.remove(index);
            if let Some(reserved) = self.reserved_by_slot.get_mut(slot) {
                *reserved = reserved.saturating_sub(1);
            }
            if self.try_claim_slot(slot) {
                self.active_urls.insert(candidate.url.clone());
                promoted.push(candidate);
            }
        }
        promoted
    }

    /// The reserve track to promote next and its slot: healthy hosts first, then the language with
    /// the fewest files (so leftovers are shared fairly), then the viewer's order, then discovery order.
    fn pick_best_reserve(&self) -> Option<(usize, usize)> {
        let mut best: Option<(usize, usize, (bool, usize, usize))> = None;
        for (index, track) in self.reserve.iter().enumerate() {
            let Some(slot) = self.slot_of(&track.lang) else {
                continue;
            };
            if !self.can_claim_slot(slot) {
                continue;
            }
            let active = self.active_by_slot.get(slot).copied().unwrap_or(usize::MAX);
            let key = (self.is_failed_host(&track.url), active, slot);
            if best.is_none_or(|(_, _, best_key)| key < best_key) {
                best = Some((index, slot, key));
            }
        }
        best.map(|(index, slot, _)| (index, slot))
    }

    fn is_failed_host(&self, url: &str) -> bool {
        host_of(url).is_some_and(|host| self.failed_hosts.contains(&host))
    }
}

/// `total` split evenly over `languages`; the first languages get one more when it does not divide
/// (40 over 3 languages: 14, 13, 13). Empty without languages.
pub fn language_shares(languages: usize, total: usize) -> Vec<usize> {
    if languages == 0 {
        return Vec::new();
    }
    let base = total / languages;
    let remainder = total % languages;
    (0..languages)
        .map(|slot| base + usize::from(slot < remainder))
        .collect()
}

/// True when `label` (`"en"`, `"eng"`, `"en-US"`, `"English"`, `"English (SDH)"`) names `language`.
pub fn matches_subtitle_label(label: &str, language: &Language) -> bool {
    let trimmed = label.trim();
    if trimmed.is_empty() {
        return false;
    }
    if language.has_code(trimmed) {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    let name = language.name.to_ascii_lowercase();
    lower == name
        || lower
            .strip_prefix(&name)
            .is_some_and(|rest| rest.starts_with([' ', '-', '(', '[', '_', ':', '.']))
}

/// Lower rank downloads first: preferred languages get `0..preferred.len()`, others get `preferred.len()`.
pub fn subtitle_rank(preferred: &[Language], label: &str) -> usize {
    preferred
        .iter()
        .position(|language| matches_subtitle_label(label, language))
        .unwrap_or(preferred.len())
}

#[cfg(test)]
#[path = "subtitle_budget_tests.rs"]
mod tests;

//! TitleCache seeds for a stream open: fresh play-at-once, stale short probe.

use std::time::{Duration, Instant};

use app_services::{LinkHealth, PreferredResolution, SeekSupport, StreamChecker};
use core_model::PlayableLink;
use title_cache::{Freshness, Lookup};

use crate::checked_open::PlayingSeed;
use crate::open_run::{check_one, check_pending, OpenState};
use crate::open_types::{OpenCache, OpenHooks};

/// Plants the stream that is already playing (during Refresh Sources) so it stays in the list as
/// working and is never duplicated when the provider returns it again. It keeps what its check
/// found about skipping ahead, so the player still knows after the refresh.
pub(crate) fn plant_playing(
    state: &mut OpenState,
    playing: &PlayingSeed<'_>,
    hooks: &OpenHooks<'_>,
) {
    state.ordered.push((
        playing.link.clone(),
        Some(LinkHealth::Working {
            size_bytes: None,
            subtitles: Vec::new(),
            seek: playing.seek,
            decoding: playing.decoding,
            flaw: playing.flaw,
        }),
    ));
    state.checked = 1;
    state.working = 1;
    state.play_index = Some(0);
    state.next_to_check = 1;
    state.ready_announced = true;
    (hooks.on_progress)(state.progress());
    (hooks.on_update)(&state.snapshot());
}

/// How many saved streams to plant when the cache is fresh.
const TRUSTED_RECHECK: usize = 8;
/// How many saved streams to test first when the cache is stale.
const STALE_TEST_FIRST: usize = 3;
/// Cap for probing stale saved streams before falling through to the live search.
const STALE_TEST_SECS: u64 = 3;

pub(crate) fn plant_saved(
    state: &mut OpenState,
    open_cache: &OpenCache,
    checker: &StreamChecker,
    hooks: &OpenHooks<'_>,
) {
    let Some((freshness, seeds)) = saved_seeds(open_cache, state.rules.resolution) else {
        return;
    };
    tracing::info!(
        ?freshness,
        seeds = seeds.len(),
        "planting saved sources for open"
    );
    for link in seeds {
        state.ordered.push((link, None));
    }
    (hooks.on_progress)(state.progress());
    (hooks.on_update)(&state.snapshot());
    match freshness {
        Freshness::Fresh => {
            check_trusted_seed(state, checker, hooks);
            check_pending(state, checker, hooks);
        }
        Freshness::Stale => check_stale_seeds(state, checker, hooks),
    }
}

fn saved_seeds(
    open_cache: &OpenCache,
    preferred: PreferredResolution,
) -> Option<(Freshness, Vec<PlayableLink>)> {
    let Lookup::Hit(hit) = open_cache.cache.load(&open_cache.title_key) else {
        return None;
    };
    let take = match hit.freshness {
        Freshness::Fresh => TRUSTED_RECHECK,
        Freshness::Stale => STALE_TEST_FIRST,
    };
    let mut usable: Vec<PlayableLink> = hit
        .title
        .playing_order()
        .into_iter()
        .filter(|cached| cached.health != title_cache::LinkHealth::Broken)
        .map(|cached| cached.link.clone())
        .collect();
    // Stable: cached links matching the preferred resolution come first, keeping playing_order inside each group.
    usable.sort_by_key(|link| !preferred.matches_quality(link.quality));
    usable.truncate(take);
    (!usable.is_empty()).then_some((hit.freshness, usable))
}

/// Whether a saved source plays before the search is done: only when the search can hardly find a
/// better one, so never one that can't skip ahead or that is known to be a bad choice.
fn may_start_at_once(
    link: &PlayableLink,
    health: &LinkHealth,
    wanted: PreferredResolution,
) -> bool {
    wanted.matches_quality(link.quality)
        && health.seek().is_some_and(SeekSupport::is_seekable)
        && health.flaw().is_none()
}

fn check_trusted_seed(state: &mut OpenState, checker: &StreamChecker, hooks: &OpenHooks<'_>) {
    let Some((link, slot)) = state.ordered.first_mut() else {
        return;
    };
    let health = checker.check(link);
    let playable = state.rules.can_play(&health);
    let starts_at_once = may_start_at_once(link, &health, state.rules.resolution);
    *slot = Some(health);
    state.checked = 1;
    state.next_to_check = 1;
    if playable {
        state.working = 1;
        state.play_index = Some(0);
        if starts_at_once {
            state.announce_ready(hooks);
        }
    }
}

fn check_stale_seeds(state: &mut OpenState, checker: &StreamChecker, hooks: &OpenHooks<'_>) {
    let deadline = Instant::now() + Duration::from_secs(STALE_TEST_SECS);
    while state.next_to_check < state.ordered.len() && Instant::now() < deadline {
        if state.ready_announced {
            break;
        }
        check_one(state, checker, hooks);
        let ready_matches = state
            .play_index
            .and_then(|idx| state.ordered.get(idx))
            .and_then(|(link, health)| Some((link, health.as_ref()?)))
            .is_some_and(|(link, health)| may_start_at_once(link, health, state.rules.resolution));
        if ready_matches {
            state.announce_ready(hooks);
            break;
        }
    }
}

#[cfg(test)]
#[path = "open_seeds_tests.rs"]
mod tests;

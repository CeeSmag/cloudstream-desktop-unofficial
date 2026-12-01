//! Race-free generation-tagged lifecycle for the active stream's video interceptor and verifier
//! job, so `start_at` and `stop` never leak handles or leave two streams' hooks active at once.

use std::sync::{Mutex, PoisonError};

use core_model::PlayableLink;
use extension_api::{VerifierJobId, VideoInterceptorId};

use crate::video_interception::PlaybackLinkHooks;

#[derive(Default)]
struct ActiveHandles {
    interceptor: Option<VideoInterceptorId>,
    verifier: Option<VerifierJobId>,
}

#[derive(Default)]
struct HooksSlot {
    generation: u64,
    active: Option<ActiveHandles>,
}

/// Result of preparing link hooks for a new stream start.
pub(crate) enum PreparedHooks {
    /// Hooks are installed for `generation`; pass `interceptor_id` into `PlaybackRequest`.
    Active {
        generation: u64,
        interceptor_id: Option<String>,
    },
    /// A concurrent `stop()` or newer `start_at()` superseded this start while opening hooks.
    Superseded,
}

/// Coordinates opening, replacing, and releasing the active stream's interceptor and verifier job
/// without ever holding its mutex across RPC calls.
#[derive(Default)]
pub(crate) struct ActiveHooksState {
    slot: Mutex<HooksSlot>,
}

impl ActiveHooksState {
    /// Releases any previous hooks, opens hooks for `link`, and installs them unless superseded.
    pub(crate) fn prepare(
        &self,
        hooks: &dyn PlaybackLinkHooks,
        link: &PlayableLink,
    ) -> PreparedHooks {
        let (my_gen, previous) = self.begin_generation();
        release_handles(hooks, previous);

        let interceptor = hooks.open_interceptor(link);
        let verifier = hooks.start_verifier(link);
        let handles = ActiveHandles {
            interceptor,
            verifier,
        };

        let mut slot = self.slot.lock().unwrap_or_else(PoisonError::into_inner);
        if slot.generation != my_gen {
            drop(slot);
            release_handles(hooks, Some(handles));
            return PreparedHooks::Superseded;
        }
        let interceptor_id = handles
            .interceptor
            .as_ref()
            .map(|id| id.as_str().to_owned());
        let displaced = slot.active.replace(handles);
        drop(slot);
        release_handles(hooks, displaced);
        PreparedHooks::Active {
            generation: my_gen,
            interceptor_id,
        }
    }

    /// Releases the handles installed for `generation` (used when `player.play()` fails).
    pub(crate) fn release_if_generation(&self, hooks: &dyn PlaybackLinkHooks, generation: u64) {
        let taken = {
            let mut slot = self.slot.lock().unwrap_or_else(PoisonError::into_inner);
            if slot.generation == generation {
                slot.active.take()
            } else {
                None
            }
        };
        release_handles(hooks, taken);
    }

    /// Bumps generation (cancelling any in-flight `prepare`) and releases active handles.
    pub(crate) fn release_all(&self, hooks: &dyn PlaybackLinkHooks) {
        let (_, previous) = self.begin_generation();
        release_handles(hooks, previous);
    }

    fn begin_generation(&self) -> (u64, Option<ActiveHandles>) {
        let mut slot = self.slot.lock().unwrap_or_else(PoisonError::into_inner);
        slot.generation = slot.generation.wrapping_add(1);
        (slot.generation, slot.active.take())
    }
}

fn release_handles(hooks: &dyn PlaybackLinkHooks, handles: Option<ActiveHandles>) {
    let Some(handles) = handles else {
        return;
    };
    if let Some(id) = handles.verifier {
        hooks.cancel_verifier(&id);
    }
    if let Some(id) = handles.interceptor {
        hooks.close_interceptor(&id);
    }
}

#[cfg(test)]
#[path = "playback_hooks_state_tests.rs"]
mod tests;

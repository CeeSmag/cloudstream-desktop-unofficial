//! Coalesced single-frame delivery queue for decoded poster tiles.
//!
//! `ArtworkLoader` workers build `StoredPixels` off the UI thread and push into this bounded queue.
//! At most one `upgrade_in_event_loop` wakeup is ever in flight at a time, so a burst of 20-40 fast
//! `.px` disk hits applies onto Slint models in 1-2 frames instead of 30+ staggered repaints.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};

use super::asset_store::{AssetKey, StoredPixels};
use super::poster_hydrate::PosterSlot;

/// Hard upper bound on queued decoded posters awaiting the next UI-thread drain.
pub(crate) const MAX_PENDING_POSTERS: usize = 256;

/// One decoded poster ready to apply on the UI thread.
pub(crate) struct ReadyPoster {
    pub(crate) slot: PosterSlot,
    pub(crate) key: AssetKey,
    pub(crate) pixels: StoredPixels,
}

#[derive(Default)]
struct BatchInner {
    items: VecDeque<ReadyPoster>,
    wake_scheduled: bool,
}

/// Thread-safe coalescing queue shared between `ArtworkLoader` callbacks and the UI thread.
#[derive(Clone, Default)]
pub(crate) struct PosterDeliveryBatch(Arc<Mutex<BatchInner>>);

impl PosterDeliveryBatch {
    /// Queues `ready` (evicting the oldest item if at [`MAX_PENDING_POSTERS`]) and returns `true`
    /// only when the caller must schedule a UI-thread drain callback.
    pub(crate) fn push(&self, ready: ReadyPoster) -> bool {
        let mut inner = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if inner.items.len() >= MAX_PENDING_POSTERS {
            let _ = inner.items.pop_front();
        }
        inner.items.push_back(ready);
        if inner.wake_scheduled {
            false
        } else {
            inner.wake_scheduled = true;
            true
        }
    }

    /// Resets the wake flag and returns every queued poster in arrival order.
    pub(crate) fn drain(&self) -> Vec<ReadyPoster> {
        let mut inner = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        inner.wake_scheduled = false;
        inner.items.drain(..).collect()
    }

    /// Clears wake scheduling if posting to the UI event loop failed (e.g. window closed).
    pub(crate) fn cancel_wake(&self) {
        let mut inner = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        inner.wake_scheduled = false;
    }

    /// Drops every queued poster immediately (used when suspending artwork for playback).
    pub(crate) fn clear(&self) {
        let mut inner = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        inner.items.clear();
        inner.items.shrink_to_fit();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Barrier, Condvar, Mutex};
    use std::time::{Duration, Instant};

    use slint::{Rgb8Pixel, SharedPixelBuffer};

    use super::*;
    use crate::ui_events::PosterKind;

    fn sample_ready(index: usize) -> ReadyPoster {
        let pixel = StoredPixels::Rgb8(SharedPixelBuffer::<Rgb8Pixel>::clone_from_slice(
            &[10, 20, 30],
            1,
            1,
        ));
        ReadyPoster {
            slot: PosterSlot {
                kind: PosterKind::Shelf,
                shelf: 0,
                index,
                url: format!("https://img.test/{index}.jpg"),
            },
            key: crate::bridge::asset_store::tile_key(&format!("https://img.test/{index}.jpg")),
            pixels: pixel,
        }
    }

    #[test]
    fn push_coalesces_multiple_arrivals_into_one_wake_and_caps_queue() {
        let batch = PosterDeliveryBatch::default();
        assert!(batch.push(sample_ready(0)), "first push schedules wake");
        for idx in 1..(MAX_PENDING_POSTERS + 20) {
            assert!(!batch.push(sample_ready(idx)), "subsequent pushes coalesce");
        }
        let drained = batch.drain();
        assert_eq!(drained.len(), MAX_PENDING_POSTERS);
        assert_eq!(drained.first().expect("first").slot.index, 20);
        assert!(batch.push(sample_ready(999)), "next push re-arms wake");
        batch.clear();
        assert!(batch.drain().is_empty());
    }

    #[test]
    fn concurrent_producers_and_draining_consumer_never_lose_a_wakeup() {
        let batch = PosterDeliveryBatch::default();
        let wakes = Arc::new((Mutex::new(0usize), Condvar::new()));
        let delivered = Arc::new(AtomicUsize::new(0));
        let done_producers = Arc::new(AtomicUsize::new(0));
        let producers = 8usize;
        let per_producer = 30usize;
        let expected = producers * per_producer;
        let barrier = Arc::new(Barrier::new(producers + 1));

        let consumer = {
            let batch = batch.clone();
            let wakes = Arc::clone(&wakes);
            let delivered = Arc::clone(&delivered);
            let done_producers = Arc::clone(&done_producers);
            let barrier = Arc::clone(&barrier);
            std::thread::spawn(move || {
                barrier.wait();
                let deadline = Instant::now() + Duration::from_secs(5);
                loop {
                    let (lock, cv) = &*wakes;
                    let mut pending_wakes = lock.lock().expect("wakes");
                    while *pending_wakes == 0 {
                        if done_producers.load(Ordering::Acquire) == producers
                            && delivered.load(Ordering::Acquire) >= expected
                        {
                            return;
                        }
                        assert!(Instant::now() < deadline, "consumer timed out: lost wakeup");
                        let (guard, _) = cv
                            .wait_timeout(pending_wakes, Duration::from_millis(20))
                            .expect("wait");
                        pending_wakes = guard;
                    }
                    *pending_wakes -= 1;
                    drop(pending_wakes);
                    let items = batch.drain();
                    delivered.fetch_add(items.len(), Ordering::Release);
                }
            })
        };

        let handles: Vec<_> = (0..producers)
            .map(|pid| {
                let batch = batch.clone();
                let wakes = Arc::clone(&wakes);
                let done_producers = Arc::clone(&done_producers);
                let barrier = Arc::clone(&barrier);
                std::thread::spawn(move || {
                    barrier.wait();
                    for idx in 0..per_producer {
                        if batch.push(sample_ready(pid * 1000 + idx)) {
                            let (lock, cv) = &*wakes;
                            *lock.lock().expect("wakes") += 1;
                            cv.notify_one();
                        }
                    }
                    done_producers.fetch_add(1, Ordering::Release);
                    wakes.1.notify_one();
                })
            })
            .collect();

        for handle in handles {
            handle.join().expect("producer finished");
        }
        consumer.join().expect("consumer finished");
        assert!(batch.drain().is_empty(), "no undrained posters remain");
    }
}

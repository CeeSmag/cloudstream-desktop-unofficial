//! Single-thread coalescing worker that drives an [`AwakeBackend`].

use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::{self, JoinHandle};

/// Platform-specific display and idle wake-lock implementation.
pub(crate) trait AwakeBackend: Send + 'static {
    /// Active lock token held on the worker thread until released.
    type Guard;

    /// Acquires the OS wake lock. Returns `None` if no OS inhibitor is available.
    fn acquire(&mut self) -> Option<Self::Guard>;

    /// Releases a previously acquired OS wake lock.
    fn release(&mut self, guard: Self::Guard);
}

#[derive(Default)]
struct WorkerState {
    desired: bool,
    applied: bool,
    shutdown: bool,
}

struct SharedSignal {
    state: Mutex<WorkerState>,
    changed: Condvar,
}

impl SharedSignal {
    fn new() -> Self {
        Self {
            state: Mutex::new(WorkerState::default()),
            changed: Condvar::new(),
        }
    }

    fn set_desired(&self, active: bool) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if state.shutdown || state.desired == active {
            return;
        }
        state.desired = active;
        self.changed.notify_all();
    }

    fn mark_applied(&self, applied: bool) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.applied = applied;
        self.changed.notify_all();
    }

    fn request_shutdown(&self) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.desired = false;
        state.shutdown = true;
        self.changed.notify_all();
    }

    /// Waits until either shutdown is requested or `desired` differs from `applied`.
    fn wait_for_change(&self) -> Option<bool> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        while !state.shutdown && state.desired == state.applied {
            state = self
                .changed
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
        (!state.shutdown).then_some(state.desired)
    }

    #[cfg(test)]
    fn wait_until_settled(&self, expected: bool) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        while !state.shutdown && state.applied != expected {
            state = self
                .changed
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }
}

/// Owns the dedicated background thread and releases OS locks cleanly on [`Drop`].
pub(crate) struct WorkerHandle {
    signal: Arc<SharedSignal>,
    thread: Option<JoinHandle<()>>,
}

impl WorkerHandle {
    pub(crate) fn spawn<B: AwakeBackend>(backend: B) -> Self {
        let signal = Arc::new(SharedSignal::new());
        let worker_signal = Arc::clone(&signal);
        let thread = thread::Builder::new()
            .name("display-awake".to_owned())
            .spawn(move || run_worker(backend, &worker_signal))
            .map_err(|error| {
                tracing::warn!(%error, "could not start display-awake worker thread");
            })
            .ok();
        Self { signal, thread }
    }

    pub(crate) fn set_active(&self, active: bool) {
        self.signal.set_desired(active);
    }

    #[cfg(test)]
    pub(crate) fn wait_until_settled(&self, expected: bool) {
        self.signal.wait_until_settled(expected);
    }
}

impl Drop for WorkerHandle {
    fn drop(&mut self) {
        self.signal.request_shutdown();
        if let Some(handle) = self.thread.take() {
            if handle.join().is_err() {
                tracing::warn!("display-awake worker thread panicked during shutdown");
            }
        }
    }
}

fn run_worker<B: AwakeBackend>(mut backend: B, signal: &SharedSignal) {
    let mut guard: Option<B::Guard> = None;

    while let Some(target) = signal.wait_for_change() {
        if target {
            if guard.is_none() {
                guard = backend.acquire();
            }
            signal.mark_applied(true);
        } else {
            if let Some(active_guard) = guard.take() {
                backend.release(active_guard);
            }
            signal.mark_applied(false);
        }
    }

    if let Some(active_guard) = guard.take() {
        backend.release(active_guard);
    }
}

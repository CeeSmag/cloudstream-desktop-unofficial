//! Keeps the operating system display and power manager active while a video is playing.
//!
//! All OS calls run on a dedicated background worker thread so blocking IPC (Linux D-Bus/X11)
//! never stalls the UI thread and thread-affine Win32 state (`SetThreadExecutionState`) is always
//! acquired and released on the same thread.

#[cfg(target_os = "linux")]
mod linux_backend;
#[cfg(target_os = "linux")]
mod linux_dbus;
#[cfg(target_os = "linux")]
mod linux_x11;
#[cfg(windows)]
mod windows_backend;
mod worker;

use worker::{AwakeBackend, WorkerHandle};

/// Handle that controls an OS-level display and idle wake lock on a dedicated worker thread.
///
/// Dropping the handle immediately releases any held OS lock and joins the worker thread.
pub struct DisplayAwake {
    worker: WorkerHandle,
}

impl DisplayAwake {
    /// Starts the background worker with the current platform's OS wake-lock backend.
    pub fn start(app_name: &'static str, reason: &'static str) -> Self {
        #[cfg(windows)]
        let backend = {
            let _ = (app_name, reason);
            windows_backend::WindowsBackend::new()
        };
        #[cfg(target_os = "linux")]
        let backend = linux_backend::LinuxBackend::new(app_name, reason);
        #[cfg(not(any(windows, target_os = "linux")))]
        let backend = NoopBackend {
            _app_name: app_name,
            _reason: reason,
        };
        Self::with_backend(backend)
    }

    /// Starts the background worker over a custom [`AwakeBackend`] (used in tests).
    pub(crate) fn with_backend<B: AwakeBackend>(backend: B) -> Self {
        Self {
            worker: WorkerHandle::spawn(backend),
        }
    }

    /// Requests the wake lock to become active (`true`) or inactive (`false`).
    ///
    /// Non-blocking: rapid toggles coalesce so the worker only applies the latest desired state.
    pub fn set_active(&self, active: bool) {
        self.worker.set_active(active);
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
struct NoopBackend {
    _app_name: &'static str,
    _reason: &'static str,
}

#[cfg(not(any(windows, target_os = "linux")))]
impl AwakeBackend for NoopBackend {
    type Guard = ();

    fn acquire(&mut self) -> Option<Self::Guard> {
        tracing::debug!("display awake has no backend on this operating system");
        None
    }

    fn release(&mut self, _guard: Self::Guard) {}
}

#[cfg(test)]
#[path = "worker_tests.rs"]
mod tests;

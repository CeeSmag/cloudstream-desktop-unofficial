//! Windows wake-lock backend using Win32 `SetThreadExecutionState`.
//!
//! `SetThreadExecutionState` is thread-affine; [`crate::worker`] guarantees every `acquire` and
//! `release` call executes on the same dedicated OS thread, and thread exit automatically clears
//! any held execution state if the process terminates unexpectedly.

use windows_sys::Win32::System::Power::{
    SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED,
};

use crate::worker::AwakeBackend;

const ACTIVE_FLAGS: u32 = ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED;
const CLEAR_FLAGS: u32 = ES_CONTINUOUS;

/// Windows display and system wake-lock backend.
pub(crate) struct WindowsBackend;

/// Token proving `SetThreadExecutionState` was activated on the worker thread.
pub(crate) struct WindowsGuard;

impl WindowsBackend {
    pub(crate) fn new() -> Self {
        Self
    }
}

impl AwakeBackend for WindowsBackend {
    type Guard = WindowsGuard;

    fn acquire(&mut self) -> Option<Self::Guard> {
        let previous = set_execution_state(ACTIVE_FLAGS);
        if previous == 0 {
            tracing::warn!("SetThreadExecutionState failed to activate display wake lock");
            return None;
        }
        tracing::debug!(
            previous,
            "windows display and system wake lock acquired via SetThreadExecutionState"
        );
        Some(WindowsGuard)
    }

    fn release(&mut self, _guard: Self::Guard) {
        let previous = set_execution_state(CLEAR_FLAGS);
        if previous == 0 {
            tracing::warn!("SetThreadExecutionState failed to clear display wake lock");
            return;
        }
        tracing::debug!(
            previous,
            "windows display and system wake lock released via SetThreadExecutionState"
        );
    }
}

#[allow(unsafe_code)]
fn set_execution_state(flags: u32) -> u32 {
    // SAFETY: `SetThreadExecutionState` takes a plain `u32` bitmask value with no pointers or
    // memory ownership requirements and updates only the calling thread's power execution flags.
    unsafe { SetThreadExecutionState(flags) }
}

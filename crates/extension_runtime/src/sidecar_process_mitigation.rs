//! The Windows process mitigation a sandboxed plugin JVM is started with, and how its state is read back.
//!
//! Windows turns on *strict handle checks* by itself for every AppContainer process: any use of a handle
//! that is already closed raises `EXCEPTION_INVALID_HANDLE` and ends the process. The JVM is built on the
//! opposite contract: to cancel a blocking connect or read on Windows, the JDK closes the socket's handle
//! from another thread and expects the blocked call to fail with an error. With the check on, a cancelled
//! or timed-out request kills the whole plugin (seen: `sun.nio.ch.Net.pollConnect` -> `WS2_32` ->
//! `ntdll`, `0xc0000008`, when the viewer left a title while its stream search was still connecting).
//!
//! So the sandboxed JVM is created with the check explicitly off. The check only *detects* handle misuse;
//! the isolation stays: the AppContainer filesystem jail, the memory-capped kill-on-close Job Object and
//! the bytecode sandbox. Pure: no Windows calls here, so it is tested on every OS.

/// `PROC_THREAD_ATTRIBUTE_MITIGATION_POLICY` (`ProcThreadAttributeMitigationPolicy` = 7, input only).
pub(crate) const PROC_THREAD_ATTRIBUTE_MITIGATION_POLICY: usize = 0x0002_0007;

/// `PROCESS_CREATION_MITIGATION_POLICY_STRICT_HANDLE_CHECKS_ALWAYS_OFF` (`winnt.h`): bits 24-25 set to 2.
const STRICT_HANDLE_CHECKS_ALWAYS_OFF: u64 = 0x0000_0002 << 24;

/// `ProcessStrictHandleCheckPolicy` in the `PROCESS_MITIGATION_POLICY` enumeration.
pub(crate) const PROCESS_STRICT_HANDLE_CHECK_POLICY: i32 = 3;

/// `RaiseExceptionOnInvalidHandleReference`, bit 0 of `PROCESS_MITIGATION_STRICT_HANDLE_CHECK_POLICY`.
const RAISE_ON_INVALID_HANDLE: u32 = 0x1;

/// The mitigation flags a sandboxed plugin JVM is created with.
pub(crate) fn creation_policy() -> u64 {
    STRICT_HANDLE_CHECKS_ALWAYS_OFF
}

/// Whether a process dies on the use of a closed handle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StrictHandleChecks {
    /// A closed handle makes the call fail; the JVM's cancellation works.
    Off,
    /// A closed handle ends the process.
    On,
}

impl StrictHandleChecks {
    /// Reads the flags `GetProcessMitigationPolicy(ProcessStrictHandleCheckPolicy)` returns.
    pub(crate) fn from_flags(flags: u32) -> Self {
        if flags & RAISE_ON_INVALID_HANDLE == 0 {
            Self::Off
        } else {
            Self::On
        }
    }
}

/// Logs the state a sandboxed plugin JVM got. The plugin starts either way: with the check on it works
/// until a request is cancelled mid-connect, which is how it ran before this policy was set.
pub(crate) fn report(pid: u32, state: StrictHandleChecks) {
    match state {
        StrictHandleChecks::Off => {
            tracing::debug!(pid, "sandboxed sidecar runs without strict handle checks");
        }
        StrictHandleChecks::On => tracing::warn!(
            pid,
            "Windows kept strict handle checks on for the sandboxed sidecar; cancelling a network call may end this plugin's process"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tracing::Level;

    #[test]
    fn the_policy_asks_for_strict_handle_checks_always_off() {
        // winnt.h: PROCESS_CREATION_MITIGATION_POLICY_STRICT_HANDLE_CHECKS_MASK = 3 << 24, ALWAYS_OFF = 2 << 24.
        assert_eq!(creation_policy(), 0x0200_0000);
        assert_eq!(
            creation_policy() & (0x3 << 24),
            0x2 << 24,
            "ALWAYS_OFF, not ALWAYS_ON"
        );
        assert_eq!(
            creation_policy() & !(0x3 << 24),
            0,
            "no other mitigation is touched"
        );
        assert_eq!(PROC_THREAD_ATTRIBUTE_MITIGATION_POLICY, 0x0002_0007);
        assert_eq!(PROCESS_STRICT_HANDLE_CHECK_POLICY, 3);
    }

    #[test]
    fn only_the_raise_bit_turns_the_check_on() {
        assert_eq!(StrictHandleChecks::from_flags(0), StrictHandleChecks::Off);
        assert_eq!(StrictHandleChecks::from_flags(0x1), StrictHandleChecks::On);
        assert_eq!(StrictHandleChecks::from_flags(0x3), StrictHandleChecks::On);
        assert_eq!(
            StrictHandleChecks::from_flags(0x2),
            StrictHandleChecks::Off,
            "'permanently enabled' alone raises nothing"
        );
    }

    #[test]
    fn a_check_windows_kept_on_is_a_warning_and_off_is_only_detail() {
        let ((), off) = log_capture::captured(|| report(7, StrictHandleChecks::Off));
        assert!(off.nothing_above(Level::DEBUG), "{off:?}");
        let ((), on) = log_capture::captured(|| report(7, StrictHandleChecks::On));
        assert_eq!(on.count(Level::WARN), 1, "{on:?}");
        assert!(on.text.contains("strict handle checks"), "{on:?}");
    }
}

//! A sandboxed plugin JVM may not start another program: the policy it is created with, and how it is
//! read back before it runs.
//!
//! Plugins never need a program of their own, so Windows is asked to refuse them all. That makes every way
//! round the checks inside the JVM worthless when it ends in "start a program". Two independent limits:
//!
//! 1. **The child process policy**, part of the process from its creation. It belongs to the token, so it
//!    holds for every way a process can be created by the JVM or by native code in it. Microsoft calls it
//!    effective only where no other process can be opened with the right to create processes, which is why
//!    it is set for AppContainer processes only.
//! 2. **An active process limit of one** in the job (`sidecar_job_object.rs`), given before the first
//!    instruction runs. It also holds where Windows does not know the policy.
//!
//! The policy counts Windows' console host too: a console program that is given a console then ends at once
//! with `0xc0000142`. So the JVM starts with no console at all (`DETACHED_PROCESS`).
//! Pure: no Windows calls here, so it is tested on every OS.

/// `PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY` (`ProcThreadAttributeChildProcessPolicy` = 14, input only).
pub(crate) const PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY: usize = 0x0002_000E;

/// `PROCESS_CREATION_CHILD_PROCESS_RESTRICTED` (`WinBase.h`); the attribute's value is a `DWORD`.
pub(crate) const CHILD_PROCESS_RESTRICTED: u32 = 0x1;

/// `ProcessChildProcessPolicy` in the `PROCESS_MITIGATION_POLICY` enumeration.
pub(crate) const PROCESS_CHILD_PROCESS_POLICY: i32 = 13;

/// `NoChildProcessCreation`, bit 0 of `PROCESS_MITIGATION_CHILD_PROCESS_POLICY`.
const NO_CHILD_PROCESS_CREATION: u32 = 0x1;

/// `UpdateProcThreadAttribute` on a Windows that does not know the attribute.
const ERROR_NOT_SUPPORTED: u32 = 50;

/// `GetProcessMitigationPolicy` on a Windows that does not know the policy.
const ERROR_INVALID_PARAMETER: u32 = 87;

/// What Windows did with the wish for the policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PolicyRequest {
    /// The process is created with it.
    Accepted,
    /// Windows before 10: the job's limit of one process holds alone.
    UnknownToWindows,
}

impl PolicyRequest {
    /// Reads the outcome of adding the attribute; any other failure is one of the start itself.
    pub(crate) fn from_outcome(outcome: Result<(), u32>) -> Result<Self, u32> {
        match outcome {
            Ok(()) => Ok(Self::Accepted),
            Err(ERROR_NOT_SUPPORTED) => Ok(Self::UnknownToWindows),
            Err(code) => Err(code),
        }
    }
}

/// What refuses a program to a sandboxed plugin that is about to run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ProgramsRefusedBy {
    /// The policy, seen on the process itself, and the job.
    PolicyAndJob,
    /// The job alone: this Windows cannot set the policy, or cannot tell whether it is set.
    JobOnly,
}

/// Judges the policy read back from the suspended process: its flags, or the Win32 error of reading them.
/// An error means the process must not run: Windows took the policy and does not apply it, or something
/// unexpected keeps us from knowing.
pub(crate) fn judge(
    request: PolicyRequest,
    read_back: Result<u32, u32>,
) -> Result<ProgramsRefusedBy, String> {
    match (request, read_back) {
        (PolicyRequest::UnknownToWindows, _)
        | (PolicyRequest::Accepted, Err(ERROR_INVALID_PARAMETER)) => Ok(ProgramsRefusedBy::JobOnly),
        (PolicyRequest::Accepted, Ok(flags)) if flags & NO_CHILD_PROCESS_CREATION != 0 => {
            Ok(ProgramsRefusedBy::PolicyAndJob)
        }
        (PolicyRequest::Accepted, Ok(flags)) => Err(format!(
            "Windows took the child process policy but does not apply it (flags {flags:#x})"
        )),
        (PolicyRequest::Accepted, Err(code)) => Err(format!(
            "the child process policy cannot be read back (Win32 {code})"
        )),
    }
}

/// Logs what keeps a sandboxed plugin from starting programs.
pub(crate) fn report(pid: u32, refused_by: ProgramsRefusedBy) {
    match refused_by {
        ProgramsRefusedBy::PolicyAndJob => {
            tracing::debug!(pid, "sandboxed sidecar cannot start other programs");
        }
        ProgramsRefusedBy::JobOnly => tracing::warn!(
            pid,
            "this Windows does not show a child process policy; only the job's limit of one process keeps the sandboxed sidecar from starting programs"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tracing::Level;

    #[test]
    fn the_values_are_those_of_the_windows_headers() {
        // WinBase.h: ProcThreadAttributeValue(14, thread = FALSE, input = TRUE, additive = FALSE).
        assert_eq!(PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY, 14 | 0x0002_0000);
        assert_eq!(
            CHILD_PROCESS_RESTRICTED, 0x1,
            "RESTRICTED; 0x2 would be OVERRIDE, which allows programs"
        );
        assert_eq!(PROCESS_CHILD_PROCESS_POLICY, 13);
    }

    #[test]
    fn only_a_windows_that_does_not_know_the_policy_may_do_without_it() {
        assert_eq!(
            PolicyRequest::from_outcome(Ok(())),
            Ok(PolicyRequest::Accepted)
        );
        assert_eq!(
            PolicyRequest::from_outcome(Err(ERROR_NOT_SUPPORTED)),
            Ok(PolicyRequest::UnknownToWindows)
        );
        assert_eq!(PolicyRequest::from_outcome(Err(5)), Err(5));
    }

    #[test]
    fn a_policy_seen_on_the_process_lets_it_run() {
        for flags in [0x1, 0x5] {
            assert_eq!(
                judge(PolicyRequest::Accepted, Ok(flags)),
                Ok(ProgramsRefusedBy::PolicyAndJob)
            );
        }
    }

    #[test]
    fn a_policy_that_was_taken_and_is_not_there_stops_the_start() {
        // 0x2 only writes an audit entry and refuses nothing.
        for flags in [0x0, 0x2] {
            let refusal = judge(PolicyRequest::Accepted, Ok(flags)).expect_err("must not run");
            assert!(refusal.contains("does not apply it"), "{refusal}");
        }
    }

    #[test]
    fn a_policy_that_cannot_be_read_stops_the_start_unless_windows_does_not_know_the_question() {
        let refusal = judge(PolicyRequest::Accepted, Err(5)).expect_err("must not run");
        assert!(refusal.contains("Win32 5"), "{refusal}");
        assert_eq!(
            judge(PolicyRequest::Accepted, Err(ERROR_INVALID_PARAMETER)),
            Ok(ProgramsRefusedBy::JobOnly)
        );
    }

    #[test]
    fn a_windows_without_the_policy_runs_on_the_job_limit_whatever_it_reads() {
        for read_back in [Ok(0), Ok(1), Err(5), Err(ERROR_INVALID_PARAMETER)] {
            assert_eq!(
                judge(PolicyRequest::UnknownToWindows, read_back),
                Ok(ProgramsRefusedBy::JobOnly)
            );
        }
    }

    #[test]
    fn doing_with_the_job_alone_is_a_warning() {
        let ((), both) = log_capture::captured(|| report(7, ProgramsRefusedBy::PolicyAndJob));
        assert!(both.nothing_above(Level::DEBUG), "{both:?}");
        let ((), job) = log_capture::captured(|| report(7, ProgramsRefusedBy::JobOnly));
        assert_eq!(job.count(Level::WARN), 1, "{job:?}");
    }
}

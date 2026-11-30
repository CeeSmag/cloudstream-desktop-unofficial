//! A plugin JVM that crashes: where its report goes, and how its header on the reply channel is read.
//!
//! When HotSpot dies (a native fault, `EXCEPTION_INVALID_HANDLE`, an internal error) it prints a short
//! header on **stdout** and writes the full report to a file. stdout is the sidecar's JSON-lines reply
//! channel, and no JVM option moves that header (`-XX:+DisplayVMOutputToStderr` does not: the stream is
//! chosen before the options are read; measured on JDK 21). So:
//! - the full report goes to the sidecar's data folder, which the sandbox may write
//!   ([`crash_report_options`]); by default it landed in the AppContainer profile's temp folder;
//! - the reader of stdout recognises the header ([`StdoutLine`]) and logs it once as the plugin's
//!   crash, with the problem, the faulting frame and the report's path ([`CrashHeader`]), instead of
//!   handing each line to a waiting call as an unreadable reply.

use std::path::Path;

/// File name of the full crash report; the JVM replaces `%p` with the process id.
const REPORT_FILE: &str = "hs_err_pid%p.log";

/// The header's first sentence, after which the problem line follows.
const HEADER_START: &str = "A fatal error has been detected by the Java Runtime Environment";
/// The line before the faulting frame.
const FRAME_LABEL: &str = "Problematic frame:";
/// The line before the report file's path.
const REPORT_LABEL: &str = "An error report file with more information is saved as:";
/// The start of the note HotSpot prints for every other thread that faulted meanwhile.
const OTHER_THREAD_START: &str = "[thread ";
/// The end of that note.
const OTHER_THREAD_END: &str = "also had an error]";
/// Most header lines kept for the log line (a real header has about twenty).
const MAX_HEADER_LINES: usize = 40;

/// The JVM option that writes the full crash report into `data_dir` (quoted, like the data dir).
pub(crate) fn crash_report_options(data_dir: &Path) -> String {
    format!("-XX:ErrorFile=\"{}\"", data_dir.join(REPORT_FILE).display())
}

/// What one line on the sidecar's stdout is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StdoutLine {
    /// A JSON reply: the protocol.
    Reply,
    /// Part of HotSpot's fatal-error header.
    CrashHeader,
    /// Anything else (nothing writes it in a working sidecar: plugins' output goes to stderr).
    Stray,
}

impl StdoutLine {
    /// Sorts one stdout line.
    pub(crate) fn of(line: &str) -> Self {
        let text = line.trim_start();
        if text.starts_with('{') {
            Self::Reply
        } else if text.starts_with('#') || is_other_thread_note(text) {
            Self::CrashHeader
        } else {
            Self::Stray
        }
    }
}

fn is_other_thread_note(text: &str) -> bool {
    text.starts_with(OTHER_THREAD_START) && text.contains(OTHER_THREAD_END)
}

/// The header lines of one crash, gathered until the pipe closes.
#[derive(Debug, Default)]
pub(crate) struct CrashHeader {
    lines: Vec<String>,
    other_threads: usize,
}

/// What a crash header says, for the log.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct CrashSummary {
    /// The exception or internal error, e.g. `EXCEPTION_INVALID_HANDLE (0xc0000008) at pc=…`.
    pub(crate) problem: Option<String>,
    /// The faulting frame, e.g. `C  [ntdll.dll+0x16a4fa]`.
    pub(crate) frame: Option<String>,
    /// Where the full report was written.
    pub(crate) report: Option<String>,
    /// How many other threads faulted while the report was written.
    pub(crate) other_threads: usize,
}

impl CrashHeader {
    /// Adds one [`StdoutLine::CrashHeader`] line.
    pub(crate) fn push(&mut self, line: &str) {
        self.other_threads += line.matches(OTHER_THREAD_END).count();
        let text = without_thread_notes(line);
        if !text.is_empty() && self.lines.len() < MAX_HEADER_LINES {
            self.lines.push(text);
        }
    }

    /// True when no header line was seen.
    pub(crate) fn is_empty(&self) -> bool {
        self.lines.is_empty() && self.other_threads == 0
    }

    /// Reads the problem, the faulting frame and the report's path out of the header.
    pub(crate) fn summary(&self) -> CrashSummary {
        let texts: Vec<&str> = self.lines.iter().map(|line| content(line)).collect();
        CrashSummary {
            problem: after_header_start(&texts),
            frame: line_after(&texts, FRAME_LABEL),
            report: line_after(&texts, REPORT_LABEL),
            other_threads: self.other_threads,
        }
    }

    /// Logs the crash once and forgets it.
    pub(crate) fn report_and_clear(&mut self) {
        if self.is_empty() {
            return;
        }
        let summary = self.summary();
        tracing::error!(
            target: "sidecar",
            problem = summary.problem.as_deref().unwrap_or("unknown"),
            frame = summary.frame.as_deref().unwrap_or("unknown"),
            report = summary.report.as_deref().unwrap_or("not written"),
            other_threads = summary.other_threads,
            "the plugin's JVM crashed"
        );
        *self = Self::default();
    }
}

/// The line with every `[thread N also had an error]` note taken out (HotSpot glues them anywhere).
fn without_thread_notes(line: &str) -> String {
    let mut text = line.to_owned();
    while let Some(start) = text.find(OTHER_THREAD_START) {
        let Some(length) = text
            .get(start..)
            .and_then(|rest| rest.find(OTHER_THREAD_END))
        else {
            break;
        };
        text.replace_range(start..start + length + OTHER_THREAD_END.len(), "");
    }
    text.trim().to_owned()
}

/// A header line without its leading `#` marks and spaces.
fn content(line: &str) -> &str {
    line.trim_start_matches('#').trim()
}

fn after_header_start(texts: &[&str]) -> Option<String> {
    let start = texts
        .iter()
        .position(|text| text.starts_with(HEADER_START))?;
    texts
        .iter()
        .skip(start + 1)
        .find(|text| !text.is_empty())
        .map(|text| (*text).to_owned())
}

fn line_after(texts: &[&str], label: &str) -> Option<String> {
    let at = texts.iter().position(|text| *text == label)?;
    texts
        .get(at + 1)
        .filter(|text| !text.is_empty())
        .map(|text| (*text).to_owned())
}

#[cfg(test)]
#[path = "jvm_crash_report_tests.rs"]
mod tests;

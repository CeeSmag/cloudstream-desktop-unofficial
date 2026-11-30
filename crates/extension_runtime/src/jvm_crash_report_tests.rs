use std::path::PathBuf;
use std::process::Command;

use super::*;

/// The header of the viewer's crash (Windows, JDK 21), with HotSpot's glued thread notes.
const HEADER: &str = r"#
# A fatal error has been detected by the Java Runtime Environment:
#
#  EXCEPTION_INVALID_HANDLE (0xc0000008) at pc=0x00007ff8d15da4fa, pid=11132, tid=23780
#
# JRE version: OpenJDK Runtime Environment (21.0.13.1+2) (build 21.0.13.1+2-LTS)
# Problematic frame:
# C  [ntdll.dll+0x16a4fa][thread 34272 also had an error]
#
[thread 16244 also had an error][thread 15192 also had an error]
# An error report file with more information is saved as:
# C:\data\sidecar\hs_err_pid11132.log
#";

fn header_of(text: &str) -> CrashHeader {
    let mut header = CrashHeader::default();
    for line in text.lines() {
        assert_eq!(StdoutLine::of(line), StdoutLine::CrashHeader, "{line}");
        header.push(line);
    }
    header
}

#[test]
fn the_report_option_is_quoted_and_inside_the_data_dir() {
    let report = Path::new("/my data/sidecar").join("hs_err_pid%p.log");
    assert_eq!(
        crash_report_options(Path::new("/my data/sidecar")),
        format!("-XX:ErrorFile=\"{}\"", report.display())
    );
}

#[test]
fn stdout_lines_are_replies_crash_header_or_stray() {
    assert_eq!(
        StdoutLine::of(r#"{"id":1,"result":null}"#),
        StdoutLine::Reply
    );
    assert_eq!(StdoutLine::of("  {\"id\":2}"), StdoutLine::Reply);
    assert_eq!(StdoutLine::of("#"), StdoutLine::CrashHeader);
    assert_eq!(
        StdoutLine::of("[thread 440 also had an error]"),
        StdoutLine::CrashHeader
    );
    assert_eq!(
        StdoutLine::of("[main] INFO this is not json"),
        StdoutLine::Stray
    );
    assert_eq!(StdoutLine::of("[thread pool] busy"), StdoutLine::Stray);
    assert_eq!(StdoutLine::of(""), StdoutLine::Stray);
}

#[test]
fn the_summary_names_the_problem_the_frame_and_the_report() {
    assert_eq!(
        header_of(HEADER).summary(),
        CrashSummary {
            problem: Some(
                "EXCEPTION_INVALID_HANDLE (0xc0000008) at pc=0x00007ff8d15da4fa, pid=11132, tid=23780"
                    .to_owned()
            ),
            frame: Some("C  [ntdll.dll+0x16a4fa]".to_owned()),
            report: Some(r"C:\data\sidecar\hs_err_pid11132.log".to_owned()),
            other_threads: 3,
        }
    );
}

#[test]
fn a_cut_header_still_gives_what_it_has() {
    let header =
        header_of("#\n# A fatal error has been detected by the Java Runtime Environment:\n#");
    assert_eq!(header.summary(), CrashSummary::default());
    assert!(!header.is_empty());
    assert!(CrashHeader::default().is_empty());
}

#[test]
fn a_header_is_logged_once_as_an_error_and_then_forgotten() {
    let mut header = header_of(HEADER);
    let ((), logged) = log_capture::captured(|| {
        header.report_and_clear();
        header.report_and_clear();
    });
    assert_eq!(logged.count(tracing::Level::ERROR), 1, "{logged:?}");
    assert!(
        logged.text.contains("EXCEPTION_INVALID_HANDLE"),
        "{logged:?}"
    );
    assert!(logged.text.contains("hs_err_pid11132.log"), "{logged:?}");
    assert!(header.is_empty());
}

#[test]
fn an_endless_header_is_kept_within_bounds() {
    let mut header = CrashHeader::default();
    for _ in 0..1_000 {
        header.push("# filler");
    }
    assert_eq!(header.lines.len(), MAX_HEADER_LINES);
}

/// Allocates until the heap is gone; with `-XX:+CrashOnOutOfMemoryError` that is a real JVM crash.
const EXHAUST_HEAP: &str = r"
import java.util.ArrayList;
public class ExhaustHeap {
    public static void main(String[] args) {
        ArrayList<long[]> kept = new ArrayList<>();
        while (true) { kept.add(new long[1 << 20]); }
    }
}
";

fn jdk_java() -> PathBuf {
    let home = std::env::var_os("CS_SIDECAR_JAVA_HOME")
        .or_else(|| std::env::var_os("JAVA_HOME"))
        .map(PathBuf::from)
        .expect("CS_SIDECAR_JAVA_HOME or JAVA_HOME pointing at a JDK 21");
    let name = if cfg!(windows) { "java.exe" } else { "java" };
    home.join("bin").join(name)
}

#[test]
#[ignore = "needs a JDK 21 (CS_SIDECAR_JAVA_HOME or JAVA_HOME)"]
fn a_real_jvm_crash_is_read_from_stdout_and_its_report_is_in_the_data_dir() {
    let dir = std::env::temp_dir().join(format!("cs_jvm_crash_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");
    let source = dir.join("ExhaustHeap.java");
    std::fs::write(&source, EXHAUST_HEAP).expect("program");
    // The option as the sidecar gets it, without the quotes only a shell command line needs.
    let option = crash_report_options(&dir).replace('"', "");
    let output = Command::new(jdk_java())
        .args([option.as_str(), "-XX:+CrashOnOutOfMemoryError", "-Xmx32m"])
        .arg(&source)
        .output()
        .expect("java runs");
    let mut header = CrashHeader::default();
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        if StdoutLine::of(line) == StdoutLine::CrashHeader {
            header.push(line);
        }
    }
    let summary = header.summary();
    let report = summary.report.as_deref().map(PathBuf::from);
    let report_exists = report.as_ref().is_some_and(|path| path.is_file());
    let _ = std::fs::remove_dir_all(&dir);
    assert!(!output.status.success(), "the JVM must have crashed");
    assert!(summary.problem.is_some(), "{summary:?}");
    assert_eq!(
        report.as_ref().and_then(|path| path.parent()),
        Some(dir.as_path()),
        "the report is written to the data dir: {summary:?}"
    );
    assert!(report_exists, "{summary:?}");
}

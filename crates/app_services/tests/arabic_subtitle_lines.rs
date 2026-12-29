//! Arabic subtitle files as they are found: every way of writing them gives the automatic sync the same lines.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;

use subtitle_store::{normalize_subtitle, read_subtitle_lines};
use subtitle_sync::spoken_spans;

/// Who translated it, two people in one line, a sound, a line left on screen for half a minute, and
/// one at the top of the picture with a mark for right to left.
const FILE: &str = "\
1\n\
00:00:01,000 --> 00:00:05,000\n\
ترجمة: www.example.test\n\
\n\
2\n\
00:01:00,000 --> 00:01:02,500\n\
- أين كنت؟\n\
- في البيت.\n\
\n\
3\n\
00:01:04,000 --> 00:01:05,000\n\
(صوت الباب)\n\
\n\
4\n\
00:01:06,000 --> 00:01:40,000\n\
<i>[يتنهد] لا أعرف.</i>\n\
\n\
5\n\
00:02:00,000 --> 00:02:01,500\n\
{\\an8}\u{200F}انتظر!\n";

/// The same in Windows-1256, written by another program.
const FILE_IN_WINDOWS_1256: &[u8] = b"\
1\n\
00:00:01,000 --> 00:00:05,000\n\
\xCA\xD1\xCC\xE3\xC9: www.example.test\n\
\n\
2\n\
00:01:00,000 --> 00:01:02,500\n\
- \xC3\xED\xE4 \xDF\xE4\xCA\xBF\n\
- \xDD\xED \xC7\xE1\xC8\xED\xCA.\n\
\n\
3\n\
00:01:04,000 --> 00:01:05,000\n\
(\xD5\xE6\xCA \xC7\xE1\xC8\xC7\xC8)\n\
\n\
4\n\
00:01:06,000 --> 00:01:40,000\n\
<i>[\xED\xCA\xE4\xE5\xCF] \xE1\xC7 \xC3\xDA\xD1\xDD.</i>\n\
\n\
5\n\
00:02:00,000 --> 00:02:01,500\n\
{\\an8}\xFE\xC7\xE4\xCA\xD9\xD1!\n";

/// Start and end of what the sync takes for speech, after everything the app does with a file.
fn spoken(name: &str, bytes: &[u8], language: &str) -> Vec<(i64, i64)> {
    let file = normalize_subtitle(bytes, language).expect("a subtitle");
    let path = std::env::temp_dir().join(format!("cs-arabic-{}-{name}.srt", std::process::id()));
    fs::write(&path, file.text).expect("written");
    let lines = read_subtitle_lines(&path);
    fs::remove_file(&path).expect("removed");
    let lines = lines.expect("lines");
    let lines = lines
        .iter()
        .map(|line| (line.start_ms, line.end_ms, line.text.as_str()));
    let spans = spoken_spans(lines);
    spans
        .iter()
        .map(|span| (span.start_ms, span.end_ms))
        .collect()
}

#[test]
fn every_encoding_gives_the_same_spoken_lines() {
    let said = [(60_000, 62_500), (66_000, 74_000), (120_000, 121_500)];
    let with_mark = format!("\u{FEFF}{FILE}");
    let utf_16: Vec<u8> = with_mark
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    for (name, bytes) in [
        ("utf8", FILE.as_bytes()),
        ("utf8-mark", with_mark.as_bytes()),
        ("utf16", utf_16.as_slice()),
        ("windows1256", FILE_IN_WINDOWS_1256),
    ] {
        assert_eq!(spoken(name, bytes, "Arabic"), said, "{name}");
        // Some hosts name no language.
        assert_eq!(spoken(name, bytes, ""), said, "{name}, unlabelled");
    }
}

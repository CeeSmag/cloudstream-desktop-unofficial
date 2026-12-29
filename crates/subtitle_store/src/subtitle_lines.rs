//! Reads the lines of a saved subtitle with their times, for a list to choose from and for
//! comparing them with the voices of the film. The player reads the file by itself; this only has to
//! be good enough to recognise a line, so what it does not understand is left out instead of
//! failing the file.

use std::fs::File;
use std::io::Read;
use std::path::Path;

/// The largest file read; as much as a subtitle may unpack to.
const MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;
/// The most lines kept. A long film has about 2 000; signs drawn letter by letter many more, and
/// cutting those short would lose the end of the film.
const MAX_LINES: usize = 100_000;
/// The longest text of a line; the rest is cut with an ellipsis.
const MAX_TEXT_CHARS: usize = 120;

/// One line of a subtitle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubtitleLine {
    /// When it shows by the file's own times, in milliseconds.
    pub start_ms: i64,
    /// When it goes, by the same times; the start again when the file does not say.
    pub end_ms: i64,
    /// What it says, on one row and without formatting marks.
    pub text: String,
}

/// Reads the lines of the SRT, VTT or ASS file at `path`, in the order they show. Empty when it
/// holds none this can read.
pub fn read_subtitle_lines(path: &Path) -> std::io::Result<Vec<SubtitleLine>> {
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX_FILE_BYTES)
        .read_to_end(&mut bytes)?;
    Ok(parse_subtitle_lines(&String::from_utf8_lossy(&bytes)))
}

fn parse_subtitle_lines(text: &str) -> Vec<SubtitleLine> {
    let mut lines = if text.contains("[Events]") {
        ass_lines(text)
    } else {
        cue_lines(text)
    };
    lines.sort_by_key(|line| line.start_ms);
    // The same words drawn in several layers at once are one line to the viewer.
    lines.dedup_by(|line, kept| {
        let is_same = line.start_ms == kept.start_ms && line.text == kept.text;
        if is_same {
            kept.end_ms = kept.end_ms.max(line.end_ms);
        }
        is_same
    });
    lines.truncate(MAX_LINES);
    lines
}

/// SRT and VTT: a row `start --> end`, then the text up to an empty row.
fn cue_lines(text: &str) -> Vec<SubtitleLine> {
    let mut found = Vec::new();
    let mut rows = text.lines();
    while let Some(row) = rows.next() {
        let Some((start, end)) = row.split_once("-->") else {
            continue;
        };
        // VTT may put settings after the time.
        let end = end.split_whitespace().next().unwrap_or_default();
        let said: Vec<&str> = rows
            .by_ref()
            .take_while(|row| !row.trim().is_empty())
            .collect();
        push_line(&mut found, (start, end), &said.join(" "));
    }
    found
}

/// ASS: `Dialogue:` rows, whose columns the `Format:` row of `[Events]` names; the text is last.
fn ass_lines(text: &str) -> Vec<SubtitleLine> {
    let mut found = Vec::new();
    let (mut columns, mut start_column, mut end_column) = (10, 1, 2);
    let events = text.split("[Events]").nth(1).unwrap_or_default();
    for row in events.lines() {
        if let Some(format) = row.strip_prefix("Format:") {
            let names: Vec<&str> = format.split(',').map(str::trim).collect();
            columns = names.len();
            let place = |wanted: &str| names.iter().position(|name| *name == wanted);
            start_column = place("Start").unwrap_or(1);
            end_column = place("End").unwrap_or(2);
        }
        let Some(dialogue) = row.strip_prefix("Dialogue:") else {
            continue;
        };
        let cells: Vec<&str> = dialogue.splitn(columns, ',').collect();
        if let (Some(start), Some(said)) = (cells.get(start_column), cells.last()) {
            // A drawing: its text is a list of points.
            if !said.contains("\\p1") {
                let end = cells.get(end_column).copied().unwrap_or_default();
                push_line(&mut found, (start, end), said);
            }
        }
    }
    found
}

fn push_line(lines: &mut Vec<SubtitleLine>, (start, end): (&str, &str), said: &str) {
    let text = plain_text(said);
    if let (Some(start_ms), false) = (milliseconds(start), text.is_empty()) {
        lines.push(SubtitleLine {
            start_ms,
            end_ms: milliseconds(end).map_or(start_ms, |end_ms| end_ms.max(start_ms)),
            text,
        });
    }
}

/// `01:02:03,456`, `02:03.456` (VTT without hours) or `0:01:02.45` (ASS, hundredths).
fn milliseconds(time: &str) -> Option<i64> {
    let time = time.trim().replace(',', ".");
    let (whole, fraction) = time.split_once('.').unwrap_or((&time, "0"));
    let mut seconds: i64 = 0;
    for part in whole.split(':') {
        let part: u32 = part.parse().ok()?;
        seconds = seconds.checked_mul(60)?.checked_add(i64::from(part))?;
    }
    let thousandths: String = fraction.chars().chain("000".chars()).take(3).collect();
    let ms: u32 = thousandths.parse().ok()?;
    seconds.checked_mul(1_000)?.checked_add(i64::from(ms))
}

/// The words without `<i>`, `{\an8}` and line breaks, cut to [`MAX_TEXT_CHARS`].
fn plain_text(said: &str) -> String {
    let said = said.replace("\\N", " ").replace("\\n", " ");
    let said = said.replace("\\h", " ").replace("&nbsp;", " ");
    let said = without_marks(&without_marks(&said, '{', '}'), '<', '>');
    let said = said
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&");
    let text = said.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().count() <= MAX_TEXT_CHARS {
        return text;
    }
    let kept: String = text.chars().take(MAX_TEXT_CHARS - 1).collect();
    format!("{kept}…")
}

/// `text` without the parts from `open` to `close`; an `open` that is never closed stays.
fn without_marks(text: &str, open: char, close: char) -> String {
    let mut kept = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once(open) {
        let Some((_, behind)) = after.split_once(close) else {
            break;
        };
        kept.push_str(before);
        rest = behind;
    }
    kept.push_str(rest);
    kept
}

#[cfg(test)]
#[path = "subtitle_lines_tests.rs"]
mod tests;

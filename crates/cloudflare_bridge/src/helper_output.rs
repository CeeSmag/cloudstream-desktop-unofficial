//! Reads what the helper says on its stdout: statuses, its log, and the pictures of the page on the card.

use std::io::{self, BufRead, BufReader, Read};
use std::sync::mpsc::Sender;

use crate::check_picture::PictureSource;
use crate::helper_protocol::{classify_status_line, HelperStatus, StatusLine};
use crate::picture_header::{read_picture_line, PictureHeader, PictureLine};

/// Longest line that is read whole. One with a pass has a few thousand bytes.
const MAX_LINE: u64 = 1024 * 1024;

/// Hands on everything until the helper closes its stdout or nobody wants its statuses any more.
pub(crate) fn follow_output(
    stdout: impl Read,
    statuses: &Sender<HelperStatus>,
    picture: &PictureSource,
) {
    let mut output = BufReader::new(stdout);
    let mut line = Vec::new();
    while let Ok(true) = read_line(&mut output, &mut line) {
        // What another part of the browser may have printed is not for us.
        let Ok(text) = std::str::from_utf8(&line) else {
            continue;
        };
        if let Some(news) = read_picture_line(text) {
            if let Err(error) = take_picture(&mut output, news, picture) {
                tracing::warn!(%error, "the helper's picture of a page broke off");
                break;
            }
            continue;
        }
        let Some(status) = status_of(text) else {
            continue;
        };
        if statuses.send(status).is_err() {
            break;
        }
    }
}

/// Reads the next line into `line`, without its line break. False at the end. A line that is too long
/// comes out empty.
fn read_line(output: &mut impl BufRead, line: &mut Vec<u8>) -> io::Result<bool> {
    line.clear();
    let read = output.by_ref().take(MAX_LINE).read_until(b'\n', line)?;
    if read == 0 {
        return Ok(false);
    }
    if line.last() == Some(&b'\n') {
        line.pop();
        if line.last() == Some(&b'\r') {
            line.pop();
        }
    } else if u64::try_from(read).is_ok_and(|read| read == MAX_LINE) {
        output.skip_until(b'\n')?;
        line.clear();
        tracing::warn!("the verification helper sent a line that is too long");
    }
    Ok(true)
}

/// Carries out one line about the picture. An error means that the pixels did not come.
fn take_picture(
    output: &mut impl Read,
    news: PictureLine,
    picture: &PictureSource,
) -> io::Result<()> {
    match news {
        PictureLine::Gone => picture.take_away(),
        PictureLine::Malformed => {
            tracing::warn!("the verification helper sent a malformed picture line");
        }
        PictureLine::Follows(header) => show_picture(output, &header, picture)?,
    }
    Ok(())
}

fn show_picture(
    output: &mut impl Read,
    header: &PictureHeader,
    picture: &PictureSource,
) -> io::Result<()> {
    let mut pixels = vec![0; header.part_bytes()];
    output.read_exact(&mut pixels)?;
    let mut end = [0];
    output.read_exact(&mut end)?;
    if end == *b"\n" {
        picture.show(header, pixels);
    } else {
        tracing::warn!("something else came between the pixels of a page's picture");
    }
    Ok(())
}

/// The status a line reports, logging what is not one. A line that starts like a status but is not
/// one is never logged as text: it may hold a pass (cookie values).
fn status_of(line: &str) -> Option<HelperStatus> {
    if line.is_empty() {
        return None;
    }
    match classify_status_line(line) {
        StatusLine::Status(status) => Some(status),
        StatusLine::PassUnreadable { status, reason } => {
            tracing::warn!(%reason, "the helper's pass could not be read; the check passed but its pass is not kept");
            Some(status)
        }
        StatusLine::Malformed { verb } => {
            tracing::warn!(verb, "the verification helper sent a malformed status line");
            None
        }
        StatusLine::Log => {
            log_helper_line(line);
            None
        }
    }
}

/// A line begins with its time and level. What follows may quote a site, which has no say in the level.
fn log_helper_line(line: &str) {
    match line.split_whitespace().nth(1) {
        Some("ERROR") => tracing::error!(%line, "verification helper"),
        Some("WARN") => tracing::warn!(%line, "verification helper"),
        Some("DEBUG") => tracing::debug!(%line, "verification helper"),
        _ => tracing::info!(%line, "verification helper"),
    }
}

#[cfg(test)]
#[path = "helper_output_tests.rs"]
mod tests;

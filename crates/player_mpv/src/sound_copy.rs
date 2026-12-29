//! Copies the sound of the open stream out of mpv's own cache, without downloading anything.
//!
//! `dump-cache` writes the cached packets to a file as they came (80 MB take 40 ms), and
//! `sound_reader` has a second, silent mpv turn its sound into plain samples. Measured with the
//! real libmpv on MP4, Matroska and HLS: 130 s of sound in 0.3 s, a third of that processor time.
//!
//! The copy's own clock starts anew, so its place in the film is told by where it ends: mpv stops
//! at the first sound packet past the asked end, within a packet (21 to 43 ms). Where the start is
//! known as well, the two must agree, or the sound has a hole and is not handed out.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use player_api::{PlayerError, SoundCopy};

use crate::mpv_api::MpvHandle;
use crate::sound_reader::read_sound;

/// The largest copy written to disk. A film of 25 Mbit/s fits 160 seconds in it.
const MAX_COPY_BYTES: f64 = 512.0 * 1024.0 * 1024.0;
/// At a stream's end one track may stop before the other; that part is left alone.
const LAST_SECONDS: f64 = 5.0;
/// The shortest stretch worth copying.
const MIN_SECONDS: f64 = 5.0;
/// How far the place told by the end may be from the one told by the start.
const MAX_MISMATCH_SECONDS: f64 = 0.4;
/// A stretch that does not start where the cache does is taken from the picture before it that
/// stands on its own, which is at most this much earlier.
const MAX_EARLIER_SECONDS: f64 = 20.0;

/// A copy older than this belongs to an app that is gone.
const LEFT_BEHIND_AFTER: Duration = Duration::from_secs(3600);

/// The part of the cache to copy, in seconds of film time.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Stretch {
    from: f64,
    to: f64,
    /// Whether `from` is where the cached range starts, so the sound starts there too.
    is_from_the_start: bool,
}

/// Copies the sound around the playing position: nothing before `from_ms`, and at most `longest_ms`.
/// `folder` takes the temporary files; they are gone when this returns.
pub(crate) fn copy_sound(
    handle: &MpvHandle,
    folder: &Path,
    (from_ms, longest_ms): (i64, i64),
    keep_going: &dyn Fn() -> bool,
) -> Result<SoundCopy, PlayerError> {
    let position = handle
        .get_double("time-pos")
        .ok_or_else(|| failed("nothing plays"))?;
    let state = handle.get_string("demuxer-cache-state").unwrap_or_default();
    let (first, longest) = (from_ms as f64 / 1000.0, longest_ms as f64 / 1000.0);
    let stretch = choose_stretch(&state, position, (first, longest))
        .ok_or_else(|| failed("too little of the stream is held"))?;
    let scratch = Scratch::new(folder)?;
    let copy = scratch.path("stretch.mkv");
    let (from, to) = (seconds(stretch.from), seconds(stretch.to));
    handle.command(&["dump-cache", &from, &to, &copy])?;
    let samples = read_sound(
        handle.shared_api(),
        &copy,
        &scratch.path("sound.wav"),
        keep_going,
    )?;
    let start = place(stretch, samples.len())?;
    tracing::info!(
        seconds = samples.len() / SoundCopy::SAMPLE_RATE as usize,
        from = stretch.from,
        "sound copied from the cache"
    );
    Ok(SoundCopy {
        start_ms: (start * 1000.0).round() as i64,
        samples,
    })
}

fn failed(reason: &str) -> PlayerError {
    PlayerError::Command {
        command: "copy sound".to_owned(),
        reason: reason.to_owned(),
    }
}

fn seconds(value: f64) -> String {
    format!("{value:.6}")
}

/// Picks what to copy from the cached range that `position` lies in: all of it from `first` on
/// when that is short enough, else `longest` seconds, two thirds of them ahead of the position.
fn choose_stretch(
    cache_state_json: &str,
    position: f64,
    (first, longest): (f64, f64),
) -> Option<Stretch> {
    let state: serde_json::Value = serde_json::from_str(cache_state_json).ok()?;
    let ranges: Vec<(f64, f64)> = state
        .get("seekable-ranges")?
        .as_array()?
        .iter()
        .filter_map(|range| Some((range.get("start")?.as_f64()?, range.get("end")?.as_f64()?)))
        .collect();
    let (start, mut end) = ranges
        .iter()
        .copied()
        .find(|(start, end)| (*start - 1.0..=*end + 1.0).contains(&position))?;
    if state.get("eof-cached").and_then(|value| value.as_bool()) == Some(true) {
        end -= LAST_SECONDS;
    }
    let held: f64 = ranges.iter().map(|(start, end)| end - start).sum();
    let bytes = state.get("total-bytes").and_then(|value| value.as_f64());
    let fitting = bytes.map_or(longest, |bytes| MAX_COPY_BYTES * held / bytes.max(1.0));
    let longest = longest.min(fitting);
    let earliest = start.max(first);
    let to = end.min((position + longest * 2.0 / 3.0).max(earliest + longest));
    let from = earliest.max(to - longest);
    (to - from >= MIN_SECONDS).then_some(Stretch {
        from,
        to,
        is_from_the_start: from <= start,
    })
}

/// The film time of the first of `samples` samples, or an error when they do not fill the stretch.
fn place(stretch: Stretch, samples: usize) -> Result<f64, PlayerError> {
    let start = stretch.to - samples as f64 / f64::from(SoundCopy::SAMPLE_RATE);
    let earlier = stretch.from - start;
    let allowed = if stretch.is_from_the_start {
        -MAX_MISMATCH_SECONDS..=MAX_MISMATCH_SECONDS
    } else {
        -MAX_MISMATCH_SECONDS..=MAX_EARLIER_SECONDS
    };
    if allowed.contains(&earlier) {
        Ok(start)
    } else {
        Err(failed("the sound has a hole"))
    }
}

/// Removes copies whose app was ended while it read them, told by their age: a copy lives for
/// seconds, and one of another running app is never that old.
fn remove_left_behind(parent: &Path) {
    let Ok(entries) = std::fs::read_dir(parent) else {
        return;
    };
    for entry in entries.flatten() {
        let changed = entry.metadata().and_then(|data| data.modified());
        let age = changed.ok().and_then(|changed| changed.elapsed().ok());
        if age.is_some_and(|age| age > LEFT_BEHIND_AFTER) {
            if let Err(error) = std::fs::remove_dir_all(entry.path()) {
                tracing::warn!(%error, "an old copy of the sound could not be removed");
            }
        }
    }
}

/// A folder of its own for one copy, gone when this is dropped.
struct Scratch {
    folder: PathBuf,
}

impl Scratch {
    fn new(parent: &Path) -> Result<Self, PlayerError> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        remove_left_behind(parent);
        let name = format!(
            "{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let folder = parent.join(name);
        std::fs::create_dir_all(&folder)
            .map_err(|error| failed(&format!("cannot make a folder for it: {error}")))?;
        Ok(Self { folder })
    }

    fn path(&self, name: &str) -> String {
        self.folder.join(name).to_string_lossy().into_owned()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_dir_all(&self.folder) {
            tracing::warn!(%error, "the copied sound could not be removed");
        }
    }
}

#[cfg(test)]
#[path = "sound_copy_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "sound_copy_live_tests.rs"]
mod live_tests;

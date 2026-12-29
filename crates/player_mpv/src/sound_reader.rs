//! Turns the sound of a local file into plain samples with a second mpv that has no window and no
//! loudspeaker: it writes a WAV file as fast as it can and never touches the picture.

use std::sync::Arc;
use std::time::{Duration, Instant};

use player_api::{PlayerError, SoundCopy};

use crate::mpv_api::{MpvApi, MpvHandle};
use crate::mpv_event::{EndReason, MpvEvent};

/// The longest a file may take; a few minutes of sound take well under a second.
const TIME_LIMIT: Duration = Duration::from_secs(20);
/// How often a cancel is looked for.
const LOOK_EVERY: Duration = Duration::from_millis(50);
/// The largest WAV file read: half an hour of samples.
const MAX_WAV_BYTES: u64 = 30 * 60 * 2 * SoundCopy::SAMPLE_RATE as u64;

const OPTIONS: &[(&str, &str)] = &[
    ("idle", "yes"),
    ("vid", "no"),
    ("sid", "no"),
    ("vo", "null"),
    ("force-window", "no"),
    ("ytdl", "no"),
    ("cache", "no"),
    ("ao", "pcm"),
    ("audio-samplerate", "16000"),
    ("audio-channels", "mono"),
    ("audio-format", "s16"),
    // Fills holes in the sound with silence, so that what comes after one keeps its place.
    ("af", "lavfi=[aresample=async=1]"),
    // One core is enough for sound, and leaves the others to the app.
    ("ad-lavc-threads", "1"),
];

/// The samples of `file`'s sound; `wav` is written on the way.
pub(crate) fn read_sound(
    api: &Arc<MpvApi>,
    file: &str,
    wav: &str,
    keep_going: &dyn Fn() -> bool,
) -> Result<Vec<i16>, PlayerError> {
    let reader = MpvHandle::create(Arc::clone(api))?;
    for (name, value) in OPTIONS {
        reader.set_option(name, value)?;
    }
    reader.set_option("ao-pcm-file", wav)?;
    reader.initialize()?;
    reader.command(&["loadfile", file])?;
    wait_until_read(&reader, keep_going)?;
    // Closing it is what completes the file.
    drop(reader);
    let bytes = read_at_most(wav).map_err(|error| failed(&error.to_string()))?;
    samples_of_wav(&bytes).ok_or_else(|| failed("it has no sound"))
}

fn failed(reason: &str) -> PlayerError {
    PlayerError::Command {
        command: "read sound".to_owned(),
        reason: reason.to_owned(),
    }
}

fn wait_until_read(reader: &MpvHandle, keep_going: &dyn Fn() -> bool) -> Result<(), PlayerError> {
    let started = Instant::now();
    while started.elapsed() < TIME_LIMIT {
        if !keep_going() {
            return Err(failed("no longer wanted"));
        }
        match reader.wait_event(LOOK_EVERY) {
            MpvEvent::EndFile(EndReason::Finished) => return Ok(()),
            MpvEvent::EndFile(EndReason::Failed(code)) => {
                return Err(failed(&reader.describe(code)))
            }
            MpvEvent::EndFile(EndReason::Stopped) | MpvEvent::Shutdown => {
                return Err(failed("it was stopped"))
            }
            _ => {}
        }
    }
    Err(failed("it took too long"))
}

fn read_at_most(path: &str) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(MAX_WAV_BYTES)
        .read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// The samples of a WAV file as asked for above; `None` for any other kind, or without a sample.
fn samples_of_wav(bytes: &[u8]) -> Option<Vec<i16>> {
    let mut rest = bytes
        .strip_prefix(b"RIFF")
        .and_then(|rest| rest.get(4..))
        .and_then(|rest| rest.strip_prefix(b"WAVE"))?;
    let mut is_as_asked = false;
    loop {
        let (name, after) = rest.split_first_chunk::<4>()?;
        let (size, body) = after.split_first_chunk::<4>()?;
        let size = usize::try_from(u32::from_le_bytes(*size)).ok()?;
        match name {
            b"fmt " => is_as_asked = is_mono_16_bit(body),
            b"data" => {
                let data = body.get(..size.min(body.len()))?;
                let samples = data.as_chunks::<2>().0.iter();
                let samples: Vec<i16> = samples.map(|pair| i16::from_le_bytes(*pair)).collect();
                return (is_as_asked && !samples.is_empty()).then_some(samples);
            }
            _ => {}
        }
        rest = body.get(size..)?;
    }
}

fn is_mono_16_bit(format: &[u8]) -> bool {
    let word = |at: usize| -> Option<u16> {
        let pair = format.get(at..)?.first_chunk::<2>()?;
        Some(u16::from_le_bytes(*pair))
    };
    let rate = u16::try_from(SoundCopy::SAMPLE_RATE).ok();
    word(2) == Some(1) && word(4) == rate && word(6) == Some(0) && word(14) == Some(16)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav(channels: u16, rate: u32, bits: u16, data: &[u8]) -> Vec<u8> {
        let mut file = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0".to_vec();
        file.extend(channels.to_le_bytes());
        file.extend(rate.to_le_bytes());
        file.extend([0; 6]);
        file.extend(bits.to_le_bytes());
        file.extend(b"LIST\x02\0\0\0ab");
        file.extend(b"data");
        file.extend(u32::try_from(data.len()).expect("small").to_le_bytes());
        file.extend(data);
        file
    }

    #[test]
    fn samples_are_read_past_other_parts_of_the_file() {
        let file = wav(1, 16_000, 16, &[1, 0, 0xFF, 0xFF, 7]);
        assert_eq!(samples_of_wav(&file), Some(vec![1, -1]));
    }

    #[test]
    fn a_file_cut_short_gives_what_is_there() {
        let mut file = wav(1, 16_000, 16, &[1, 0, 2, 0, 3, 0]);
        file.truncate(file.len() - 3);
        assert_eq!(samples_of_wav(&file), Some(vec![1]));
    }

    #[test]
    fn anything_else_is_refused() {
        for file in [
            wav(2, 16_000, 16, &[1, 0]),
            wav(1, 48_000, 16, &[1, 0]),
            wav(1, 16_000, 32, &[1, 0]),
            wav(1, 16_000, 16, &[]),
            b"RIFF".to_vec(),
            Vec::new(),
        ] {
            assert_eq!(samples_of_wav(&file), None);
        }
    }
}

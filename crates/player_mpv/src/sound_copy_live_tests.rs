//! The sound copied out of the real libmpv's cache is put where it was in the film.
//!
//! Without a video: `CS_LIBMPV_PATH=...\\libmpv-2.dll
//! cargo test -p player_mpv --lib -- --ignored sound_copy --nocapture`. With `CS_SOUND_VIDEO` (a
//! film or an HLS list of 10 minutes or more, at best on a local server) and `CS_SOUND_WAV` (its
//! sound, mono, 16 kHz) also for real containers with a picture.
#![allow(clippy::print_stdout)] // the numbers are worth seeing

use std::path::Path;
use std::time::{Duration, Instant};

use player_api::{PlaybackRequest, PlaybackState, SoundCopy, StreamKind, VideoPlayer};

use crate::libmpv_locator::locate_libmpv;
use crate::mpv_player::{MpvPlayer, PlayerOptions};

const RATE: usize = SoundCopy::SAMPLE_RATE as usize;
const SECONDS: usize = 240;

fn player(folder: &Path) -> MpvPlayer {
    let options = PlayerOptions {
        headless: true,
        sound_folder: Some(folder.to_path_buf()),
        ..PlayerOptions::default()
    };
    MpvPlayer::new(&locate_libmpv().expect("libmpv located"), &options).expect("player")
}

fn play_paused_at(player: &MpvPlayer, url: &str, position_ms: i64) {
    // A local file has no cache unless asked for; the app's streams are on the network.
    player
        .handle()
        .set_property("cache", "yes")
        .expect("cache on");
    let request = PlaybackRequest {
        url: url.to_owned(),
        kind: if url.contains(".m3u8") {
            StreamKind::Hls
        } else {
            StreamKind::Video
        },
        start_position_ms: position_ms,
        ..PlaybackRequest::default()
    };
    player.play(&request).expect("plays");
    let deadline = Instant::now() + Duration::from_secs(20);
    while player.status().state != PlaybackState::Playing || player.status().position_ms <= 0 {
        assert!(Instant::now() < deadline, "{:?}", player.status());
        std::thread::sleep(Duration::from_millis(20));
    }
    player.set_paused(true).expect("paused");
    std::thread::sleep(Duration::from_secs(2));
}

fn sample(value: usize) -> i16 {
    i16::try_from(value).unwrap_or(i16::MAX)
}

/// The film's sound: noise that is loud and quiet in turns no two of which are as long.
fn made_up_sound() -> Vec<i16> {
    let mut seed = 7_u32;
    let mut sound = Vec::with_capacity(SECONDS * RATE);
    let mut turn = 0;
    while sound.len() < SECONDS * RATE {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let length = RATE / 4 + (seed >> 16) as usize % RATE;
        let loud = if turn % 2 == 0 { 9_000 } else { 200 };
        sound.extend((0..length).map(|at| sample(at.wrapping_mul(7_919) % loud)));
        turn += 1;
    }
    sound.truncate(SECONDS * RATE);
    sound
}

/// How far `copy` lies from its place in `film`, in milliseconds, told by its loudness.
fn misplaced_ms(film: &[i16], copy: &SoundCopy) -> i64 {
    const STEP_MS: usize = 5;
    let step = RATE * STEP_MS / 1000;
    let loudness = |sound: &[i16]| -> Vec<f64> {
        sound
            .chunks_exact(step)
            .map(|part| part.iter().map(|s| f64::from(*s).abs()).sum::<f64>().sqrt())
            .collect()
    };
    let (film, copied) = (loudness(film), loudness(&copy.samples));
    let place = copy.start_ms / STEP_MS as i64;
    let mean = copied.iter().sum::<f64>() / copied.len() as f64;
    let likeness = |off: i64| -> f64 {
        copied
            .iter()
            .enumerate()
            .filter_map(|(at, value)| {
                let there = usize::try_from(place + off + at as i64).ok()?;
                Some((value - mean) * film.get(there)?)
            })
            .sum()
    };
    let best = (-1_000..=1_000).max_by(|a, b| likeness(*a).total_cmp(&likeness(*b)));
    -best.unwrap_or(i64::MAX) * STEP_MS as i64
}

fn check(player: &MpvPlayer, film: &[i16], longest_ms: i64) {
    let started = Instant::now();
    let copy = player.copy_sound(longest_ms, &|| true).expect("copied");
    let took = started.elapsed();
    let off = misplaced_ms(film, &copy);
    println!(
        "{} s from {} ms in {took:?}: {off} ms off",
        copy.samples.len() / RATE,
        copy.start_ms
    );
    assert!(off.abs() <= 60, "{off} ms off");
}

fn folder(name: &str) -> std::path::PathBuf {
    let folder = std::env::temp_dir().join(format!("cs_sound_{}_{name}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("a folder");
    folder
}

#[test]
#[ignore = "needs libmpv (set CS_LIBMPV_PATH)"]
fn sound_copy_lies_where_it_was_in_the_film() {
    let folder = folder("place");
    let film = made_up_sound();
    let file = folder.join("film.wav");
    std::fs::write(&file, wav_of(&film)).expect("written");
    let player = player(&folder);
    for (position_ms, longest_ms) in [(90_000, 60_000), (10_000, 120_000), (150_000, 600_000)] {
        play_paused_at(&player, &file.to_string_lossy(), position_ms);
        check(&player, &film, longest_ms);
    }
    drop(player);
    let left = std::fs::read_dir(&folder).expect("folder").count();
    let _ = std::fs::remove_dir_all(&folder);
    assert_eq!(left, 1, "only the film is left");
}

#[test]
#[ignore = "needs libmpv (set CS_LIBMPV_PATH)"]
fn sound_copy_ends_at_once_when_it_is_no_longer_wanted() {
    let folder = folder("cancel");
    let file = folder.join("film.wav");
    std::fs::write(&file, wav_of(&made_up_sound())).expect("written");
    let player = player(&folder);
    play_paused_at(&player, &file.to_string_lossy(), 90_000);
    let outcome = player.copy_sound(120_000, &|| false);
    assert!(outcome.is_err(), "{outcome:?}");
    drop(player);
    let left = std::fs::read_dir(&folder).expect("folder").count();
    let _ = std::fs::remove_dir_all(&folder);
    assert_eq!(left, 1, "only the film is left");
}

#[test]
#[ignore = "needs libmpv, CS_SOUND_VIDEO and CS_SOUND_WAV"]
fn sound_copy_of_a_film_with_a_picture_lies_where_it_was() {
    let url = std::env::var("CS_SOUND_VIDEO").expect("CS_SOUND_VIDEO");
    let wav = std::fs::read(std::env::var("CS_SOUND_WAV").expect("CS_SOUND_WAV")).expect("wav");
    let samples = wav.get(44..).expect("samples").as_chunks::<2>().0.iter();
    let film: Vec<i16> = samples.map(|pair| i16::from_le_bytes(*pair)).collect();
    let folder = folder("picture");
    let player = player(&folder);
    for (position_ms, longest_ms) in [
        (0, 180_000),
        (203_700, 180_000),
        (301_234, 60_000),
        (420_000, 600_000),
    ] {
        play_paused_at(&player, &url, position_ms);
        check(&player, &film, longest_ms);
        player.read_ahead(Some(240_000)).expect("reads on");
        std::thread::sleep(Duration::from_secs(3));
        println!("after reading on while paused:");
        check(&player, &film, longest_ms);
        player.read_ahead(None).expect("the usual again");
    }
    drop(player);
    let _ = std::fs::remove_dir_all(&folder);
}

fn wav_of(samples: &[i16]) -> Vec<u8> {
    let size = u32::try_from(samples.len() * 2).expect("small");
    let rate = SoundCopy::SAMPLE_RATE;
    let mut file = b"RIFF".to_vec();
    file.extend((size + 36).to_le_bytes());
    file.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    file.extend(rate.to_le_bytes());
    file.extend((rate * 2).to_le_bytes());
    file.extend(b"\x02\0\x10\0data");
    file.extend(size.to_le_bytes());
    file.extend(samples.iter().flat_map(|sample| sample.to_le_bytes()));
    file
}

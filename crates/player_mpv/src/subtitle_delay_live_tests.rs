//! What the real libmpv does with `sub-delay`: it moves a subtitle file and a track inside the
//! stream alike, at once, also while paused, either way, and keeps the delay over a `loadfile`.
//! No video is needed: the streams are made here.
//! Run with `CS_LIBMPV_PATH=...\\libmpv-2.dll
//! cargo test -p player_mpv --lib -- --ignored subtitle_delay --nocapture`.
#![allow(clippy::print_stdout)] // the numbers are worth seeing

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use player_api::SubtitleDelay;

use super::apply_subtitle_delay;
use crate::libmpv_locator::locate_libmpv;
use crate::mpv_api::{MpvApi, MpvHandle};
use crate::mpv_event::MpvEvent;
use crate::mpv_player::PlayerOptions;
use crate::player_configuration::configure;

/// The one line of every subtitle here runs from 10 s to 12 s.
const LINE: &str = "line at ten";
const LINE_START_MS: i64 = 10_000;
const LINE_LENGTH_MS: i64 = 2_000;

fn headless() -> MpvHandle {
    let library = locate_libmpv().expect("libmpv located");
    let handle = MpvHandle::create(Arc::new(MpvApi::load(&library).expect("libmpv loads")))
        .expect("handle created");
    let options = PlayerOptions {
        headless: true,
        ..PlayerOptions::default()
    };
    configure(&handle, &options, false).expect("configured");
    handle.initialize().expect("initialized");
    handle.set_property("pause", "yes").expect("paused");
    handle
}

fn scratch(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("cs_sub_delay_{}_{name}", std::process::id()))
}

fn subtitle_file(name: &str) -> PathBuf {
    let path = scratch(name);
    let text = format!("1\n00:00:10,000 --> 00:00:12,000\n{LINE}\n\n");
    std::fs::write(&path, text).expect("srt written");
    path
}

fn load(handle: &MpvHandle, url: &str) {
    handle.command(&["loadfile", url]).expect("loadfile");
    let deadline = Instant::now() + Duration::from_secs(20);
    while Instant::now() < deadline {
        if handle.wait_event(Duration::from_millis(100)) == MpvEvent::FileLoaded {
            return;
        }
    }
    panic!("the file never loaded");
}

/// A 60 s stream with the subtitle file beside it, and that file chosen.
fn load_with_file(handle: &MpvHandle, file: &Path) {
    let stream = file.with_extension("mkv");
    std::fs::write(&stream, matroska_with_a_subtitle()).expect("mkv written");
    load(handle, &stream.to_string_lossy());
    handle
        .command(&["sub-add", &file.to_string_lossy(), "select"])
        .expect("sub-add");
    assert_eq!(
        handle.get_string("current-tracks/sub/external").as_deref(),
        Some("yes"),
        "the file shows, not the track inside the stream"
    );
}

/// Ends the player, which then lets go of the files, and removes them.
fn finish(handle: MpvHandle, file: &Path) {
    drop(handle);
    let _ = std::fs::remove_file(file.with_extension("mkv"));
    let _ = std::fs::remove_file(file);
}

/// Whether the line shows within a second; it is read again and again because mpv works on its
/// own thread.
fn becomes(handle: &MpvHandle, shown: bool) -> bool {
    let deadline = Instant::now() + Duration::from_secs(1);
    loop {
        let text = handle.get_string("sub-text").unwrap_or_default();
        if text.contains(LINE) == shown {
            return true;
        }
        if Instant::now() > deadline {
            return false;
        }
        handle.wait_event(Duration::from_millis(20));
    }
}

fn seek(handle: &MpvHandle, position_ms: i64) {
    let seconds = format!("{:.3}", position_ms as f64 / 1000.0);
    handle
        .command(&["seek", &seconds, "absolute+exact"])
        .expect("seek");
    let deadline = Instant::now() + Duration::from_secs(10);
    while handle.get_string("seeking").as_deref() == Some("yes") && Instant::now() < deadline {
        handle.wait_event(Duration::from_millis(20));
    }
    std::thread::sleep(Duration::from_millis(150));
}

fn delay(handle: &MpvHandle, ms: i64) {
    apply_subtitle_delay(handle, SubtitleDelay::from_ms(ms)).expect("delay set");
}

/// Where the line must show, and just outside where it must not, for a line moved by `delay_ms`.
fn check_moved_line(handle: &MpvHandle, delay_ms: i64) {
    check_line(handle, SubtitleDelay::from_ms(delay_ms));
}

fn check_line(handle: &MpvHandle, delay: SubtitleDelay) {
    let start = delay.shown_at(LINE_START_MS);
    let end = delay.shown_at(LINE_START_MS + LINE_LENGTH_MS);
    for (position, shown) in [
        (start - 200, false),
        (start + 200, true),
        (end - 200, true),
        (end + 200, false),
    ] {
        seek(handle, position);
        assert!(
            becomes(handle, shown),
            "{delay:?}: at {position} ms the line must{} show",
            if shown { "" } else { " not" }
        );
    }
    println!("{delay:?}: the line runs from {start} to {end} ms");
}

#[test]
#[ignore = "needs libmpv (set CS_LIBMPV_PATH)"]
fn subtitle_delay_moves_a_subtitle_file_either_way() {
    let file = subtitle_file("file.srt");
    let handle = headless();
    load_with_file(&handle, &file);
    for ms in [0, 500, -500, 7_300, -7_300, 0] {
        delay(&handle, ms);
        check_moved_line(&handle, ms);
    }
    finish(handle, &file);
}

/// A file for a film of another speed: first stretched, then moved.
#[test]
#[ignore = "needs libmpv (set CS_LIBMPV_PATH)"]
fn subtitle_delay_stretches_a_subtitle_file_and_takes_it_back() {
    let file = subtitle_file("stretched.srt");
    let handle = headless();
    load_with_file(&handle, &file);
    for (ms, speed) in [(0, 1.2), (-3_000, 1.2), (900, 0.8), (0, 1.0)] {
        let delay = SubtitleDelay::from_ms(ms).at_speed(speed);
        apply_subtitle_delay(&handle, delay).expect("set");
        check_line(&handle, delay);
    }
    finish(handle, &file);
}

#[test]
#[ignore = "needs libmpv (set CS_LIBMPV_PATH)"]
fn subtitle_delay_counts_at_once_while_paused_and_without_a_jump() {
    let file = subtitle_file("paused.srt");
    let handle = headless();
    load_with_file(&handle, &file);
    seek(&handle, LINE_START_MS - 1_000);
    assert!(becomes(&handle, false));
    delay(&handle, -1_500);
    assert!(becomes(&handle, true), "moved earlier, it shows at once");
    delay(&handle, 0);
    assert!(becomes(&handle, false), "and goes at once");
    finish(handle, &file);
}

#[test]
#[ignore = "needs libmpv (set CS_LIBMPV_PATH)"]
fn subtitle_delay_stays_when_another_stream_is_loaded() {
    let file = subtitle_file("kept.srt");
    let handle = headless();
    load_with_file(&handle, &file);
    delay(&handle, 700);
    load_with_file(&handle, &file);
    check_moved_line(&handle, 700);
    finish(handle, &file);
}

/// Subtitles inside the stream, on a line of a small Matroska file made here.
#[test]
#[ignore = "needs libmpv (set CS_LIBMPV_PATH)"]
fn subtitle_delay_moves_a_track_inside_the_stream_either_way() {
    let file = scratch("embedded.mkv");
    std::fs::write(&file, matroska_with_a_subtitle()).expect("mkv written");
    let handle = headless();
    load(&handle, &file.to_string_lossy());
    handle.set_property("sid", "1").expect("subtitle on");
    for ms in [0, 500, -500, 20_000, -9_000, 0] {
        delay(&handle, ms);
        check_moved_line(&handle, ms);
    }
    drop(handle);
    let _ = std::fs::remove_file(file);
}

/// However far a subtitle is moved, the picture goes on. For lines that are shown early mpv has to
/// read ahead in the stream; here that is further than the cache may hold.
#[test]
#[ignore = "needs libmpv (set CS_LIBMPV_PATH)"]
fn subtitle_delay_at_its_limits_lets_the_stream_play_on() {
    let file = scratch("limits.mkv");
    std::fs::write(&file, matroska_with_a_subtitle()).expect("mkv written");
    for ms in [-30_000, -SubtitleDelay::MAX_MS, SubtitleDelay::MAX_MS] {
        let handle = headless();
        handle.set_property("cache", "yes").expect("cache on");
        for limit in ["demuxer-max-bytes", "demuxer-max-back-bytes"] {
            handle.set_property(limit, "131072").expect("small cache");
        }
        load(&handle, &file.to_string_lossy());
        handle.set_property("sid", "1").expect("subtitle on");
        delay(&handle, ms);
        handle.set_property("pause", "no").expect("plays");
        let until = Instant::now() + Duration::from_secs(3);
        while Instant::now() < until {
            handle.wait_event(Duration::from_millis(50));
        }
        let position: f64 = handle
            .get_string("time-pos")
            .and_then(|text| text.parse().ok())
            .unwrap_or(-1.0);
        println!("delay {ms} ms: {position:.1} s after 3 s of playing");
        assert!(position > 1.5, "the stream stood still");
    }
    let _ = std::fs::remove_file(file);
}

/// One EBML element: its id, its length, its content.
fn element(id: &[u8], content: &[u8]) -> Vec<u8> {
    let length = u64::try_from(content.len()).expect("length") | (1 << 56);
    [id, &length.to_be_bytes(), content].concat()
}

fn number(id: &[u8], value: u32) -> Vec<u8> {
    element(id, &value.to_be_bytes())
}

/// 60 s of silence with one text subtitle track holding [`LINE`].
fn matroska_with_a_subtitle() -> Vec<u8> {
    const SECONDS: u32 = 60;
    const RATE: u16 = 8_000;
    let header = element(
        &[0x1A, 0x45, 0xDF, 0xA3],
        &element(&[0x42, 0x82], b"matroska"),
    );
    let info = element(
        &[0x15, 0x49, 0xA9, 0x66],
        &[
            number(&[0x2A, 0xD7, 0xB1], 1_000_000),
            element(&[0x44, 0x89], &(f64::from(SECONDS) * 1000.0).to_be_bytes()),
        ]
        .concat(),
    );
    let audio = [
        element(&[0xB5], &f64::from(RATE).to_be_bytes()),
        number(&[0x9F], 1),
        number(&[0x62, 0x64], 16),
    ]
    .concat();
    let sound_track = [
        number(&[0xD7], 1),
        number(&[0x73, 0xC5], 1),
        number(&[0x83], 2),
        element(&[0x86], b"A_PCM/INT/LIT"),
        element(&[0xE1], &audio),
    ]
    .concat();
    let text_track = [
        number(&[0xD7], 2),
        number(&[0x73, 0xC5], 2),
        number(&[0x83], 0x11),
        element(&[0x86], b"S_TEXT/UTF8"),
    ]
    .concat();
    let tracks = element(
        &[0x16, 0x54, 0xAE, 0x6B],
        &[
            element(&[0xAE], &sound_track),
            element(&[0xAE], &text_track),
        ]
        .concat(),
    );
    let mut segment = [info, tracks].concat();
    for second in 0..SECONDS {
        let mut cluster = number(&[0xE7], second * 1000);
        // Track 1, no time offset, key frame, then one second of silence.
        let sound = [vec![0x81, 0, 0, 0x80], vec![0; usize::from(RATE) * 2]].concat();
        cluster.extend(element(&[0xA3], &sound));
        if i64::from(second) * 1000 == LINE_START_MS {
            let line = [&[0x82, 0, 0, 0][..], LINE.as_bytes()].concat();
            let length = u32::try_from(LINE_LENGTH_MS).expect("length");
            let group = [element(&[0xA1], &line), number(&[0x9B], length)].concat();
            cluster.extend(element(&[0xA0], &group));
        }
        segment.extend(element(&[0x1F, 0x43, 0xB6, 0x75], &cluster));
    }
    [header, element(&[0x18, 0x53, 0x80, 0x67], &segment)].concat()
}

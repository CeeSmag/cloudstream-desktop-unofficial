//! T4: how often automatic subtitle sync is right, refuses, or is wrong, on real films.
//!
//! No film is part of this repository. Put films and their subtitles, which must be in time, into
//! one folder, `<film>.<any video ending>` and beside it `<film>.<language>.srt` (or vtt, ass), then
//! `CS_SYNC_FILMS=<folder> CS_LIBMPV_PATH=... cargo test --release -p app_shell --test
//!  t4_sync_accuracy -- --ignored --nocapture`.
//!
//! The sound comes the way it does in the app: from the real player's cache while it plays from a
//! web server. Every stretch of a film is then compared with its own subtitle moved by known times,
//! with the subtitles of the other films, and with its own one made for another speed or another
//! cut. One wrong shift fails the test; everything else is only counted. Shifts of one stretch are
//! not independent cases, so the stretches and films are counted beside the tries.
#![allow(clippy::expect_used, clippy::panic, clippy::print_stdout)] // test code: failing fast is the point

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use player_api::{CacheLimits, PlaybackRequest, PlaybackState, StreamKind, VideoPlayer};
use player_mpv::{locate_libmpv, MpvPlayer, PlayerOptions};
use subtitle_store::{normalize_subtitle, read_subtitle_lines};
use subtitle_sync::{judge, spoken_spans, Heard, Listener, Span, Verdict, STEP_MS};

use film_server::serve;

mod film_server;

/// How far a subtitle may be off after a shift that counts as right.
const RIGHT_MS: i64 = 200;
/// The lengths of sound compared, in milliseconds; a sync starts with what is held and goes on
/// to the longest.
const LENGTHS: [i64; 4] = [60_000, 120_000, 180_000, 300_000];
const SHIFTS: [i64; 5] = [-47_300, -2_100, 0, 900, 33_700];
/// The sound is copied from the player in stretches of this length.
const COPY_MS: i64 = 240_000;
/// Room for one such stretch of 14 Mbit/s.
const ROOM: CacheLimits = CacheLimits {
    ahead_bytes: 400 << 20,
    behind_bytes: 100 << 20,
};
/// A file for 25 pictures a second beside a film of 23.976, and the other way round.
const SPEEDS: [f64; 2] = [25.0 / 23.976, 23.976 / 25.0];
/// How much of the film another cut lacks.
const CUT_MS: i64 = 7_000;

/// A film with what was heard of it, without holes: silence where nothing could be copied.
struct Film {
    name: String,
    heard: Heard,
}

struct Subtitle {
    /// Which film it belongs to.
    film: String,
    name: String,
    lines: Vec<Span>,
}

/// What came out for one kind of file and one length of sound.
#[derive(Default)]
struct Count {
    right: usize,
    refused: usize,
    wrong: usize,
    /// How far the right ones were off.
    off_ms: Vec<i64>,
}

type Counts = BTreeMap<(&'static str, i64), Count>;

fn is_subtitle(path: &Path) -> bool {
    let ending = path.extension().and_then(|ending| ending.to_str());
    ending.is_some_and(|ending| ["srt", "vtt", "ass"].contains(&ending))
}

fn name_of(path: &Path) -> String {
    let name = path.file_stem().expect("a name");
    name.to_string_lossy().into_owned()
}

/// Reads a subtitle the way the app does after a download.
fn read_subtitle(path: &Path, films: &[PathBuf]) -> Option<Subtitle> {
    let name = name_of(path);
    // `<film>` or `<film>.<language>`; the language helps to read old Arabic code pages.
    let language_after = |film: &String| {
        let rest = name.strip_prefix(film.as_str())?;
        (rest.is_empty() || rest.starts_with('.')).then(|| rest.trim_matches('.').to_owned())
    };
    let (film, language) = films
        .iter()
        .map(|film| name_of(film))
        .find_map(|film| language_after(&film).map(|language| (film, language)))?;
    let bytes = std::fs::read(path).expect("subtitle read");
    let clean = normalize_subtitle(&bytes, &language).expect("a subtitle");
    let saved = std::env::temp_dir().join(format!("cs_accuracy_{}.txt", std::process::id()));
    std::fs::write(&saved, clean.text).expect("written");
    let lines = read_subtitle_lines(&saved).expect("lines");
    let _ = std::fs::remove_file(saved);
    let lines = lines.iter();
    Some(Subtitle {
        film,
        name,
        lines: spoken_spans(lines.map(|l| (l.start_ms, l.end_ms, l.text.as_str()))),
    })
}

fn wait_for(is_so: impl Fn() -> bool, limit: Duration) -> bool {
    let deadline = Instant::now() + limit;
    while !is_so() {
        if Instant::now() > deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    true
}

/// How much is held from the playing position on.
fn held_ahead_ms(player: &MpvPlayer) -> i64 {
    let status = player.status();
    let mut held = status.downloaded.iter();
    let around = held.find(|range| range.contains(status.position_ms));
    around.map_or(0, |range| range.end_ms - status.position_ms)
}

/// Listens to a whole film, stretch by stretch, and reports what it cost.
fn listen_to(film: &Path, folder: &Path) -> Film {
    let options = PlayerOptions {
        headless: true,
        sound_folder: Some(folder.to_path_buf()),
        ..PlayerOptions::default()
    };
    let player = MpvPlayer::new(&locate_libmpv().expect("libmpv"), &options).expect("player");
    player.set_cache_limits(ROOM).expect("room");
    let request = PlaybackRequest {
        url: serve(film),
        kind: StreamKind::Video,
        ..PlaybackRequest::default()
    };
    player.play(&request).expect("plays");
    let is_playing = || player.status().state == PlaybackState::Playing;
    let plays = wait_for(is_playing, Duration::from_secs(30));
    assert!(plays, "{} does not play", film.display());
    player.set_paused(true).expect("paused");
    let length_ms = player.status().duration_ms;
    let mut voice = vec![0_u8; usize::try_from(length_ms / STEP_MS).expect("a length")];
    let (mut at_ms, mut spent) = (0, Duration::ZERO);
    let mut is_heard = vec![false; voice.len()];
    while at_ms < length_ms {
        let started = Instant::now();
        if let Some(heard) = hear_from(&player, (at_ms, length_ms)) {
            keep(&heard, &mut voice, &mut is_heard);
        }
        spent += started.elapsed();
        at_ms += COPY_MS;
    }
    println!(
        "{}: {} of {} s heard, loading and listening took {spent:.1?}",
        name_of(film),
        is_heard.iter().filter(|heard| **heard).count() as i64 * STEP_MS / 1000,
        length_ms / 1000
    );
    Film {
        name: name_of(film),
        heard: Heard { start_ms: 0, voice },
    }
}

/// What is heard from `at_ms` on, as far as the player holds it.
fn hear_from(player: &MpvPlayer, (at_ms, length_ms): (i64, i64)) -> Option<Heard> {
    player.seek_to(at_ms).expect("jumps");
    let wanted_ms = COPY_MS.min(length_ms - at_ms - 6_000);
    let is_held = || {
        (player.status().position_ms - at_ms).abs() < 10_000 && held_ahead_ms(player) >= wanted_ms
    };
    wait_for(is_held, Duration::from_secs(20));
    let copy = player.copy_sound(COPY_MS * 3 / 2, &|| true);
    let copy = copy.inspect_err(|error| println!("  nothing from {at_ms} ms: {error}"));
    let copy = copy.ok()?;
    let mut listener = Listener::new(copy.start_ms);
    listener.hear(&copy.samples);
    Some(listener.finish())
}

/// Puts what was heard at its place in the film.
fn keep(heard: &Heard, voice: &mut [u8], is_heard: &mut [bool]) {
    for (step, score) in (heard.start_ms / STEP_MS..).zip(&heard.voice) {
        let Ok(step) = usize::try_from(step) else {
            continue;
        };
        if let (Some(voice), Some(is_heard)) = (voice.get_mut(step), is_heard.get_mut(step)) {
            (*voice, *is_heard) = (*score, true);
        }
    }
}

fn stretch(heard: &Heard, from_ms: i64, length_ms: i64) -> Heard {
    let step = |ms: i64| usize::try_from(ms / STEP_MS).expect("inside the film");
    let voice = heard.voice.get(step(from_ms)..step(from_ms + length_ms));
    Heard {
        start_ms: from_ms / STEP_MS * STEP_MS,
        voice: voice.expect("inside the film").to_vec(),
    }
}

fn changed(lines: &[Span], change: impl Fn(i64) -> i64) -> Vec<Span> {
    let lines = lines.iter().map(|line| Span {
        start_ms: change(line.start_ms),
        end_ms: change(line.end_ms),
    });
    lines.collect()
}

/// Judges `lines` and counts the answer; `wanted` are the shifts that would be right.
fn count(count: &mut Count, (lines, heard): (&[Span], &Heard), wanted: &[i64]) {
    match judge(lines, heard).verdict {
        Verdict::Shift(found) => {
            let off = wanted.iter().map(|wanted| found - wanted);
            match off.min_by_key(|off| off.abs()) {
                Some(off) if off.abs() <= RIGHT_MS => {
                    count.right += 1;
                    count.off_ms.push(off);
                }
                _ => count.wrong += 1,
            }
        }
        _ => count.refused += 1,
    }
}

/// Every test on one stretch of a film. The film's time in the middle is where another cut differs.
fn try_stretch(counts: &mut Counts, heard: &Heard, (own, others): (&Subtitle, &[&Subtitle])) {
    let length_ms = (heard.end_ms() - heard.start_ms + STEP_MS) / 1_000 * 1_000;
    let middle_ms = (heard.start_ms + heard.end_ms()) / 2;
    let mut tally = |kind, lines: &[Span], wanted: &[i64]| {
        count(
            counts.entry((kind, length_ms)).or_default(),
            (lines, heard),
            wanted,
        );
    };
    for shift in SHIFTS {
        tally(
            "its own file",
            &changed(&own.lines, |ms| ms - shift),
            &[shift],
        );
        for other in others {
            tally(
                "another film's",
                &changed(&other.lines, |ms| ms - shift),
                &[],
            );
        }
    }
    for speed in SPEEDS {
        let other_speed = |ms: i64| (ms as f64 * speed) as i64;
        tally("another speed", &changed(&own.lines, other_speed), &[]);
    }
    let other_cut = |ms: i64| if ms < middle_ms { ms } else { ms - CUT_MS };
    tally("another cut", &changed(&own.lines, other_cut), &[0, CUT_MS]);
}

fn print(counts: &mut Counts, (films, subtitles, stretches): (usize, usize, usize)) {
    println!("{films} films, {subtitles} subtitles, {stretches} different stretches of sound");
    println!("(several tries share a stretch, so they are not independent cases)");
    for ((kind, length_ms), count) in counts {
        count.off_ms.sort_unstable();
        let middle = count.off_ms.get(count.off_ms.len() / 2).copied();
        println!(
            "{kind:>15}, {:>3} s of sound: {:>5} right, {:>5} refused, {:>3} WRONG; middle error {} ms",
            length_ms / 1000,
            count.right,
            count.refused,
            count.wrong,
            middle.unwrap_or_default()
        );
    }
}

fn read_folder(folder: &Path) -> (Vec<PathBuf>, Vec<Subtitle>) {
    let entries = std::fs::read_dir(folder).expect("CS_SYNC_FILMS is a folder");
    let files: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    let (subtitles, films): (Vec<PathBuf>, Vec<PathBuf>) =
        files.into_iter().partition(|path| is_subtitle(path));
    let subtitles = subtitles
        .iter()
        .filter_map(|path| read_subtitle(path, &films))
        .collect();
    (films, subtitles)
}

#[test]
#[ignore = "needs libmpv (CS_LIBMPV_PATH) and a folder of films with subtitles (CS_SYNC_FILMS)"]
fn no_wrong_shift_on_real_films() {
    let folder = PathBuf::from(std::env::var("CS_SYNC_FILMS").expect("CS_SYNC_FILMS"));
    let (films, subtitles) = read_folder(&folder);
    assert!(
        !films.is_empty() && !subtitles.is_empty(),
        "films with subtitles"
    );
    let scratch = std::env::temp_dir().join(format!("cs_accuracy_{}", std::process::id()));
    let (mut counts, mut stretches) = (Counts::new(), 0);
    for path in &films {
        let film = listen_to(path, &scratch);
        let others: Vec<&Subtitle> = subtitles.iter().filter(|s| s.film != film.name).collect();
        let mut own = Counts::new();
        for subtitle in subtitles.iter().filter(|s| s.film == film.name) {
            for length_ms in LENGTHS {
                let mut from_ms = 0;
                while from_ms + length_ms < film.heard.end_ms() {
                    let heard = stretch(&film.heard, from_ms, length_ms);
                    try_stretch(&mut own, &heard, (subtitle, &others));
                    from_ms += length_ms;
                    stretches += 1;
                }
            }
            println!(
                "  {} has {} spoken lines",
                subtitle.name,
                subtitle.lines.len()
            );
        }
        for (key, count) in own {
            let all = counts.entry(key).or_default();
            all.right += count.right;
            all.refused += count.refused;
            all.wrong += count.wrong;
            all.off_ms.extend(count.off_ms);
        }
    }
    let _ = std::fs::remove_dir_all(scratch);
    print(&mut counts, (films.len(), subtitles.len(), stretches));
    let wrong: usize = counts.values().map(|count| count.wrong).sum();
    assert_eq!(wrong, 0, "wrong shifts");
}

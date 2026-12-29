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
//! cut; first with a fixed length of sound, then with one more minute at a time, as while watching.
//! One wrong answer fails the test; everything else is only counted. Shifts of one stretch are not
//! independent cases.
#![allow(clippy::expect_used, clippy::panic, clippy::print_stdout)] // test code: failing fast is the point

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use player_api::{CacheLimits, PlaybackRequest, PlaybackState, StreamKind, VideoPlayer};
use player_mpv::{locate_libmpv, MpvPlayer, PlayerOptions};
use subtitle_store::{normalize_subtitle, read_subtitle_lines};
use subtitle_sync::{judge, spoken_spans, Fix, Heard, Listener, Span, Verdict, STEP_MS};

use film_server::serve;

mod film_server;

/// How far a subtitle may be off after a shift that counts as right.
const RIGHT_MS: i64 = 200;
/// Up to this it is the right place and a little off, as the lines of a scene themselves may be;
/// beyond it the answer is wrong.
const RIGHT_PLACE_MS: i64 = 500;
/// The lengths of sound compared, in milliseconds; a sync starts with what is held and goes on
/// to the longest.
const LENGTHS: [i64; 4] = [60_000, 120_000, 180_000, 300_000];
/// How much earlier the lines are made to show, both ways: what people meet, and odd values.
const SHIFTS: [i64; 17] = [
    -60_000, -47_310, -30_000, -15_000, -7_500, -3_000, -1_200, -500, 0, 500, 1_200, 3_000, 7_500,
    15_000, 30_000, 33_770, 60_000,
];
/// For files that must be refused, a few shifts say enough.
const FEW_SHIFTS: [i64; 5] = [-47_310, -2_100, 0, 900, 33_770];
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
/// While watching, the app looks again after each minute of new sound, at most this often.
const MINUTE_MS: i64 = 60_000;
const LOOKS: i64 = 25;
/// Every so far into a film somebody presses the button.
const PRESS_EVERY_MS: i64 = 120_000;

/// A film with what was heard of it, without holes: silence where nothing could be copied.
struct Film {
    name: String,
    heard: Heard,
}

struct Subtitle {
    /// Which film it belongs to.
    film: String,
    language: String,
    lines: Vec<Span>,
}

/// What came out for one kind of file and one length of sound.
#[derive(Default)]
struct Count {
    right: usize,
    a_little_off: usize,
    refused: usize,
    wrong: usize,
    /// How far the right ones were off.
    off_ms: Vec<i64>,
}

/// By kind of file and its language, and length of sound.
type Counts = BTreeMap<(String, i64), Count>;

/// How a sync ended that goes on listening, and after how many minutes of sound.
#[derive(Default)]
struct Listening {
    right_after: Vec<i64>,
    does_not_fit_after: Vec<i64>,
    a_little_off: usize,
    /// The film was over, or it looked often enough.
    never: usize,
    wrong: usize,
}

/// A file as somebody may have it, and the changes that put it in time.
struct Case {
    kind: String,
    lines: Vec<Span>,
    wanted: Vec<Fix>,
}

fn shifted(shift_ms: i64) -> Fix {
    Fix {
        shift_ms,
        speed: 1.0,
    }
}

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
        language,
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
    let copy = player.copy_sound(0, COPY_MS * 3 / 2, &|| true);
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

/// How good a proven answer is.
enum Place {
    /// Within [`RIGHT_MS`]; how far off.
    Right(i64),
    ALittleOff,
    Wrong,
}

/// Compares `found` with the nearest of what is `wanted`.
fn place(found: Fix, wanted: &[Fix]) -> Place {
    let same_speed = wanted
        .iter()
        .filter(|w| (w.speed - found.speed).abs() < 1e-9);
    let off = same_speed.map(|wanted| found.shift_ms - wanted.shift_ms);
    match off.min_by_key(|off| off.abs()) {
        Some(off) if off.abs() <= RIGHT_MS => Place::Right(off),
        Some(off) if off.abs() <= RIGHT_PLACE_MS => Place::ALittleOff,
        _ => Place::Wrong,
    }
}

/// The files to try with the sound from `cut_ms` on, or around it, where another cut differs.
fn cases((own, others): (&Subtitle, &[&Subtitle]), cut_ms: i64, own_shifts: &[i64]) -> Vec<Case> {
    let case = |kind: &str, lines, wanted| Case {
        kind: format!("{kind} {}", own.language),
        lines,
        wanted,
    };
    let mut cases = Vec::new();
    for shift in own_shifts {
        let lines = changed(&own.lines, |ms| ms - shift);
        cases.push(case("its own file", lines, vec![shifted(*shift)]));
    }
    for shift in FEW_SHIFTS {
        for other in others {
            let lines = changed(&other.lines, |ms| ms - shift);
            cases.push(case("another film's", lines, vec![]));
        }
    }
    for speed in SPEEDS {
        let lines = changed(&own.lines, |ms| (ms as f64 / speed) as i64);
        let wanted = Fix { shift_ms: 0, speed };
        cases.push(case("another speed", lines, vec![wanted]));
    }
    // The file knows nothing of a scene that the film has.
    let kept = own.lines.iter().copied();
    let kept: Vec<Span> = kept
        .filter(|line| line.end_ms <= cut_ms || line.start_ms >= cut_ms + CUT_MS)
        .collect();
    let lines = changed(&kept, |ms| if ms <= cut_ms { ms } else { ms - CUT_MS });
    let wanted = vec![shifted(0), shifted(CUT_MS)];
    cases.push(case("another cut", lines, wanted));
    cases
}

/// Every test on one stretch of a film.
fn try_stretch(counts: &mut Counts, heard: &Heard, files: (&Subtitle, &[&Subtitle])) {
    let length_ms = (heard.end_ms() - heard.start_ms + STEP_MS) / 1_000 * 1_000;
    let middle_ms = (heard.start_ms + heard.end_ms()) / 2;
    for case in cases(files, middle_ms, &SHIFTS) {
        let count = counts.entry((case.kind, length_ms)).or_default();
        let Verdict::Fits(found) = judge(&case.lines, heard).verdict else {
            count.refused += 1;
            continue;
        };
        match place(found, &case.wanted) {
            Place::Right(off) => {
                count.right += 1;
                count.off_ms.push(off);
            }
            Place::ALittleOff => count.a_little_off += 1,
            Place::Wrong => count.wrong += 1,
        }
    }
}

/// Listens from `from_ms` on, a minute more at a time, until the answer is certain.
fn listen_on(listening: &mut Listening, film: &Heard, (from_ms, case): (i64, &Case)) {
    for minutes in 1..=LOOKS {
        let length_ms = minutes * MINUTE_MS;
        if from_ms + length_ms >= film.end_ms() {
            break;
        }
        match judge(&case.lines, &stretch(film, from_ms, length_ms)).verdict {
            Verdict::Fits(found) => {
                match place(found, &case.wanted) {
                    Place::Right(_) => listening.right_after.push(minutes),
                    Place::ALittleOff => listening.a_little_off += 1,
                    Place::Wrong => listening.wrong += 1,
                }
                if !matches!(place(found, &case.wanted), Place::Right(_)) {
                    println!("  {} from {from_ms} ms: {found:?}", case.kind);
                }
                return;
            }
            Verdict::DoesNotFit => return listening.does_not_fit_after.push(minutes),
            _ => {}
        }
    }
    listening.never += 1;
}

/// "61 % after 2 min, 80 % after 3" and so on.
fn print_listening(all: &BTreeMap<String, Listening>) {
    println!(
        "listening on, with one more minute at a time (from every other minute of the films):"
    );
    for (kind, l) in all {
        let ended = l.right_after.len() + l.does_not_fit_after.len() + l.a_little_off;
        let tries = ended + l.never + l.wrong;
        let share = |after: &[i64], minutes| {
            after.iter().filter(|m| **m <= minutes).count() * 100 / tries.max(1)
        };
        let within = |after: &[i64]| {
            let shares = [1, 2, 3, 5, 7, 10, 15, 25].map(|m| format!("{m}: {}", share(after, m)));
            shares.join(", ")
        };
        println!(
            "{kind:>20}, {tries:>4} tries, {} a little off, {} WRONG",
            l.a_little_off, l.wrong
        );
        println!("{:>22}% right within min {}", "", within(&l.right_after));
        println!(
            "{:>22}% \"does not fit\" within min {}",
            "",
            within(&l.does_not_fit_after)
        );
    }
}

fn print(counts: &mut Counts) {
    for ((kind, length_ms), count) in counts {
        count.off_ms.sort_unstable();
        let middle = count.off_ms.get(count.off_ms.len() / 2).copied();
        println!(
            "{kind:>20}, {:>3} s of sound: {:>5} right, {:>3} a little off, {:>5} refused, {:>3} WRONG; middle error {} ms",
            length_ms / 1000,
            count.right,
            count.a_little_off,
            count.refused,
            count.wrong,
            middle.unwrap_or_default()
        );
    }
}

/// Stretch after stretch of each length.
fn try_film(counts: &mut Counts, film: &Heard, files: (&Subtitle, &[&Subtitle])) {
    for length_ms in LENGTHS {
        let mut from_ms = 0;
        while from_ms + length_ms < film.end_ms() {
            try_stretch(counts, &stretch(film, from_ms, length_ms), files);
            from_ms += length_ms;
        }
    }
}

/// Presses the button all over the film and listens on until the answer is certain.
fn watch_film(
    all: &mut BTreeMap<String, Listening>,
    film: &Heard,
    files: (&Subtitle, &[&Subtitle]),
) {
    let mut from_ms = 0;
    while from_ms + MINUTE_MS < film.end_ms() {
        for case in cases(files, from_ms + 90_000, &[-33_770]) {
            let listening = all.entry(case.kind.clone()).or_default();
            listen_on(listening, film, (from_ms, &case));
        }
        from_ms += PRESS_EVERY_MS;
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
    let mut counts = Counts::new();
    let mut listening = BTreeMap::<String, Listening>::new();
    for path in &films {
        let film = listen_to(path, &scratch);
        let mut own = Counts::new();
        for subtitle in subtitles.iter().filter(|s| s.film == film.name) {
            let is_other = |s: &&Subtitle| s.film != film.name && s.language == subtitle.language;
            let others: Vec<&Subtitle> = subtitles.iter().filter(is_other).collect();
            try_film(&mut own, &film.heard, (subtitle, &others));
            watch_film(&mut listening, &film.heard, (subtitle, &others));
            println!(
                "  {} spoken lines in {}",
                subtitle.lines.len(),
                subtitle.language
            );
        }
        print(&mut own);
        for (key, count) in own {
            let all = counts.entry(key).or_default();
            all.right += count.right;
            all.a_little_off += count.a_little_off;
            all.refused += count.refused;
            all.wrong += count.wrong;
            all.off_ms.extend(count.off_ms);
        }
    }
    let _ = std::fs::remove_dir_all(scratch);
    println!("all {} films together", films.len());
    println!("(several tries share a stretch, so they are not independent cases)");
    print(&mut counts);
    print_listening(&listening);
    let wrong: usize = counts.values().map(|count| count.wrong).sum();
    let wrong_later: usize = listening.values().map(|l| l.wrong).sum();
    assert_eq!((wrong, wrong_later), (0, 0), "wrong shifts");
}

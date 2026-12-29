//! The verdict on made-up films: voices with a known place, and files that are off by a known time.

use super::*;
use crate::heard::STEP_MS;

/// Numbers that look random and are the same in every run.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, from: i64, to: i64) -> i64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        from + i64::try_from(self.0 % u64::try_from(to - from).expect("a range")).expect("small")
    }
}

/// `seconds` of dialogue: lines of 0.8 to 4 seconds, most close together, some after a long rest.
fn dialogue(seed: u64, seconds: i64) -> Vec<Span> {
    let mut dice = Dice(seed * 0x9E37_79B9 + 1);
    let (mut lines, mut at) = (Vec::new(), 2_000);
    while at < seconds * 1_000 {
        let end = at + dice.roll(800, 4_000);
        lines.push(Span {
            start_ms: at,
            end_ms: end,
        });
        let rest = if dice.roll(0, 5) == 0 { 9_000 } else { 1_500 };
        at = end + dice.roll(150, rest);
    }
    lines
}

/// What the detector would say to `lines` between two film times. `trouble` is how much of the
/// voice is lost in noise and how much noise passes for a voice, in percent.
fn heard(lines: &[Span], from_ms: i64, to_ms: i64, trouble: i64) -> Heard {
    let mut dice = Dice(from_ms.unsigned_abs() + 77);
    let steps = (to_ms - from_ms) / STEP_MS;
    let voice = (0..steps).map(|step| {
        let at = from_ms + step * STEP_MS - DETECTOR_DELAY_MS;
        let speaks = lines.iter().any(|l| (l.start_ms..l.end_ms).contains(&at));
        let mistaken = dice.roll(0, 100) < trouble;
        let level = if speaks != mistaken { 190 } else { 10 };
        u8::try_from(level + dice.roll(0, 60)).expect("a score")
    });
    Heard {
        start_ms: from_ms,
        voice: voice.collect(),
    }
}

fn moved(lines: &[Span], ms: i64) -> Vec<Span> {
    let by = |line: &Span| Span {
        start_ms: line.start_ms + ms,
        end_ms: line.end_ms + ms,
    };
    lines.iter().map(by).collect()
}

const HOUR: i64 = 3_600;

/// The shift that was found, for a file at the film's own speed.
fn found_ms(answer: &Answer) -> i64 {
    match answer.verdict {
        Verdict::Fits(fix) if fix.speed == 1.0 => fix.shift_ms,
        _ => panic!("no shift: {answer:?}"),
    }
}

fn is_moved(answer: &Answer) -> bool {
    matches!(answer.verdict, Verdict::Fits(_))
}

/// How clear the best shift was, if there were lines enough to count it.
fn clearness(answer: &Answer) -> f32 {
    let measure = answer.measure.filter(|measure| measure.lines >= MIN_LINES);
    measure.map_or(0.0, |measure| measure.clearness)
}

#[test]
fn every_shift_up_to_a_minute_either_way_is_found() {
    let film = dialogue(1, HOUR);
    let sound = heard(&film, 600_000, 780_000, 20);
    for shift in (-60_000..=60_000).step_by(3_701) {
        let answer = judge(&moved(&film, -shift), &sound);
        assert!(
            (found_ms(&answer) - shift).abs() <= 40,
            "{shift}: {answer:?}"
        );
    }
}

#[test]
fn it_is_found_at_any_place_of_the_film_also_at_its_very_start() {
    let film = dialogue(2, HOUR);
    for from in [0, 1_700_000, 3_400_000] {
        let answer = judge(
            &moved(&film, 2_500),
            &heard(&film, from, from + 180_000, 20),
        );
        assert!((found_ms(&answer) + 2_500).abs() <= 40, "{answer:?}");
    }
}

/// Other shifts bring two or three times as many lines into the sound; the right one still counts.
#[test]
fn a_calm_scene_between_busy_ones_is_found() {
    for seed in 60..70 {
        let mut place = 0;
        let mut film = dialogue(seed, HOUR);
        film.retain(|line| {
            place += 1;
            !(1_000_000..1_240_000).contains(&line.start_ms) || place % 5 < 2
        });
        let sound = heard(&film, 1_000_000, 1_240_000, 10);
        let answer = judge(&moved(&film, -42_000), &sound);
        assert!(
            (found_ms(&answer) - 42_000).abs() <= 40,
            "{seed}: {answer:?}"
        );
    }
}

#[test]
fn another_films_file_is_never_moved() {
    for seed in 0..40 {
        let film = dialogue(3, HOUR);
        let sound = heard(&film, 900_000, 1_200_000, 10);
        let answer = judge(&dialogue(seed + 100, HOUR), &sound);
        assert_eq!(answer.verdict, Verdict::DoesNotFit, "{seed}: {answer:?}");
    }
}

/// Where the lines begin, end or rest for minutes, most shifts bring none into the sound. The few
/// that do must not stand out only because the rest is empty.
#[test]
fn another_films_file_with_lines_for_a_part_of_the_sound_does_not_stand_out() {
    let film = dialogue(3, HOUR);
    let mut highest = 0.0_f32;
    for seed in 0..60 {
        let from = 900_000 + seed as i64 * 4_000;
        let sound = heard(&film, from, from + 100_000, 10);
        let ends = from - 80_000 + seed as i64 * 2_500;
        let mut file = dialogue(seed + 100, HOUR);
        file.retain(|line| line.end_ms < ends);
        let answer = judge(&file, &sound);
        assert!(!is_moved(&answer), "{seed}: {answer:?}");
        highest = highest.max(clearness(&answer));
    }
    assert!(highest < MIN_CLEARNESS, "{highest}");
}

/// The same where the film is quiet for minutes just where the file has its lines.
#[test]
fn another_films_file_does_not_stand_out_where_the_film_is_quiet() {
    let film = dialogue(3, HOUR);
    let only = |lines: &[Span], from_ms: i64, to_ms: i64| {
        let mut lines = lines.to_vec();
        lines.retain(|line| (from_ms..to_ms).contains(&line.start_ms));
        lines
    };
    let mut highest = 0.0_f32;
    for seed in 0..60 {
        let from = 900_000 + seed as i64 * 4_000;
        let said = only(&film, from, from + 60_000);
        let sound = heard(&said, from, from + 300_000, 0);
        for (starts, ends) in [(80_000, 200_000), (100_000, 300_000)] {
            let file = only(&dialogue(seed + 100, HOUR), from + starts, from + ends);
            let answer = judge(&file, &sound);
            assert!(!is_moved(&answer), "{seed}: {answer:?}");
            highest = highest.max(clearness(&answer));
        }
    }
    assert!(highest < MIN_CLEARNESS, "{highest}");
}

#[test]
fn a_file_that_is_off_by_more_than_is_tried_is_not_moved() {
    let film = dialogue(4, HOUR);
    let sound = heard(&film, 900_000, 1_200_000, 10);
    for shift in [-600_000, -120_000, 100_000, 300_000] {
        let answer = judge(&moved(&film, shift), &sound);
        assert!(!is_moved(&answer), "{shift}: {answer:?}");
    }
}

#[test]
fn a_file_for_another_speed_is_stretched_and_moved() {
    let film = dialogue(5, HOUR);
    for from in [120_000, 1_500_000, 3_000_000] {
        let sound = heard(&film, from, from + 480_000, 15);
        for speed in SPEEDS {
            let file: Vec<Span> = film.iter().map(|line| line.at_speed(1.0 / speed)).collect();
            let answer = judge(&moved(&file, 6_000), &sound);
            let Verdict::Fits(fix) = answer.verdict else {
                panic!("{speed}: {answer:?}");
            };
            assert_eq!(fix.speed, speed, "{answer:?}");
            assert!(
                (fix.shift_ms as f64 + 6_000.0 * speed).abs() <= 40.0,
                "{answer:?}"
            );
        }
    }
}

/// What a sync measured with `lines` lines, all in agreement, at the file's own speed.
fn measured(lines: usize, clearness: f32) -> Measure {
    Measure {
        lines,
        clearness,
        ahead: 8.0,
        agreement: 1.0,
        best: Fix {
            shift_ms: -1_700,
            speed: 1.0,
        },
    }
}

#[test]
fn the_fewer_lines_there_are_the_better_they_must_fit() {
    for (lines, clearness, is_proven) in [
        (7, 30.0, false),
        (8, 18.1, true),
        // A wrong place in the film itself, seen on a real one.
        (11, 13.0, false),
        (11, 16.6, true),
        (20, 12.1, true),
        // Another film's file after seven minutes.
        (53, 10.6, false),
        (100, 12.1, true),
    ] {
        let verdict = verdict(&measured(lines, clearness));
        let fits = matches!(verdict, Verdict::Fits(_));
        assert_eq!(fits, is_proven, "{lines} lines, {clearness}: {verdict:?}");
    }
}

/// 25/24 was once ahead by 4.24 where 25/23.976 was right.
#[test]
fn of_two_speeds_that_are_nearly_the_same_the_right_one_must_be_far_ahead() {
    for (lines, ahead, is_proven) in [(92, 4.24, false), (39, 9.0, false), (92, 6.0, true)] {
        let mut measure = measured(lines, 22.0);
        measure.ahead = ahead;
        measure.best.speed = SPEEDS[1];
        let fits = matches!(verdict(&measure), Verdict::Fits(_));
        assert_eq!(fits, is_proven, "{lines} lines, ahead by {ahead}");
    }
}

/// For a minute or two a scene may fit nearly as well without stretching the file.
#[test]
fn a_file_for_another_speed_is_never_moved_without_being_stretched() {
    let film = dialogue(5, HOUR);
    for from in (60_000..3_000_000).step_by(98_000) {
        for (seconds, speed) in [(60, SPEEDS[1]), (90, SPEEDS[3]), (150, SPEEDS[2])] {
            let file: Vec<Span> = film.iter().map(|line| line.at_speed(1.0 / speed)).collect();
            let answer = judge(&file, &heard(&film, from, from + seconds * 1_000, 5));
            if let Verdict::Fits(fix) = answer.verdict {
                assert_eq!(fix.speed, speed, "{from}: {answer:?}");
            }
        }
    }
}

#[test]
fn a_file_for_another_cut_is_not_moved_where_the_cut_is() {
    let film = dialogue(6, HOUR);
    let mut file = film.clone();
    for line in file.iter_mut().filter(|line| line.start_ms > 1_000_000) {
        line.start_ms += 6_000;
        line.end_ms += 6_000;
    }
    let answer = judge(&file, &heard(&film, 910_000, 1_090_000, 10));
    assert!(!is_moved(&answer), "{answer:?}");
    let before = judge(&file, &heard(&film, 700_000, 900_000, 10));
    assert!(found_ms(&before).abs() <= 40, "{before:?}");
}

#[test]
fn a_few_lines_prove_nothing_however_well_they_fit() {
    let film = dialogue(7, HOUR);
    let few: Vec<Span> = film.iter().copied().step_by(8).collect();
    let answer = judge(&few, &heard(&few, 900_000, 1_080_000, 0));
    assert_eq!(answer.verdict, Verdict::TooFewLines, "{answer:?}");
    let none = judge(&[], &heard(&film, 900_000, 1_080_000, 0));
    assert_eq!(none.verdict, Verdict::TooFewLines, "{none:?}");
}

#[test]
fn silence_and_a_voice_that_never_stops_say_nothing() {
    let film = dialogue(8, HOUR);
    for level in [0, 255] {
        let sound = Heard {
            start_ms: 0,
            voice: vec![level; 10_000],
        };
        assert_eq!(judge(&film, &sound).verdict, Verdict::NoSpeech);
    }
    assert_eq!(judge(&film, &Heard::default()).verdict, Verdict::NoSpeech);
}

#[test]
fn noise_that_drowns_the_voices_gives_no_answer_instead_of_a_wrong_one() {
    for seed in 0..20 {
        let film = dialogue(seed + 50, HOUR);
        let answer = judge(&moved(&film, 7_000), &heard(&film, 900_000, 1_080_000, 48));
        if is_moved(&answer) {
            assert!((found_ms(&answer) + 7_000).abs() <= 200, "{answer:?}");
        }
    }
}

#[test]
fn times_far_outside_the_film_do_no_harm() {
    let film = dialogue(9, 600);
    let mut file = film.clone();
    file.push(Span {
        start_ms: i64::MAX - 10_000,
        end_ms: i64::MAX - 5_000,
    });
    let answer = judge(&file, &heard(&film, 200_000, 400_000, 10));
    assert!(found_ms(&answer).abs() <= 40, "{answer:?}");
}

/// From samples to the answer, through the voice detector.
#[test]
fn a_shift_is_found_from_the_sound_itself() {
    let film = dialogue(10, HOUR);
    let mut listener = crate::Listener::new(600_000);
    listener.hear(&crate::made_up_speech(&film, 600_000, 780_000));
    let answer = judge(&moved(&film, 4_000), &listener.finish());
    assert!((found_ms(&answer) + 4_000).abs() <= 100, "{answer:?}");
}

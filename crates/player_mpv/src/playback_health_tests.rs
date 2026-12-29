use super::*;

fn after(start: Instant, seconds: u64) -> Instant {
    start + Duration::from_secs(seconds)
}

fn playing(dropped: u64) -> HealthReading {
    HealthReading {
        dropped,
        fps: Some(60.0),
        is_playing: true,
        ..HealthReading::default()
    }
}

fn following(generation: u64) -> (PlaybackHealth, Instant) {
    let start = Instant::now();
    let mut health = PlaybackHealth::default();
    assert_eq!(health.follow(start, Some(generation)), None);
    (health, start)
}

/// Samples second by second, `lost_each` more frames every time; how often it was reported.
fn play(health: &mut PlaybackHealth, start: Instant, seconds: u64, lost_each: u64) -> usize {
    (0..=seconds)
        .filter(|second| health.add_sample(after(start, *second), playing(second * lost_each)))
        .count()
}

#[test]
fn a_smooth_stream_keeps_up_and_reports_its_figures_when_it_ends() {
    let (mut health, start) = following(3);
    health.note_position(start + Duration::from_millis(420));
    health.note_position(after(start, 5));
    assert_eq!(play(&mut health, start, 60, 0), 0);
    assert_eq!(
        health.follow(after(start, 61), None),
        Some(HealthReport {
            generation: 3,
            first_picture_ms: Some(420),
            dropped: 0,
            late: 0,
            kept_up: true,
        })
    );
    assert_eq!(health.follow(after(start, 62), None), None, "reported once");
}

#[test]
fn losing_a_tenth_of_the_frames_is_reported_every_ten_seconds() {
    let (mut health, start) = following(1);
    assert_eq!(play(&mut health, start, 9, 6), 0, "not judged before 10 s");
    let (mut health, start) = following(1);
    assert_eq!(play(&mut health, start, 10, 6), 1);
    let (mut health, start) = following(1);
    assert_eq!(play(&mut health, start, 60, 6), 5, "judged anew each time");
    let report = health.follow(after(start, 61), Some(2));
    assert!(report.is_some_and(|report| !report.kept_up && report.dropped == 360));
}

#[test]
fn losing_a_good_part_in_each_of_four_seconds_is_reported_at_once() {
    let cases = [(3, 9, 0), (4, 9, 1), (8, 9, 1), (9, 9, 2), (9, 8, 0)];
    for (seconds, lost_each, reported) in cases {
        let (mut health, start) = following(1);
        let found = play(&mut health, start, seconds, lost_each);
        assert_eq!(found, reported, "{lost_each} of 60 for {seconds} s");
    }
}

#[test]
fn a_jump_that_loses_many_frames_in_some_seconds_is_not_reported_early() {
    let (mut health, start) = following(1);
    for (second, dropped) in [0, 0, 60, 120, 180, 180, 180, 240, 240]
        .into_iter()
        .enumerate()
    {
        assert!(!health.add_sample(after(start, second as u64), playing(dropped)));
    }
}

#[test]
fn losing_fewer_frames_than_that_is_not_reported() {
    let (mut health, start) = following(1);
    assert_eq!(play(&mut health, start, 60, 5), 0);
}

#[test]
fn a_burst_of_lost_frames_that_passes_is_not_reported() {
    let (mut health, start) = following(1);
    let mut reported = 0;
    for second in 0..=40 {
        let dropped = if second < 15 { 0 } else { 50 };
        reported += usize::from(health.add_sample(after(start, second), playing(dropped)));
    }
    assert_eq!(reported, 0, "50 frames once is less than a tenth of 600");
}

#[test]
fn a_pause_or_a_wait_starts_the_judging_again() {
    let (mut health, start) = following(1);
    let waiting = HealthReading {
        is_playing: false,
        ..playing(48)
    };
    assert_eq!(play(&mut health, start, 8, 6), 0);
    assert!(!health.add_sample(after(start, 9), waiting));
    for second in 10..20 {
        assert!(!health.add_sample(after(start, second), playing(second * 6)));
    }
    assert!(health.add_sample(after(start, 20), playing(120)));
}

#[test]
fn an_unknown_or_impossible_frame_rate_is_judged_as_24_frames_a_second() {
    for fps in [None, Some(0.0), Some(f64::NAN), Some(-1.0)] {
        let (mut health, start) = following(1);
        let reading = |dropped| HealthReading {
            fps,
            ..playing(dropped)
        };
        assert!(!health.add_sample(start, reading(0)));
        assert!(
            health.add_sample(after(start, 10), reading(24)),
            "a tenth of 240 frames, rate {fps:?}"
        );
    }
}

#[test]
fn a_new_stream_starts_from_nothing() {
    let (mut health, start) = following(1);
    assert_eq!(play(&mut health, start, 9, 6), 0);
    assert!(health.follow(after(start, 10), Some(2)).is_some());
    assert!(health.wants_sample(after(start, 10)));
    assert!(
        !health.add_sample(after(start, 11), playing(600)),
        "the old stream's samples are gone"
    );
}

#[test]
fn counters_are_wanted_once_a_second_and_only_while_a_stream_is_open() {
    let (mut health, start) = following(1);
    assert!(health.wants_sample(start));
    assert!(!health.add_sample(start, playing(0)));
    assert!(!health.wants_sample(start + Duration::from_millis(999)));
    assert!(health.wants_sample(after(start, 1)));
    let _ = health.follow(after(start, 1), None);
    assert!(!health.wants_sample(after(start, 9)));
    assert!(!health.add_sample(after(start, 9), playing(9)));
}

#[test]
fn a_counter_that_falls_back_never_reads_as_lost_frames() {
    let (mut health, start) = following(1);
    assert!(!health.add_sample(start, playing(500)));
    assert!(!health.add_sample(after(start, 10), playing(3)));
}

#[test]
fn a_stream_that_did_not_keep_up_is_logged_as_a_warning_and_a_smooth_one_is_not() {
    let report = |kept_up| HealthReport {
        generation: 4,
        first_picture_ms: None,
        dropped: 7,
        late: 1,
        kept_up,
    };
    let ((), smooth) = log_capture::captured(|| report(true).log());
    assert!(smooth.nothing_above(tracing::Level::INFO));
    assert!(smooth.text.contains("dropped_frames=7"), "{}", smooth.text);
    let ((), behind) = log_capture::captured(|| report(false).log());
    assert_eq!(behind.count(tracing::Level::WARN), 1);
}

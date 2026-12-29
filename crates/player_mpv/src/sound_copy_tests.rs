use super::*;

fn state(ranges: &[(f64, f64)], more: &str) -> String {
    let ranges: Vec<String> = ranges
        .iter()
        .map(|(start, end)| format!("{{\"start\":{start},\"end\":{end}}}"))
        .collect();
    format!("{{\"seekable-ranges\":[{}]{more}}}", ranges.join(","))
}

fn stretch(ranges: &[(f64, f64)], position: f64, longest: f64) -> Option<(f64, f64, bool)> {
    stretch_from(ranges, position, (0.0, longest))
}

fn stretch_from(
    ranges: &[(f64, f64)],
    position: f64,
    first_and_longest: (f64, f64),
) -> Option<(f64, f64, bool)> {
    choose_stretch(&state(ranges, ""), position, first_and_longest)
        .map(|found| (found.from, found.to, found.is_from_the_start))
}

#[test]
fn a_short_cache_is_copied_whole() {
    assert_eq!(
        stretch(&[(100.0, 220.0)], 110.0, 300.0),
        Some((100.0, 220.0, true))
    );
}

#[test]
fn of_a_long_cache_most_is_taken_ahead_of_the_position() {
    assert_eq!(
        stretch(&[(100.0, 900.0)], 400.0, 180.0),
        Some((340.0, 520.0, false))
    );
    assert_eq!(
        stretch(&[(100.0, 900.0)], 110.0, 180.0),
        Some((100.0, 280.0, true)),
        "at its start"
    );
    assert_eq!(
        stretch(&[(100.0, 900.0)], 890.0, 180.0),
        Some((720.0, 900.0, false)),
        "at its end"
    );
}

#[test]
fn what_was_copied_before_is_left_out() {
    let held = [(100.0, 900.0)];
    let copied = |first| stretch_from(&held, 400.0, (first, 180.0));
    assert_eq!(copied(520.0), Some((520.0, 700.0, false)), "the next part");
    assert_eq!(copied(850.0), Some((850.0, 900.0, false)), "what is left");
    assert_eq!(copied(897.0), None, "too little");
    assert_eq!(copied(50.0), Some((340.0, 520.0, false)), "nothing yet");
}

#[test]
fn only_the_range_that_plays_counts() {
    let ranges = [(500.0, 600.0), (0.0, 30.0)];
    assert_eq!(stretch(&ranges, 550.0, 300.0), Some((500.0, 600.0, true)));
    assert_eq!(stretch(&ranges, 10.0, 300.0), Some((0.0, 30.0, true)));
    assert_eq!(stretch(&ranges, 300.0, 300.0), None, "between them");
}

#[test]
fn nothing_is_copied_when_there_is_too_little_or_no_answer() {
    assert_eq!(stretch(&[(0.0, 4.0)], 1.0, 300.0), None);
    assert_eq!(stretch(&[], 1.0, 300.0), None);
    for text in ["", "null", "{}", "{\"seekable-ranges\":3}"] {
        assert_eq!(choose_stretch(text, 1.0, (0.0, 300.0)), None, "{text}");
    }
}

#[test]
fn the_copy_stays_under_its_size() {
    // 100 s are held and take twice what may be written.
    let total = MAX_COPY_BYTES * 2.0;
    let text = state(&[(0.0, 100.0)], &format!(",\"total-bytes\":{total}"));
    let found = choose_stretch(&text, 0.0, (0.0, 300.0)).expect("a stretch");
    assert!((found.to - found.from - 50.0).abs() < 0.01, "{found:?}");
}

#[test]
fn the_last_seconds_of_a_stream_are_left_alone() {
    let text = state(&[(0.0, 100.0)], ",\"eof-cached\":true");
    let found = choose_stretch(&text, 50.0, (0.0, 300.0)).expect("a stretch");
    assert!((found.to - 95.0).abs() < 0.01, "{found:?}");
}

const FROM_THE_START: Stretch = Stretch {
    from: 100.0,
    to: 160.0,
    is_from_the_start: true,
};

fn placed(stretch: Stretch, seconds: f64) -> Option<f64> {
    place(stretch, (seconds * 16_000.0) as usize).ok()
}

#[test]
fn the_sound_is_placed_by_its_end() {
    let start = placed(FROM_THE_START, 60.04).expect("placed");
    assert!((start - 99.96).abs() < 0.001, "{start}");
}

#[test]
fn sound_that_does_not_fill_its_stretch_is_refused() {
    assert_eq!(placed(FROM_THE_START, 58.0), None, "a hole");
    assert_eq!(placed(FROM_THE_START, 62.0), None, "too much");
}

#[test]
fn a_stretch_from_the_middle_may_start_at_the_picture_before_it() {
    let middle = Stretch {
        is_from_the_start: false,
        ..FROM_THE_START
    };
    let start = placed(middle, 64.0).expect("placed");
    assert!((start - 96.0).abs() < 0.001, "{start}");
    assert_eq!(placed(middle, 58.0), None, "a hole");
    assert_eq!(placed(middle, 90.0), None, "far too much");
}

#[test]
fn the_scratch_folder_goes_with_all_that_is_in_it() {
    let parent = std::env::temp_dir().join(format!("cs_scratch_{}", std::process::id()));
    let scratch = Scratch::new(&parent).expect("a folder");
    let other = Scratch::new(&parent).expect("another");
    assert_ne!(scratch.folder, other.folder);
    std::fs::write(scratch.path("sound.wav"), b"x").expect("written");
    let folder = scratch.folder.clone();
    drop(scratch);
    assert!(!folder.exists());
    drop(other);
    let _ = std::fs::remove_dir(parent);
}

#[test]
fn only_copies_that_were_left_behind_are_removed() {
    let parent = std::env::temp_dir().join(format!("cs_left_{}", std::process::id()));
    let (old, new) = (parent.join("1-0"), parent.join("2-0"));
    for folder in [&old, &new] {
        std::fs::create_dir_all(folder).expect("a folder");
        std::fs::write(folder.join("stretch.mkv"), b"x").expect("written");
    }
    remove_left_behind(&parent);
    assert!(old.exists() && new.exists(), "both are new");
    let two_hours_ago = std::time::SystemTime::now() - Duration::from_secs(7_200);
    assert!(set_modified(&old, two_hours_ago));
    remove_left_behind(&parent);
    assert!(!old.exists() && new.exists());
    let _ = std::fs::remove_dir_all(parent);
}

/// Sets the time of a folder; Windows opens a folder only with a special flag.
fn set_modified(folder: &Path, time: std::time::SystemTime) -> bool {
    let mut options = std::fs::OpenOptions::new();
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const BACKUP_SEMANTICS: u32 = 0x0200_0000;
        const WRITE_ATTRIBUTES: u32 = 0x0100;
        options
            .access_mode(WRITE_ATTRIBUTES)
            .custom_flags(BACKUP_SEMANTICS);
    }
    #[cfg(not(windows))]
    options.read(true);
    let opened = options.open(folder);
    opened.is_ok_and(|folder| folder.set_modified(time).is_ok())
}

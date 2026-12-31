use super::*;

/// An element: id bytes, size (up to 126), body.
fn element(id: &[u8], body: &[u8]) -> Vec<u8> {
    let size = 0x80 | u8::try_from(body.len()).expect("short body");
    [id, &[size], body].concat()
}

fn track(kind: u8) -> Vec<u8> {
    element(
        &[0xAE],
        &[element(&[0xD7], &[1]), element(&[0x83], &[kind])].concat(),
    )
}

fn tracks(kinds: &[u8]) -> Vec<u8> {
    let list: Vec<u8> = kinds.iter().flat_map(|kind| track(*kind)).collect();
    element(&[0x16, 0x54, 0xAE, 0x6B], &list)
}

fn info(scale: Option<&[u8]>, duration: &[u8]) -> Vec<u8> {
    let scale = scale.map(|scale| element(&[0x2A, 0xD7, 0xB1], scale));
    let duration = element(&[0x44, 0x89], duration);
    element(
        &[0x15, 0x49, 0xA9, 0x66],
        &[scale.unwrap_or_default(), duration].concat(),
    )
}

/// A file whose segment goes on far past the data, as in every real one.
fn file(parts: &[Vec<u8>]) -> Vec<u8> {
    let header = element(&[0x1A, 0x45, 0xDF, 0xA3], &[]);
    let segment = [0x18, 0x53, 0x80, 0x67, 0x10, 0xFF, 0xFF, 0xFF];
    [&header[..], &segment, &parts.concat()].concat()
}

fn has_no_sound(kinds: &[u8]) -> bool {
    matroska_facts(&file(&[tracks(kinds)])).has_no_sound
}

#[test]
fn a_track_list_with_a_picture_and_no_sound_is_silent() {
    assert!(has_no_sound(&[1]));
    assert!(has_no_sound(&[1, 0x11]), "subtitles are no sound");
    assert!(!has_no_sound(&[1, 2]));
    assert!(!has_no_sound(&[2, 1]));
    assert!(!has_no_sound(&[3]), "picture and sound in one track");
    assert!(!has_no_sound(&[0x11]), "no picture either");
    assert!(!has_no_sound(&[]));
}

#[test]
fn a_track_list_cut_short_says_nothing_about_the_sound() {
    let whole = file(&[tracks(&[1, 0x11])]);
    for end in 0..whole.len() {
        let facts = matroska_facts(whole.get(..end).expect("in range"));
        assert!(!facts.has_no_sound, "cut at {end}");
    }
    assert!(matroska_facts(&whole).has_no_sound);
}

#[test]
fn a_track_that_does_not_say_what_it_holds_could_be_sound() {
    let nameless = element(&[0xAE], &element(&[0xD7], &[2]));
    let list = element(&[0x16, 0x54, 0xAE, 0x6B], &[track(1), nameless].concat());
    assert!(!matroska_facts(&file(&[list])).has_no_sound);
}

#[test]
fn the_length_is_the_duration_times_its_unit() {
    let length = |part: Vec<u8>| matroska_facts(&file(&[part])).length_ms;
    let (short, long) = (22_000.0_f32.to_be_bytes(), 5_400_000.0_f64.to_be_bytes());
    assert_eq!(length(info(None, &short)), Some(22_000));
    assert_eq!(length(info(None, &long)), Some(5_400_000));
    // One unit is 100 000 ns, a tenth of the usual one.
    assert_eq!(
        length(info(Some(&[0x01, 0x86, 0xA0]), &long)),
        Some(540_000)
    );
    for odd in [f64::NAN, f64::INFINITY, 0.0, -5.0] {
        assert_eq!(length(info(None, &odd.to_be_bytes())), None, "{odd}");
    }
    assert_eq!(length(info(None, &[1, 2, 3])), None, "not a real number");
    assert_eq!(length(tracks(&[1, 2])), None);
}

#[test]
fn the_length_and_the_tracks_are_found_in_either_order() {
    let length = info(None, &60_000.0_f32.to_be_bytes());
    for parts in [
        [length.clone(), tracks(&[1])],
        [tracks(&[1]), length.clone()],
    ] {
        let facts = matroska_facts(&file(&parts));
        assert!(facts.has_no_sound);
        assert_eq!(facts.length_ms, Some(60_000));
    }
}

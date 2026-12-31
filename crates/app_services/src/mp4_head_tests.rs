use super::*;

fn mp4_box(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let size = u32::try_from(body.len() + 8).expect("short body");
    [&size.to_be_bytes()[..], kind, body].concat()
}

fn track(handler: &[u8; 4]) -> Vec<u8> {
    let handler = mp4_box(b"hdlr", &[&[0; 8][..], handler, &[0; 13]].concat());
    let media = mp4_box(b"mdia", &[mp4_box(b"mdhd", &[0; 24]), handler].concat());
    mp4_box(b"trak", &[mp4_box(b"tkhd", &[0; 84]), media].concat())
}

/// The header of an index: its version and the bytes of the unit and the length.
fn header(version: u8, unit: u32, length: &[u8]) -> Vec<u8> {
    let dates = if version == 1 { 16 } else { 8 };
    let body = [
        &[version, 0, 0, 0][..],
        &vec![0; dates],
        &unit.to_be_bytes(),
        length,
        &[0; 80],
    ];
    mp4_box(b"mvhd", &body.concat())
}

fn file(index: &[Vec<u8>]) -> Vec<u8> {
    [
        mp4_box(b"ftyp", b"isom\0\0\0\0"),
        mp4_box(b"moov", &index.concat()),
        mp4_box(b"mdat", &[0; 40]),
    ]
    .concat()
}

fn usual_header() -> Vec<u8> {
    header(0, 1_000, &22_000_u32.to_be_bytes())
}

fn has_no_sound(handlers: &[&[u8; 4]]) -> bool {
    let mut index = vec![usual_header()];
    index.extend(handlers.iter().map(|handler| track(handler)));
    mp4_facts(&file(&index)).has_no_sound
}

fn length(index: &[Vec<u8>]) -> Option<i64> {
    mp4_facts(&file(index)).length_ms
}

#[test]
fn an_index_with_a_picture_and_no_sound_is_silent() {
    assert!(has_no_sound(&[b"vide"]));
    assert!(has_no_sound(&[b"vide", b"text"]));
    assert!(!has_no_sound(&[b"vide", b"soun"]));
    assert!(!has_no_sound(&[b"soun", b"vide"]));
    assert!(!has_no_sound(&[b"text"]), "no picture either");
    assert!(!has_no_sound(&[]));
}

#[test]
fn an_index_cut_short_says_nothing_about_the_sound() {
    let whole = file(&[usual_header(), track(b"vide")]);
    let index_ends = whole.len() - 48;
    for end in 0..index_ends {
        let facts = mp4_facts(whole.get(..end).expect("in range"));
        assert!(!facts.has_no_sound, "cut at {end}");
    }
    assert!(mp4_facts(whole.get(..index_ends).expect("in range")).has_no_sound);
}

#[test]
fn a_track_without_a_handler_could_be_sound() {
    let nameless = mp4_box(b"trak", &mp4_box(b"mdia", &mp4_box(b"mdhd", &[0; 24])));
    let index = [usual_header(), track(b"vide"), nameless];
    assert!(!mp4_facts(&file(&index)).has_no_sound);
}

#[test]
fn the_length_is_read_in_both_versions_of_the_header() {
    assert_eq!(length(&[usual_header()]), Some(22_000));
    let long = header(1, 90_000, &486_000_000_u64.to_be_bytes());
    assert_eq!(length(&[long]), Some(5_400_000));
    for unknown in [
        header(0, 1_000, &u32::MAX.to_be_bytes()),
        header(1, 1_000, &u64::MAX.to_be_bytes()),
        header(0, 1_000, &0_u32.to_be_bytes()),
        header(0, 0, &22_000_u32.to_be_bytes()),
        mp4_box(b"mvhd", &[0; 6]),
    ] {
        assert_eq!(length(&[unknown]), None);
    }
}

#[test]
fn a_long_index_tells_the_length_although_its_end_was_not_read() {
    let whole = file(&[usual_header(), track(b"vide"), track(b"soun")]);
    let facts = mp4_facts(whole.get(..200).expect("in range"));
    assert_eq!(facts.length_ms, Some(22_000));
    assert!(!facts.has_no_sound);
}

#[test]
fn a_file_in_fragments_is_as_long_as_its_fragments() {
    let first_fragment = header(0, 1_000, &4_000_u32.to_be_bytes());
    let total = mp4_box(
        b"mehd",
        &[&[0; 4][..], &2_700_000_u32.to_be_bytes()].concat(),
    );
    let known = mp4_box(b"mvex", &[total, mp4_box(b"trex", &[0; 24])].concat());
    assert_eq!(length(&[first_fragment.clone(), known]), Some(2_700_000));
    let unknown = mp4_box(b"mvex", &mp4_box(b"trex", &[0; 24]));
    assert_eq!(length(&[first_fragment, unknown]), None);
}

#[test]
fn an_index_at_the_end_of_the_file_and_odd_sizes_tell_nothing() {
    let nothing = HeadFacts::default();
    let start = mp4_box(b"ftyp", b"isom\0\0\0\0");
    let video_first = [&start[..], &[0, 0, 0, 0], b"mdat", &[7; 60]].concat();
    assert_eq!(mp4_facts(&video_first), nothing);
    let huge = [&start[..], &[0, 0, 0, 1], b"free", &[0xFF; 8], &[0; 20]].concat();
    assert_eq!(mp4_facts(&huge), nothing);
    let too_small = [&start[..], &[0, 0, 0, 3], b"moov", &[0; 20]].concat();
    assert_eq!(mp4_facts(&too_small), nothing);
    assert_eq!(mp4_facts(&[]), nothing);
}

proptest::proptest! {
    /// Whatever a host sends, reading it ends and stays in range.
    #[test]
    fn any_bytes_are_read_without_trouble(body in proptest::collection::vec(proptest::num::u8::ANY, 0..300)) {
        let _ = mp4_facts(&[&mp4_box(b"ftyp", b"isom")[..], &body].concat());
        let _ = mp4_facts(&file(&[body]));
    }
}

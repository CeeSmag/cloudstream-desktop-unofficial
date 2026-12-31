use core_model::AudioTrackFile;

use super::*;

const SILENT_PLAYLIST: &str = "#EXTM3U\n#EXT-X-STREAM-INF:CODECS=\"avc1.4d401f\"\na.m3u8\n";
const SHORT_PLAYLIST: &str = "#EXTM3U\n#EXTINF:22,\na.ts\n#EXT-X-ENDLIST\n";

fn answer(head: &str) -> ProbeResponse {
    ProbeResponse {
        status: 200,
        head: head.as_bytes().to_vec(),
        ..ProbeResponse::default()
    }
}

fn film() -> ExpectedLength {
    ExpectedLength::of_title("Movie", false, None)
}

fn flaw(head: &str) -> Option<SourceFlaw> {
    flaw_of(&PlayableLink::default(), &answer(head), film())
}

#[test]
fn a_stream_with_only_a_picture_has_no_sound() {
    assert_eq!(flaw(SILENT_PLAYLIST), Some(SourceFlaw::NoSound));
    let marked = format!("\u{feff}{SILENT_PLAYLIST}");
    assert_eq!(flaw(&marked), Some(SourceFlaw::NoSound));
}

#[test]
fn separate_audio_files_bring_the_sound() {
    let link = PlayableLink {
        audio_tracks: vec![AudioTrackFile {
            url: "https://cdn.test/sound.m4a".into(),
            ..AudioTrackFile::default()
        }],
        ..PlayableLink::default()
    };
    assert_eq!(flaw_of(&link, &answer(SILENT_PLAYLIST), film()), None);
}

#[test]
fn another_video_than_the_title_has_the_wrong_length() {
    assert_eq!(flaw(SHORT_PLAYLIST), Some(SourceFlaw::WrongLength));
    let any = ExpectedLength::Any;
    let link = PlayableLink::default();
    assert_eq!(flaw_of(&link, &answer(SHORT_PLAYLIST), any), None);
}

#[test]
fn an_answer_that_was_not_read_to_its_end_proves_nothing_missing() {
    let mut longer = answer(SILENT_PLAYLIST);
    longer.total_bytes = Some(longer.head.len() as u64 + 1);
    assert_eq!(flaw_of(&PlayableLink::default(), &longer, film()), None);
    longer.total_bytes = Some(longer.head.len() as u64);
    let whole = flaw_of(&PlayableLink::default(), &longer, film());
    assert_eq!(whole, Some(SourceFlaw::NoSound));
    let full = "#".repeat(usize::try_from(PROBE_BYTES).expect("fits"));
    assert_eq!(flaw(&format!("{SILENT_PLAYLIST}{full}")), None);
}

#[test]
fn an_answer_nobody_understands_has_no_flaw() {
    for head in ["", "hello", "<html></html>", "{\"a\":1}"] {
        assert_eq!(flaw(head), None, "{head}");
    }
}

#[test]
fn another_video_is_worse_than_one_without_sound() {
    assert!(SourceFlaw::WrongLength > SourceFlaw::NoSound);
}

use super::*;

fn is_silent(playlist: &str) -> bool {
    hls_facts(playlist, true).has_no_sound
}

const SILENT: &str = "#EXTM3U\n\
    #EXT-X-STREAM-INF:BANDWIDTH=900000,CODECS=\"avc1.4d401f\"\nlow.m3u8\n\
    #EXT-X-STREAM-INF:BANDWIDTH=9000000,CODECS=\"hvc1.2.4.L153.B0, wvtt\",RESOLUTION=1920x1080\nhigh.m3u8\n";

#[test]
fn a_playlist_whose_variants_name_only_pictures_is_silent() {
    assert!(is_silent(SILENT));
    assert!(!hls_facts(SILENT, false).has_no_sound, "not all of it read");
}

#[test]
fn a_playlist_is_not_called_silent_when_any_variant_could_have_sound() {
    for variant in [
        "CODECS=\"avc1.4d401f,mp4a.40.2\"",
        "CODECS=\"mp4a.40.2\"",
        "CODECS=\"avc1.4d401f,strange.1\"",
        "CODECS=\"wvtt\"",
        "BANDWIDTH=1",
        "CODECS=\"avc1.4d401f\",AUDIO=\"sound\"",
        "CODECS=\"\"",
    ] {
        let playlist = format!("{SILENT}#EXT-X-STREAM-INF:{variant}\nmore.m3u8\n");
        assert!(!is_silent(&playlist), "{variant}");
    }
}

#[test]
fn sound_offered_apart_keeps_a_playlist_from_being_silent() {
    let with = |media: &str| format!("{SILENT}#EXT-X-MEDIA:{media}\n");
    assert!(!is_silent(&with(
        "TYPE=AUDIO,GROUP-ID=\"a\",URI=\"a.m3u8\""
    )));
    assert!(!is_silent(&with("GROUP-ID=\"a\"")), "it could be sound");
    assert!(is_silent(&with("TYPE=SUBTITLES,GROUP-ID=\"s\"")));
}

#[test]
fn a_playlist_of_pieces_says_nothing_about_its_sound() {
    assert!(!is_silent("#EXTM3U\n#EXTINF:6,\na.ts\n#EXT-X-ENDLIST\n"));
    assert!(!is_silent("#EXTM3U\n"));
}

#[test]
fn attributes_are_read_with_their_quotes() {
    let line = "BANDWIDTH=1,NAME=\"a, b=c\",CODECS=\"avc1,mp4a\",FRAME-RATE=25";
    assert_eq!(attribute(line, "CODECS"), Some("avc1,mp4a"));
    assert_eq!(attribute(line, "NAME"), Some("a, b=c"));
    assert_eq!(attribute(line, "FRAME-RATE"), Some("25"));
    assert_eq!(attribute(line, "b"), None, "inside the quotes");
    let supplemental = "SUPPLEMENTAL-CODECS=\"dvh1.08.07/db4h\"";
    assert_eq!(attribute(supplemental, "CODECS"), None);
    assert_eq!(attribute("CODECS=\"open", "CODECS"), None);
}

#[test]
fn a_finished_playlist_is_as_long_as_its_pieces() {
    let pieces = "#EXTM3U\r\n#EXTINF:10.0,\r\na.ts\r\n#EXTINF:8,Title, more\r\nb.ts\r\n#EXTINF:4.5\r\nc.ts\r\n";
    let finished = format!("{pieces}#EXT-X-ENDLIST\r\n");
    assert_eq!(hls_facts(&finished, true).length_ms, Some(22_500));
    assert_eq!(hls_facts(pieces, true).length_ms, None, "live");
    assert_eq!(hls_facts(&finished, false).length_ms, None, "cut short");
    let odd = format!("{pieces}#EXTINF:soon,\nd.ts\n#EXT-X-ENDLIST\n");
    assert_eq!(hls_facts(&odd, true).length_ms, None);
    assert_eq!(hls_facts("#EXTM3U\n#EXT-X-ENDLIST\n", true).length_ms, None);
}

#[test]
fn a_manifest_that_never_speaks_of_audio_is_silent() {
    let manifest = |sets: &str| format!("<?xml version=\"1.0\"?>\n<MPD>{sets}</MPD>\n");
    let picture = "<AdaptationSet><Representation codecs=\"avc1.640028\"/></AdaptationSet>";
    let is_silent = |sets: &str, whole| dash_facts(&manifest(sets), whole).has_no_sound;
    assert!(is_silent(picture, true));
    assert!(!is_silent(picture, false));
    for other in [
        "<AdaptationSet mimeType=\"audio/mp4\"/>",
        "<AdaptationSet contentType='Audio'/>",
        "<Representation codecs=\"mp4a.40.2\"/>",
        "<Period xlink:href=\"more.xml\"/>",
    ] {
        assert!(!is_silent(&format!("{picture}{other}"), true), "{other}");
    }
    assert!(!is_silent("<AdaptationSet/>", true), "names no codec");
    let cut_short = manifest(picture).replace("</MPD>", "");
    assert!(!dash_facts(&cut_short, true).has_no_sound);
}

#[test]
fn a_manifest_gives_its_length_unless_it_is_live() {
    let length = |attributes: &str| {
        let start = format!("<?xml version='1.0'?><MPD {attributes}><Period duration=\"PT1S\">");
        dash_facts(&start, false).length_ms
    };
    let known = "mediaPresentationDuration=\"PT1H30M5.5S\"";
    assert_eq!(length(known), Some(5_405_500));
    assert_eq!(
        length(&format!("type=\"static\"\n{known}")),
        Some(5_405_500)
    );
    assert_eq!(length(&format!("type='dynamic' {known}")), None);
    assert_eq!(length("type=\"static\""), None);
}

#[test]
fn lengths_are_read_as_the_standard_writes_them() {
    let cases = [
        ("PT22S", Some(22.0)),
        ("P0DT45M", Some(2_700.0)),
        ("P1D", Some(86_400.0)),
        ("P0Y0M0DT2H", None),
        ("PT", Some(0.0)),
        ("PT5", None),
        ("PTS", None),
        ("22", None),
        ("P", Some(0.0)),
        ("", None),
    ];
    for (text, expected) in cases {
        assert_eq!(iso_seconds(text), expected, "{text}");
    }
}

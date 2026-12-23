use super::*;
use VideoCodec::{Av1, Hevc, Vp9, H264};

/// An element of a Matroska file: id bytes, size (up to 126), body.
fn element(id: &[u8], body: &[u8]) -> Vec<u8> {
    let size = 0x80 | u8::try_from(body.len()).expect("short body");
    [id, &[size], body].concat()
}

fn matroska(codec_id: &[u8], settings: &[u8]) -> Vec<u8> {
    let audio = element(
        &[0xAE],
        &[element(&[0x83], &[2]), element(&[0x86], b"A_AAC")].concat(),
    );
    let video = element(
        &[0xAE],
        &[
            element(&[0x83], &[1]),
            element(&[0x86], codec_id),
            element(&[0x63, 0xA2], settings),
        ]
        .concat(),
    );
    let tracks = element(&[0x16, 0x54, 0xAE, 0x6B], &[audio, video].concat());
    let header = element(&[0x1A, 0x45, 0xDF, 0xA3], &[]);
    [header, element(&[0x18, 0x53, 0x80, 0x67], &tracks)].concat()
}

fn mp4(box_name: &[u8; 4], settings: &[u8]) -> Vec<u8> {
    [
        &[0, 0, 0, 24][..],
        b"ftypisom....moov....",
        box_name,
        settings,
    ]
    .concat()
}

/// HEVC settings with this profile.
fn hevc_settings(profile: u8) -> Vec<u8> {
    let mut settings = vec![0; 23];
    settings.splice(0..2, [1, profile]);
    settings
}

fn coding(head: &[u8]) -> Option<Coding> {
    let link = PlayableLink::default();
    video_format(&link, head).map(|format| (format.codec, format.is_ten_bit))
}

#[test]
fn a_matroska_file_names_the_codec_of_its_video_track() {
    let cases: [(&[u8], Vec<u8>, Coding); 6] = [
        (b"V_MPEG4/ISO/AVC", vec![1, 100, 0, 40], (H264, false)),
        (b"V_MPEG4/ISO/AVC", vec![1, 110, 0, 40], (H264, true)),
        (b"V_MPEGH/ISO/HEVC", hevc_settings(1), (Hevc, false)),
        (b"V_MPEGH/ISO/HEVC", hevc_settings(2), (Hevc, true)),
        (b"V_VP9", Vec::new(), (Vp9, false)),
        (b"V_AV1", vec![0x81, 0x08, 0x4C, 0], (Av1, true)),
    ];
    for (id, settings, expected) in cases {
        assert_eq!(coding(&matroska(id, &settings)), Some(expected));
    }
    assert_eq!(coding(&matroska(b"V_MPEG2", &[])), None);
}

#[test]
fn an_mp4_file_that_starts_with_its_index_tells_too() {
    assert_eq!(coding(&mp4(b"avcC", &[1, 77, 0, 40])), Some((H264, false)));
    assert_eq!(coding(&mp4(b"hvcC", &hevc_settings(2))), Some((Hevc, true)));
    assert_eq!(coding(&mp4(b"av1C", &[0x81, 0, 0])), Some((Av1, false)));
    let vp9 = [1, 0, 0, 0, 2, 51];
    assert_eq!(coding(&mp4(b"vpcC", &vp9)), Some((Vp9, true)));
    assert_eq!(coding(&mp4(b"mdat", &[0; 64])), None, "index at the end");
}

#[test]
fn a_playlist_is_judged_by_its_best_variant() {
    let playlist = "#EXTM3U\n\
        #EXT-X-STREAM-INF:BANDWIDTH=900000,CODECS=\"avc1.4d401f,mp4a.40.2\"\nlow.m3u8\n\
        #EXT-X-STREAM-INF:BANDWIDTH=9000000,CODECS=\"mp4a.40.2,hvc1.2.4.L153.B0\"\nhigh.m3u8\n";
    assert_eq!(coding(playlist.as_bytes()), Some((Hevc, true)));
    assert_eq!(coding(b"#EXTM3U\n#EXTINF:6,\na.ts\n"), None);
}

#[test]
fn codec_names_are_read_like_the_standard_writes_them() {
    let cases = [
        ("avc1.640028", Some((H264, false))),
        ("avc1.6e0028", Some((H264, true))),
        ("hev1.1.6.L120", Some((Hevc, false))),
        ("dvh1.05.06", Some((Hevc, true))),
        ("vp09.00.40.08", Some((Vp9, false))),
        ("vp09.02.40.10", Some((Vp9, true))),
        ("av01.0.08M.08", Some((Av1, false))),
        ("av01.0.08M.10", Some((Av1, true))),
        ("mp4a.40.2", None),
        ("avc1", Some((H264, false))),
    ];
    for (name, expected) in cases {
        assert_eq!(coding_of_codec_name(name), expected, "{name}");
    }
}

#[test]
fn a_manifest_tells_only_when_all_its_videos_are_alike() {
    let same = br#"<MPD><R codecs="avc1.640028"/><R codecs="avc1.640028"/><R codecs="mp4a.40.2"/>"#;
    assert_eq!(coding(same), Some((H264, false)));
    let mixed = br#"<MPD><R codecs="avc1.640028"/><R codecs="av01.0.08M.10"/>"#;
    assert_eq!(coding(mixed), None);
}

#[test]
fn a_name_is_asked_only_when_the_file_says_nothing() {
    let named = |name: &str, head: &[u8]| {
        let link = PlayableLink {
            name: name.to_owned(),
            quality: 1440,
            ..PlayableLink::default()
        };
        video_format(&link, head)
    };
    let format = |codec, is_ten_bit| {
        Some(VideoFormat {
            codec,
            is_ten_bit,
            height: Some(1440),
        })
    };
    assert_eq!(named("Sample 1440p x265 10bit", b""), format(Hevc, true));
    assert_eq!(named("Sample.AV1.WEB", b""), format(Av1, false));
    assert_eq!(named("Wav1 mix", b""), None, "part of another word");
    assert_eq!(named("Sample 1440p", b""), None);
    let h264 = mp4(b"avcC", &[1, 100, 0, 40]);
    assert_eq!(named("Sample x265", &h264), format(H264, false));
}

#[test]
fn a_file_cut_off_anywhere_is_read_without_trouble() {
    for whole in [
        matroska(b"V_MPEGH/ISO/HEVC", &hevc_settings(2)),
        mp4(b"hvcC", &hevc_settings(2)),
    ] {
        for end in 0..whole.len() {
            let _ = coding(whole.get(..end).expect("in range"));
        }
    }
}

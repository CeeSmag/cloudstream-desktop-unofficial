//! Reads how a stream's video is compressed from its first bytes: the track list of a Matroska
//! file, the decoder settings of an MP4 file, the codec names in a playlist. A stream whose start
//! says nothing is judged by the words in its name, and otherwise stays unknown.

use core_model::PlayableLink;
use player_api::{VideoCodec, VideoFormat};

use crate::matroska_head::{
    elements, is_matroska, number_of, track_entries, TRACK_TYPE, VIDEO_TRACK,
};

/// Matroska elements of a track: which codec, and its settings.
const CODEC_ID: u32 = 0x86;
const CODEC_PRIVATE: u32 = 0x63A2;
/// H.264 profiles from this one on (High 10, High 4:2:2, High 4:4:4) no graphics card decodes.
const H264_HIGH_10: u8 = 110;

/// Codec and bit depth, without the size of the picture.
type Coding = (VideoCodec, bool);

/// The video format of `link`, whose file starts with `head`; `None` when nothing tells.
pub(crate) fn video_format(link: &PlayableLink, head: &[u8]) -> Option<VideoFormat> {
    let (codec, is_ten_bit) = coding_in(head).or_else(|| coding_in_name(&link.name))?;
    Some(VideoFormat {
        codec,
        is_ten_bit,
        height: u32::try_from(link.quality).ok().filter(|lines| *lines > 0),
    })
}

fn coding_in(head: &[u8]) -> Option<Coding> {
    if is_matroska(head) {
        return track_entries(head).find_map(coding_of_track);
    }
    if head.get(4..8) == Some(&b"ftyp"[..]) {
        return coding_in_mp4(head);
    }
    let text = String::from_utf8_lossy(head);
    let text = text.trim_start();
    if text.starts_with("#EXTM3U") {
        return coding_of_best_variant(text);
    }
    if text.starts_with("<?xml") || text.starts_with("<MPD") {
        return only_coding(text.split("codecs=").skip(1).filter_map(in_quotes));
    }
    None
}

/// The coding of one Matroska track, if it is a video track.
fn coding_of_track(entry: &[u8]) -> Option<Coding> {
    let (mut kind, mut id, mut settings) = (0, &[][..], &[][..]);
    for (element, body) in elements(entry) {
        match element {
            TRACK_TYPE => kind = number_of(body),
            CODEC_ID => id = body,
            CODEC_PRIVATE => settings = body,
            _ => {}
        }
    }
    if kind != VIDEO_TRACK {
        return None;
    }
    let codec = match id {
        b"V_MPEG4/ISO/AVC" => VideoCodec::H264,
        b"V_MPEGH/ISO/HEVC" => VideoCodec::Hevc,
        b"V_VP9" => VideoCodec::Vp9,
        b"V_AV1" => VideoCodec::Av1,
        _ => return None,
    };
    Some((codec, is_ten_bit(codec, settings)))
}

/// MP4 keeps the same settings in a box named after the codec.
fn coding_in_mp4(head: &[u8]) -> Option<Coding> {
    let boxes = [
        (&b"avcC"[..], VideoCodec::H264),
        (b"hvcC", VideoCodec::Hevc),
        (b"vpcC", VideoCodec::Vp9),
        (b"av1C", VideoCodec::Av1),
    ];
    boxes.into_iter().find_map(|(name, codec)| {
        let at = head.windows(name.len()).position(|part| part == name)?;
        let body = head.get(at + name.len()..)?;
        // `vpcC` alone starts with a version of its own.
        let settings = if codec == VideoCodec::Vp9 {
            body.get(4..)?
        } else {
            body
        };
        Some((codec, is_ten_bit(codec, settings)))
    })
}

/// Reads the bit depth out of a codec's settings (`AVCDecoderConfigurationRecord` and its like).
/// Settings that say nothing mean eight bits.
fn is_ten_bit(codec: VideoCodec, settings: &[u8]) -> bool {
    let byte = |at: usize| settings.get(at).copied().unwrap_or(0);
    match codec {
        VideoCodec::H264 => byte(1) >= H264_HIGH_10 && byte(1) != 0,
        // The profile (2 = Main 10); a bit depth above eight in any other profile counts too.
        VideoCodec::Hevc => byte(1) & 0x1F == 2 || byte(17) & 0b111 > 0,
        VideoCodec::Vp9 => byte(0) >= 2,
        VideoCodec::Av1 => byte(2) & 0b0100_0000 != 0,
    }
}

/// The coding of the variant with the most data, which is the one mpv plays.
fn coding_of_best_variant(playlist: &str) -> Option<Coding> {
    let variants = playlist
        .lines()
        .filter_map(|line| line.trim().strip_prefix("#EXT-X-STREAM-INF:"));
    let best = variants.max_by_key(|line| bandwidth_of(line))?;
    let names = best.split("CODECS=").nth(1).and_then(in_quotes)?;
    names.split(',').find_map(coding_of_codec_name)
}

fn bandwidth_of(variant: &str) -> u64 {
    let digits = variant
        .split(',')
        .find_map(|part| part.trim().strip_prefix("BANDWIDTH="));
    digits.and_then(|text| text.parse().ok()).unwrap_or(0)
}

/// The text in the quotes that `text` starts with.
fn in_quotes(text: &str) -> Option<&str> {
    text.strip_prefix('"')?.split('"').next()
}

/// The coding all the named videos share; `None` when they differ, since the player picks later.
fn only_coding<'a>(names: impl Iterator<Item = &'a str>) -> Option<Coding> {
    let mut codings = names.flat_map(|list| list.split(',').filter_map(coding_of_codec_name));
    let first = codings.next()?;
    codings.all(|other| other == first).then_some(first)
}

/// Reads a name such as `hvc1.2.4.L153.B0` (RFC 6381); `None` for sound and unknown names.
fn coding_of_codec_name(name: &str) -> Option<Coding> {
    let mut parts = name.trim().split('.');
    let kind = parts.next()?;
    let profile = parts.next().unwrap_or_default();
    match kind {
        "avc1" | "avc3" => {
            let number = profile
                .get(..2)
                .and_then(|hex| u8::from_str_radix(hex, 16).ok());
            Some((VideoCodec::H264, number >= Some(H264_HIGH_10)))
        }
        "hvc1" | "hev1" | "dvh1" | "dvhe" => {
            // Dolby Vision (`dv…`) is always ten bits.
            Some((VideoCodec::Hevc, profile == "2" || kind.starts_with("dv")))
        }
        "vp09" => Some((VideoCodec::Vp9, profile >= "02")),
        "av01" => Some((VideoCodec::Av1, parts.nth(1) == Some("10"))),
        _ => None,
    }
}

/// Words that release names use.
fn coding_in_name(name: &str) -> Option<Coding> {
    let name = name.to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|word| name.contains(word));
    let is_av1 = || {
        name.split(|c: char| !c.is_ascii_alphanumeric())
            .any(|word| word == "av1")
    };
    let codec = if has(&["hevc", "x265", "h265", "h.265"]) {
        VideoCodec::Hevc
    } else if is_av1() {
        VideoCodec::Av1
    } else if has(&["x264", "h264", "h.264"]) {
        VideoCodec::H264
    } else {
        return None;
    };
    Some((codec, has(&["10bit", "10-bit", "10 bit", "hi10"])))
}

#[cfg(test)]
#[path = "video_format_tests.rs"]
mod tests;

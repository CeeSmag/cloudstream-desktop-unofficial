//! Release names as people write them.

use super::*;

fn episodes(text: &str) -> Option<(u32, u32, u32)> {
    ReleaseName::new(text)
        .episodes()
        .map(|(season, range)| (season, *range.start(), *range.end()))
}

#[test]
fn episodes_one_is_read_in_every_usual_form() {
    for text in [
        "Sample.Show.S06E09.HDTV.x264-GRP[site]",
        "Sample Show (2005) - s06e09 - The Name",
        "Sample Show S6 E9",
        "Sample.Show.S06.E09.WEBRip",
        "Se06.Ep009.NF.Web-DL",
        "Sample_Show_6x09_[720p]",
        "S06E09",
    ] {
        assert_eq!(episodes(text), Some((6, 9, 9)), "{text}");
    }
}

#[test]
fn episodes_two_in_one_file_are_a_range() {
    for text in [
        "Sample.Show.S07E11E12.HDTV",
        "Sample Show - S07E11-E12",
        "Sample Show S07E11-12 720p",
        "Sample Show S07E11 & E12",
    ] {
        assert_eq!(episodes(text), Some((7, 11, 12)), "{text}");
    }
}

#[test]
fn episodes_numbers_that_mean_something_else_are_left_alone() {
    assert_eq!(episodes("Sample.Show.S01E01.720p.WEB"), Some((1, 1, 1)));
    assert_eq!(episodes("Sample.Show.S01E01 2 Fast"), Some((1, 1, 1)));
    assert_eq!(episodes("Sample.Show.S01E05-1080p"), Some((1, 5, 5)));
    for text in [
        "Sample Film 2010 1920x1080",
        "Sample Film 2x4",
        "Classes 101",
        "Sample.Film.DDP5.1.x264",
        "[Group] Sample Show - 1100",
        "",
    ] {
        assert_eq!(episodes(text), None, "{text}");
    }
}

#[test]
fn source_and_group_are_read_from_a_release() {
    let release = ReleaseName::new("Sample.Film.2010.1080p.BluRay.x264-GROUP.mkv");
    assert_eq!(release.source(), Some(PictureSource::BluRay));
    assert_eq!(release.group(), Some("group"));
    let release = ReleaseName::new("Sample.Film.2010.720p.WEB-DL.x264.TAKER");
    assert_eq!(release.source(), Some(PictureSource::Web));
    assert_eq!(
        ReleaseName::new("Sample.Film.2010.720p.x264.TAKER").group(),
        Some("taker")
    );
    let release = ReleaseName::new("Sample.Show.S06E09.HDTV.x264-KEEPERS[site]");
    assert_eq!(release.source(), Some(PictureSource::Television));
    assert_eq!(release.group(), Some("keepers"));
}

#[test]
fn group_a_name_that_is_no_release_has_none() {
    for text in [
        "Server 1",
        "Arabic",
        "",
        "Sample.Film.2010.1080p",
        "Sample.Film.2010.WEB-DL",
    ] {
        assert_eq!(ReleaseName::new(text).group(), None, "{text}");
    }
}

#[test]
fn unfit_words_count_only_after_the_title() {
    assert!(ReleaseName::new("Sample.Film.TS.XviD.Dual").is_cinema_recording());
    assert!(ReleaseName::new("Sample.Film.2008.HDCAM.x264").is_cinema_recording());
    assert!(!ReleaseName::new("Cam.2018.1080p.WEB").is_cinema_recording());
    assert!(ReleaseName::new("Sample_Film_Trailer_(HD)").is_trailer());
    assert!(!ReleaseName::new("Trailer.Park.2010.BluRay").is_trailer());
    assert!(ReleaseName::new("Sample Film 2020 WEB AI translated").is_machine_made());
    assert!(!ReleaseName::new("AI.2001.BluRay.x264-GROUP").is_machine_made());
}

#[test]
fn halves_of_a_film_are_recognised() {
    for text in [
        "Sample.Film.DVDRip.XviD-GRP CD1",
        "Sample Film (2008) CD 2",
        "a film cd1",
    ] {
        assert!(ReleaseName::new(text).is_half_a_film(), "{text}");
    }
    assert!(!ReleaseName::new("Sample.Film.Part.1.2008.BluRay").is_half_a_film());
}

#[test]
fn details_words_of_the_title_say_nothing_about_the_file() {
    let title = ReleaseName::new("[Group] Ai no Sample Cam - 01 [720p]");
    assert!(!title.is_machine_made() && !title.is_trailer() && !title.is_cinema_recording());
    assert!(ReleaseName::new("Other.Film.HDCAM.x264").is_cinema_recording());
    assert!(ReleaseName::new("[Group] Other Show - 01 (AI translated)").is_machine_made());
}

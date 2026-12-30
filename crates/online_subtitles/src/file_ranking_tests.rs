//! The order of files for one video, with made-up releases and real-looking numbers.

use proptest::prelude::*;

use super::*;

const FILM: Place = Place::Film;
/// A film of 152 minutes whose talking ends after 145.
const FILM_S: u32 = 9_120;

fn file(release: &str, length_s: u32, lines: u32) -> OnlineFile {
    OnlineFile {
        address: format!(
            "https://sub.test/{}/{length_s}/{lines}",
            release.replace(' ', "_")
        ),
        release: release.into(),
        length_s: (length_s > 0).then_some(length_s),
        lines,
        fps_milli: None,
        hearing_impaired: false,
        machine_made: false,
        is_converted: false,
        region: None,
    }
}

fn video(length_s: u32, release: &str) -> PlayingVideo {
    PlayingVideo {
        length_s: Some(length_s),
        release: release.into(),
    }
}

/// Without knowing what the title is called.
fn rank(files: &[OnlineFile], place: Place, video: &PlayingVideo) -> Vec<RankedFile> {
    rank_files(files, place, video, TitleNames::default())
}

fn names(ranked: &[RankedFile]) -> Vec<&str> {
    ranked.iter().map(|one| one.file.release.as_str()).collect()
}

fn episode(season: u32, episode: u32) -> Place {
    Place::Episode {
        season: Some(season),
        episode,
    }
}

#[test]
fn rank_files_other_episodes_trailers_and_cinema_recordings_are_left_out() {
    let files = [
        file("Sample.Show.S06E10.HDTV.x264-GRP", 3_400, 500),
        file("Sample.Show.S06E09.HDTV.x264-GRP", 3_400, 501),
        file("Sample.Show.S05E09.HDTV.x264-GRP", 3_400, 502),
        file("Sample Show ep nine", 3_400, 503),
        file("Sample.Show.S06E09.Trailer", 3_400, 504),
        file("Sample.Show.S06E09.WEB empty", 3_400, 0),
    ];
    let ranked = rank(&files, episode(6, 9), &video(3_600, ""));
    let mut left = names(&ranked);
    left.sort_unstable();
    assert_eq!(
        left,
        ["Sample Show ep nine", "Sample.Show.S06E09.HDTV.x264-GRP"]
    );

    let film = [
        file("Sample.Film.2008.TS.XviD", 8_700, 900),
        file("Sample.Film.2008.WEB", 8_700, 901),
    ];
    assert_eq!(
        names(&rank(&film, FILM, &video(FILM_S, ""))),
        ["Sample.Film.2008.WEB"]
    );
    let cinema = video(FILM_S, "Sample.Film.2008.HDCAM.x264-GRP");
    assert_eq!(
        rank(&film, FILM, &cinema).len(),
        2,
        "fits a recording as well"
    );
}

#[test]
fn rank_files_a_double_episode_belongs_to_both_its_numbers() {
    let files = [file("Sample.Show.S07E11E12.HDTV", 2_540, 900)];
    let long = video(2_640, "");
    assert_eq!(rank(&files, episode(7, 12), &long).len(), 1);
    assert_eq!(rank(&files, episode(7, 11), &long).len(), 1);
    assert_eq!(rank(&files, episode(7, 13), &long).len(), 0);
    let half = rank(&files, episode(7, 12), &video(1_290, ""));
    assert!(
        half.iter().all(|one| one.marks.other_version),
        "too long for one half: {half:?}"
    );
}

#[test]
fn rank_files_the_same_group_then_the_same_source_come_first() {
    let files = [
        file("Sample.Film.2008.720p.BluRay.x264-OTHER", 8_690, 1_000),
        file("Sample.Film.2008.1080p.WEB-DL.x264-THIRD", 8_690, 1_001),
        file("Sample Film", 8_690, 1_002),
        file("Sample.Film.2008.DVDRip.XviD-GROUP", 8_690, 1_003),
    ];
    let playing = video(FILM_S, "Sample.Film.2008.2160p.WEB-DL.x265-GROUP");
    assert_eq!(
        names(&rank(&files, FILM, &playing)),
        [
            "Sample.Film.2008.DVDRip.XviD-GROUP",
            "Sample.Film.2008.1080p.WEB-DL.x264-THIRD",
            "Sample Film",
            "Sample.Film.2008.720p.BluRay.x264-OTHER",
        ]
    );
}

#[test]
fn rank_files_files_for_25_pictures_a_second_are_marked_and_come_later() {
    let mut files = vec![
        file("Sample.Film.PAL.DVDRip", 8_334, 1_886),
        file("Sample.Film.A", 8_690, 1_640),
        file("Sample.Film.B", 8_693, 1_700),
        file("Sample.Film.C", 8_686, 1_650),
    ];
    let wrongly_said = OnlineFile {
        fps_milli: Some(25_000),
        ..file("Sample.Film.D", 8_691, 1_808)
    };
    files.push(wrongly_said);
    let ranked = rank(&files, FILM, &video(FILM_S, ""));
    let last = ranked.last().expect("files");
    assert_eq!(last.file.release, "Sample.Film.PAL.DVDRip");
    assert!(last.marks.other_version);
    assert!(
        ranked.iter().filter(|one| one.marks.other_version).count() == 1,
        "the uploader's word alone marks nothing: {ranked:?}"
    );
}

#[test]
fn rank_files_a_length_that_does_not_suit_is_marked() {
    let files = [
        file("too long", 9_800, 1_000),
        file("too short", 7_000, 1_001),
        file("one disc of two CD1", 4_900, 1_002),
        file("half", 4_800, 1_003),
        file("unknown", 0, 1_004),
        file("fits", 8_690, 900),
    ];
    let ranked = rank(&files, FILM, &video(FILM_S, ""));
    assert_eq!(names(&ranked).first(), Some(&"fits"));
    assert_eq!(
        names(&ranked).get(1),
        Some(&"unknown"),
        "nothing speaks against it"
    );
    let marked: Vec<bool> = ranked.iter().map(|one| one.marks.other_version).collect();
    assert_eq!(marked, [false, false, true, true, true, true]);
    assert!(names(&ranked)[4..].contains(&"half"), "halves are last");
}

#[test]
fn rank_files_machine_made_ones_come_last_and_are_marked() {
    let files = [
        OnlineFile {
            machine_made: true,
            ..file("Sample.Film.2008.WEB", 8_690, 2_000)
        },
        file("Sample.Film.2008.WEB AI translated", 8_691, 2_001),
        file("Sample.Film.2008.old", 5_000, 700),
    ];
    let ranked = rank(&files, FILM, &video(FILM_S, ""));
    assert_eq!(names(&ranked).first(), Some(&"Sample.Film.2008.old"));
    assert_eq!(
        ranked.iter().filter(|one| one.marks.machine_made).count(),
        2
    );
}

#[test]
fn rank_files_the_same_text_is_offered_once_and_the_list_is_short() {
    let copies = [
        file("Sample.A", 8_690, 1_000),
        file("Sample.B", 8_690, 1_000),
    ];
    assert_eq!(
        names(&rank(&copies, FILM, &video(FILM_S, ""))),
        ["Sample.A"]
    );
    let first_is_converted = [
        OnlineFile {
            is_converted: true,
            ..file("Sample.A", 8_690, 1_000)
        },
        file("Sample.B", 8_690, 1_000),
    ];
    assert_eq!(
        names(&rank(&first_is_converted, FILM, &video(FILM_S, ""))),
        ["Sample.B"],
        "the one that need not be converted, which may fail"
    );
    let many: Vec<OnlineFile> = (0..90)
        .map(|n| file("Sample", 8_600 + n, 1_000 + n))
        .collect();
    assert_eq!(rank(&many, FILM, &video(FILM_S, "")).len(), MAX_LISTED);
}

#[test]
fn automatic_picks_take_three_that_suit_or_the_best_of_the_rest() {
    let suiting: Vec<OnlineFile> = (0..5)
        .map(|n| file("Sample", 8_600 + n, 1_000 + n))
        .collect();
    let ranked = rank(&suiting, FILM, &video(FILM_S, ""));
    assert_eq!(automatic_picks(&ranked).len(), 3);

    let mixed = [file("fits", 8_690, 900), file("too long", 9_800, 1_000)];
    let ranked = rank(&mixed, FILM, &video(FILM_S, ""));
    assert_eq!(
        names(automatic_picks(&ranked)),
        ["fits"],
        "nothing unfit beside one that fits"
    );

    let ranked = rank(&[file("too long", 9_800, 1_000)], FILM, &video(FILM_S, ""));
    assert_eq!(
        automatic_picks(&ranked).len(),
        1,
        "better than nothing: it can be moved"
    );
    assert!(automatic_picks(&[]).is_empty());
}

fn any_file() -> impl Strategy<Value = OnlineFile> {
    let release = prop_oneof![
        Just("Sample.Film.2008.1080p.BluRay.x264-GROUP".to_owned()),
        Just("Sample.Film.2008.WEB-DL".to_owned()),
        Just("Sample.Show.S01E02".to_owned()),
        Just(String::new()),
        ".{0,40}",
    ];
    (
        release,
        any::<u32>(),
        0_u32..3_000,
        any::<bool>(),
        any::<bool>(),
    )
        .prop_map(
            |(release, length_s, lines, hearing_impaired, machine_made)| OnlineFile {
                hearing_impaired,
                machine_made,
                ..file(&release, length_s, lines)
            },
        )
}

#[test]
fn playing_video_named_takes_the_name_that_says_most() {
    let release = "Sample.Film.2008.1080p.BluRay.x264-GROUP.mkv";
    let named = |names: &[&str]| PlayingVideo::named(Some(60), names).release;
    assert_eq!(named(&["ExampleTube 1080p", release]), release);
    assert_eq!(named(&[release, "master.m3u8"]), release);
    assert_eq!(named(&["Server 1", "master.m3u8"]), "Server 1");
    assert_eq!(named(&[]), "");
}

proptest! {
    /// Whatever a site sends: no crash, and the site's own order never changes ours.
    #[test]
    fn rank_files_the_order_does_not_depend_on_the_answers_order(
        files in proptest::collection::vec(any_file(), 0..30),
        length in any::<u32>(),
    ) {
        let playing = video(length, "Sample.Film.2008.1080p.BluRay.x264-GROUP");
        let ranked = rank(&files, episode(1, 2), &playing);
        let mut turned = files;
        turned.reverse();
        prop_assert_eq!(&ranked, &rank(&turned, episode(1, 2), &playing));
        prop_assert!(ranked.len() <= MAX_LISTED);
    }
}

/// The files the real site once listed for one episode, with made-up names: a film and a special
/// filed under it, and the first episode of its last season, which has the same length.
#[test]
fn automatic_picks_never_a_file_of_another_title_and_a_special_only_when_nothing_else_is_there() {
    let show = crate::test_site::title(
        "1",
        "Sample on Trees",
        2013,
        crate::video_query::TitleKind::Series,
    );
    let ranked = |files: &[OnlineFile]| {
        let names = TitleNames::new(Some(&show), "");
        rank_files(files, episode(1, 1), &video(1_450, ""), names)
    };
    let film = file("The.Pretty.Other.2013.1080p.WEB-DL.H264-GRP", 1_440, 1_044);
    let last_season = file(
        "[Raws] Sample on Trees - The Closing Season - 01",
        1_436,
        290,
    );
    let right = file("Sample.on.Trees.S01E01.720p", 1_410, 270);
    let too_long = file("[Group] Sample on Trees - 01", 2_000, 300);

    let all = ranked(&[
        film.clone(),
        last_season.clone(),
        too_long.clone(),
        right.clone(),
    ]);
    assert_eq!(names(automatic_picks(&all)), [right.release.as_str()]);
    assert_eq!(all.last().map(|one| one.marks.other_title), Some(true));
    let without = ranked(&[film.clone(), too_long.clone(), last_season.clone()]);
    assert_eq!(
        names(automatic_picks(&without)),
        [last_season.release.as_str()]
    );
    let longer = ranked(&[film.clone(), too_long.clone()]);
    assert_eq!(names(automatic_picks(&longer)), [too_long.release.as_str()]);
    let only_wrong = ranked(&[film]);
    assert_eq!(only_wrong.len(), 1, "the viewer may still choose it");
    assert!(automatic_picks(&only_wrong).is_empty());
}

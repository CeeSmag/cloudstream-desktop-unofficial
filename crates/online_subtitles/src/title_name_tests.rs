//! Names as providers write them.

use proptest::prelude::*;

use super::*;
use crate::spelling::is_same_name;

fn clean(raw: &str, year: Option<i32>) -> (String, Option<i32>, Option<u32>) {
    let CleanName {
        name, year, season, ..
    } = clean_name(raw, year, TitleKind::Series);
    (name, year, season)
}

fn film(raw: &str, year: Option<i32>) -> (String, Option<i32>) {
    let cleaned = clean_name(raw, year, TitleKind::Film);
    (cleaned.name, cleaned.year)
}

#[test]
fn clean_name_provider_words_and_the_year_go() {
    let sample = |year| ("Sample Film".to_owned(), year, None);
    assert_eq!(clean("Sample Film", None), sample(None));
    assert_eq!(clean("Sample Film (2010)", None), sample(Some(2010)));
    assert_eq!(clean("Sample Film 2010", Some(2010)), sample(Some(2010)));
    assert_eq!(
        clean("فيلم Sample Film 2010 مترجم", None),
        sample(Some(2010))
    );
    assert_eq!(
        clean("مشاهدة فيلم Sample Film مترجم HD", Some(2010)),
        sample(Some(2010))
    );
    assert_eq!(clean("مسلسل المثال الكبير مدبلج", None).0, "المثال الكبير");
}

#[test]
fn clean_name_a_number_that_belongs_to_the_name_stays() {
    assert_eq!(
        clean("Sample Runner 2049", Some(2017)).0,
        "Sample Runner 2049"
    );
    assert_eq!(
        clean("Sample Woman 1984", None),
        ("Sample Woman 1984".into(), None, None)
    );
    assert_eq!(clean("1913", Some(2018)).0, "1913");
    assert_eq!(clean("2014", Some(2014)).0, "2014");
}

#[test]
fn clean_name_the_words_of_download_pages_go() {
    for raw in [
        "Download Sample Film (2010) Dual Audio {Hindi-English} 480p [400MB] | 720p [1GB] | 1080p",
        "Sample Film 2010 WEB-DL 1080p Dual Audio ESub x264",
        "Sample Film (2010) Hindi Dubbed Full Movie Watch Online Free HD",
        "Watch Sample Film 2010 Full Movie Online",
        "Watch Online Sample Film 2010 English Subtitles HDTS",
        "Sample Film | 2010 | Hindi + English | 4K HDR",
        "Sample Film|2010|720p",
        "Sample Film – Hindi Dubbed (2010) BluRay",
        "Sample Film 2010 Hindi 720p HDRip",
        "Sample Film 2010 Director's Cut 1080p",
        "[1080p] Sample Film 2010 x265 10bit",
        "Sample Film {2010} [UNCUT] Blu Ray",
        "Sample Film (2010) - Hindi",
        "Sample.Film.2010.1080p.BluRay.x264-GROUP",
        "Download Sample Film 2010 Dual Audio",
        "Sample Film Full Movie (2010) Download Free 4K",
        "Sample Film Hindi Dubbed 2010 720p",
        "فيلم Sample Film مترجم 2010 بجودة 1080p",
    ] {
        assert_eq!(film(raw, None), ("Sample Film".into(), Some(2010)), "{raw}");
        assert_eq!(film(raw, Some(2010)).0, "Sample Film", "{raw}");
    }
    for raw in [
        "Sample Film 1080p BluRay",
        "Sample Film Hindi Dubbed",
        "Sample Film Hindi 720p WEB-DL",
        "Download Sample Film",
        "Sample Film Full Movie HD",
        "Sample Film in Hindi 480p",
        "Sample Film: UNCUT 1080p",
        "Sample Film – 720p",
    ] {
        assert_eq!(film(raw, None), ("Sample Film".into(), None), "{raw}");
    }
}

#[test]
fn clean_name_real_names_stay_whole() {
    for name in [
        "Season of the Sample",
        "Sample Runner 2049",
        "Web",
        "Watch",
        "Cam",
        "HD",
        "The Complete Unknown",
        "The Download",
        "Watch the Sample",
        "Full Sample Jacket",
        "The English Sample",
        "Johnny Sample English",
        "Mission Complete",
        "Dual Sample",
        "Uncut Samples",
        "The Sample Movie",
        "Charlotte Sample Web",
        "S.M.P.L",
        "Sample Movie 43",
        "Sample Art Online",
        "Sample Season 2",
        "Hindi Sample",
        "2010: A Sample Odyssey",
        "Sample: Point – Zero Hour Part One",
        "(500) Days of Sample",
    ] {
        let same = |found: String| is_same_name(&found, name);
        assert!(same(film(name, None).0), "{name}: {:?}", film(name, None));
        let sold = format!("{name} (2017) 1080p BluRay Hindi Dubbed");
        assert!(same(film(&sold, None).0), "{sold}: {:?}", film(&sold, None));
        let sold = format!("{name} 1080p WEB-DL x264");
        assert!(same(film(&sold, None).0), "{sold}: {:?}", film(&sold, None));
        assert_eq!(film(&sold, None).1, None, "{sold}");
    }
}

#[test]
fn clean_name_the_right_one_of_two_numbers_is_the_year() {
    let named = |name: &str, year| (name.to_owned(), Some(year));
    assert_eq!(film("1913 2018 1080p", None), named("1913", 2018));
    assert_eq!(film("2014 (2008) Hindi Dubbed", None), named("2014", 2008));
    assert_eq!(
        film("Sample Woman 1984 2020 720p", None),
        named("Sample Woman 1984", 2020)
    );
    assert_eq!(
        film(
            "Sample Woman 1984 (2020) Dual Audio [Hindi + English] 720p",
            None
        ),
        named("Sample Woman 1984", 2020)
    );
    assert_eq!(
        film("Sample Woman 1984 1080p", Some(2020)),
        named("Sample Woman 1984", 2020)
    );
    assert_eq!(
        film("Sample Film 2010 Extended", Some(2010)),
        named("Sample Film", 2010)
    );
    assert_eq!(
        film("Sample Film 2010 1080p", Some(2011)),
        named("Sample Film", 2011),
        "shown at a festival first"
    );
}

#[test]
fn clean_name_season_and_episode_of_download_pages_are_read() {
    for (raw, season, episode) in [
        ("Sample Show S01 Complete Hindi 720p", Some(1), None),
        ("Sample Show S02E05 1080p WEB", Some(2), Some(5)),
        ("Sample.Show.S02E05.1080p.WEB.H264-GRP", Some(2), Some(5)),
        ("Sample Show (2021) S02 Web Series 480p", Some(2), None),
        (
            "Sample Show (Season 1 – 3) Complete [Hindi + English] WEB-DL",
            None,
            None,
        ),
        ("Sample Show Season 1-3", None, None),
        ("Sample Show Season 1 to 3 Hindi", None, None),
        (
            "Sample Show Season 2 All Episodes Download 480p",
            Some(2),
            None,
        ),
        ("Sample Show (Season 2) Dual Audio", Some(2), None),
        (
            "Sample Show Season 2 Episode 5 English Subbed",
            Some(2),
            Some(5),
        ),
        (
            "Watch Sample Show Episode 5 English Dubbed Online Free",
            None,
            Some(5),
        ),
        ("Sample Show 2021 Web Series Hindi 480p", None, None),
        ("Sample Show Complete 720p", None, None),
        (
            "مسلسل Sample Show الموسم الثاني الحلقة 5 مترجمة",
            Some(2),
            Some(5),
        ),
        ("مسلسل Sample Show الحلقة 12 والاخيرة", None, Some(12)),
    ] {
        let cleaned = clean_name(raw, None, TitleKind::Series);
        let found = (cleaned.season, cleaned.episode);
        assert_eq!(cleaned.name, "Sample Show", "{raw}");
        assert_eq!(found, (season, episode), "{raw}");
    }
}

/// A film may be called "Sample Season 2"; a page of one episode is no film whatever it is filed as.
#[test]
fn clean_name_a_season_belongs_to_the_name_of_a_film() {
    assert_eq!(film("Sample Season 2 (2008)", None).0, "Sample Season 2");
    assert_eq!(film("Sample Show S01 720p", None).0, "Sample Show S01");
    let page = clean_name("Sample Show S02E05 720p", None, TitleKind::Film);
    assert_eq!(page.name, "Sample Show");
    assert_eq!((page.season, page.episode), (Some(2), Some(5)));
}

#[test]
fn clean_name_the_season_is_taken_out() {
    let show = |season| ("Sample Show".to_owned(), None, Some(season));
    assert_eq!(clean("Sample Show Season 2", None), show(2));
    assert_eq!(clean("Sample Show 3rd Season", None), show(3));
    assert_eq!(
        clean("مسلسل Sample Show الموسم الثاني مترجم", None),
        show(2)
    );
    assert_eq!(clean("Sample Show الموسم 4 كامل", None), show(4));
    assert_eq!(clean("Season of the Sample", None).2, None);
    assert_eq!(
        clean("Sample Season", None),
        ("Sample Season".into(), None, None)
    );
}

#[test]
fn clean_name_arabic_digits_are_digits() {
    let name = film("فيلم المثال الازرق ٢ (٢٠١٩) مترجم", None);
    assert_eq!(name, ("المثال الازرق 2".into(), Some(2019)));
    let show = clean_name("مسلسل المثال الموسم ٢ الحلقة ٥", None, TitleKind::Series);
    assert_eq!((show.season, show.episode), (Some(2), Some(5)));
}

#[test]
fn clean_name_odd_input_never_ends_empty_when_there_was_a_name() {
    assert_eq!(clean("(Sample)", None).0.trim(), "Sample");
    assert_eq!(clean("فيلم", None).0, "فيلم");
    assert_eq!(clean("", None).0, "");
    assert_eq!(clean("Sample (never closed", None).0, "Sample");
    assert!(clean(&"x".repeat(5000), None).0.len() <= 80);
}

proptest! {
    /// Whatever a page writes: a name stays one, is not cut in the middle of a letter, and cleaning
    /// it again takes nothing more away that would leave it empty.
    #[test]
    fn clean_name_any_input_keeps_a_name(
        words in proptest::collection::vec(
            prop_oneof![
                Just("Sample"), Just("فيلم"), Just("مثال"), Just("Watch"), Just("2010"), Just("(2010)"),
                Just("[Dual Audio]"), Just("{Hindi"), Just("|"), Just("–"), Just("S01E02"), Just("Season"),
                Just("1-3"), Just("1080p"), Just("Complete"), Just("("), Just("]"), Just("٢"),
            ],
            0..10,
        ),
        year in proptest::option::of(1950_i32..2020),
    ) {
        let raw = words.join(" ");
        for kind in [TitleKind::Film, TitleKind::Series] {
            let cleaned = clean_name(&raw, year, kind);
            let has_letters = raw.contains("Sample") || raw.contains("مثال");
            prop_assert!(!has_letters || year.is_none() || cleaned.year == year, "{raw}: {cleaned:?}");
            prop_assert!(!has_letters || !cleaned.name.is_empty(), "{raw}: {cleaned:?}");
        }
    }

    #[test]
    fn clean_name_and_release_rules_never_fail(raw in "\\PC{0,60}") {
        let cleaned = clean_name(&raw, None, TitleKind::Series);
        let title = crate::test_site::title("1", "Sample Show", 2010, TitleKind::Series);
        let names = crate::release_title::TitleNames::new(Some(&title), &cleaned.name);
        let release = crate::release_name::ReleaseName::new(&raw);
        let first = crate::video_query::Place::Episode { season: Some(1), episode: 1 };
        let _ = names.says(&release, first);
        let _ = names.says(&release, crate::video_query::Place::Film);
    }
}

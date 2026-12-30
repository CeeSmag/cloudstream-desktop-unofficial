//! What release names say about their title, with made-up titles in the shapes of real ones.

use super::*;
use crate::test_site::title;
use crate::video_query::TitleKind;

const FIRST: Place = Place::Episode {
    season: Some(1),
    episode: 1,
};

/// A series known in English, by its first letters, and in a language with other letters.
fn show() -> TitleNames {
    let show = SiteTitle {
        other_names: vec!["見本の欠片".into(), "Mihon no Kakera".into(), "نقطة".into()],
        ..title("1", "Sample on Trees", 2013, TitleKind::Series)
    };
    TitleNames::new(Some(&show), "")
}

fn film(name: &str, year: i32) -> TitleNames {
    TitleNames::new(Some(&title("1", name, year, TitleKind::Film)), "")
}

fn says(names: &TitleNames, release: &str, place: Place) -> TitleSays {
    names.says(&ReleaseName::new(release), place)
}

#[test]
fn says_another_title_when_none_of_its_names_is_there() {
    for release in [
        "The.Pretty.Other.2013.1080p.WEB-DL.DD5.1.H264-GRP",
        "Frozen.Example.S01 E01.To.the.Ends.Bluray.1080p",
        "[Group] Other Show - 01 [720p]",
        "Office.Example.S01E01.HDTV",
        "Dark.S01E01.WEB",
    ] {
        assert_eq!(
            says(&show(), release, FIRST),
            TitleSays::Another,
            "{release}"
        );
    }
}

#[test]
fn says_nothing_when_the_title_is_not_readable() {
    for release in [
        "",
        "Popo",
        "S1E01 - Pilot",
        "E01 - Pilot",
        "01 - Live Free",
        "Episode_1_-_Pilot",
        "EP 1",
        "4_5857274792519926479",
        "D_4kvqc~1547223045~102.100.0",
        "نقطة أخرى S01E01 1080p",
        "другой S01E01 WEB",
        "720p.HDTV.x264",
        "www",
        "[Some Group]",
        "37.S01E01.HDTV",
        "A Note About This Episode",
    ] {
        assert_eq!(says(&show(), release, FIRST), TitleSays::Fits, "{release}");
    }
}

#[test]
fn says_it_fits_in_every_spelling_of_its_names() {
    for release in [
        "Sample.on.Trees.S01E01.720p.BluRay.x264-GRP",
        "[Group] Mihon no Kakera - 01 [BD]",
        "[Group & Other] Mihon no Kakera S1 - 01 [BD][Re]",
        "[Group] Mihon no Kakera (Sample on Trees) S1 - 01 [720p]",
        "hon.no.Kakera.S01E01.720p",
        "Sampel.on.Trees.S01E01.720p",
        "grpx-sot.s01e01.1080p.bluray",
        "SoT.S01E01.720p",
        "SmTr.S01E01.720p",
        "Sample on Trees (2013) - S01E01 (1) - To You",
        "Sample.on.Trees.2015.S01E01.720p",
    ] {
        assert_eq!(says(&show(), release, FIRST), TitleSays::Fits, "{release}");
    }
    let late = Place::Episode {
        season: Some(1),
        episode: 1_100,
    };
    let release = "Sample on Trees Ep1100 [site]";
    assert_eq!(says(&show(), release, late), TitleSays::Fits);
    let office = film("The Sample Office", 2005);
    assert_eq!(
        says(&office, "Sample Office US 2005 720p", Place::Film),
        TitleSays::Fits
    );
}

#[test]
fn says_more_than_the_name_for_specials_and_named_seasons() {
    for release in [
        "[Group] Mihon no Kakera - The Closing Season - 01 [720p]",
        "Sample on Trees (Mihon no Kakera) OVA 1 Memoirs (1280x720)",
        "[raws] Mihon No Kakera Oad 1",
        "Mihon no Kakera: Omoide - 01",
    ] {
        let said = says(&show(), release, FIRST);
        assert_eq!(said, TitleSays::MoreThanTheName, "{release}");
    }
}

#[test]
fn says_another_for_a_film_where_an_episode_is_wanted_and_the_other_way_round() {
    let movie = "Mihon no Kakera Movie 2 - Sora [by someone]";
    assert_eq!(says(&show(), movie, FIRST), TitleSays::Another);
    let nothing_known = TitleNames::default();
    assert_eq!(says(&nothing_known, movie, FIRST), TitleSays::Another);
    let special = Place::Episode {
        season: Some(0),
        episode: 2,
    };
    assert_ne!(says(&show(), movie, special), TitleSays::Another);
    let named_so = TitleNames::new(
        Some(&title("1", "Sample Movie Club", 2013, TitleKind::Series)),
        "",
    );
    let club = "Sample.Movie.Club.720p.WEB";
    assert_eq!(says(&named_so, club, FIRST), TitleSays::Fits);
    let episode = "Sample.Film.S01E01.720p.WEB";
    assert_eq!(
        says(&film("Sample Film", 2010), episode, Place::Film),
        TitleSays::Another
    );
}

#[test]
fn says_another_for_other_parts_and_years_of_a_film() {
    let first = film("The Sample Father", 1972);
    for release in [
        "The.Sample.Father.Part.II.1974.720p.BRRip",
        "The Sample Father II",
        "The Sample Father 3 720p",
        "The.Sample.Father.Part.III.1990.720p",
        "Sample.Father.2001.DVDRip",
        "The.Sample.Father.Epic.1901-1959.HDTV",
    ] {
        assert_eq!(
            says(&first, release, Place::Film),
            TitleSays::Another,
            "{release}"
        );
    }
    for release in [
        "The.Sample.Father.1972.1080p",
        "The Sample Father Part I (1972) 1080p",
        "The.Sample.Father.Part.1.DVDRip.CD2",
        "The Sample Father (1972) vers Part 2 of 2",
        "Sample Father 5.1 AC3 DVDRip",
        "Sample.Father.1973.remastered.2008.720p",
        "Sample Father (1920 x 1080)",
        "Sample Father",
    ] {
        assert_ne!(
            says(&first, release, Place::Film),
            TitleSays::Another,
            "{release}"
        );
    }
    let second = film("The Sample Father Part II", 1974);
    for release in ["The Sample Father II 720p", "Sample.Father.2.1974.1080p"] {
        assert_eq!(says(&second, release, Place::Film), TitleSays::Fits);
    }
    let release = "The.Sample.Father.1972.1080p";
    assert_eq!(says(&second, release, Place::Film), TitleSays::Another);
    let numbered = film("Sample Woman 1984", 2020);
    let release = "Sample.Woman.1984.1080p.WEB";
    assert_eq!(says(&numbered, release, Place::Film), TitleSays::Fits);
}

#[test]
fn says_another_for_a_series_made_anew() {
    let made_anew = "Sample.on.Trees.2023.S01E01.1080p.WEB";
    assert_eq!(says(&show(), made_anew, FIRST), TitleSays::Another);
    let tenth = Place::Episode {
        season: Some(10),
        episode: 1,
    };
    let release = "Sample.on.Trees.2023.S10E01.1080p.WEB";
    assert_eq!(says(&show(), release, tenth), TitleSays::Fits);
}

#[test]
fn says_another_for_a_bare_number_of_another_episode() {
    for release in [
        "[Group] Mihon no Kakera 646",
        "[Group] Mihon no Kakera - 02 [720p]",
        "[Group] Mihon no Kakera S4 - 01 [BD]",
        "Sample on Trees Season 2 Ep 01",
        "Sample on Trees Episode 12",
    ] {
        assert_eq!(
            says(&show(), release, FIRST),
            TitleSays::Another,
            "{release}"
        );
    }
    for release in [
        "[Group] Mihon no Kakera 001",
        "[Group] Mihon no Kakera 01-02 [BD]",
        "[Group] Mihon no Kakera S1 - 01 [BD]",
        "Sample on Trees Season 1 - 4 complete",
        "Sample on Trees Season 1 Episode 1",
        "Sample on Trees 2013 1080p",
        "Sample on Trees 5.1 AC3",
    ] {
        assert_eq!(says(&show(), release, FIRST), TitleSays::Fits, "{release}");
    }
    let any_season = FIRST.in_any_season();
    assert_eq!(
        says(&show(), "Mihon no Kakera S2 - 31", any_season),
        TitleSays::Fits
    );
    let hundred = title("1", "Sample Psycho 100", 2016, TitleKind::Series);
    let hundred = TitleNames::new(Some(&hundred), "");
    assert_eq!(
        says(&hundred, "Sample Psycho 100 - 01", FIRST),
        TitleSays::Fits
    );
    assert_eq!(
        says(&hundred, "Sample Psycho 100 - 05", FIRST),
        TitleSays::Another
    );
}

/// Uploaders file a whole season under its first episode; all of it has the same length.
#[test]
fn says_another_for_other_episodes_of_a_later_season() {
    let says_of = |release: &str, episode| {
        let place = Place::Episode {
            season: Some(2),
            episode,
        };
        says(&show(), release, place)
    };
    for release in [
        "[Group] Mihon no Kakera S2 - 07",
        "Mihon no Kakera Season 2 - 02 [CR]",
        "[Group] Mihon no Kakera S1 - 01",
        "[Group] Mihon no Kakera - 07",
    ] {
        assert_eq!(says_of(release, 1), TitleSays::Another, "{release}");
    }
    for release in [
        "[Group] Mihon no Kakera S2 - 01",
        "Mihon no Kakera Season 2 - 01 [CR]",
        "[Group] Mihon no Kakera - 01",
    ] {
        assert_eq!(says_of(release, 1), TitleSays::Fits, "{release}");
    }
    // Counted through all seasons: the first one had 25.
    let counted_through = "[Group] Mihon no Kakera - 31 [720p]";
    assert_eq!(says_of(counted_through, 6), TitleSays::MoreThanTheName);
    let known = says(&TitleNames::default(), "Mihon no Kakera S2 - 07", FIRST);
    assert_eq!(known, TitleSays::Another, "also when no name is known");
}

#[test]
fn says_nothing_against_a_name_written_by_ear_with_the_right_year() {
    let by_ear = |own: &str| {
        let film = SiteTitle {
            other_names: vec![own.into()],
            ..title("1", "Sons of Sample", 2015, TitleKind::Film)
        };
        says(
            &TitleNames::new(Some(&film), ""),
            "Welad.Mithal.2015.720p.WEB",
            Place::Film,
        )
    };
    assert_eq!(by_ear("ولاد مثال"), TitleSays::Fits);
    assert_eq!(by_ear("Sons of Sample"), TitleSays::Another);
    let release = "The.Pretty.Other.2013.720p.WEB";
    assert_eq!(says(&show(), release, FIRST), TitleSays::Another, "no film");
}

#[test]
fn learn_from_a_name_that_several_files_agree_on_is_one_of_the_title() {
    let release = |text: &str| ReleaseName::new(text);
    let files: Vec<ReleaseName> = (1..=3)
        .map(|n| release(&format!("[G{n}] Kage no Mihon - 01 [720p]")))
        .chain([release("Pretty.Other.S01E01.720p")])
        .collect();
    let with_files = |files: &[&ReleaseName]| {
        let mut names = show();
        names.learn_from(files, &release(""));
        names
    };
    let agreed = with_files(&files.iter().collect::<Vec<_>>());
    let kage = "Kage no Mihon - 01 [1080p]";
    assert_eq!(says(&agreed, kage, FIRST), TitleSays::Fits);
    let other = "Pretty.Other.S01E01.720p";
    assert_eq!(says(&agreed, other, FIRST), TitleSays::Another);
    let two = with_files(&files.iter().take(2).collect::<Vec<_>>());
    assert_eq!(says(&two, kage, FIRST), TitleSays::Another);
    let known: Vec<ReleaseName> = (0..20)
        .map(|_| release("Sample.on.Trees.S01E01.720p"))
        .collect();
    let few = with_files(&files.iter().chain(&known).collect::<Vec<_>>());
    assert_eq!(says(&few, kage, FIRST), TitleSays::Another, "3 of 24");
}

#[test]
fn letters_apart_counts_changes() {
    for (one, other, apart) in [
        ("", "", 0),
        ("abc", "", 3),
        ("abc", "abd", 1),
        ("ab", "ba", 2),
        ("sampel", "sample", 2),
    ] {
        assert_eq!(letters_apart(one, other), apart, "{one} {other}");
        assert_eq!(letters_apart(other, one), apart, "{other} {one}");
    }
}

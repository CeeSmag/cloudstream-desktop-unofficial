//! Names as providers write them.

use super::*;

fn clean(raw: &str, year: Option<i32>) -> (String, Option<i32>, Option<u32>) {
    let CleanName { name, year, season } = clean_name(raw, year);
    (name, year, season)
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
    assert_eq!(clean("1917", Some(2019)).0, "1917");
    assert_eq!(clean("2012", Some(2012)).0, "2012");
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
        clean("Open Season", None),
        ("Open Season".into(), None, None)
    );
}

#[test]
fn clean_name_odd_input_never_ends_empty_when_there_was_a_name() {
    assert_eq!(clean("(Sample)", None).0.trim(), "Sample");
    assert_eq!(clean("فيلم", None).0, "فيلم");
    assert_eq!(clean("", None).0, "");
    assert_eq!(clean("Sample (never closed", None).0, "Sample");
    assert!(clean(&"x".repeat(5000), None).0.len() <= 80);
}

#[test]
fn is_same_name_spelling_does_not_matter() {
    assert!(is_same_name("Kuruluş: Örnek", "kurulus ornek"));
    assert!(is_same_name("Spider-Sample", "Spidersample"));
    assert!(is_same_name("Tom & Sample", "Tom and Sample"));
    assert!(is_same_name("لعبة المثال", "لعبه المثّال"));
    assert!(is_same_name("کفرناحوم", "كفرناحوم"));
    assert!(is_same_name("أحمد", "احمد"));
}

#[test]
fn is_same_name_other_titles_are_other_titles() {
    assert!(!is_same_name("Sample Film", "Sample Film 2"));
    assert!(!is_same_name("Sample Film", "The Sample Film"));
    assert!(!is_same_name("", ""));
    assert!(!is_same_name("!!!", "???"));
}

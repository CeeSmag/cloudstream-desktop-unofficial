//! What the banner shows of a title page.

use super::*;

#[test]
fn format_rating_assigns_official_color_tones() {
    let rated = |rating: Option<i32>| LoadDetails {
        rating,
        ..LoadDetails::default()
    };
    assert_eq!(format_rating(&rated(None)), (String::new(), "mid"));
    assert_eq!(format_rating(&rated(Some(0))), (String::new(), "mid"));
    assert_eq!(
        format_rating(&rated(Some(4200))),
        ("Rating: 4.2".into(), "low")
    );
    assert_eq!(
        format_rating(&rated(Some(6300))),
        ("Rating: 6.3".into(), "mid")
    );
    assert_eq!(
        format_rating(&rated(Some(8600))),
        ("Rating: 8.6".into(), "high")
    );
}

#[test]
fn a_slide_falls_back_to_what_the_shelf_knew() {
    let candidate = SearchResult {
        name: "Example Title".to_owned(),
        url: "https://samplecine.test/1".to_owned(),
        poster_url: Some("https://img.test/1.jpg".to_owned()),
        ..SearchResult::default()
    };
    let bare = HomePreviewItem::new("SampleCine", &candidate, LoadDetails::default());
    assert_eq!(bare.title, "Example Title");
    assert_eq!(bare.poster, "https://img.test/1.jpg");
    assert_eq!(bare.backdrop.as_deref(), Some("https://img.test/1.jpg"));
    assert_eq!(bare.logo, None);

    let full = LoadDetails {
        name: "Real Title".to_owned(),
        poster_url: Some("https://img.test/page.jpg".to_owned()),
        background_poster_url: Some("https://img.test/wide.jpg".to_owned()),
        logo_url: Some(String::new()),
        ..LoadDetails::default()
    };
    let slide = HomePreviewItem::new("SampleCine", &candidate, full);
    assert_eq!(slide.title, "Real Title");
    assert_eq!(slide.poster, "https://img.test/page.jpg");
    assert_eq!(slide.backdrop.as_deref(), Some("https://img.test/wide.jpg"));
    assert_eq!(slide.logo, None, "an empty address is no logo");
}

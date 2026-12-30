//! The addresses, in the form the site documents.

use super::*;
use crate::title_id::TitleId;

fn request(title: Option<TitleId>, place: Place, language: &str) -> FileRequest {
    FileRequest {
        title: title.expect("an id"),
        place,
        language: LanguageCode::new(language).expect("a language"),
        made_by: MadeBy::People,
    }
}

fn path(request: &FileRequest) -> String {
    let address = files_address(request);
    let (path, _) = address.split_once('?').expect("a query");
    path.replace("https://api.thesubtitledb.org", "")
}

#[test]
fn files_address_every_id_has_its_own_form() {
    let episode = Place::Episode {
        season: Some(2),
        episode: 7,
    };
    let of = |id, place| path(&request(id, place, "ar"));
    assert_eq!(
        of(TitleId::imdb("tt1234567"), Place::Film),
        "/v1/by-imdb/tt1234567"
    );
    assert_eq!(
        of(TitleId::imdb("tt1234567"), episode),
        "/v1/by-imdb/tt1234567/season/2/episode/7"
    );
    assert_eq!(of(TitleId::tmdb("42"), Place::Film), "/v1/by-tmdb/movie/42");
    assert_eq!(
        of(TitleId::tmdb("42"), episode),
        "/v1/by-tmdb/tv/42/season/2/episode/7"
    );
    assert_eq!(
        of(TitleId::mal("21"), episode),
        "/v1/by-mal/21/episode/7",
        "counted per season"
    );
    assert_eq!(of(TitleId::mal("21"), Place::Film), "/v1/by-mal/21");
}

#[test]
fn files_address_a_missing_season_is_the_first() {
    let place = Place::Episode {
        season: None,
        episode: 3,
    };
    let request = request(TitleId::tmdb("42"), place, "ar");
    assert_eq!(path(&request), "/v1/by-tmdb/tv/42/season/1/episode/3");
}

#[test]
fn files_address_asks_people_first_and_machines_only_when_told() {
    let mut request = request(TitleId::tmdb("42"), Place::Film, "ar");
    assert!(
        files_address(&request).ends_with("?lang=ar&ai=exclude&limit=100&response_class=detailed")
    );
    request.made_by = MadeBy::Machines;
    assert!(files_address(&request).contains("&ai=only&"));
}

#[test]
fn files_address_other_forms_of_a_language_are_asked_for_too() {
    let asked = |language| files_address(&request(TitleId::tmdb("42"), Place::Film, language));
    assert!(asked("pt").contains("?lang=pt,pt-BR&"));
    assert!(asked("zh").contains("?lang=zh,zh-TW&"));
    assert!(asked("es").contains("?lang=es,es-419&"));
}

#[test]
fn region_of_only_forms_of_the_wanted_language_are_accepted() {
    let language = |code| LanguageCode::new(code).expect("a language");
    assert_eq!(region_of("ar", language("ar")), Some(None));
    assert_eq!(region_of("pb", language("pt")), Some(Some("Brazil")));
    assert_eq!(region_of("pt", language("pt")), Some(None));
    assert_eq!(region_of("pb", language("ar")), None);
    assert_eq!(region_of("fa", language("ar")), None);
    assert_eq!(region_of("", language("ar")), None);
}

#[test]
fn titles_address_the_name_cannot_add_anything() {
    let address = titles_address(
        "Tom & Sample?ai=only#",
        TitleKind::Series,
        Some((2010, 2012)),
    );
    assert_eq!(
        address,
        "https://api.thesubtitledb.org/v1/by-search?q=Tom%20%26%20Sample%3Fai%3Donly%23&type=tv&year_from=2010&year_to=2012&limit=8"
    );
    assert!(!titles_address("Sample", TitleKind::Film, None).contains("year"));
}

#[test]
fn file_address_only_the_documented_form_is_taken() {
    let good = "https://api.thesubtitledb.org/get/G2UXEiZhRCTn9i3bHAOBYw";
    assert_eq!(file_address(good, "srt").as_deref(), Some(good));
    assert_eq!(file_address(good, "SRT").as_deref(), Some(good));
    assert_eq!(
        file_address(good, "sub"),
        Some(format!("{good}?format=vtt"))
    );
    assert_eq!(file_address(good, "usf"), None, "nobody can read it");
    for bad in [
        "http://api.thesubtitledb.org/get/G2UXEiZhRCTn9i3bHAOBYw",
        "https://files.sub.test/get/G2UXEiZhRCTn9i3bHAOBYw",
        "https://api.thesubtitledb.org/get/../v1/upload",
        "https://api.thesubtitledb.org/get/abc?x=https://other.test",
        "https://api.thesubtitledb.org/get/",
        "https://api.thesubtitledb.org.other.test/get/G2UXEiZhRCTn9i3bHAOBYw",
        "",
    ] {
        assert_eq!(file_address(bad, "srt"), None, "{bad}");
        assert!(file_address_problem(bad).is_some(), "{bad}");
    }
    assert_eq!(file_address_problem(good), None);
    assert_eq!(file_address_problem(&format!("{good}?format=vtt")), None);
}

#[test]
fn is_on_site_every_spelling_of_the_host_is_caught() {
    for address in [
        "https://api.thesubtitledb.org/get/abc",
        "http://API.TheSubtitleDB.org:80/v1",
        "https://user@api.thesubtitledb.org/x",
    ] {
        assert!(is_on_site(address), "{address}");
    }
    assert!(!is_on_site("https://api.thesubtitledb.org.other.test/"));
    assert!(!is_on_site(
        "https://subs.test/?u=https://api.thesubtitledb.org/get/abc"
    ));
    assert!(!is_on_site(""));
}

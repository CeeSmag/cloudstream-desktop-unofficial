use std::collections::HashMap;

use app_services::PluginHit;
use core_model::PluginListing;

use super::*;

fn hit(name: &str, language: &str, size: Option<u64>) -> PluginHit {
    PluginHit {
        repository_url: "https://repo/repo.json".into(),
        repository_name: "Aggregator Repo".into(),
        repository_icon_url: None,
        plugin: PluginListing {
            name: name.into(),
            internal_name: name.replace(' ', ""),
            language: Some(language.into()),
            file_size: size,
            description: Some(format!("{name} streams movies")),
            authors: vec!["anon".into()],
            ..PluginListing::default()
        },
    }
}

fn names(list: &[&PluginHit]) -> Vec<String> {
    list.iter().map(|hit| hit.plugin.name.clone()).collect()
}

fn catalog() -> Vec<PluginHit> {
    vec![
        hit("Zoro", "en", Some(200)),
        hit("Anime World", "hi", None),
        hit("Cine Stream", "en", Some(900)),
        hit("Animeflv", "es", Some(500)),
    ]
}

#[test]
fn filter_plugins_sorts_by_name_language_size_or_date_added() {
    let hits = catalog();
    let empty = HashMap::new();
    let mut query = PluginQuery::default();
    let all = filter_plugins(&hits, &empty, &query);
    assert_eq!(
        names(&all),
        ["Anime World", "Animeflv", "Cine Stream", "Zoro"]
    );
    query.sort = PluginSort::Language;
    let by_language = filter_plugins(&hits, &empty, &query);
    assert_eq!(
        names(&by_language),
        ["Cine Stream", "Zoro", "Anime World", "Animeflv"]
    );
    query.sort = PluginSort::Size;
    let by_size = filter_plugins(&hits, &empty, &query);
    assert_eq!(
        names(&by_size),
        ["Cine Stream", "Animeflv", "Zoro", "Anime World"]
    );
    let installed = HashMap::from([
        ("Zoro".to_owned(), 1_700_000_000_000),
        ("Animeflv".to_owned(), 1_750_000_000_000),
        ("AnimeSiteE".to_owned(), 0),
    ]);
    query.sort = PluginSort::DateAdded;
    let by_date = filter_plugins(&hits, &installed, &query);
    assert_eq!(
        names(&by_date),
        ["Animeflv", "Zoro", "Anime World", "Cine Stream"]
    );
}

#[test]
fn filter_plugins_search_puts_name_matches_first() {
    let mut hits = catalog();
    let empty = HashMap::new();
    hits.push(PluginHit {
        repository_name: "Anime Repo".into(),
        ..hit("Kiss", "en", None)
    });
    let query = PluginQuery {
        text: "anime".into(),
        ..PluginQuery::default()
    };
    let found = filter_plugins(&hits, &empty, &query);
    assert_eq!(
        names(&found),
        ["Anime World", "Animeflv", "Kiss"],
        "repository match last"
    );
    let query = PluginQuery {
        text: "streams cine".into(),
        ..PluginQuery::default()
    };
    assert_eq!(
        names(&filter_plugins(&hits, &empty, &query)),
        ["Cine Stream"]
    );
}

#[test]
fn filter_plugins_language_repository_and_installed_views() {
    let mut hits = catalog();
    hits.push(PluginHit {
        repository_url: "https://other/repo.json".into(),
        repository_name: "Other Repo".into(),
        ..hit("Other Only", "en", Some(100))
    });
    let installed = HashMap::from([("Zoro".to_owned(), 1_700_000_000_000)]);
    let query = PluginQuery {
        language: "en".into(),
        repository_url: "https://repo/repo.json".into(),
        view: PluginView::NotInstalled,
        ..PluginQuery::default()
    };
    assert_eq!(
        names(&filter_plugins(&hits, &installed, &query)),
        ["Cine Stream"]
    );
    let repo_only = PluginQuery {
        repository_url: "https://other/repo.json".into(),
        ..PluginQuery::default()
    };
    assert_eq!(
        names(&filter_plugins(&hits, &installed, &repo_only)),
        ["Other Only"]
    );
    let query = PluginQuery {
        view: PluginView::Installed,
        ..PluginQuery::default()
    };
    assert_eq!(names(&filter_plugins(&hits, &installed, &query)), ["Zoro"]);
}

fn labels(choices: &[LanguageChoice]) -> Vec<&str> {
    choices.iter().map(|choice| choice.label.as_str()).collect()
}

#[test]
fn language_choices_lists_each_language_once_by_name_with_its_flag() {
    assert_eq!(
        labels(&language_choices(&catalog())),
        ["🇬🇧\u{a0}English", "🇮🇳\u{a0}Hindi", "🇪🇸\u{a0}Spanish"]
    );
}

#[test]
fn language_choices_joins_two_codes_of_one_language() {
    let hits = vec![hit("Sample A", "hi", None), hit("Sample B", "HIN", None)];
    let choices = language_choices(&hits);
    assert_eq!(labels(&choices), ["🇮🇳\u{a0}Hindi"]);
    assert_eq!(
        choices.first().map(|choice| choice.key.as_str()),
        Some("hi")
    );
}

#[test]
fn language_choices_keeps_an_unknown_code_as_its_label() {
    let hits = vec![hit("Sample A", "Multi", None), hit("Sample B", "", None)];
    assert_eq!(labels(&language_choices(&hits)), ["multi"]);
}

#[test]
fn language_key_for_label_finds_the_key_or_every_language() {
    let hits = catalog();
    assert_eq!(language_key_for_label(&hits, "🇮🇳\u{a0}Hindi"), "hi");
    assert_eq!(language_key_for_label(&hits, "All languages"), "");
}

#[test]
fn filter_plugins_language_key_matches_every_code_of_that_language() {
    let hits = vec![hit("Sample A", "hi", None), hit("Sample B", "hin", None)];
    let query = PluginQuery {
        language: "hi".into(),
        ..PluginQuery::default()
    };
    assert_eq!(
        names(&filter_plugins(&hits, &HashMap::new(), &query)),
        ["Sample A", "Sample B"]
    );
}

#[test]
fn format_file_size_handles_bytes_kb_and_mb() {
    assert_eq!(format_file_size(None), None);
    assert_eq!(format_file_size(Some(512)), Some("512 B".to_owned()));
    assert_eq!(format_file_size(Some(6_929)), Some("6.8 KB".to_owned()));
    assert_eq!(format_file_size(Some(2_097_152)), Some("2.0 MB".to_owned()));
}

#[test]
fn the_count_says_how_many_of_all_a_search_shows() {
    assert_eq!(count_text(0, 0), "0");
    assert_eq!(count_text(732, 732), "732");
    assert_eq!(count_text(12, 732), "12 of 732");
}

#[test]
fn hidden_text_tells_about_plugins_that_are_not_for_video() {
    assert_eq!(hidden_text(0), "");
    assert_eq!(hidden_text(1), "1 plugin that is not for video is hidden");
    assert_eq!(
        hidden_text(35),
        "35 plugins that are not for video are hidden"
    );
}

#[test]
fn filter_plugins_sorts_by_repository_then_name() {
    let mut hits = catalog();
    hits[0].repository_name = "aaa".into();
    let query = PluginQuery {
        sort: PluginSort::Repository,
        ..PluginQuery::default()
    };
    assert_eq!(
        names(&filter_plugins(&hits, &HashMap::new(), &query)),
        ["Zoro", "Anime World", "Animeflv", "Cine Stream"]
    );
}

use super::*;

const NBSP: char = '\u{a0}';

fn label(flag: &str, name: &str) -> Option<String> {
    Some(format!("{flag}{NBSP}{name}"))
}

#[test]
fn language_label_english_uses_the_british_flag() {
    assert_eq!(language_label("en"), label("🇬🇧", "English"));
}

#[test]
fn language_label_reads_common_plugin_languages() {
    assert_eq!(language_label("hi"), label("🇮🇳", "Hindi"));
    assert_eq!(language_label("ar"), label("🇦🇪", "Arabic"));
    assert_eq!(language_label("es"), label("🇪🇸", "Spanish"));
    assert_eq!(language_label("de"), label("🇩🇪", "German"));
}

#[test]
fn language_label_takes_the_flag_from_the_region() {
    assert_eq!(language_label("es-MX"), label("🇲🇽", "Mexican Spanish"));
    assert_eq!(language_label("pt-br"), label("🇧🇷", "Portuguese (Brazil)"));
}

#[test]
fn language_label_maps_a_numeric_region_through_the_table() {
    assert_eq!(
        language_label("es-419"),
        label("🇪🇸", "Spanish (Latin America)")
    );
}

#[test]
fn language_label_uses_the_table_country_for_a_whole_tag() {
    let traditional = language_label("zh-hant");
    assert!(traditional.is_some_and(|text| text.starts_with("🇹🇼")));
}

#[test]
fn language_label_finds_three_letter_and_open_subtitles_codes() {
    assert_eq!(language_label("hin"), label("🇮🇳", "Hindi"));
    assert_eq!(language_label("eng"), label("🇬🇧", "English"));
    assert_eq!(language_label("mx"), label("🇲🇽", "Mexican Spanish"));
}

#[test]
fn language_label_ignores_case_and_surrounding_spaces() {
    assert_eq!(language_label("  EN "), label("🇬🇧", "English"));
}

#[test]
fn language_label_unknown_or_short_code_returns_none() {
    assert_eq!(language_label("multi"), None);
    assert_eq!(language_label(""), None);
    assert_eq!(language_label("   "), None);
    assert_eq!(language_label("x"), None);
}

#[test]
fn language_display_unknown_code_shows_the_code() {
    assert_eq!(language_display(" multi "), "multi");
    assert_eq!(language_display("en"), format!("🇬🇧{NBSP}English"));
}

#[test]
fn language_key_joins_every_code_of_one_language() {
    assert_eq!(language_key("hi"), "hi");
    assert_eq!(language_key("HIN"), "hi");
    assert_eq!(language_key("es-MX"), "es-mx");
    assert_eq!(language_key(" Multi "), "multi");
}

#[test]
fn language_sort_name_sorts_by_english_name() {
    assert_eq!(language_sort_name("de"), "german");
    assert_eq!(language_sort_name("MULTI"), "multi");
}

#[test]
fn flag_of_two_letter_country_draws_its_flag() {
    assert_eq!(flag_of("fr").as_deref(), Some("🇫🇷"));
}

#[test]
fn flag_of_first_two_letter_candidate_decides_even_when_not_letters() {
    // The region "12" is the first two-character candidate; digits make no flag.
    assert_eq!(flag_of("xx-12"), None);
}

#[test]
fn flag_of_short_or_blank_tag_returns_none() {
    assert_eq!(flag_of("e"), None);
    assert_eq!(flag_of("  "), None);
}

#[test]
fn flag_of_tag_without_two_letter_candidate_returns_none() {
    assert_eq!(flag_of("abcd"), None);
}

#[test]
fn region_subtag_is_two_or_three_letters_or_digits_after_the_last_separator() {
    assert_eq!(region_subtag("pt-BR"), Some("BR"));
    assert_eq!(region_subtag("es_419"), Some("419"));
    assert_eq!(region_subtag("zh-hant-TW"), Some("TW"));
}

#[test]
fn region_subtag_wrong_length_or_not_alphanumeric_is_no_region() {
    assert_eq!(
        region_subtag("zh-hant"),
        None,
        "four letters is a script, not a region"
    );
    assert_eq!(region_subtag("xx-1"), None, "one character is too short");
    assert_eq!(region_subtag("pt-B!"), None, "letters and digits only");
    assert_eq!(region_subtag("en"), None, "no separator, no region");
}

#[test]
fn country_table_later_duplicate_wins() {
    assert_eq!(flag_of("lat").as_deref(), Some("🇱🇻"));
    assert_eq!(flag_of("pa").as_deref(), Some("🇵🇰"));
}

#[test]
fn language_table_has_every_official_row() {
    assert_eq!(LANGUAGES.len(), 168);
    assert!(LANGUAGES
        .iter()
        .all(|row| !row.name.is_empty() && !row.ietf.is_empty()));
}

#[test]
fn country_table_holds_only_two_letter_countries() {
    assert!(LANGUAGE_COUNTRIES
        .iter()
        .all(|(_, country)| country.len() == 2 && country.chars().all(|c| c.is_ascii_uppercase())));
}

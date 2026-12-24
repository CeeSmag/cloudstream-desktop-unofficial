//! The preferred subtitle languages as removable chips and the list to add another while there is
//! room (like the old SubtitleLanguages.tsx), shown in Settings > Audio & subtitles and in the player's
//! subtitle language panel. Only these languages are downloaded, and they are the language tags of
//! the player's Sources and Subtitles menus.

use app_services::MAX_PREFERRED_SUBTITLES;
use playback_session::{language_shares, MAX_SUBTITLE_DOWNLOADS};
use player_api::{all_languages, Language};

use crate::posters::string_model;
use crate::source_menu::abbreviation;
use crate::CloudStream;

/// Shows `chosen` as chips, offers the languages not chosen yet, and says what gets downloaded.
pub(crate) fn show_subtitle_languages(ui: &CloudStream, chosen: &[Language]) {
    ui.set_subtitle_chosen(string_model(chosen.iter().map(chip_label)));
    ui.set_subtitle_labels(string_model(addable(chosen)));
    ui.set_subtitle_full(chosen.len() >= MAX_PREFERRED_SUBTITLES);
    ui.set_subtitle_add_value(add_prompt(chosen).into());
    ui.set_subtitle_language_note(download_note(chosen).into());
    ui.set_subtitle_downloads_off(chosen.is_empty());
    ui.set_subtitle_max_languages(i32::try_from(MAX_PREFERRED_SUBTITLES).unwrap_or(i32::MAX));
}

/// "EN  English": the tag the player shows, then the name.
pub(crate) fn chip_label(language: &Language) -> String {
    format!("{}  {}", abbreviation(language.name), language.name)
}

/// The languages that can still be added, in the app's order.
pub(crate) fn addable(chosen: &[Language]) -> Vec<String> {
    all_languages()
        .iter()
        .filter(|language| !chosen.iter().any(|c| c.code() == language.code()))
        .map(|language| language.name.to_owned())
        .collect()
}

/// What the add list says before a pick.
pub(crate) fn add_prompt(chosen: &[Language]) -> String {
    if chosen.len() >= MAX_PREFERRED_SUBTITLES {
        format!("Up to {MAX_PREFERRED_SUBTITLES} languages")
    } else {
        "Choose…".to_owned()
    }
}

/// How many subtitle files each chosen language gets, or that downloads are off without one.
pub(crate) fn download_note(chosen: &[Language]) -> String {
    let shares = language_shares(chosen.len(), MAX_SUBTITLE_DOWNLOADS);
    let most = shares.iter().copied().max().unwrap_or(0);
    let least = shares.iter().copied().min().unwrap_or(0);
    match shares.len() {
        0 => "Subtitle downloads are off. Add a language to turn them on.".to_owned(),
        1 => format!("Downloads up to {most} subtitles in this language"),
        _ if most == least => {
            format!("Downloads up to {MAX_SUBTITLE_DOWNLOADS} subtitles: {most} per language")
        }
        _ => format!(
            "Downloads up to {MAX_SUBTITLE_DOWNLOADS} subtitles: {least}–{most} per language"
        ),
    }
}

/// The short confirmation after the languages changed: their tags, or that downloads are off.
pub(crate) fn language_change_feedback(chosen: &[Language]) -> String {
    if chosen.is_empty() {
        return "Subtitle downloads off".to_owned();
    }
    let tags: Vec<String> = chosen
        .iter()
        .map(|language| abbreviation(language.name))
        .collect();
    format!("Subtitles: {}", tags.join(", "))
}

#[cfg(test)]
mod tests {
    use player_api::{find_language, ENGLISH};

    use super::*;

    fn languages(names: &[&str]) -> Vec<Language> {
        names
            .iter()
            .filter_map(|name| find_language(name))
            .collect()
    }

    #[test]
    fn chip_label_shows_tag_and_name() {
        assert_eq!(chip_label(&ENGLISH), "EN  English");
    }

    #[test]
    fn addable_leaves_out_chosen_languages() {
        let list = addable(&[ENGLISH]);
        assert!(!list.iter().any(|name| name == "English"));
        assert!(list.iter().any(|name| name == "Arabic"));
        assert_eq!(list.len(), all_languages().len() - 1);
    }

    #[test]
    fn add_prompt_says_when_full() {
        let four = languages(&["English", "Arabic", "French", "Spanish"]);
        assert_eq!(add_prompt(&four), "Up to 4 languages");
        assert_eq!(add_prompt(&four[..3]), "Choose…");
        assert_eq!(add_prompt(&[ENGLISH]), "Choose…");
    }

    #[test]
    fn download_note_says_each_languages_share_or_that_downloads_are_off() {
        assert!(download_note(&[]).contains("off"));
        assert_eq!(
            download_note(&[ENGLISH]),
            "Downloads up to 40 subtitles in this language"
        );
        assert_eq!(
            download_note(&languages(&["English", "Arabic"])),
            "Downloads up to 40 subtitles: 20 per language"
        );
        assert_eq!(
            download_note(&languages(&["English", "Arabic", "French"])),
            "Downloads up to 40 subtitles: 13–14 per language"
        );
        assert_eq!(
            download_note(&languages(&["English", "Arabic", "French", "Spanish"])),
            "Downloads up to 40 subtitles: 10 per language"
        );
    }

    #[test]
    fn language_change_feedback_lists_tags_or_says_off() {
        assert_eq!(language_change_feedback(&[]), "Subtitle downloads off");
        assert_eq!(
            language_change_feedback(&languages(&["English", "Arabic"])),
            "Subtitles: EN, AR"
        );
    }
}

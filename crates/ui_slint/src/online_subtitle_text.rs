//! The words for subtitles found online.

use online_subtitles::RankedFile;
use player_api::Language;

/// The Subtitles panel's status while missing languages are looked for.
pub(crate) const FINDING_ONLINE_TEXT: &str = "Looking for subtitles online…";

/// The name of a file in the Subtitles menu. It starts with the language, which is what sorts it,
/// gives it its flag and turns it on by itself; the rest says where it comes from.
pub(crate) fn track_label(language: &Language, found: &RankedFile) -> String {
    let mut notes = vec!["online"];
    notes.extend(found.file.region);
    if found.marks.machine_made {
        notes.push("machine-made");
    }
    format!("{} ({})", language.name, notes.join(", "))
}

#[cfg(test)]
#[path = "online_subtitle_text_tests.rs"]
mod tests;

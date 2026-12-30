//! The addresses of TheSubtitleDB the app uses, and no others.

use crate::site_address::encoded;
use crate::subtitle_site::{FileRequest, MadeBy};
use crate::title_id::IdService;
use crate::video_query::{LanguageCode, Place, TitleKind};

const API: &str = "https://api.thesubtitledb.org";
const DOWNLOADS: &str = "https://api.thesubtitledb.org/get/";
/// As many files as one answer may hold.
const MAX_FILES: u32 = 100;
/// Titles asked for by name; the wanted one was among the first six in every try.
const MAX_TITLES: u32 = 8;
/// Forms the site can turn into WebVTT and the app cannot read by itself.
const AS_VTT: &str = "?format=vtt";

/// A language's own code and the codes the site files its other forms under: what to ask for, and
/// how the answer names it.
struct OtherForm {
    language: &'static str,
    asked: &'static str,
    answered: &'static str,
    region: &'static str,
}

const OTHER_FORMS: [OtherForm; 3] = [
    OtherForm {
        language: "pt",
        asked: "pt,pt-BR",
        answered: "pb",
        region: "Brazil",
    },
    OtherForm {
        language: "zh",
        asked: "zh,zh-TW",
        answered: "zt",
        region: "Traditional",
    },
    OtherForm {
        language: "es",
        asked: "es,es-419",
        answered: "ea",
        region: "Latin America",
    },
];

/// The address with the files of one film or episode.
pub(crate) fn files_address(request: &FileRequest) -> String {
    let id = request.title.text();
    let title = match (request.title.service(), request.place.kind()) {
        (IdService::Imdb, _) => format!("by-imdb/{id}"),
        (IdService::Tmdb, TitleKind::Film) => format!("by-tmdb/movie/{id}"),
        (IdService::Tmdb, TitleKind::Series) => format!("by-tmdb/tv/{id}"),
        (IdService::Mal, _) => format!("by-mal/{id}"),
    };
    let place = match (request.title.service(), request.place) {
        (_, Place::Film) => String::new(),
        // Every season has a number of its own there, so the episode alone names it.
        (IdService::Mal, Place::Episode { episode, .. }) => format!("/episode/{episode}"),
        (_, Place::Episode { season, episode }) => {
            format!("/season/{}/episode/{episode}", season.unwrap_or(1))
        }
    };
    let made_by = match request.made_by {
        MadeBy::People => "exclude",
        MadeBy::Machines => "only",
    };
    let code = request.language.to_string();
    let language = other_form(request.language).map_or(code.as_str(), |form| form.asked);
    format!(
        "{API}/v1/{title}{place}?lang={language}&ai={made_by}&limit={MAX_FILES}&response_class=detailed"
    )
}

/// The address that looks titles up by name.
pub(crate) fn titles_address(name: &str, kind: TitleKind, years: Option<(i32, i32)>) -> String {
    let kind = match kind {
        TitleKind::Film => "movie",
        TitleKind::Series => "tv",
    };
    let years = years.map_or(String::new(), |(from, to)| {
        format!("&year_from={from}&year_to={to}")
    });
    format!(
        "{API}/v1/by-search?q={}&type={kind}{years}&limit={MAX_TITLES}",
        encoded(name)
    )
}

fn other_form(language: LanguageCode) -> Option<&'static OtherForm> {
    let code = language.to_string();
    OTHER_FORMS.iter().find(|form| form.language == code)
}

/// Whether the answer's `code` is `language`, and where that form of it is spoken.
pub(crate) fn region_of(code: &str, language: LanguageCode) -> Option<Option<&'static str>> {
    if code == language.to_string() {
        return Some(None);
    }
    other_form(language)
        .filter(|form| form.answered == code)
        .map(|form| Some(form.region))
}

/// The address to download a file from, made anew from the one in the answer. `None` when that is
/// anything but the documented form, or when neither the app nor the site can read the file.
pub(crate) fn file_address(answered: &str, format: &str) -> Option<String> {
    let name = answered
        .strip_prefix(DOWNLOADS)
        .filter(|name| is_file_name(name))?;
    match format.to_ascii_lowercase().as_str() {
        "srt" | "vtt" | "ass" | "ssa" => Some(format!("{DOWNLOADS}{name}")),
        "sub" | "txt" | "smi" | "sami" | "mpl" | "tmp" => {
            Some(format!("{DOWNLOADS}{name}{AS_VTT}"))
        }
        _ => None,
    }
}

/// Whether the file at `address` has another form at the site.
pub(crate) fn is_converted(address: &str) -> bool {
    address.ends_with(AS_VTT)
}

/// Whether `address` is on the site's computer, whatever it asks for there.
pub(crate) fn is_on_site(address: &str) -> bool {
    let address = address.trim().to_ascii_lowercase();
    let rest = address.split_once("://").map_or("", |(_, rest)| rest);
    let host = rest.split(['/', '?', '#', ':']).next().unwrap_or_default();
    host.rsplit('@').next() == Some("api.thesubtitledb.org")
}

/// What keeps `address` from being downloaded: only one that [`file_address`] makes may be.
pub(crate) fn file_address_problem(address: &str) -> Option<&'static str> {
    let name = address.strip_prefix(DOWNLOADS).unwrap_or_default();
    let is_file = is_file_name(name.strip_suffix(AS_VTT).unwrap_or(name));
    (!is_file).then_some("not a file of the site")
}

/// The site's names for files are 22 letters and digits; others may come, addresses may not.
fn is_file_name(name: &str) -> bool {
    (8..=64).contains(&name.len())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

#[cfg(test)]
#[path = "tsdb_address_tests.rs"]
mod tests;

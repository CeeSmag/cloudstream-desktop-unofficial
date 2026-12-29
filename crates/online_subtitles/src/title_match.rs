//! Decides whether one of the titles a site found is the wanted one. Subtitles of the wrong title
//! are worse than none, so only a clear match counts: the same name, the year within one, the same
//! kind, and nothing else that fits as well.

use crate::subtitle_site::SiteTitle;
use crate::title_name::{is_same_name, CleanName};
use crate::video_query::TitleKind;

/// How far two sources may differ about the year (a festival, a release in another country).
const MAX_YEARS_APART: i32 = 1;

/// The years a title of `year` may be filed under.
pub(crate) fn years_around(year: i32) -> (i32, i32) {
    (year - MAX_YEARS_APART, year + MAX_YEARS_APART)
}

/// Whether kind and year speak for `title`. Without a year nothing does.
pub(crate) fn could_be(title: &SiteTitle, wanted: &CleanName, kind: TitleKind) -> bool {
    let is_near = |(wanted, found): (i32, i32)| (wanted - found).abs() <= MAX_YEARS_APART;
    title.kind == kind && wanted.year.zip(title.year).is_some_and(is_near)
}

/// Whether one of the names of `title` is the wanted one.
pub(crate) fn has_name(title: &SiteTitle, wanted: &CleanName) -> bool {
    is_same_name(&title.name, &wanted.name)
        || title
            .other_names
            .iter()
            .any(|name| is_same_name(name, &wanted.name))
}

/// The one title that is certainly the wanted one.
pub(crate) fn sure_match<'a>(
    found: &'a [SiteTitle],
    wanted: &CleanName,
    kind: TitleKind,
) -> Option<&'a SiteTitle> {
    let matching: Vec<&SiteTitle> = found
        .iter()
        .filter(|title| could_be(title, wanted, kind) && has_name(title, wanted))
        .collect();
    let of_the_year: Vec<&SiteTitle> = matching
        .iter()
        .copied()
        .filter(|title| title.year == wanted.year)
        .collect();
    match (matching.as_slice(), of_the_year.as_slice()) {
        ([only], _) | (_, [only]) => Some(only),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::title_id::TitleId;
    use crate::title_name::clean_name;

    fn title(id: &str, name: &str, year: i32, kind: TitleKind) -> SiteTitle {
        SiteTitle {
            id: TitleId::tmdb(id).expect("an id"),
            name: name.into(),
            other_names: vec!["Örnek".into()],
            year: Some(year),
            kind,
        }
    }

    fn matched(found: &[SiteTitle], name: &str, year: Option<i32>) -> Option<String> {
        sure_match(found, &clean_name(name, year), TitleKind::Film).map(|t| t.id.text().to_owned())
    }

    #[test]
    fn sure_match_name_year_and_kind_all_have_to_fit() {
        let found = [
            title("1", "Sample", 2004, TitleKind::Series),
            title("2", "Sample", 2003, TitleKind::Film),
            title("3", "Sample", 2023, TitleKind::Film),
            title("4", "Sample House", 2023, TitleKind::Film),
        ];
        assert_eq!(matched(&found, "Sample", Some(2023)), Some("3".into()));
        assert_eq!(
            matched(&found, "sample", Some(2004)),
            Some("2".into()),
            "one year off"
        );
        assert_eq!(matched(&found, "Sample", Some(2010)), None);
        assert_eq!(matched(&found, "Another", Some(2023)), None);
    }

    #[test]
    fn sure_match_without_a_year_nothing_is_sure() {
        let found = [title("2", "Sample", 2003, TitleKind::Film)];
        assert_eq!(matched(&found, "Sample", None), None);
    }

    #[test]
    fn sure_match_two_that_fit_equally_are_not_sure() {
        let twins = [
            title("1", "Sample", 2023, TitleKind::Film),
            title("2", "Sample", 2023, TitleKind::Film),
        ];
        assert_eq!(matched(&twins, "Sample", Some(2023)), None);
        let years_apart = [
            title("1", "Sample", 2022, TitleKind::Film),
            title("2", "Sample", 2023, TitleKind::Film),
        ];
        assert_eq!(
            matched(&years_apart, "Sample", Some(2023)),
            Some("2".into())
        );
        assert_eq!(
            matched(&years_apart, "Sample", Some(2024)),
            Some("2".into())
        );
        let both_sides = [
            title("1", "Sample", 2022, TitleKind::Film),
            title("2", "Sample", 2024, TitleKind::Film),
        ];
        assert_eq!(matched(&both_sides, "Sample", Some(2023)), None);
    }

    #[test]
    fn sure_match_a_name_in_another_language_counts() {
        let found = [title("7", "Sample", 2023, TitleKind::Film)];
        assert_eq!(matched(&found, "ORNEK", Some(2023)), Some("7".into()));
    }
}

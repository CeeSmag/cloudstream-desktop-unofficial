//! Decides whether one of the titles a site found is the wanted one. Subtitles of the wrong title
//! are worse than none, so only a clear match counts: the same name, the year within one, the same
//! kind, and nothing else that fits as well.

use crate::spelling::is_same_name;
use crate::subtitle_site::SiteTitle;
use crate::title_name::CleanName;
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

/// What the name, the year and the kind leave of the found titles.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Matching<'a> {
    None,
    /// Certainly the wanted one.
    One(&'a SiteTitle),
    /// Equally good ones.
    Several(Vec<&'a SiteTitle>),
}

/// The titles that may be the wanted one.
pub(crate) fn matching<'a>(
    found: &'a [SiteTitle],
    wanted: &CleanName,
    kind: TitleKind,
) -> Matching<'a> {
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
        ([], _) => Matching::None,
        ([only], _) | (_, [only]) => Matching::One(only),
        (_, []) => Matching::Several(matching),
        _ => Matching::Several(of_the_year),
    }
}

/// How many times as many files make another entry of the same name one that hardly counts.
const FAR_MORE: u32 = 10;

/// What the files of one of several titles of the same name show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Evidence {
    /// How many files the site has for it in all languages; 0 when it does not say.
    pub(crate) file_count: u32,
    /// Whether files of the wanted film or episode are made for a video of this length; `None`
    /// when it has none, or nobody looked.
    pub(crate) fits: Option<bool>,
}

/// Which of several titles of the same name, year and kind is the one that plays. Only one may have
/// files that fit, and each other one must have files that do not, or hardly any files at all: sites
/// keep nearly empty copies of a well-known title.
pub(crate) fn told_apart(titles: &[Evidence]) -> Option<usize> {
    let at = titles.iter().position(|one| one.fits == Some(true))?;
    let count = titles.get(at)?.file_count;
    let is_out = |other: &Evidence| match other.fits {
        Some(fits) => !fits,
        None => count > 0 && count / FAR_MORE >= other.file_count,
    };
    let others = titles.iter().enumerate().filter(|(other, _)| *other != at);
    others.map(|(_, other)| other).all(is_out).then_some(at)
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
            file_count: 0,
        }
    }

    fn matched(found: &[SiteTitle], name: &str, year: Option<i32>) -> Option<String> {
        let wanted = clean_name(name, year, TitleKind::Film);
        match matching(found, &wanted, TitleKind::Film) {
            Matching::One(title) => Some(title.id.text().to_owned()),
            _ => None,
        }
    }

    #[test]
    fn matching_name_year_and_kind_all_have_to_fit() {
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
    fn matching_without_a_year_nothing_is_sure() {
        let found = [title("2", "Sample", 2003, TitleKind::Film)];
        assert_eq!(matched(&found, "Sample", None), None);
    }

    #[test]
    fn matching_two_that_fit_equally_are_not_sure() {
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
    fn told_apart_only_with_clear_evidence() {
        let evidence = |file_count, fits| Evidence { file_count, fits };
        let first = |others: &[Evidence]| {
            let mut all = vec![evidence(300, Some(true))];
            all.extend(others);
            told_apart(&all)
        };
        assert_eq!(first(&[evidence(290, Some(false))]), Some(0), "too short");
        assert_eq!(first(&[evidence(30, None)]), Some(0), "nearly empty");
        assert_eq!(first(&[evidence(31, None)]), None, "might be it");
        assert_eq!(first(&[evidence(1, Some(true))]), None, "both fit");
        let mixed = [evidence(3_000, Some(false)), evidence(290, None)];
        assert_eq!(first(&mixed), None, "one of them nobody knows");
        let unknown = [evidence(0, Some(true)), evidence(0, None)];
        assert_eq!(told_apart(&unknown), None, "the site tells no numbers");
        assert_eq!(told_apart(&[evidence(300, None), evidence(1, None)]), None);
    }

    #[test]
    fn matching_a_name_in_another_language_counts() {
        let found = [title("7", "Sample", 2023, TitleKind::Film)];
        assert_eq!(matched(&found, "ORNEK", Some(2023)), Some("7".into()));
    }
}

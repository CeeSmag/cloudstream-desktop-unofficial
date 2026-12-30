//! The check lab (`scripts/check_lab.py`), compiled only with the feature `check-lab`: the check people
//! get beside one that differs in a single point, so that the viewer can meet the same site with both.
//! A version never makes the browser say anything else of itself.

/// Names the version; without it checks go as in the helper people get.
const VARIABLE: &str = "CS_CHECK_LAB";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Version {
    /// As in the helper people get.
    Shipped,
    /// Every page starts on the card, the first one too.
    InView,
}

fn parse(name: &str) -> Option<Version> {
    match name {
        "" => Some(Version::Shipped),
        "in-view" => Some(Version::InView),
        _ => None,
    }
}

fn chosen() -> Option<Version> {
    parse(&std::env::var(VARIABLE).unwrap_or_default())
}

/// Says in the log which version this is, for the script to compare with the one it asked for. False
/// when it was asked for one it does not know.
pub(crate) fn announce() -> bool {
    let version = chosen();
    match version {
        Some(version) => tracing::info!("check lab: {version:?}"),
        None => tracing::error!("the check lab does not know this version"),
    }
    version.is_some()
}

pub(crate) fn starts_in_view() -> bool {
    chosen() == Some(Version::InView)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_versions_are_taken() {
        assert_eq!(parse(""), Some(Version::Shipped));
        assert_eq!(parse("in-view"), Some(Version::InView));
        assert_eq!(parse("quiet"), None);
    }
}

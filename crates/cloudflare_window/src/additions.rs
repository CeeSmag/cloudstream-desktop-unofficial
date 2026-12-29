//! What a check adds to a site's page on top of what the browser does by itself.
//!
//! The program always has all of it. A build with the feature `check-lab` can leave parts out, so that
//! the viewer can meet the same site with and without them and see which one matters
//! (`scripts/check_lab.py`). Leaving something out never makes the browser say anything else of itself.

/// One of those additions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) enum Addition {
    /// A script of ours hears of the box and scrolls the page to it.
    Script,
    /// The page is asked for in dark.
    Dark,
    /// The page starts in a window outside every screen, and once more on the card when it needs the viewer.
    OutOfSight,
    /// The page starts once its window is in place and shown, not before.
    ShownFirst,
}

/// True when checks have `addition`.
#[cfg(not(feature = "check-lab"))]
pub(crate) const fn has(_addition: Addition) -> bool {
    true
}

#[cfg(feature = "check-lab")]
pub(crate) use lab::{announce, has};

#[cfg(feature = "check-lab")]
mod lab {
    use super::Addition;

    /// The words of what is left out, with commas between them.
    const VARIABLE: &str = "CS_CHECK_LAB_WITHOUT";

    const ALL: [Addition; 4] = [
        Addition::Script,
        Addition::Dark,
        Addition::OutOfSight,
        Addition::ShownFirst,
    ];

    const fn word(addition: Addition) -> &'static str {
        match addition {
            Addition::Script => "script",
            Addition::Dark => "dark",
            Addition::OutOfSight => "out-of-sight",
            Addition::ShownFirst => "shown-first",
        }
    }

    fn left_out() -> String {
        std::env::var(VARIABLE).unwrap_or_default()
    }

    fn names(list: &str, addition: Addition) -> bool {
        list.split(',').any(|name| name == word(addition))
    }

    pub(crate) fn has(addition: Addition) -> bool {
        !names(&left_out(), addition)
    }

    /// Says in the log what this helper leaves out, for the script to compare with what it asked for.
    /// False when it was asked for something it does not know.
    pub(crate) fn announce() -> bool {
        let list = left_out();
        let is_known = |name: &str| ALL.iter().any(|addition| word(*addition) == name);
        let unknown = list
            .split(',')
            .find(|name| !name.is_empty() && !is_known(name));
        if let Some(name) = unknown {
            tracing::error!(%name, "the check lab does not know this part of a check");
            return false;
        }
        let without: Vec<&str> = ALL
            .into_iter()
            .filter(|addition| names(&list, *addition))
            .map(word)
            .collect();
        tracing::info!("check lab: checks without [{}]", without.join(","));
        true
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn only_the_named_parts_are_left_out() {
            for (list, expected) in [
                ("", [false; 4]),
                ("dark", [false, true, false, false]),
                ("script,out-of-sight", [true, false, true, false]),
                ("script,dark,out-of-sight,shown-first", [true; 4]),
                ("darker", [false; 4]),
            ] {
                assert_eq!(
                    ALL.map(|addition| names(list, addition)),
                    expected,
                    "{list}"
                );
            }
        }
    }
}

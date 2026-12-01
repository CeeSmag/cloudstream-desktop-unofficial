//! The language groups (dub / sub) of a title page, as the official app offers them.
//!
//! An anime lists its episodes once per language group; the groups point to different streams,
//! so the page shows one group at a time and the viewer switches with Dub / Sub pills. Next and
//! previous episode stay inside the shown group (the official `RepoLinkGenerator` only walks the
//! selected group).

use core_model::DubStatus;

use crate::ui_events::EpisodeRow;

/// The groups a title has, in the order the provider listed them.
pub(crate) fn dub_options(episodes: &[EpisodeRow]) -> Vec<DubStatus> {
    let mut options = Vec::new();
    for row in episodes {
        if !options.contains(&row.dub) {
            options.push(row.dub);
        }
    }
    options
}

/// What decides the group a title page opens on, strongest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DubHints {
    /// The group of the episode the viewer left off at.
    pub(crate) resumed: Option<DubStatus>,
    /// The group the viewer last chose for this title.
    pub(crate) remembered: Option<DubStatus>,
    /// The viewer's default (Settings).
    pub(crate) preferred: DubStatus,
}

/// The group the page opens on: the resumed episode's, else the one chosen for this title, else
/// the viewer's default, else the provider's first. `None` for a title without episodes.
///
/// The official app picks the same way (ResultViewModel2: the resumed episode wins, otherwise the
/// stored per-title choice or the default, falling back to another group only when the preferred
/// one is missing).
pub(crate) fn initial_dub(options: &[DubStatus], hints: DubHints) -> Option<DubStatus> {
    [hints.resumed, hints.remembered, Some(hints.preferred)]
        .into_iter()
        .flatten()
        .find(|wanted| options.contains(wanted))
        .or_else(|| options.first().copied())
}

/// The episodes of one group, in the provider's order.
pub(crate) fn rows_of_group(episodes: &[EpisodeRow], dub: DubStatus) -> Vec<EpisodeRow> {
    episodes
        .iter()
        .filter(|row| row.dub == dub)
        .cloned()
        .collect()
}

/// Pill text of a group, as the official app labels them.
pub(crate) fn dub_label(dub: DubStatus) -> &'static str {
    match dub {
        DubStatus::Subbed => "Sub",
        DubStatus::Dubbed => "Dub",
        DubStatus::None => "Other",
    }
}

/// The groups a viewer can choose as their default, in the order Settings lists them.
pub(crate) const PREFERRED_DUB_CHOICES: [DubStatus; 2] = [DubStatus::Subbed, DubStatus::Dubbed];

/// The group a Settings pill text names (see [`dub_label`]).
pub(crate) fn dub_from_label(label: &str) -> Option<DubStatus> {
    PREFERRED_DUB_CHOICES
        .into_iter()
        .find(|dub| dub_label(*dub) == label)
}

/// The group the resumed episode belongs to, found by its provider payload.
pub(crate) fn dub_of_key(episodes: &[EpisodeRow], key: Option<&str>) -> Option<DubStatus> {
    let key = key?;
    episodes
        .iter()
        .find(|row| row.data == key)
        .map(|row| row.dub)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(data: &str, dub: DubStatus) -> EpisodeRow {
        EpisodeRow {
            data: data.to_owned(),
            dub,
            ..EpisodeRow::default()
        }
    }

    fn anime() -> Vec<EpisodeRow> {
        vec![
            row("d1", DubStatus::Dubbed),
            row("s1", DubStatus::Subbed),
            row("d2", DubStatus::Dubbed),
            row("s2", DubStatus::Subbed),
        ]
    }

    const NO_HINTS: DubHints = DubHints {
        resumed: None,
        remembered: None,
        preferred: DubStatus::Subbed,
    };

    #[test]
    fn dub_options_lists_each_group_once_in_provider_order() {
        assert_eq!(
            dub_options(&anime()),
            [DubStatus::Dubbed, DubStatus::Subbed]
        );
        assert!(dub_options(&[]).is_empty());
    }

    #[test]
    fn initial_dub_resumed_episode_wins_over_everything() {
        let hints = DubHints {
            resumed: Some(DubStatus::Dubbed),
            remembered: Some(DubStatus::Subbed),
            ..NO_HINTS
        };
        let options = [DubStatus::Subbed, DubStatus::Dubbed];
        assert_eq!(initial_dub(&options, hints), Some(DubStatus::Dubbed));
    }

    #[test]
    fn initial_dub_remembered_choice_beats_the_default() {
        let hints = DubHints {
            remembered: Some(DubStatus::Dubbed),
            ..NO_HINTS
        };
        let options = [DubStatus::Subbed, DubStatus::Dubbed];
        assert_eq!(initial_dub(&options, hints), Some(DubStatus::Dubbed));
    }

    #[test]
    fn initial_dub_missing_preference_falls_back_to_the_providers_first() {
        let options = [DubStatus::Dubbed];
        assert_eq!(initial_dub(&options, NO_HINTS), Some(DubStatus::Dubbed));
        let hints = DubHints {
            remembered: Some(DubStatus::Subbed),
            ..NO_HINTS
        };
        assert_eq!(initial_dub(&options, hints), Some(DubStatus::Dubbed));
        assert_eq!(initial_dub(&[], NO_HINTS), None);
    }

    #[test]
    fn initial_dub_default_applies_when_both_exist() {
        let options = [DubStatus::Dubbed, DubStatus::Subbed];
        assert_eq!(initial_dub(&options, NO_HINTS), Some(DubStatus::Subbed));
    }

    #[test]
    fn rows_of_group_keeps_provider_order_and_drops_other_groups() {
        let subbed: Vec<String> = rows_of_group(&anime(), DubStatus::Subbed)
            .into_iter()
            .map(|row| row.data)
            .collect();
        assert_eq!(subbed, ["s1", "s2"]);
    }

    #[test]
    fn dub_of_key_finds_the_group_of_a_resumed_episode() {
        assert_eq!(dub_of_key(&anime(), Some("s2")), Some(DubStatus::Subbed));
        assert_eq!(dub_of_key(&anime(), Some("missing")), None);
        assert_eq!(dub_of_key(&anime(), None), None);
    }

    #[test]
    fn dub_from_label_reads_back_every_settings_choice() {
        for dub in PREFERRED_DUB_CHOICES {
            assert_eq!(dub_from_label(dub_label(dub)), Some(dub));
        }
        assert_eq!(dub_from_label("Other"), None);
    }

    #[test]
    fn dub_label_matches_the_official_texts() {
        assert_eq!(dub_label(DubStatus::Subbed), "Sub");
        assert_eq!(dub_label(DubStatus::Dubbed), "Dub");
    }
}

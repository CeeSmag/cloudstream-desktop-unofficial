//! The player's Sources menu: which streams it lists, in what order, and what each row says.
//!
//! Broken streams are hidden except the one playing, and so are streams that can't skip ahead when
//! the viewer turned them off. Shown streams are sorted video above audio-only, streams that can
//! skip ahead above those that can't, then by file size (largest first, unknown sizes last), ties
//! broken by quality then order.
//! The viewer can filter to a single resolution group (`1080p` or `2160p`, or none) and to streams
//! with subtitles in chosen preferred languages.
//!
//! The menu starts on the preferred resolution of the Settings. That filter is the app's, not the
//! viewer's, so it never empties the list: it gives way when no stream passes it
//! ([`SourceFilter::settle`]). A filter the viewer pressed stays, even with nothing to show.

use app_services::{
    full_label, is_audio_only_url, link_rank, stream_kind, LinkHealth, PreferredResolution,
    SeekSupport, HD_MAX_QUALITY,
};
use core_model::{PlayableLink, SubtitleTrack};
use player_api::Language;

/// A resolution group the viewer can filter by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tier {
    /// 1080p and lower.
    Hd,
    /// Above 1080p: 1440p, 2160p and higher.
    Uhd,
}

impl Tier {
    /// What its toggle says.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Hd => "1080p",
            Self::Uhd => "2160p",
        }
    }
}

/// The group of a stream's vertical resolution as the provider reports it; None when unknown.
pub(crate) fn tier_of(quality: i32) -> Option<Tier> {
    match quality {
        q if q <= 0 => None,
        q if q <= HD_MAX_QUALITY => Some(Tier::Hd),
        _ => Some(Tier::Uhd),
    }
}

/// Dropdown labels for Settings > Playback > "Preferred resolution".
pub(crate) fn preferred_resolution_labels() -> Vec<String> {
    PreferredResolution::ALL
        .iter()
        .map(|choice| preferred_resolution_label(*choice).to_owned())
        .collect()
}

/// Human-readable label for a [`PreferredResolution`] choice.
pub(crate) fn preferred_resolution_label(resolution: PreferredResolution) -> &'static str {
    match resolution {
        PreferredResolution::Hd => Tier::Hd.label(),
        PreferredResolution::Uhd => Tier::Uhd.label(),
        PreferredResolution::Any => "Any (largest file)",
    }
}

/// Maps a Settings dropdown label back to its [`PreferredResolution`].
pub(crate) fn parse_preferred_resolution_label(label: &str) -> Option<PreferredResolution> {
    PreferredResolution::ALL
        .into_iter()
        .find(|choice| preferred_resolution_label(*choice) == label)
}

/// Which resolutions the menu shows, and who wanted it so.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum ResolutionFilter {
    /// Every resolution.
    #[default]
    Any,
    /// The preferred resolution of the Settings, set by the app. Every resolution is shown while
    /// it `gave_way`, because nothing passed it.
    Preferred { tier: Tier, gave_way: bool },
    /// Pressed by the viewer.
    Chosen(Tier),
}

impl ResolutionFilter {
    /// The one group that is shown now (`None`: all of them).
    pub(crate) fn tier(self) -> Option<Tier> {
        match self {
            Self::Any | Self::Preferred { gave_way: true, .. } => None,
            Self::Preferred { tier, .. } | Self::Chosen(tier) => Some(tier),
        }
    }
}

/// The filters of the menu.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct SourceFilter {
    pub(crate) resolution: ResolutionFilter,
    /// Names of the wanted subtitle languages (`English`).
    pub(crate) subtitles: Vec<String>,
}

impl SourceFilter {
    /// Initial filter for a newly opened video: starts with the Settings preferred resolution selected.
    pub(crate) fn for_preferred(preferred: PreferredResolution) -> Self {
        let set_by_app = |tier| ResolutionFilter::Preferred {
            tier,
            gave_way: false,
        };
        let resolution = match preferred {
            PreferredResolution::Hd => set_by_app(Tier::Hd),
            PreferredResolution::Uhd => set_by_app(Tier::Uhd),
            PreferredResolution::Any => ResolutionFilter::Any,
        };
        Self {
            resolution,
            subtitles: Vec::new(),
        }
    }

    /// Decides whether the preferred resolution holds for `list` or gives way because no stream
    /// passes it. Streams arrive while the menu is `on_screen`: there it can give way but not come
    /// back, or the list would shrink under the viewer's hand when the first stream of that
    /// resolution arrives. The next opening decides anew.
    pub(crate) fn settle(&mut self, list: &SourceList<'_>, on_screen: bool) {
        let ResolutionFilter::Preferred { tier, gave_way } = self.resolution else {
            return;
        };
        let candidates = offered(list);
        let nothing_passes = !candidates.is_empty()
            && !candidates
                .iter()
                .any(|c| c.is_in(tier) && self.keeps_subtitles(c, list));
        self.resolution = ResolutionFilter::Preferred {
            tier,
            gave_way: nothing_passes || (on_screen && gave_way),
        };
    }

    /// Shows `tier` only, or every resolution when it was the one shown.
    pub(crate) fn toggle_tier(&mut self, tier: Tier) {
        self.resolution = if self.resolution.tier() == Some(tier) {
            ResolutionFilter::Any
        } else {
            ResolutionFilter::Chosen(tier)
        };
    }

    /// Whether the subtitle filter alone keeps `candidate`; the playing stream always stays.
    fn keeps_subtitles(&self, candidate: &Candidate<'_>, list: &SourceList<'_>) -> bool {
        let is_wanted = |language: &&Language| self.subtitles.iter().any(|n| n == language.name);
        candidate.index == list.selected
            || list
                .preferred
                .iter()
                .filter(is_wanted)
                .all(|language| offers(&candidate.languages, language))
    }

    pub(crate) fn toggle_subtitle(&mut self, name: &str) {
        toggle(&mut self.subtitles, name.to_owned());
    }
}

fn toggle<T: PartialEq>(list: &mut Vec<T>, item: T) {
    if let Some(at) = list.iter().position(|entry| *entry == item) {
        list.remove(at);
    } else {
        list.push(item);
    }
}

/// What the menu is built from.
#[derive(Debug, Clone, Copy)]
pub(crate) struct SourceList<'a> {
    pub(crate) links: &'a [(PlayableLink, Option<LinkHealth>)],
    /// The title's subtitle files from the provider: every stream offers them.
    pub(crate) subtitles: &'a [SubtitleTrack],
    pub(crate) selected: usize,
    /// The viewer's preferred subtitle languages, in their order.
    pub(crate) preferred: &'a [Language],
    /// Whether streams that can't skip ahead are offered (Settings > Playback).
    pub(crate) allow_from_start: bool,
}

/// One row of the menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SourceRow {
    /// Place in the open list (what switching takes).
    pub(crate) index: usize,
    pub(crate) label: String,
    /// `HLS`, `DASH`, a file type such as `MKV`, or `Video`.
    pub(crate) kind: String,
    pub(crate) checking: bool,
    pub(crate) working: bool,
    pub(crate) selected: bool,
    /// The host sends it only from its start: the player can't skip ahead in it.
    pub(crate) from_start_only: bool,
    /// `1.3 GB`; empty when unknown.
    pub(crate) size: String,
    /// The preferred subtitle languages it offers, as two capital letters (`EN`).
    pub(crate) flags: Vec<String>,
}

/// The rows to show and the counts next to the filters.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct SourceMenu {
    pub(crate) rows: Vec<SourceRow>,
    /// Streams before any filter.
    pub(crate) total: usize,
    pub(crate) hd_count: usize,
    pub(crate) uhd_count: usize,
    /// Streams the resolution filter alone keeps.
    pub(crate) resolution_shown: usize,
    /// Streams the subtitle filter alone keeps.
    pub(crate) subtitle_shown: usize,
    /// While the preferred resolution gave way: one line that says why others are listed.
    pub(crate) resolution_note: String,
}

impl SourceMenu {
    /// Leaves the streams of `shown` (their places in the open list) in that order and puts the
    /// others below them: for a list the viewer's pointer is on.
    pub(crate) fn keep_places(&mut self, shown: &[usize]) {
        self.rows.sort_by_cached_key(|row| {
            let place = shown.iter().position(|index| *index == row.index);
            place.unwrap_or(usize::MAX)
        });
    }
}

/// A stream offered by the menu, before the filters.
struct Candidate<'a> {
    index: usize,
    link: &'a PlayableLink,
    health: Option<&'a LinkHealth>,
    languages: Vec<&'a str>,
    from_start_only: bool,
}

impl Candidate<'_> {
    fn is_in(&self, tier: Tier) -> bool {
        tier_of(self.link.quality) == Some(tier)
    }
}

/// Builds the menu for `list` with `filter` applied.
pub(crate) fn source_menu(list: &SourceList<'_>, filter: &SourceFilter) -> SourceMenu {
    let candidates = offered(list);
    let keeps_subtitles = |c: &Candidate<'_>| filter.keeps_subtitles(c, list);
    let shown_tier = filter.resolution.tier();
    let keeps_tier = |c: &Candidate<'_>| shown_tier.is_none_or(|tier| c.is_in(tier));
    let count_tier = |tier| candidates.iter().filter(|c| c.is_in(tier)).count();
    let mut kept: Vec<&Candidate<'_>> = candidates
        .iter()
        .filter(|c| keeps_subtitles(c) && keeps_tier(c))
        .collect();
    // Video above audio-only, then streams that can skip ahead (what the open picks first), then
    // largest file first (unknown sizes last); the stable sort keeps offered()'s best-first
    // (link_rank, index) tie-breaker.
    kept.sort_by_key(|c| {
        (
            is_audio_only_url(&c.link.url),
            c.from_start_only,
            std::cmp::Reverse(size_of(c.health)),
        )
    });
    SourceMenu {
        rows: kept.iter().map(|c| row(c, list)).collect(),
        total: candidates.len(),
        hd_count: count_tier(Tier::Hd),
        uhd_count: count_tier(Tier::Uhd),
        resolution_shown: candidates.iter().filter(|c| keeps_tier(c)).count(),
        subtitle_shown: candidates.iter().filter(|c| keeps_subtitles(c)).count(),
        resolution_note: resolution_note(filter.resolution, &candidates, &kept),
    }
}

/// What to say while the preferred resolution gave way (empty when it did not, or when nothing is
/// listed anyway).
fn resolution_note(
    resolution: ResolutionFilter,
    offered: &[Candidate<'_>],
    kept: &[&Candidate<'_>],
) -> String {
    let ResolutionFilter::Preferred {
        tier,
        gave_way: true,
    } = resolution
    else {
        return String::new();
    };
    let name = tier.label();
    if kept.is_empty() {
        String::new()
    } else if kept.iter().any(|c| c.is_in(tier)) {
        format!("Some are in {name} now. Press {name} to see only those.")
    } else if offered.iter().any(|c| c.is_in(tier)) {
        format!("No {name} source has these subtitles. The others are shown.")
    } else {
        format!("No {name} source found. The others are shown.")
    }
}

/// The streams worth offering (not known to be broken, and not turned off for being unable to
/// skip ahead, plus the playing one), best first.
fn offered<'a>(list: &SourceList<'a>) -> Vec<Candidate<'a>> {
    let mut shown: Vec<Candidate<'a>> = list
        .links
        .iter()
        .enumerate()
        .map(|(index, (link, health))| Candidate {
            index,
            link,
            health: health.as_ref(),
            languages: languages_of(health.as_ref(), list.subtitles),
            from_start_only: is_from_start_only(health.as_ref()),
        })
        .filter(|c| {
            let usable = c.health.is_none_or(LinkHealth::is_working)
                && (list.allow_from_start || !c.from_start_only);
            c.index == list.selected || usable
        })
        .collect();
    shown.sort_by_key(|c| (std::cmp::Reverse(link_rank(c.link)), c.index));
    shown
}

/// The subtitle languages a stream offers: its own, then the title's files.
fn languages_of<'a>(health: Option<&'a LinkHealth>, shared: &'a [SubtitleTrack]) -> Vec<&'a str> {
    let own: &[String] = match health {
        Some(LinkHealth::Working { subtitles, .. }) => subtitles,
        _ => &[],
    };
    own.iter()
        .map(String::as_str)
        .chain(shared.iter().map(|track| track.lang.as_str()))
        .filter(|value| !value.trim().is_empty())
        .collect()
}

fn is_from_start_only(health: Option<&LinkHealth>) -> bool {
    health.and_then(LinkHealth::seek) == Some(SeekSupport::FromStartOnly)
}

fn size_of(health: Option<&LinkHealth>) -> Option<u64> {
    match health {
        Some(LinkHealth::Working { size_bytes, .. }) => *size_bytes,
        _ => None,
    }
}

fn row(candidate: &Candidate<'_>, list: &SourceList<'_>) -> SourceRow {
    SourceRow {
        index: candidate.index,
        label: full_label(candidate.link),
        kind: stream_kind(candidate.link),
        checking: candidate.health.is_none(),
        working: candidate.health.is_some_and(LinkHealth::is_working),
        selected: candidate.index == list.selected,
        from_start_only: candidate.from_start_only,
        size: size_of(candidate.health)
            .map(file_size_text)
            .unwrap_or_default(),
        flags: list
            .preferred
            .iter()
            .filter(|language| offers(&candidate.languages, language))
            .map(|language| abbreviation(language.name))
            .collect(),
    }
}

fn offers(values: &[&str], language: &Language) -> bool {
    values.iter().any(|value| language_matches(value, language))
}

/// Whether `value`, a subtitle language as a stream names it (`eng`, `en-US`, `Arabic`,
/// `English SDH`), is `language`.
pub(crate) fn language_matches(value: &str, language: &Language) -> bool {
    let named = value.trim().to_lowercase();
    let name = language.name.to_lowercase();
    language.has_code(&named) || named == name || named.starts_with(&format!("{name} "))
}

/// The first two letters of a language's name in capitals: `EN`, `AR`.
pub(crate) fn abbreviation(name: &str) -> String {
    name.chars().take(2).collect::<String>().to_uppercase()
}

/// A file size for people: B, KB, MB or GB with one decimal.
pub(crate) fn file_size_text(bytes: u64) -> String {
    const UNIT: f64 = 1024.0;
    let value = bytes as f64;
    if value < UNIT {
        format!("{bytes} B")
    } else if value < UNIT * UNIT {
        format!("{:.1} KB", value / UNIT)
    } else if value < UNIT * UNIT * UNIT {
        format!("{:.1} MB", value / (UNIT * UNIT))
    } else {
        format!("{:.1} GB", value / (UNIT * UNIT * UNIT))
    }
}

#[cfg(test)]
#[path = "source_menu_tests.rs"]
mod tests;

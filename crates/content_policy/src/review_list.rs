//! Plugins allowed although their listing does not say "video".
//!
//! Repository labels cannot tell a video site from a game: VideoShare and ExampleGame are both `Others`. The
//! rule denies those labels, and this list names the plugins a person checked and found to serve
//! video (from the listing's description and repository, census of Nov 2026), plus AggregatorProvider,
//! the one non-content plugin the app keeps because it brings in the repositories.
//!
//! An entry matches one repository ([`RepositoryId`], however its address is written) and one
//! internal name, so a same-named plugin elsewhere is not let in. Add entries only after checking
//! the plugin; each needs a reason.

use crate::repository_id::RepositoryId;

/// One reviewed plugin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReviewedPlugin {
    /// [`RepositoryId`] text of the repository that publishes it.
    pub repository: &'static str,
    /// The plugin's `internalName`, exactly.
    pub internal_name: &'static str,
    /// Why it is allowed.
    pub reason: &'static str,
}

/// Allowed after review.
pub const REVIEWED: &[ReviewedPlugin] = &[
    entry(
        "github.com/example_repo_703/example_repo_137",
        "example_plugin_706",
        "Video talks from media.ccc.de",
    ),
    entry(
        "github.com/example_repo_204/example_repo_011",
        "example_plugin_113",
        "Anime video through Aniyomi extensions",
    ),
    entry(
        "gitlab.com/example_repo_673/example_repo_013",
        "example_plugin_075",
        "Plays the video links pinned in its Telegram group",
    ),
    entry(
        "github.com/example_repo_360/desi",
        "example_plugin_378",
        "Lecture and OTT videos",
    ),
    entry(
        "github.com/example_repo_362/example_repo_535",
        "example_plugin_250",
        "Football match replays",
    ),
    entry(
        "github.com/example_repo_444/example_repo_039",
        "example_plugin_250",
        "Football replays and highlights",
    ),
    entry(
        "github.com/example_repo_444/example_repo_039",
        "example_plugin_253",
        "Full football match replays",
    ),
    entry(
        "github.com/example_repo_624/example_repo_003",
        "example_plugin_025",
        "Videos from Dailymotion",
    ),
    entry(
        "github.com/example_repo_624/example_repo_003",
        "ArchiveVideoProvider",
        "Videos from archive.org",
    ),
    entry(
        "github.com/example-owner/official-extensions",
        "example_plugin_025",
        "Videos from Dailymotion",
    ),
    entry(
        "github.com/example-owner/official-extensions",
        "ArchiveVideoProvider",
        "Videos from archive.org",
    ),
    entry(
        "github.com/example-owner/official-extensions",
        "example_plugin_070",
        "VideoShare videos through Invidious",
    ),
    entry(
        "github.com/example_repo_672/example_repo_107",
        "CreatorVideos",
        "Free videos from creatorvideos.tv",
    ),
    entry(
        "github.com/example_repo_672/example_repo_107",
        "VideoShare",
        "Videos, playlists and channels from VideoShare",
    ),
    entry(
        "github.com/example_repo_447/example_repo_140",
        "example_plugin_054",
        "Skillshare video courses",
    ),
    entry(
        "github.com/example-aggregator/aggregatorrepo",
        "AggregatorProvider",
        "No content: adds the repositories of the other plugins",
    ),
];

const fn entry(
    repository: &'static str,
    internal_name: &'static str,
    reason: &'static str,
) -> ReviewedPlugin {
    ReviewedPlugin {
        repository,
        internal_name,
        reason,
    }
}

/// The entry of `list` for this plugin, if any.
#[must_use]
pub fn find_reviewed(
    list: &'static [ReviewedPlugin],
    repository_url: &str,
    internal_name: &str,
) -> Option<&'static ReviewedPlugin> {
    let repository = RepositoryId::of(repository_url);
    list.iter().find(|entry| {
        entry.internal_name == internal_name && entry.repository == repository.as_str()
    })
}

#[cfg(test)]
#[path = "review_list_tests.rs"]
mod tests;

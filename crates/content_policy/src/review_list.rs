//! Plugins allowed although their listing does not say "video".
//!
//! Repository labels cannot tell a video site from a game: a video-sharing site and a game are both
//! `Others`. The rule denies those labels, and this list holds the plugins a person checked and
//! found to serve video (from the listing's description and repository, census of Nov 2026), plus
//! the one non-content plugin the app keeps because it brings in the repositories.
//!
//! An entry matches one repository ([`RepositoryId`], however its address is written) and one
//! internal name, so a same-named plugin elsewhere is not let in. Entries keep only a fingerprint
//! of the two ([`reviewed_key`]), never the names (RULES.md, "No plugin or repository names"); the
//! names live in the gitignored `local_data/content_policy/reviewed.json`, and
//! `plugin-content-policy --key <repository url> <internal name>` prints the fingerprint of a new
//! entry. Add entries only after checking the plugin; each needs a reason.

use crate::repository_id::RepositoryId;

/// One reviewed plugin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReviewedPlugin {
    /// [`reviewed_key`] of the repository that publishes it and its `internalName`.
    pub key: u64,
    /// Why it is allowed.
    pub reason: &'static str,
    /// It brings no content of its own (it adds repositories).
    pub non_content: bool,
}

/// Reason of a plugin that brings no content.
pub const NON_CONTENT_REASON: &str = "No content: adds the repositories of the other plugins";

/// Allowed after review.
pub const REVIEWED: &[ReviewedPlugin] = &[
    video(
        0x54a0_b1f4_262e_ffe5,
        "Video talks from a conference archive",
    ),
    video(
        0x5e64_4591_89b0_fc24,
        "Anime video through another app's extensions",
    ),
    video(
        0x92cf_2566_eac4_6fd5,
        "Plays the video links pinned in its chat group",
    ),
    video(0x57de_a5ec_ac0a_4c25, "Lecture and streaming videos"),
    video(0x7deb_b447_fa29_07bf, "Football match replays"),
    video(0x1001_986b_c924_a889, "Football replays and highlights"),
    video(0x7978_c766_3c15_85c2, "Full football match replays"),
    video(0xd9a0_a9aa_b5be_6ab6, "Videos from a video-sharing site"),
    video(0x17f1_aeb8_64a5_fbb8, "Videos from a public archive"),
    video(0x4b8a_a23a_623c_3fa3, "Videos from a video-sharing site"),
    video(0xf049_635d_bde5_b8b5, "Videos from a public archive"),
    video(
        0x435b_42e7_89e8_64b2,
        "Videos from a video-sharing site through a mirror front end",
    ),
    video(
        0x755f_23de_a28a_e6ae,
        "Free videos from a creators' video site",
    ),
    video(
        0xaf7f_90d5_09b9_7656,
        "Videos, playlists and channels from a video-sharing site",
    ),
    video(0x7a74_331b_bd61_4114, "Video courses"),
    ReviewedPlugin {
        key: 0x5de4_1227_59d4_1668,
        reason: NON_CONTENT_REASON,
        non_content: true,
    },
];

const fn video(key: u64, reason: &'static str) -> ReviewedPlugin {
    ReviewedPlugin {
        key,
        reason,
        non_content: false,
    }
}

/// The fingerprint of one plugin of one repository: [`fingerprint`] of the repository's
/// [`RepositoryId`] and the internal name, exactly as written.
#[must_use]
pub fn reviewed_key(repository_url: &str, internal_name: &str) -> u64 {
    let repository = RepositoryId::of(repository_url);
    fingerprint(&[repository.as_str(), internal_name])
}

/// 64-bit FNV-1a of `parts` joined by line feeds: how code recognises a real plugin without
/// naming it (RULES.md, "No plugin or repository names"). Not a secret: it only keeps the name out
/// of the source.
#[must_use]
pub fn fingerprint(parts: &[&str]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for (index, part) in parts.iter().enumerate() {
        let separator: &[u8] = if index == 0 { b"" } else { b"\n" };
        for byte in separator.iter().chain(part.as_bytes()) {
            hash = (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3);
        }
    }
    hash
}

/// The entry of `list` for this plugin, if any.
#[must_use]
pub fn find_reviewed(
    list: &'static [ReviewedPlugin],
    repository_url: &str,
    internal_name: &str,
) -> Option<&'static ReviewedPlugin> {
    let key = reviewed_key(repository_url, internal_name);
    list.iter().find(|entry| entry.key == key)
}

#[cfg(test)]
#[path = "review_list_tests.rs"]
mod tests;

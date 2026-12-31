//! The file digest a repository publishes for a plugin (`fileHash`), read like the official app.
//!
//! The official app accepts `sha256:<hex>` / `sha256-<hex>` (`DigestPair.parse`) and, on its older
//! download path, bare SHA-256 hex. An algorithm it cannot compute, or text it cannot read, is
//! skipped rather than refused; this module keeps that rule.

use core_model::{FileDigest, PluginListing};

/// Algorithm names accepted for SHA-256 (compared without case).
const SHA256_NAMES: &[&str] = &["sha256", "sha-256"];

/// What a listing's `fileHash` says about the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PublishedDigest {
    /// A SHA-256 the download must match.
    Sha256(FileDigest),
    /// An algorithm the app does not compute; the check is skipped.
    UnknownAlgorithm(String),
    /// Not `algorithm:hex`, `algorithm-hex` or bare SHA-256 hex; the check is skipped.
    Unreadable,
}

/// The SHA-256 a download of `listing` must have; `None` when the listing publishes none the app
/// can check.
pub fn listed_digest(listing: &PluginListing) -> Option<FileDigest> {
    match read_published_digest(listing.file_hash.as_deref()?) {
        PublishedDigest::Sha256(digest) => Some(digest),
        PublishedDigest::UnknownAlgorithm(_) | PublishedDigest::Unreadable => None,
    }
}

/// Reads a listing's `fileHash` text.
pub(crate) fn read_published_digest(text: &str) -> PublishedDigest {
    let text = text.trim();
    if let Ok(bare) = FileDigest::from_hex(text) {
        return PublishedDigest::Sha256(bare);
    }
    let Some((algorithm, hex)) = text.split_once(':').or_else(|| text.split_once('-')) else {
        return PublishedDigest::Unreadable;
    };
    let is_sha256 = SHA256_NAMES
        .iter()
        .any(|name| name.eq_ignore_ascii_case(algorithm.trim()));
    if !is_sha256 {
        return PublishedDigest::UnknownAlgorithm(algorithm.trim().to_owned());
    }
    FileDigest::from_hex(hex.trim()).map_or(PublishedDigest::Unreadable, PublishedDigest::Sha256)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::digest_of_bytes;

    fn expected_pk() -> FileDigest {
        digest_of_bytes(b"PK")
    }

    #[test]
    fn read_published_digest_accepts_colon_dash_and_bare_forms() {
        let hex = expected_pk().to_hex();
        for text in [
            format!("sha256:{hex}"),
            format!("SHA256-{hex}"),
            format!("sha-256:{}", hex.to_uppercase()),
            hex.clone(),
            format!("  sha256:{hex}  "),
        ] {
            assert_eq!(
                read_published_digest(&text),
                PublishedDigest::Sha256(expected_pk()),
                "{text}"
            );
        }
    }

    #[test]
    fn read_published_digest_reports_unknown_algorithm() {
        assert_eq!(
            read_published_digest("md5:00ff"),
            PublishedDigest::UnknownAlgorithm("md5".into())
        );
    }

    #[test]
    fn read_published_digest_reports_unreadable_text() {
        for text in ["", "nothing", "sha256:zz", "sha256:00ff", &"g".repeat(64)] {
            assert_eq!(
                read_published_digest(text),
                PublishedDigest::Unreadable,
                "{text}"
            );
        }
    }

    #[test]
    fn listed_digest_is_only_what_the_app_can_check() {
        let listing = |file_hash: Option<&str>| PluginListing {
            file_hash: file_hash.map(str::to_owned),
            ..PluginListing::default()
        };
        let hex = expected_pk().to_hex();
        assert_eq!(listed_digest(&listing(Some(&hex))), Some(expected_pk()));
        for unchecked in [None, Some("md5:00ff"), Some("nothing")] {
            assert_eq!(listed_digest(&listing(unchecked)), None, "{unchecked:?}");
        }
    }
}

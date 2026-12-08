//! The file digest a repository publishes for a plugin (`fileHash`), read like the official app.
//!
//! The official app accepts `sha256:<hex>` / `sha256-<hex>` (`DigestPair.parse`) and, on its older
//! download path, bare SHA-256 hex. An algorithm it cannot compute, or text it cannot read, is
//! skipped rather than refused; this module keeps that rule.

use sha2::{Digest, Sha256};

/// Bytes in a SHA-256 digest.
const SHA256_BYTES: usize = 32;

/// Algorithm names accepted for SHA-256 (compared without case).
const SHA256_NAMES: &[&str] = &["sha256", "sha-256"];

/// What a listing's `fileHash` says about the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PublishedDigest {
    /// A SHA-256 the download must match.
    Sha256([u8; SHA256_BYTES]),
    /// An algorithm the app does not compute; the check is skipped.
    UnknownAlgorithm(String),
    /// Not `algorithm:hex`, `algorithm-hex` or bare SHA-256 hex; the check is skipped.
    Unreadable,
}

/// Reads a listing's `fileHash` text.
pub(crate) fn read_published_digest(text: &str) -> PublishedDigest {
    let text = text.trim();
    if let Some(bare) = decode_sha256_hex(text) {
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
    decode_sha256_hex(hex.trim()).map_or(PublishedDigest::Unreadable, PublishedDigest::Sha256)
}

/// SHA-256 of `bytes`.
pub(crate) fn sha256_of(bytes: &[u8]) -> [u8; SHA256_BYTES] {
    Sha256::digest(bytes).into()
}

/// Lowercase hex of `digest`, for messages and logs.
pub(crate) fn hex_of(digest: &[u8]) -> String {
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn decode_sha256_hex(text: &str) -> Option<[u8; SHA256_BYTES]> {
    if text.len() != SHA256_BYTES * 2 {
        return None;
    }
    let mut digest = [0_u8; SHA256_BYTES];
    let (pairs, _) = text.as_bytes().as_chunks::<2>();
    for (slot, pair) in digest.iter_mut().zip(pairs) {
        let pair = std::str::from_utf8(pair).ok()?;
        *slot = u8::from_str_radix(pair, 16).ok()?;
    }
    Some(digest)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn expected_pk() -> [u8; SHA256_BYTES] {
        sha256_of(b"PK")
    }

    #[test]
    fn read_published_digest_accepts_colon_dash_and_bare_forms() {
        let hex = hex_of(&expected_pk());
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
    fn hex_of_round_trips_through_the_reader() {
        let digest = sha256_of(b"ExamplePlugin");
        assert_eq!(
            read_published_digest(&hex_of(&digest)),
            PublishedDigest::Sha256(digest)
        );
        assert_eq!(hex_of(&[0x00, 0xab, 0xff]), "00abff");
    }
}

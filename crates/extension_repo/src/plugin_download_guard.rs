//! Rejects plugin downloads that are not HTTPS, not hosted with the repository, not a ZIP, or not
//! the file the listing's `fileHash` names.
//!
//! The listing's `fileSize` is only a hint, as in the official app (it shows the size and never
//! checks it): repositories publish it from a different build step, and a stale size refused
//! working updates.

use core_model::{FileDigest, PluginListing};

use crate::plugin_disk::digest_of_bytes;
use crate::published_digest::{read_published_digest, PublishedDigest};
use crate::RepoError;

/// ZIP local-file header magic (`.cs3` files are ZIP archives).
const ZIP_MAGIC: &[u8] = b"PK";

/// Hosts treated as one family so GitHub repos can ship plugins via raw/CDN URLs.
const GITHUB_FAMILY: &[&str] = &[
    "github.com",
    "www.github.com",
    "raw.githubusercontent.com",
    "objects.githubusercontent.com",
    "codeload.github.com",
    "cdn.jsdelivr.net",
];

/// Why a download URL or payload was refused before it is stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DownloadReject {
    /// Scheme is missing or not `https`.
    NotHttps,
    /// Host could not be read from the URL.
    MissingHost,
    /// Download host is not the repository host (or an allowed sibling).
    HostMismatch,
    /// The downloaded bytes' SHA-256 is not the one the listing publishes.
    HashMismatch {
        listed: FileDigest,
        downloaded: FileDigest,
    },
    /// Payload is empty or does not look like a ZIP/`.cs3`.
    NotZipArchive,
}

impl DownloadReject {
    /// The error for the download of `url`. A file that is not the listed one has a type of its
    /// own: only then is it worth reading the repository's list again.
    pub(crate) fn into_error(self, url: &str) -> RepoError {
        let url = url.to_owned();
        let reason = match self {
            Self::NotHttps => "download URL must use https",
            Self::MissingHost => "download URL has no host",
            Self::HostMismatch => "download host does not match the repository host",
            Self::HashMismatch { listed, downloaded } => {
                return RepoError::NotTheListedFile {
                    url,
                    listed,
                    downloaded,
                }
            }
            Self::NotZipArchive => "downloaded bytes are not a ZIP archive",
        };
        RepoError::Rejected {
            url,
            reason: reason.to_owned(),
        }
    }
}

/// Checks that `download_url` is HTTPS and hosted with `repository_url`.
pub(crate) fn check_download_url(
    download_url: &str,
    repository_url: &str,
) -> Result<(), DownloadReject> {
    let download_host = https_host(download_url)?;
    let repository_host = https_host(repository_url)?;
    if hosts_compatible(download_host, repository_host) {
        Ok(())
    } else {
        Err(DownloadReject::HostMismatch)
    }
}

/// Checks the published digest (when present) and ZIP magic before the file is renamed into
/// place; a size that differs from the listing is logged, never refused.
pub(crate) fn check_download_bytes(
    bytes: &[u8],
    listing: &PluginListing,
) -> Result<(), DownloadReject> {
    note_size_difference(bytes, listing);
    if let Some(published) = listing.file_hash.as_deref() {
        check_published_digest(bytes, listing, published)?;
    }
    if bytes.len() < ZIP_MAGIC.len() || !bytes.starts_with(ZIP_MAGIC) {
        return Err(DownloadReject::NotZipArchive);
    }
    Ok(())
}

fn note_size_difference(bytes: &[u8], listing: &PluginListing) {
    let Some(listed) = listing.file_size else {
        return;
    };
    let downloaded = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
    if listed != downloaded {
        tracing::warn!(
            plugin = %listing.internal_name,
            listed,
            downloaded,
            "the downloaded plugin's size differs from its listing; keeping it (the size is only a hint)"
        );
    }
}

fn check_published_digest(
    bytes: &[u8],
    listing: &PluginListing,
    published: &str,
) -> Result<(), DownloadReject> {
    match read_published_digest(published) {
        PublishedDigest::Sha256(listed) => {
            let downloaded = digest_of_bytes(bytes);
            if downloaded == listed {
                return Ok(());
            }
            Err(DownloadReject::HashMismatch { listed, downloaded })
        }
        PublishedDigest::UnknownAlgorithm(algorithm) => {
            tracing::warn!(plugin = %listing.internal_name, %algorithm, "the listing's file hash uses an algorithm the app does not check; skipping it");
            Ok(())
        }
        PublishedDigest::Unreadable => {
            tracing::warn!(plugin = %listing.internal_name, "the listing's file hash is not readable; skipping it");
            Ok(())
        }
    }
}

fn https_host(url: &str) -> Result<&str, DownloadReject> {
    let rest = url
        .strip_prefix("https://")
        .ok_or(DownloadReject::NotHttps)?;
    let authority = rest.split('/').next().unwrap_or("");
    let host = authority.split('@').next_back().unwrap_or("");
    let host = host.split(':').next().unwrap_or("").trim();
    if host.is_empty() {
        return Err(DownloadReject::MissingHost);
    }
    Ok(host)
}

fn hosts_compatible(download: &str, repository: &str) -> bool {
    let download = download.to_ascii_lowercase();
    let repository = repository.to_ascii_lowercase();
    if download == repository {
        return true;
    }
    if is_subdomain(&download, &repository) || is_subdomain(&repository, &download) {
        return true;
    }
    in_github_family(&download) && in_github_family(&repository)
}

fn is_subdomain(host: &str, parent: &str) -> bool {
    host.len() > parent.len() + 1
        && host.ends_with(parent)
        && host.as_bytes().get(host.len() - parent.len() - 1) == Some(&b'.')
}

fn in_github_family(host: &str) -> bool {
    GITHUB_FAMILY.contains(&host)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_download_url_accepts_same_https_host() {
        assert!(check_download_url(
            "https://cdn.example/Plugin.cs3",
            "https://cdn.example/repo.json"
        )
        .is_ok());
    }

    #[test]
    fn check_download_url_rejects_http() {
        assert_eq!(
            check_download_url("http://cdn.example/p.cs3", "https://cdn.example/r"),
            Err(DownloadReject::NotHttps)
        );
    }

    #[test]
    fn check_download_url_rejects_foreign_host() {
        assert_eq!(
            check_download_url(
                "https://evil.example/malware.cs3",
                "https://cdn.example/repo.json"
            ),
            Err(DownloadReject::HostMismatch)
        );
    }

    #[test]
    fn check_download_url_allows_github_family_hosts() {
        assert!(check_download_url(
            "https://raw.githubusercontent.com/org/repo/main/P.cs3",
            "https://raw.githubusercontent.com/org/repo/main/repo.json"
        )
        .is_ok());
        assert!(check_download_url(
            "https://cdn.jsdelivr.net/gh/org/repo/P.cs3",
            "https://raw.githubusercontent.com/org/repo/main/repo.json"
        )
        .is_ok());
    }

    #[test]
    fn check_download_url_allows_subdomain_of_repository_host() {
        assert!(check_download_url(
            "https://files.cdn.example/P.cs3",
            "https://cdn.example/repo.json"
        )
        .is_ok());
    }

    fn listing(size: Option<u64>, hash: Option<String>) -> PluginListing {
        PluginListing {
            internal_name: "ExamplePlugin".into(),
            file_size: size,
            file_hash: hash,
            ..PluginListing::default()
        }
    }

    #[test]
    fn check_download_bytes_size_mismatch_is_kept_and_warned() {
        let (checked, logged) =
            log_capture::captured(|| check_download_bytes(b"PK..", &listing(Some(99), None)));
        assert_eq!(checked, Ok(()));
        assert_eq!(logged.count(tracing::Level::WARN), 1);
        assert!(logged.text.contains("listed=99"), "{}", logged.text);
        assert!(logged.text.contains("downloaded=4"), "{}", logged.text);
    }

    #[test]
    fn check_download_bytes_matching_size_logs_nothing() {
        let (checked, logged) =
            log_capture::captured(|| check_download_bytes(b"PK..", &listing(Some(4), None)));
        assert_eq!(checked, Ok(()));
        assert!(
            logged.nothing_above(tracing::Level::INFO),
            "{}",
            logged.text
        );
    }

    #[test]
    fn check_download_bytes_matching_hash_passes() {
        let hash = format!("sha256:{}", digest_of_bytes(b"PK.."));
        assert_eq!(
            check_download_bytes(b"PK..", &listing(None, Some(hash))),
            Ok(())
        );
    }

    #[test]
    fn check_download_bytes_hash_mismatch_is_rejected() {
        let listed = FileDigest::from_bytes([0; 32]);
        assert_eq!(
            check_download_bytes(b"PK..", &listing(None, Some(listed.to_hex()))),
            Err(DownloadReject::HashMismatch {
                listed,
                downloaded: digest_of_bytes(b"PK.."),
            })
        );
    }

    #[test]
    fn check_download_bytes_unchecked_hash_is_skipped_with_a_warning() {
        for hash in ["md5:00ff", "not a hash"] {
            let (checked, logged) = log_capture::captured(|| {
                check_download_bytes(b"PK..", &listing(None, Some(hash.into())))
            });
            assert_eq!(checked, Ok(()), "{hash}");
            assert_eq!(logged.count(tracing::Level::WARN), 1, "{hash}");
        }
    }

    #[test]
    fn check_download_bytes_rejects_non_zip() {
        assert_eq!(
            check_download_bytes(b"MZ...", &listing(None, None)),
            Err(DownloadReject::NotZipArchive)
        );
        assert_eq!(
            check_download_bytes(b"", &listing(None, None)),
            Err(DownloadReject::NotZipArchive)
        );
    }

    #[test]
    fn check_download_bytes_accepts_zip_magic_without_published_size() {
        assert!(check_download_bytes(b"PK\x03\x04rest", &listing(None, None)).is_ok());
    }
}

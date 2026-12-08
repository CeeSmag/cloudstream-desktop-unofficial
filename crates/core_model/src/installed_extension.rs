use serde::{Deserialize, Serialize};

use crate::FileDigest;

/// An extension file the user installed.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledExtension {
    /// File name inside the extensions directory (unique key).
    pub file_name: String,
    /// Internal plugin name from the repository listing.
    pub internal_name: String,
    /// Repository the extension came from, if any.
    #[serde(default)]
    pub repository_url: Option<String>,
    /// Version number from the repository listing.
    #[serde(default)]
    pub version: i64,
    /// Whether the user trusts the extension to run with full library access.
    #[serde(default)]
    pub trusted: bool,
    /// Address of the extension's icon, when the repository listed one.
    #[serde(default)]
    pub icon_url: Option<String>,
    /// When the extension was first installed (milliseconds since Unix epoch). `0` means unknown
    /// (rows created before this field existed).
    #[serde(default)]
    pub installed_at_ms: i64,
    /// The content types its repository listing declared (`tvTypes`), as written. `None` means
    /// unknown (installed before they were recorded); the content policy is applied to these.
    #[serde(default)]
    pub declared_types: Option<Vec<String>>,
    /// The SHA-256 of the installed `.cs3` file, recorded when it was installed or updated. The
    /// file on disk must match it before the plugin runs. `None` means unknown (installed before
    /// digests were recorded); the first load records it.
    #[serde(default)]
    pub file_sha256: Option<FileDigest>,
}

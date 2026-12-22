use serde::{Deserialize, Serialize};

/// A home page category a provider offers.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MainPageEntry {
    /// Category title.
    pub name: String,
    /// Provider-specific payload passed back when requesting this category.
    #[serde(default)]
    pub data: String,
    /// Whether the category uses wide artwork.
    #[serde(default)]
    pub horizontal_images: bool,
}

/// Description of a provider registered by a loaded extension.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderInfo {
    /// Unique provider name, used to address it in later calls.
    pub name: String,
    /// Base URL of the site the provider scrapes.
    #[serde(default)]
    pub main_url: String,
    /// Language code of the provider's content.
    #[serde(default)]
    pub lang: String,
    /// Content types the provider supports.
    #[serde(default)]
    pub types: Vec<String>,
    /// Whether the provider has a home page.
    #[serde(default)]
    pub has_main_page: bool,
    /// Home page categories.
    #[serde(default)]
    pub main_page: Vec<MainPageEntry>,
    /// Whether the provider's plugin declares custom settings (`Plugin.openSettings != null`).
    #[serde(default)]
    pub has_settings: bool,
    /// Whether the site wants its home page rows asked for one after the other.
    #[serde(default)]
    pub sequential_main_page: bool,
    /// Milliseconds to wait between those rows.
    #[serde(default)]
    pub sequential_main_page_delay: i64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deserialize_provider_info_reads_main_page_entries() {
        let json = r#"{"name":"Sample Archive","mainUrl":"https://archive.org","lang":"en",
            "types":["Others"],"hasMainPage":true,
            "mainPage":[{"name":"","data":"","horizontalImages":false}]}"#;
        let info: ProviderInfo = serde_json::from_str(json).expect("valid provider JSON");
        assert_eq!(info.name, "Sample Archive");
        assert!(info.has_main_page);
        assert_eq!(info.main_page.len(), 1);
        assert!(!info.has_settings);

        let with_settings = r#"{"name":"SampleCine","hasMainPage":true,"hasSettings":true}"#;
        let info: ProviderInfo = serde_json::from_str(with_settings).expect("valid JSON");
        assert!(info.has_settings);
        assert!(!info.sequential_main_page);

        let sequential = r#"{"name":"SampleCine","sequentialMainPage":true,
            "sequentialMainPageDelay":250}"#;
        let info: ProviderInfo = serde_json::from_str(sequential).expect("valid JSON");
        assert!(info.sequential_main_page);
        assert_eq!(info.sequential_main_page_delay, 250);
    }
}

//! Pure data types shared across the app. No I/O.
#![forbid(unsafe_code)]

mod bookmark;
mod cast_member;
mod discovered_repository;
mod dub_status;
mod episode_info;
mod episode_list;
mod file_digest;
mod home_page;
mod installed_extension;
mod lenient;
mod link_search;
mod load_details;
mod playable_link;
mod plugin_listing;
mod plugin_page;
mod plugin_setting;
mod plugin_settings_ui;
mod provider_info;
mod redact_url;
mod repository_entry;
mod resume_pointer;
mod score;
mod search_result;
mod stable_key;
mod stream_user_agent;
mod title_extras;
mod watch_progress;

pub use bookmark::Bookmark;
pub use cast_member::CastMember;
pub use discovered_repository::DiscoveredRepository;
pub use dub_status::DubStatus;
pub use episode_info::EpisodeInfo;
pub use file_digest::{FileDigest, InvalidFileDigest, FILE_DIGEST_BYTES};
pub use home_page::{HomePage, HomePageSection};
pub use installed_extension::InstalledExtension;
pub use link_search::{LinkSearchCursor, LinkSearchUpdate};
pub use load_details::LoadDetails;
pub use playable_link::{AudioTrackFile, PlayableLink, PlayableLinks, SubtitleTrack};
pub use plugin_listing::PluginListing;
pub use plugin_page::{PageAction, PageCommand, PageCookie, PageEvent, PageSettings, PageView};
pub use plugin_setting::{PluginSetting, PluginSettingChange, PluginSettingKind};
pub use plugin_settings_ui::{
    SettingsUiFrame, SettingsUiInput, SettingsUiKeyModifiers, SettingsUiMode, SettingsUiOpenSpec,
    SettingsUiScreen, SettingsUiUpdate,
};
pub use provider_info::{MainPageEntry, ProviderInfo};
pub use redact_url::{redact_url, redact_urls_in_text};
pub use repository_entry::RepositoryEntry;
pub use resume_pointer::ResumePointer;
pub use score::Score;
pub use search_result::{SearchPage, SearchResult};
pub use stable_key::stable_key;
pub use stream_user_agent::{DEFAULT_STREAM_USER_AGENT, FALLBACK_STREAM_USER_AGENT};
pub use title_extras::{NextAiring, SeasonName, ShowStatus, Trailer};
pub use watch_progress::WatchProgress;

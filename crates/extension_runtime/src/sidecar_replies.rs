//! The Rust type each sidecar method's reply is read into.
//!
//! [`RpcProviderGateway`](crate::RpcProviderGateway) names these aliases when it decodes a reply,
//! so the compiler keeps them equal to what the app really reads. Tools use [`check_reply`] to
//! learn whether the app could read a reply a plugin produced (`tools/extension_recorder`, through
//! `app_services`' `plugin-reply-check` command).

use core_model::{
    DiscoveredRepository, DubStatus, HomePage, LinkSearchUpdate, LoadDetails, PlayableLinks,
    ProviderInfo, SearchPage,
};
use serde::de::DeserializeOwned;
use serde_json::{json, Value};

/// Reply of `load_extension`.
pub(crate) type LoadExtensionReply = Vec<ProviderInfo>;
/// Reply of `main_page`.
pub(crate) type MainPageReply = Option<HomePage>;
/// Reply of `search`.
pub(crate) type SearchReply = SearchPage;
/// Reply of `load`.
pub(crate) type LoadReply = Option<LoadDetails>;
/// Reply of `load_links` and `extract`.
pub(crate) type LinksReply = PlayableLinks;
/// Reply of `start_link_search`: the search id.
pub(crate) type StartLinkSearchReply = String;
/// Reply of `poll_link_search`.
pub(crate) type PollLinkSearchReply = LinkSearchUpdate;
/// Reply of `take_added_repositories`.
pub(crate) type AddedRepositoriesReply = Vec<DiscoveredRepository>;

/// Reads `reply` as the app reads the reply of `method`, and sums up what it holds.
///
/// `Err` carries the reason the app would give (`GatewayError::Decode`), or says the method is
/// unknown.
pub fn check_reply(method: &str, reply: Value) -> Result<Value, String> {
    match method {
        "load_extension" => read::<LoadExtensionReply>(reply).map(|providers| {
            let main_pages: usize = providers.iter().map(|p| p.main_page.len()).sum();
            json!({ "providers": providers.len(), "mainPageEntries": main_pages })
        }),
        "main_page" => read::<MainPageReply>(reply).map(|page| {
            let rows = page.as_ref().map_or(0, |page| page.items.len());
            let items = page.map_or(0, |page| page.items.iter().map(|row| row.list.len()).sum());
            json!({ "rows": rows, "items": items })
        }),
        "search" => read::<SearchReply>(reply).map(|page| json!({ "items": page.items.len() })),
        "load" => read::<LoadReply>(reply).map(|details| match details {
            Some(details) => json!({
                "found": true, "episodes": details.episodes.len(), "playData": play_data(&details),
            }),
            None => json!({ "found": false, "episodes": 0 }),
        }),
        "load_links" | "extract" => read::<LinksReply>(reply)
            .map(|links| json!({ "links": links.links.len(), "subtitles": links.subtitles.len() })),
        "start_link_search" => read::<StartLinkSearchReply>(reply).map(|_| json!({})),
        "poll_link_search" => read::<PollLinkSearchReply>(reply).map(|update| {
            json!({
                "links": update.links.len(), "subtitles": update.subtitles.len(),
                "done": update.done, "success": update.success,
            })
        }),
        "take_added_repositories" => read::<AddedRepositoriesReply>(reply)
            .map(|found| json!({ "repositories": found.len() })),
        other => Err(format!("unknown method {other}")),
    }
}

/// What the app hands to the link search when the viewer plays this title: the first episode of
/// a series, else the film's `dataUrl`, else the title's own address (as the details page does).
/// What the title page opens on: the first episode of the group the app prefers by default
/// (Sub, `app_services::dub_setting`), else the first episode, else the film's own data.
fn play_data(details: &LoadDetails) -> String {
    let preferred = details
        .episodes
        .iter()
        .find(|episode| episode.dub == DubStatus::Subbed);
    match preferred.or_else(|| details.episodes.first()) {
        Some(episode) => episode.data.clone(),
        None => details
            .data_url
            .clone()
            .unwrap_or_else(|| details.url.clone()),
    }
}

fn read<R: DeserializeOwned>(reply: Value) -> Result<R, String> {
    serde_json::from_value(reply).map_err(|error| error.to_string())
}

#[cfg(test)]
#[path = "sidecar_replies_tests.rs"]
mod tests;

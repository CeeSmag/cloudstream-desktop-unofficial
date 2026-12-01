//! Watching a live channel in one action (`docs/LIVE_TV.md`): no title page in between. The
//! plugin's answer for the channel gives its stream data, then the usual open starts with the
//! item marked live (first working source, no saved progress).

use app_services::{PlaybackItem, PlaybackKind};
use core_model::{redact_url, SearchResult};

use crate::background_work::spawn_work;
use crate::request_tickets::RequestKind;
use crate::text_sanitize::clean_display_text;
use crate::ui_events::{LiveEvent, UiEvent};
use crate::LiveGuide;
use slint::ComponentHandle;

use super::bridge_context::BridgeContext;
use super::stream_opening::begin_open;

/// A channel whose stream data is known, ready for [`begin_open`].
#[derive(Debug, Clone)]
pub(crate) struct ChannelToOpen {
    pub(crate) item: PlaybackItem,
    pub(crate) data: String,
    pub(crate) title: String,
}

/// Starts watching `channel`: reads its stream data on a worker, then opens it. A newer channel
/// (a second Watch, a zap) makes this one's answer stale.
pub(crate) fn play_channel(ctx: &BridgeContext, channel: &SearchResult, shown_title: &str) {
    let ticket = ctx.issue_ticket(RequestKind::ChannelOpen);
    tracing::debug!(provider = %channel.api_name, channel = %redact_url(&channel.url), "watch channel");
    if let Some(ui) = ctx.window() {
        ui.global::<LiveGuide>()
            .set_playing_url(channel.url.clone().into());
        if !ui.get_player_open() {
            ui.set_notice(format!("Opening {shown_title}…").into());
        }
    }
    let services = ctx.owned_services();
    let sender = ctx.sender();
    let channel = channel.clone();
    let title = shown_title.to_owned();
    spawn_work("channel-open", move || {
        let event = match services.catalog.details(&channel.api_name, &channel.url) {
            Ok(details) => {
                let data = details.data_url.unwrap_or_else(|| channel.url.clone());
                LiveEvent::ReadyToOpen(Box::new(ChannelToOpen {
                    item: live_item(&channel),
                    data,
                    title,
                }))
            }
            Err(error) => {
                tracing::warn!(provider = %channel.api_name, %error, "a channel could not be opened");
                LiveEvent::OpenFailed(format!("The channel could not be opened: {error}"))
            }
        };
        sender.send(UiEvent::Live(ticket, event));
    });
}

/// Opens a channel whose stream data arrived.
pub(crate) fn open_resolved_channel(ctx: &BridgeContext, channel: ChannelToOpen) {
    begin_open(ctx, channel.item, channel.data, &channel.title);
}

/// What the player and the history know about a channel: live, so nothing is saved.
fn live_item(channel: &SearchResult) -> PlaybackItem {
    PlaybackItem {
        provider: channel.api_name.clone(),
        media_key: channel.url.clone(),
        title: clean_display_text(&channel.name),
        detail_url: channel.url.clone(),
        poster_url: channel.poster_url.clone(),
        season: None,
        episode: None,
        next_episode: None,
        kind: PlaybackKind::LiveChannel,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_item_is_marked_live_and_keyed_by_the_channel() {
        let channel = SearchResult {
            name: "Channel 7".into(),
            url: "https://live.example/#seven".into(),
            api_name: "SampleLive".into(),
            ..SearchResult::default()
        };
        let item = live_item(&channel);
        assert!(item.kind.is_live());
        assert_eq!(item.provider, "SampleLive");
        assert_eq!(item.media_key, "https://live.example/#seven");
        assert_eq!(item.next_episode, None);
    }
}

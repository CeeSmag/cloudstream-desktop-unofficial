//! The Guide list Home of a live-channel provider (`docs/LIVE_TV.md`): fills the `LiveGuide`
//! global from the provider's Home rows and the favourites, follows the chosen group and channel,
//! and reads the channel's description a moment after it is chosen.

use std::time::Duration;

use core_model::SearchResult;
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::background_work::spawn_work;
use crate::live_guide_focus::GuideFocus;
use crate::live_guide_model::{
    clamped_index, favourite_results, guide_groups, number_label, GuideChannel, GuideGroup,
    EMPTY_GROUP_TEXT, NO_FAVOURITES_TEXT,
};
use crate::posters::poster_from_search;
use crate::request_tickets::RequestKind;
use crate::ui_events::{LiveEvent, PosterKind, UiEvent};
use crate::{CloudStream, LiveGuide, PosterItem};

use super::bridge_context::BridgeContext;
use super::poster_hydrate::{hydrate_poster_images, release_poster_images};

/// How long a channel must stay chosen before its description is read (arrow keys held down
/// would otherwise ask the plugin for every channel they pass).
const CHANNEL_INFO_DELAY: Duration = Duration::from_millis(300);

/// The guide between callbacks: whose it is, where the focus is, and its groups.
#[derive(Debug, Default)]
pub(crate) struct LiveGuideState {
    pub(crate) provider: String,
    pub(crate) focus: GuideFocus,
    pub(crate) groups: Vec<GuideGroup>,
    /// Counts channel up / down presses in the player; only the last one opens its channel.
    pub(crate) zap_press: u64,
}

/// Shows `provider`'s guide from the Home rows just loaded. The place the viewer had is kept
/// when the provider is the same (coming back from the player), else it starts on the first
/// country with channels.
pub(crate) fn show_guide(ctx: &BridgeContext, ui: &CloudStream, provider: &str) {
    let groups = build_groups(ctx, provider);
    {
        let mut session = ctx.session.borrow_mut();
        let state = &mut session.live_guide;
        if state.provider != provider {
            state.focus = GuideFocus {
                group: first_filled_group(&groups),
                ..GuideFocus::default()
            };
            state.provider = provider.to_owned();
        }
        state.groups = groups;
        keep_focus_inside(state);
    }
    let titles: Vec<slint::SharedString> = ctx
        .session
        .borrow()
        .live_guide
        .groups
        .iter()
        .map(|group| group.title.clone().into())
        .collect();
    ui.global::<LiveGuide>()
        .set_groups(ModelRc::new(VecModel::from(titles)));
    show_group(ctx, ui);
}

/// Leaves the guide (another provider's shelves are shown): its pictures may go.
pub(crate) fn clear_guide(ctx: &BridgeContext, ui: &CloudStream) {
    ui.global::<LiveGuide>()
        .set_channels(ModelRc::new(VecModel::from(Vec::<PosterItem>::new())));
    release_poster_images(ctx, PosterKind::Channel);
}

fn build_groups(ctx: &BridgeContext, provider: &str) -> Vec<GuideGroup> {
    let rows: Vec<(String, Vec<SearchResult>)> = ctx
        .session
        .borrow()
        .home_shelves
        .iter()
        .map(|shelf| (shelf.title.clone(), shelf.items.clone()))
        .collect();
    let bookmarks = ctx.services.library.bookmarks().unwrap_or_else(|error| {
        tracing::warn!(%error, "could not read the favourite channels");
        Vec::new()
    });
    guide_groups(&rows, &favourite_results(&bookmarks, provider))
}

fn first_filled_group(groups: &[GuideGroup]) -> usize {
    groups
        .iter()
        .position(|group| !group.channels.is_empty())
        .unwrap_or(0)
}

fn keep_focus_inside(state: &mut LiveGuideState) {
    state.focus.group = clamped_index(state.groups.len(), state.focus.group);
    let channels = state
        .groups
        .get(state.focus.group)
        .map_or(0, |group| group.channels.len());
    state.focus.channel = clamped_index(channels, state.focus.channel);
}

/// Shows the chosen group's channels and then the chosen channel.
fn show_group(ctx: &BridgeContext, ui: &CloudStream) {
    let (rows, is_favourites) = {
        let session = ctx.session.borrow();
        let state = &session.live_guide;
        let rows: Vec<PosterItem> = state
            .groups
            .get(state.focus.group)
            .map(|group| group.channels.iter().map(channel_row).collect())
            .unwrap_or_default();
        (rows, state.focus.group == 0)
    };
    let guide = ui.global::<LiveGuide>();
    guide.set_empty_text(
        if is_favourites {
            NO_FAVOURITES_TEXT
        } else {
            EMPTY_GROUP_TEXT
        }
        .into(),
    );
    guide.set_channels(ModelRc::new(VecModel::from(rows)));
    hydrate_poster_images(ctx, PosterKind::Channel);
    show_channel(ctx, ui);
}

/// One row of the channel list: the poster tile, with the channel number as its subtitle.
fn channel_row(channel: &GuideChannel) -> PosterItem {
    PosterItem {
        subtitle: number_label(channel.number).into(),
        ..poster_from_search(&channel.result)
    }
}

/// Shows where the focus is, fills the panel and asks for the channel's description.
pub(crate) fn show_channel(ctx: &BridgeContext, ui: &CloudStream) {
    show_focus(ctx, ui);
    let (group_title, channel) = {
        let session = ctx.session.borrow();
        let state = &session.live_guide;
        let group = state.groups.get(state.focus.group);
        (
            group.map(|group| group.title.clone()).unwrap_or_default(),
            group.and_then(|group| group.channels.get(state.focus.channel).cloned()),
        )
    };
    let guide = ui.global::<LiveGuide>();
    guide.set_panel_group(group_title.into());
    guide.set_panel_plot("".into());
    guide.set_panel_favourite(
        channel
            .as_ref()
            .is_some_and(|c| is_favourite(ctx, &c.result)),
    );
    guide.set_panel_loading(channel.is_some());
    if let Some(channel) = channel {
        load_channel_info_later(ctx, channel.result);
    }
}

/// Copies the focus to the window.
pub(crate) fn show_focus(ctx: &BridgeContext, ui: &CloudStream) {
    let focus = ctx.session.borrow().live_guide.focus;
    let guide = ui.global::<LiveGuide>();
    guide.set_group_index(i32::try_from(focus.group).unwrap_or(0));
    guide.set_channel_index(i32::try_from(focus.channel).unwrap_or(0));
    guide.set_focus_column(focus.column.index());
    guide.set_panel_button(focus.button.index());
}

fn is_favourite(ctx: &BridgeContext, channel: &SearchResult) -> bool {
    ctx.services
        .library
        .is_bookmarked(&channel.api_name, &channel.url)
        .unwrap_or(false)
}

fn load_channel_info_later(ctx: &BridgeContext, channel: SearchResult) {
    let ticket = ctx.issue_ticket(RequestKind::ChannelInfo);
    let c = ctx.clone();
    slint::Timer::single_shot(CHANNEL_INFO_DELAY, move || {
        if !c.session.borrow().tickets.is_current(ticket) {
            return; // another channel was chosen meanwhile
        }
        let services = c.owned_services();
        let sender = c.sender();
        spawn_work("channel-info", move || {
            let info = services
                .catalog
                .details(&channel.api_name, &channel.url)
                .map(|details| details.plot.unwrap_or_default())
                .map_err(|error| error.to_string());
            sender.send(UiEvent::Live(ticket, LiveEvent::Description(info)));
        });
    });
}

/// The chosen channel's description arrived.
pub(crate) fn show_channel_info(ui: &CloudStream, info: Result<String, String>) {
    let guide = ui.global::<LiveGuide>();
    guide.set_panel_loading(false);
    let text = info.unwrap_or_else(|error| {
        tracing::debug!(%error, "no description for the chosen channel");
        String::new()
    });
    guide.set_panel_plot(crate::text_sanitize::clean_display_text(&text).into());
}

/// The chosen channel, if the group has any.
pub(crate) fn chosen_channel(ctx: &BridgeContext) -> Option<GuideChannel> {
    let session = ctx.session.borrow();
    let state = &session.live_guide;
    state
        .groups
        .get(state.focus.group)?
        .channels
        .get(state.focus.channel)
        .cloned()
}

/// Shows the chosen group from scratch (a click, a key, or a favourite added or removed).
pub(crate) fn refresh_group(ctx: &BridgeContext, ui: &CloudStream) {
    show_group(ctx, ui);
}

/// Rebuilds the favourites group after a change, keeping the focus where it was.
pub(crate) fn rebuild_favourites(ctx: &BridgeContext, ui: &CloudStream) {
    let provider = ctx.session.borrow().live_guide.provider.clone();
    let groups = build_groups(ctx, &provider);
    let mut session = ctx.session.borrow_mut();
    session.live_guide.groups = groups;
    keep_focus_inside(&mut session.live_guide);
    let on_favourites = session.live_guide.focus.group == 0;
    drop(session);
    if on_favourites {
        show_group(ctx, ui);
    } else {
        show_channel(ctx, ui);
    }
}

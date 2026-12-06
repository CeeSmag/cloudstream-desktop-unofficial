//! The Guide list Home of a live-channel provider (`docs/LIVE_TV.md`): fills the `LiveGuide`
//! global from the provider's Home rows and the favourites, follows the chosen group and channel,
//! searches every group, and reads the channel's description a moment after it is chosen.

use std::time::Duration;

use core_model::SearchResult;
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::background_work::spawn_work;
use crate::live_guide_focus::{GuideColumn, GuideFocus};
use crate::live_guide_model::{
    clamped_index, favourite_results, guide_groups, no_match_text, number_label, search_channels,
    search_title, GuideChannel, GuideGroup, EMPTY_GROUP_TEXT, NO_FAVOURITES_TEXT,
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

/// The guide between callbacks: whose it is, where the focus is, its groups and the search.
#[derive(Debug, Default)]
pub(crate) struct LiveGuideState {
    pub(crate) provider: String,
    pub(crate) focus: GuideFocus,
    pub(crate) groups: Vec<GuideGroup>,
    /// What the viewer typed in the search box; empty when not searching.
    pub(crate) search: String,
    /// The channels of every group the search found, in guide order.
    pub(crate) found: Vec<GuideChannel>,
    /// Counts channel up / down presses in the player; only the last one opens its channel.
    pub(crate) zap_press: u64,
}

impl LiveGuideState {
    /// True while the channel list shows search results instead of a group.
    pub(crate) fn is_searching(&self) -> bool {
        !self.search.trim().is_empty()
    }

    /// The channels the list shows: the search results, or the chosen group's channels.
    pub(crate) fn shown_channels(&self) -> &[GuideChannel] {
        if self.is_searching() {
            return &self.found;
        }
        self.groups
            .get(self.focus.group)
            .map_or(&[], |group| group.channels.as_slice())
    }

    fn list_title(&self) -> String {
        if self.is_searching() {
            return search_title(&self.search);
        }
        self.groups
            .get(self.focus.group)
            .map(|group| group.title.clone())
            .unwrap_or_default()
    }

    fn empty_text(&self) -> String {
        if self.is_searching() {
            no_match_text(&self.search)
        } else if self.focus.group == 0 {
            NO_FAVOURITES_TEXT.to_owned()
        } else {
            EMPTY_GROUP_TEXT.to_owned()
        }
    }

    /// Rebuilds the search results from the current groups.
    fn refresh_found(&mut self) {
        self.found = search_channels(&self.groups, &self.search);
    }
}

/// Shows `provider`'s guide from the Home rows just loaded. The place the viewer had is kept
/// when the provider is the same (coming back from the player), else it starts on the first
/// country with channels.
pub(crate) fn show_guide(ctx: &BridgeContext, ui: &CloudStream, provider: &str) {
    populate_guide_data(ctx, ui, provider);
    hydrate_poster_images(ctx, PosterKind::Channel);
    show_channel(ctx, ui);
}

/// Populates `LiveGuide` groups and channel rows into RAM without hydrating channel logos or
/// scheduling channel-description fetches (used for data-only Layer 2 preloading).
pub(crate) fn populate_guide_data(ctx: &BridgeContext, ui: &CloudStream, provider: &str) {
    let groups = build_groups(ctx, provider);
    let (titles, rows, title, empty) = {
        let mut session = ctx.session.borrow_mut();
        let state = &mut session.live_guide;
        if state.provider != provider {
            state.focus = GuideFocus {
                group: first_filled_group(&groups),
                ..GuideFocus::default()
            };
            state.provider = provider.to_owned();
            state.search.clear();
            ui.global::<LiveGuide>().set_search_text("".into());
        }
        state.groups = groups;
        state.refresh_found();
        keep_focus_inside(state);
        let titles: Vec<slint::SharedString> = state
            .groups
            .iter()
            .map(|group| group.title.clone().into())
            .collect();
        let rows: Vec<PosterItem> = state.shown_channels().iter().map(channel_row).collect();
        (titles, rows, state.list_title(), state.empty_text())
    };
    let guide = ui.global::<LiveGuide>();
    guide.set_groups(ModelRc::new(VecModel::from(titles)));
    guide.set_empty_text(empty.into());
    guide.set_list_title(title.into());
    guide.set_channels(ModelRc::new(VecModel::from(rows)));
}

/// Leaves the guide (another provider's shelves are shown): its pictures may go.
pub(crate) fn clear_guide(ctx: &BridgeContext, ui: &CloudStream) {
    ui.global::<LiveGuide>()
        .set_channels(ModelRc::new(VecModel::from(Vec::<PosterItem>::new())));
    release_poster_images(ctx, PosterKind::Channel);
}

/// Drops LiveGuide RAM vectors and Slint models when Layer 2 Home is suspended to `page_cache`.
pub(crate) fn clear_guide_state(ctx: &BridgeContext, ui: &CloudStream) {
    {
        let mut session = ctx.session.borrow_mut();
        session.live_guide.groups = Vec::new();
        session.live_guide.found = Vec::new();
    }
    let guide = ui.global::<LiveGuide>();
    guide.set_groups(ModelRc::default());
    guide.set_channels(ModelRc::default());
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
    let channels = state.shown_channels().len();
    state.focus.channel = clamped_index(channels, state.focus.channel);
}

/// Shows the channels of the chosen group (or the search results) and then the chosen channel.
fn show_group(ctx: &BridgeContext, ui: &CloudStream) {
    let (rows, title, empty) = {
        let session = ctx.session.borrow();
        let state = &session.live_guide;
        let rows: Vec<PosterItem> = state.shown_channels().iter().map(channel_row).collect();
        (rows, state.list_title(), state.empty_text())
    };
    let guide = ui.global::<LiveGuide>();
    guide.set_empty_text(empty.into());
    guide.set_list_title(title.into());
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
    let channel = chosen_channel(ctx);
    let guide = ui.global::<LiveGuide>();
    let group = channel
        .as_ref()
        .map(|c| c.group.clone())
        .unwrap_or_default();
    guide.set_panel_group(group.into());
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
    let (focus, searching) = {
        let session = ctx.session.borrow();
        (session.live_guide.focus, session.live_guide.is_searching())
    };
    let guide = ui.global::<LiveGuide>();
    // While searching no group is chosen: the results come from all of them.
    let group = if searching {
        -1
    } else {
        i32::try_from(focus.group).unwrap_or(0)
    };
    guide.set_group_index(group);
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

/// The chosen channel, if the list shows any.
pub(crate) fn chosen_channel(ctx: &BridgeContext) -> Option<GuideChannel> {
    let session = ctx.session.borrow();
    let state = &session.live_guide;
    state.shown_channels().get(state.focus.channel).cloned()
}

/// The viewer typed in the search box: the list shows every group's matches (or the chosen group
/// again once the box is empty).
pub(crate) fn search_guide(ctx: &BridgeContext, ui: &CloudStream, query: &str) {
    {
        let mut session = ctx.session.borrow_mut();
        let state = &mut session.live_guide;
        state.search = query.to_owned();
        state.refresh_found();
        state.focus.channel = 0;
        state.focus.column = GuideColumn::Search;
    }
    tracing::debug!(
        found = ctx.session.borrow().live_guide.found.len(),
        "guide search"
    );
    show_group(ctx, ui);
}

/// Empties the search box (a group was chosen).
pub(crate) fn clear_search(ctx: &BridgeContext, ui: &CloudStream) {
    let mut session = ctx.session.borrow_mut();
    session.live_guide.search.clear();
    session.live_guide.found.clear();
    ui.global::<LiveGuide>().set_search_text("".into());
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
    session.live_guide.refresh_found();
    keep_focus_inside(&mut session.live_guide);
    let state = &session.live_guide;
    let on_favourites = state.focus.group == 0 && !state.is_searching();
    drop(session);
    if on_favourites {
        show_group(ctx, ui);
    } else {
        show_channel(ctx, ui);
    }
}

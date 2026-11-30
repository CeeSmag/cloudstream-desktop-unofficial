//! The Guide list's clicks and keys (`docs/LIVE_TV.md`): choosing a group or a channel, Watch,
//! and favourites.

use core_model::Bookmark;
use slint::ComponentHandle;

use crate::live_guide_focus::{press, GuideAction, GuideColumn, GuideKey, GuideSizes};
use crate::{CloudStream, LiveGuide};

use super::bridge_context::BridgeContext;
use super::catalog_events::show_library;
use super::channel_playback::play_channel;
use super::live_guide::{
    chosen_channel, rebuild_favourites, refresh_group, show_channel, show_focus,
};

/// What a key did on the guide.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GuideKeyOutcome {
    /// The guide used it.
    Handled,
    /// Up from the top of a list: the focus goes to the top bar.
    LeaveUp,
    /// Not a guide key (Back, Delete): the usual handling applies.
    NotMine,
}

pub(crate) fn wire_live_guide(ctx: &BridgeContext, ui: &CloudStream) {
    let guide = ui.global::<LiveGuide>();
    let c = ctx.clone();
    guide.on_select_group(move |index| pick_group(&c, index));
    let c = ctx.clone();
    guide.on_select_channel(move |index| pick_channel(&c, index));
    let c = ctx.clone();
    guide.on_watch(move || watch_chosen(&c));
    let c = ctx.clone();
    guide.on_toggle_favourite(move || toggle_favourite(&c));
}

/// A remote key on the guide.
pub(crate) fn handle_guide_key(
    ctx: &BridgeContext,
    ui: &CloudStream,
    key: &str,
) -> GuideKeyOutcome {
    let Some(key) = GuideKey::from_name(key) else {
        return GuideKeyOutcome::NotMine;
    };
    let (focus, sizes) = {
        let session = ctx.session.borrow();
        let state = &session.live_guide;
        let channels = state
            .groups
            .get(state.focus.group)
            .map_or(0, |group| group.channels.len());
        let sizes = GuideSizes {
            groups: state.groups.len(),
            channels,
        };
        (state.focus, sizes)
    };
    let (next, action) = press(focus, key, sizes);
    ctx.session.borrow_mut().live_guide.focus = next;
    match action {
        GuideAction::Moved => show_focus(ctx, ui),
        GuideAction::GroupChanged => refresh_group(ctx, ui),
        GuideAction::ChannelChanged => show_channel(ctx, ui),
        GuideAction::Watch => watch_chosen(ctx),
        GuideAction::ToggleFavourite => toggle_favourite(ctx),
        GuideAction::LeaveUp => return GuideKeyOutcome::LeaveUp,
    }
    GuideKeyOutcome::Handled
}

fn pick_group(ctx: &BridgeContext, index: i32) {
    let Some(ui) = ctx.window() else {
        return;
    };
    {
        let mut session = ctx.session.borrow_mut();
        let focus = &mut session.live_guide.focus;
        focus.group = usize::try_from(index).unwrap_or(0);
        focus.channel = 0;
        focus.column = GuideColumn::Groups;
    }
    refresh_group(ctx, &ui);
}

fn pick_channel(ctx: &BridgeContext, index: i32) {
    let Some(ui) = ctx.window() else {
        return;
    };
    {
        let mut session = ctx.session.borrow_mut();
        let focus = &mut session.live_guide.focus;
        focus.channel = usize::try_from(index).unwrap_or(0);
        focus.column = GuideColumn::Channels;
    }
    show_channel(ctx, &ui);
}

fn watch_chosen(ctx: &BridgeContext) {
    if let Some(channel) = chosen_channel(ctx) {
        play_channel(ctx, &channel.result, &channel.result.name);
    }
}

fn toggle_favourite(ctx: &BridgeContext) {
    let (Some(ui), Some(channel)) = (ctx.window(), chosen_channel(ctx)) else {
        return;
    };
    let channel = channel.result;
    let library = &ctx.services.library;
    let was_favourite = library
        .is_bookmarked(&channel.api_name, &channel.url)
        .unwrap_or(false);
    let result = if was_favourite {
        library.remove_bookmark(&channel.api_name, &channel.url)
    } else {
        library.add_bookmark(&Bookmark {
            provider: channel.api_name.clone(),
            url: channel.url.clone(),
            name: channel.name.clone(),
            poster_url: channel.poster_url.clone(),
            media_type: channel.media_type.clone(),
            added_at_ms: ctx.services.clock.now_ms(),
        })
    };
    if let Err(error) = result {
        tracing::warn!(%error, "the favourite channels could not be changed");
        ui.set_notice("Could not change the favourite channels".into());
        return;
    }
    tracing::debug!(provider = %channel.api_name, favourite = !was_favourite, "favourite channel");
    rebuild_favourites(ctx, &ui);
    show_library(ctx, &ui);
}

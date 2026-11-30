//! Channel up / down in the player (`docs/LIVE_TV.md`): PageUp / PageDown move to the next or
//! previous channel of the guide's chosen group. The new channel's name shows at once; the
//! channel opens once the presses settle, so a quick burst opens only the last one.

use std::time::Duration;

use crate::live_guide_model::{number_label, wrapped_index};
use crate::CloudStream;

use super::bridge_context::BridgeContext;
use super::channel_playback::play_channel;
use super::live_guide::{chosen_channel, show_focus};
use super::player_feedback::show_feedback;

/// How long the presses must pause before the channel opens.
const ZAP_SETTLE: Duration = Duration::from_millis(250);

pub(crate) fn wire_zapping(ctx: &BridgeContext, ui: &CloudStream) {
    let c = ctx.clone();
    ui.on_zap_channel(move |delta| zap(&c, delta));
}

/// Moves `delta` channels from the one playing (or chosen), shows it, and opens it once the
/// presses settle.
fn zap(ctx: &BridgeContext, delta: i32) {
    let Some(ui) = ctx.window() else {
        return;
    };
    let Some(press) = step_channel(ctx, delta) else {
        return;
    };
    tracing::debug!(delta, "zap channel");
    if let Some(channel) = chosen_channel(ctx) {
        let label = number_label(channel.number);
        let text = if label.is_empty() {
            channel.result.name.clone()
        } else {
            format!("{label} · {}", channel.result.name)
        };
        show_feedback(&ui, "channel", text, None);
    }
    show_focus(ctx, &ui);
    let c = ctx.clone();
    slint::Timer::single_shot(ZAP_SETTLE, move || {
        if c.session.borrow().live_guide.zap_press != press {
            return; // a newer press will open its own channel
        }
        if let Some(channel) = chosen_channel(&c) {
            play_channel(&c, &channel.result, &channel.result.name);
        }
    });
}

/// Moves the guide's chosen channel `delta` places (wrapping) in the list it shows (a group, or
/// the search results), and counts the press; `None` when the list is empty. The chosen channel is the playing one (Watch and the channel list
/// choose before they play), or the target of the presses still settling.
fn step_channel(ctx: &BridgeContext, delta: i32) -> Option<u64> {
    let mut session = ctx.session.borrow_mut();
    let state = &mut session.live_guide;
    let count = state.shown_channels().len();
    let next = wrapped_index(count, state.focus.channel, delta)?;
    state.focus.channel = next;
    state.zap_press = state.zap_press.wrapping_add(1);
    Some(state.zap_press)
}

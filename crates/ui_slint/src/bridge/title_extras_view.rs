//! The provider's extras on the open title page: next airing, "Coming soon…", the logo and the
//! recommended titles (Slint global `TitlePageExtras`).

use slint::{ComponentHandle, Model};

use crate::posters::posters_from_search;
use crate::title_facts::next_airing_text;
use crate::ui_events::TitleExtras;
use crate::{CloudStream, TitlePageExtras};

use super::bridge_context::BridgeContext;
use super::details_loading::load_details;
use super::home_callbacks::row;
use super::trailer_playback::look_for_trailers;

pub(crate) fn wire_title_extras(ctx: &BridgeContext, ui: &CloudStream) {
    let c = ctx.clone();
    ui.global::<TitlePageExtras>()
        .on_open_recommendation(move |index| open_recommendation(&c, row(index)));
}

/// Shows the extras of the page that was just loaded (`Session::details`).
///
/// Recommendations artwork hydration is viewport-gated by `details_viewport_hydration`.
pub(crate) fn show_title_extras(ctx: &BridgeContext, ui: &CloudStream) {
    let extras = ctx.session.borrow().details.extras.clone();
    show_extras(ctx, ui, &extras);
}

fn show_extras(ctx: &BridgeContext, ui: &CloudStream, extras: &TitleExtras) {
    let global = ui.global::<TitlePageExtras>();
    let now_secs = ctx.services.clock.now_ms() / 1_000;
    let (what, when) = extras
        .next_airing
        .and_then(|airing| next_airing_text(&airing, now_secs))
        .unwrap_or_default();
    global.set_next_airing_what(what.into());
    global.set_next_airing_when(when.into());
    global.set_coming_soon(extras.coming_soon);
    global.set_recommendations(posters_from_search(&extras.recommendations));
    look_for_trailers(ctx, ui, &extras.trailers);
}

/// Opens the recommended title at `index`, like a search result.
fn open_recommendation(ctx: &BridgeContext, index: usize) {
    let Some(ui) = ctx.window() else {
        return;
    };
    let item = ui
        .global::<TitlePageExtras>()
        .get_recommendations()
        .row_data(index);
    if let Some(item) = item {
        tracing::debug!(provider = %item.provider, "recommended title opened");
        load_details(ctx, &item);
    }
}

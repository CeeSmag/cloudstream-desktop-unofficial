//! Projects [`PromptQueue`] to `CloudflareBannerState` and drains watcher events on every UI tick.

use std::time::Instant;

use cloudflare_bridge::{CloudflareEvent, CHECK_REFUSED, CHECK_STOOD_STILL};
use slint::ComponentHandle;

use crate::cloudflare_prompts::{BannerPhase, BannerSnapshot, PromptQueue};
use crate::{CloudStream, CloudflareBannerPhase, CloudflareBannerState};

use super::bridge_context::BridgeContext;
use super::check_card::{refetch_after_late_pass, sync_check_card};
use super::home_loading::load_home;
use super::player_feedback::show_feedback;
use super::preference_callbacks::saved;

/// Said over the video, where the banner never shows. Any other failure says nothing there: the card
/// that closes is enough.
const REFUSED_IN_PLAYER: &str = "A site does not accept the check here; it is left out";
const STOOD_STILL_IN_PLAYER: &str = "A site's check did not load; it is left out for now";

/// Projects `queue`'s current snapshot into the `CloudflareBannerState` Slint global.
pub(crate) fn render_banner(ui: &CloudStream, queue: &PromptQueue) {
    apply_snapshot(ui, &queue.snapshot());
}

fn apply_snapshot(ui: &CloudStream, snap: &BannerSnapshot) {
    let banner = ui.global::<CloudflareBannerState>();
    banner.set_phase(slint_phase(snap.phase));
    banner.set_host(snap.host.as_str().into());
    banner.set_message(snap.message.as_str().into());
    banner.set_can_retry(snap.can_retry);
    banner.set_needs_input(snap.needs_input);
    banner.set_waiting_count(i32::try_from(snap.waiting_count).unwrap_or(i32::MAX));
    banner.set_can_cycle(snap.can_cycle);
}

fn slint_phase(phase: BannerPhase) -> CloudflareBannerPhase {
    match phase {
        BannerPhase::Hidden => CloudflareBannerPhase::Hidden,
        BannerPhase::OnCard => CloudflareBannerPhase::OnCard,
        BannerPhase::NeedsPermission => CloudflareBannerPhase::NeedsPermission,
        BannerPhase::NeedsInput => CloudflareBannerPhase::NeedsInput,
        BannerPhase::Verifying => CloudflareBannerPhase::Verifying,
        BannerPhase::Verified => CloudflareBannerPhase::Verified,
        BannerPhase::Failed => CloudflareBannerPhase::Failed,
    }
}

/// Drains watcher events and ends prompts whose time is over on the UI tick.
pub(crate) fn drain_cloudflare(ctx: &BridgeContext, ui: &CloudStream) {
    let pending = take_pending_events(ctx);
    let now = Instant::now();
    let mut granted = Vec::new();
    let mut any_passed = false;
    let mut changed = false;
    {
        let mut queue = ctx.prompts.borrow_mut();
        for event in pending {
            let outcome = queue.apply_event(event, now);
            if let Some(host) = outcome.granted_host {
                granted.push(host);
            }
            any_passed |= outcome.passed;
            if outcome.passed_late {
                ctx.session.borrow_mut().check_card.note_late_pass();
            }
            changed |= outcome.changed;
        }
        if queue.expire(now) {
            tracing::debug!("a Cloudflare prompt had its time");
            changed = true;
        }
        if changed {
            let snap = queue.snapshot();
            tracing::debug!(
                phase = ?snap.phase,
                host = %snap.host,
                waiting = snap.waiting_count,
                can_cycle = snap.can_cycle,
                "updated Cloudflare banner"
            );
            apply_snapshot(ui, &snap);
        }
    }
    for host in granted {
        saved(
            "Cloudflare site",
            ctx.services.settings.allow_cloudflare_host(&host),
        );
    }
    if any_passed {
        reload_empty_home(ctx, ui);
    }
    forget_failures_in_player(ctx, ui);
    sync_check_card(ctx, ui);
    refetch_after_late_pass(ctx, ui);
}

/// The banner must not jump out after a video with what failed before or during it.
fn forget_failures_in_player(ctx: &BridgeContext, ui: &CloudStream) {
    if !ui.get_player_open() {
        return;
    }
    let forgotten = {
        let mut queue = ctx.prompts.borrow_mut();
        let forgotten = queue.forget_failures();
        if forgotten.is_empty() {
            return;
        }
        render_banner(ui, &queue);
        forgotten
    };
    tracing::debug!(
        checks = forgotten.len(),
        "failed site checks are dropped in the player"
    );
    if let Some(watch) = ctx.extras.borrow().cloudflare.as_ref() {
        for id in &forgotten {
            watch.dismiss_check(id);
        }
    }
}

/// A passed check may unblock a Home that came back empty, or that still is the last session's (the
/// live guide keeps its rows in the session, not in the shelves model).
fn reload_empty_home(ctx: &BridgeContext, ui: &CloudStream) {
    let is_missing = {
        let session = ctx.session.borrow();
        session.home_shelves.is_empty() || session.unfinished_home.is_some()
    };
    if is_missing && !ui.get_home_loading() {
        load_home(ctx);
    }
}

fn take_pending_events(ctx: &BridgeContext) -> Vec<CloudflareEvent> {
    let events: Vec<_> = ctx
        .extras
        .borrow()
        .cloudflare
        .as_ref()
        .map(|watch| watch.events.try_iter().collect())
        .unwrap_or_default();
    let failed = events.iter().any(|event| {
        matches!(
            event,
            CloudflareEvent::Failed { .. } | CloudflareEvent::ResolveRuntimeMissing { .. }
        )
    });
    if let (true, Some(ui)) = (failed, ctx.window()) {
        super::webview_dialog::on_cloudflare_failed(ctx, &ui);
        tell_lost_check_in_player(&ui, &events);
    }
    events
}

/// There is no banner in the player, so a viewer who looked at a check over the video would only see
/// the card close. These two ends come about only while they do.
pub(super) fn tell_lost_check_in_player(ui: &CloudStream, events: &[CloudflareEvent]) {
    let words = events.iter().find_map(|event| match event {
        CloudflareEvent::Failed { reason, .. } if reason == CHECK_REFUSED => {
            Some(REFUSED_IN_PLAYER)
        }
        CloudflareEvent::Failed { reason, .. } if reason == CHECK_STOOD_STILL => {
            Some(STOOD_STILL_IN_PLAYER)
        }
        _ => None,
    });
    if let Some(words) = words.filter(|_| ui.get_player_open()) {
        show_feedback(ui, "source", words.to_owned(), None);
    }
}

#[cfg(test)]
#[path = "cloudflare_drain_tests.rs"]
mod tests;

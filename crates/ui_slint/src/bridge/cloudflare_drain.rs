//! Projects [`PromptQueue`] to `CloudflareBannerState` and drains watcher events on every UI tick.

use std::time::Instant;

use slint::ComponentHandle;

use crate::cloudflare_prompts::{BannerPhase, BannerSnapshot, PromptQueue};
use crate::{CloudStream, CloudflareBannerPhase, CloudflareBannerState};

use super::bridge_context::BridgeContext;
use super::check_card::{refetch_after_late_pass, sync_check_card};
use super::home_loading::load_home;
use super::preference_callbacks::saved;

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

/// Drains watcher events and expires any elapsed `"verified"` banner on the UI tick.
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
            tracing::debug!("expired verified Cloudflare banner");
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
    sync_check_card(ctx, ui);
    refetch_after_late_pass(ctx, ui);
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

fn take_pending_events(ctx: &BridgeContext) -> Vec<cloudflare_bridge::CloudflareEvent> {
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
            cloudflare_bridge::CloudflareEvent::Failed { .. }
                | cloudflare_bridge::CloudflareEvent::ResolveRuntimeMissing { .. }
        )
    });
    if let (true, Some(ui)) = (failed, ctx.window()) {
        super::webview_dialog::on_cloudflare_failed(ctx, &ui);
    }
    events
}

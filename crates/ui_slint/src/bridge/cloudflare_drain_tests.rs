//! What becomes of site checks when a video opens and closes, on a headless window.

use super::*;
use crate::bridge::test_bridge::TestBridge;

fn failed(id: &str, reason: &str) -> CloudflareEvent {
    CloudflareEvent::Failed {
        host: format!("{id}.test"),
        id: id.to_owned(),
        reason: reason.to_owned(),
        retry: reason != CHECK_REFUSED,
    }
}

/// What the watcher says about `event`, and the UI's next look at it.
fn hear(bridge: &TestBridge, event: CloudflareEvent) {
    let mut queue = bridge.ctx.prompts.borrow_mut();
    queue.apply_event(event, Instant::now());
    render_banner(&bridge.ui, &queue);
    drop(queue);
    drain_cloudflare(&bridge.ctx, &bridge.ui);
}

fn set_player(bridge: &TestBridge, open: bool) {
    bridge.ui.set_player_open(open);
    drain_cloudflare(&bridge.ctx, &bridge.ui);
}

fn phase(bridge: &TestBridge) -> CloudflareBannerPhase {
    bridge.ui.global::<CloudflareBannerState>().get_phase()
}

#[test]
fn a_failure_from_before_the_video_does_not_come_back_after_it() {
    let bridge = TestBridge::new("check_failed_before");
    hear(&bridge, failed("a", "the window was closed"));
    hear(&bridge, failed("b", CHECK_REFUSED));
    assert_eq!(phase(&bridge), CloudflareBannerPhase::Failed, "on a page");
    set_player(&bridge, true);
    set_player(&bridge, false);
    assert_eq!(phase(&bridge), CloudflareBannerPhase::Hidden);
}

#[test]
fn a_failure_during_the_video_does_not_come_up_after_it() {
    let bridge = TestBridge::new("check_failed_during");
    set_player(&bridge, true);
    hear(&bridge, failed("a", CHECK_REFUSED));
    hear(&bridge, failed("b", "the check was not passed in time"));
    set_player(&bridge, false);
    assert_eq!(phase(&bridge), CloudflareBannerPhase::Hidden);
    hear(&bridge, failed("c", "the window was closed"));
    assert_eq!(
        phase(&bridge),
        CloudflareBannerPhase::Failed,
        "a new one on a page is told as before"
    );
}

#[test]
fn checks_that_wait_are_counted_in_the_player_and_back_on_the_bar_after_it() {
    let bridge = TestBridge::new("check_waits");
    let banner = bridge.ui.global::<CloudflareBannerState>();
    set_player(&bridge, true);
    hear(&bridge, failed("gone", "the window was closed"));
    let ask = CloudflareEvent::NeedsPermission {
        host: "ask.test".into(),
        id: "ask".into(),
    };
    hear(&bridge, ask);
    let tick = CloudflareEvent::NeedsInput {
        host: "tick.test".into(),
        id: "tick".into(),
    };
    hear(&bridge, tick);
    assert_eq!(banner.get_player_count(), 2, "a failure asks for nothing");
    set_player(&bridge, false);
    assert_eq!(phase(&bridge), CloudflareBannerPhase::NeedsPermission);
    assert_eq!(banner.get_host(), "ask.test");
    assert_eq!(banner.get_waiting_count(), 1);
}

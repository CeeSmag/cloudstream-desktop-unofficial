use app_services::{Decoding, LinkHealth, SeekSupport};
use core_model::PlayableLink;
use playback_session::CheckedOpen;
use player_api::PlayerNotice;

use super::*;
use crate::bridge::player_feedback::show_notices;
use crate::bridge::test_bridge::TestBridge;

fn source(quality: i32, decoding: Decoding) -> (PlayableLink, Option<LinkHealth>) {
    let link = PlayableLink {
        url: format!("https://host.test/{quality}.mkv"),
        quality,
        ..PlayableLink::default()
    };
    let health = LinkHealth::Working {
        size_bytes: None,
        subtitles: Vec::new(),
        seek: SeekSupport::Seekable,
        decoding,
        flaw: None,
    };
    (link, Some(health))
}

/// A bridge that plays the first of `sources`.
fn playing(label: &str, sources: Vec<(PlayableLink, Option<LinkHealth>)>) -> TestBridge {
    let bridge = TestBridge::new(label);
    {
        let mut session = bridge.ctx.session.borrow_mut();
        session.links = sources.iter().map(|(link, _)| link.clone()).collect();
        session.live.publish(CheckedOpen {
            links: sources,
            play_index: Some(0),
            subtitles: Vec::new(),
        });
    }
    wire_smoother_switch(&bridge.ctx, &bridge.ui);
    bridge
}

fn is_offered(bridge: &TestBridge) -> bool {
    bridge.ui.global::<SmootherSource>().get_offered()
}

#[test]
fn a_pc_that_cannot_keep_up_gets_an_offer_and_nothing_is_switched() {
    let sources = vec![
        source(1440, Decoding::Processor),
        source(1080, Decoding::GraphicsCard),
    ];
    let bridge = playing("smoother_offer", sources);
    assert!(!is_offered(&bridge));
    show_notices(&bridge.ctx, &bridge.ui, &[PlayerNotice::CannotKeepUp]);
    assert!(is_offered(&bridge));
    assert_eq!(
        bridge.ctx.session.borrow().selected,
        0,
        "the viewer decides"
    );
    withdraw_offer(&bridge.ui);
    assert!(!is_offered(&bridge));
}

#[test]
fn without_an_easier_source_the_viewer_is_only_told() {
    let sources = vec![
        source(1080, Decoding::GraphicsCard),
        source(1440, Decoding::GraphicsCard),
    ];
    let bridge = playing("smoother_none", sources);
    show_notices(&bridge.ctx, &bridge.ui, &[PlayerNotice::CannotKeepUp]);
    assert!(!is_offered(&bridge));
    assert_eq!(
        bridge.ui.get_player_feedback().as_str(),
        "This PC can't keep up with this video"
    );
}

#[test]
fn pressing_the_button_takes_the_offer_away_even_when_its_source_is_gone() {
    let sources = vec![
        source(1440, Decoding::Processor),
        source(1080, Decoding::GraphicsCard),
    ];
    let bridge = playing("smoother_gone", sources);
    show_notices(&bridge.ctx, &bridge.ui, &[PlayerNotice::CannotKeepUp]);
    bridge.ctx.session.borrow().live.publish(CheckedOpen {
        links: vec![source(1440, Decoding::Processor)],
        play_index: Some(0),
        subtitles: Vec::new(),
    });
    bridge.ui.global::<SmootherSource>().invoke_switch();
    assert!(!is_offered(&bridge));
    assert_eq!(bridge.ctx.session.borrow().selected, 0);
}

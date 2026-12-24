//! T2 protocol test driving real JSON-lines process transport for live plugin settings UI RPCs.

use std::path::{Path, PathBuf};

use core_model::{SettingsUiInput, SettingsUiMode, SettingsUiOpenSpec, SettingsUiUpdate};
use extension_api::ProviderGateway;
use extension_runtime::{RpcProviderGateway, SidecarLaunchConfig, SidecarProcessTransport};

fn fake_sidecar_config() -> SidecarLaunchConfig {
    let program = PathBuf::from(env!("CARGO_BIN_EXE_fake_sidecar"));
    SidecarLaunchConfig {
        program,
        args: Vec::new(),
        environment: Vec::new(),
        os_fs_sandbox: false,
        spawner: None,
    }
}

fn assert_first_picture(opened: &SettingsUiUpdate) {
    assert_eq!(opened.session_id, "fake-ui-1");
    assert_eq!(opened.mode, SettingsUiMode::Compose);
    assert!(opened.open && opened.has_more_frames);
    let frame = opened.frame.as_ref();
    let place = frame.map(|frame| (frame.x, frame.y, frame.width, frame.height));
    assert_eq!(place, Some((1, 3, 2, 1)));
    assert_eq!((opened.screen.width, opened.screen.height), (4, 6));
    let colors = frame.map(|frame| frame.rgba.as_slice());
    let expected = [10, 20, 30, 255, 40, 50, 60, 255];
    assert_eq!(colors, Some(expected.as_slice()));
}

#[test]
fn settings_ui_open_poll_input_and_close_round_trip_over_process_transport() {
    let gateway = RpcProviderGateway::new(SidecarProcessTransport::new(fake_sidecar_config()));
    let path = Path::new("/ext/ExampleHub.cs3");
    gateway.load_extension(path, false).expect("load");

    let opened = gateway
        .open_settings_ui(path, SettingsUiOpenSpec::default())
        .expect("open settings ui");
    assert_first_picture(&opened);

    let polled = gateway
        .poll_settings_ui(&opened.session_id)
        .expect("poll settings ui");
    assert!(polled.open && !polled.has_more_frames && polled.frame.is_none());

    let clicked = gateway
        .input_settings_ui(
            &opened.session_id,
            &SettingsUiInput::PointerDown { x: 10.0, y: 12.0 },
        )
        .expect("pointer down");
    assert!(clicked.open);
    assert_eq!(
        clicked.frame.expect("updated frame").rgba,
        vec![99, 88, 77, 255, 66, 55, 44, 255]
    );

    let closed = gateway
        .close_settings_ui(&opened.session_id)
        .expect("close settings ui");
    assert!(!closed.open && closed.dirty);
    gateway.shutdown();
}

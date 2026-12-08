use super::*;
use crate::bridge::test_bridge::TestBridge;
use crate::{PluginSettingsDialog, PluginSettingsSurface};
use core_model::{InstalledExtension, SettingsUiFrame, SettingsUiMode, SettingsUiUpdate};

fn sample_extension() -> InstalledExtension {
    InstalledExtension {
        file_name: "ExampleHub.cs3".to_owned(),
        internal_name: "ExampleHub".to_owned(),
        repository_url: None,
        version: 1,
        trusted: false,
        icon_url: None,
        installed_at_ms: 0,
        declared_types: None,
        file_sha256: None,
    }
}

fn sample_compose_open() -> OpenedSettingsSurface {
    OpenedSettingsSurface {
        file_name: "ExampleHub.cs3".to_owned(),
        extension: Some(sample_extension()),
        outcome: Ok(SettingsUiUpdate {
            session_id: "ui-42".to_owned(),
            mode: SettingsUiMode::Compose,
            open: true,
            dirty: false,
            has_more_frames: false,
            frame: Some(SettingsUiFrame {
                width: 2,
                height: 1,
                rgba: vec![10, 20, 30, 255, 40, 50, 60, 255],
            }),
            toast: Some("Loaded insights".to_owned()),
            external_url: Some("https://login.example.test/oauth?code=secret".to_owned()),
        }),
    }
}

#[test]
fn show_surface_opened_renders_compose_frame_toast_and_url_host() {
    let test = TestBridge::new("settings_surface");
    let (ctx, ui) = (&test.ctx, &test.ui);
    let surface = ui.global::<PluginSettingsSurface>();
    reset_surface_ui(ui, "ExampleHub.cs3");

    show_surface_opened(ctx, ui, sample_compose_open());

    assert!(surface.get_open());
    assert!(!surface.get_loading());
    assert_eq!(surface.get_plugin_name().as_str(), "ExampleHub");
    assert_eq!(surface.get_toast_text().as_str(), "Loaded insights");
    assert_eq!(
        surface.get_external_url_host().as_str(),
        "login.example.test"
    );
    assert!(!ui.global::<PluginSettingsDialog>().get_open());

    show_surface_update(
        ctx,
        ui,
        Ok(SettingsUiUpdate {
            session_id: "ui-42".to_owned(),
            mode: SettingsUiMode::Compose,
            open: false,
            dirty: false,
            ..SettingsUiUpdate::default()
        }),
    );
    assert!(!surface.get_open());
}

#[test]
fn show_surface_opened_falls_back_to_generic_dialog_when_mode_is_none_or_error() {
    let test = TestBridge::new("settings_surface");
    let (ctx, ui) = (&test.ctx, &test.ui);
    reset_surface_ui(ui, "MetaHub.cs3");
    show_surface_opened(
        ctx,
        ui,
        OpenedSettingsSurface {
            file_name: "MetaHub.cs3".to_owned(),
            extension: None,
            outcome: Ok(SettingsUiUpdate {
                mode: SettingsUiMode::None,
                open: false,
                ..SettingsUiUpdate::default()
            }),
        },
    );

    assert!(!ui.global::<PluginSettingsSurface>().get_open());
    assert!(ui.global::<PluginSettingsDialog>().get_open());
}

#[test]
fn surface_takes_key_closes_while_loading() {
    let test = TestBridge::new("settings_surface");
    let (ctx, ui) = (&test.ctx, &test.ui);
    reset_surface_ui(ui, "ExampleHub.cs3");
    assert!(surface_takes_key(ctx, ui, "back"));
    assert!(!ui.global::<PluginSettingsSurface>().get_open());
}

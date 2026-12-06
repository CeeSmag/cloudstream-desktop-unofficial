//! Live plugin settings UI surface (`Plugin.openSettings`) with automatic fallback to the
//! generic preference editor (`PluginSettingsDialog`).

use std::time::Duration;

use app_services::UiServices;
use core_model::{
    InstalledExtension, SettingsUiInput, SettingsUiKeyModifiers, SettingsUiMode,
    SettingsUiOpenSpec, SettingsUiUpdate,
};
use slint::{ComponentHandle, Image, Timer};

use crate::background_work::spawn_work;
use crate::request_tickets::{RequestKind, Ticket};
use crate::ui_events::UiEvent;
use crate::{CloudStream, PluginSettingsSurface};

use super::bridge_context::BridgeContext;
use super::plugin_settings_dialog::open_form_for;
use super::plugin_settings_input::{frame_to_image, host_of_http_url, map_key_event};

/// Default logical size matching official CloudStream's settings modal proportions.
const SURFACE_WIDTH: u32 = 480;
const SURFACE_HEIGHT: u32 = 700;
/// Adaptive poll interval while Compose reports pending animations/invalidations (~30 fps).
const ANIMATION_POLL_MS: u64 = 33;

/// Background result of attempting to open a plugin's live `openSettings` UI.
#[derive(Debug)]
pub(crate) struct OpenedSettingsSurface {
    pub(crate) file_name: String,
    pub(crate) extension: Option<InstalledExtension>,
    pub(crate) outcome: Result<SettingsUiUpdate, String>,
}

/// UI-thread state for the active live settings UI session.
#[derive(Default)]
pub(crate) struct PluginSettingsSurfaceState {
    file_name: String,
    extension: Option<InstalledExtension>,
    session_id: Option<String>,
    ticket: Option<Ticket>,
    external_url: Option<String>,
    dirty: bool,
    in_flight: bool,
    pending_move: Option<(f32, f32)>,
    poll_scheduled: bool,
}

/// Connects every callback on [`PluginSettingsSurface`].
pub(crate) fn wire_plugin_settings_surface(ctx: &BridgeContext, ui: &CloudStream) {
    let surface = ui.global::<PluginSettingsSurface>();
    wire_pointer_callbacks(ctx, &surface);
    wire_key_and_action_callbacks(ctx, &surface);
}

fn wire_pointer_callbacks(ctx: &BridgeContext, surface: &PluginSettingsSurface<'_>) {
    let c = ctx.clone();
    surface.on_pointer_down(move |x, y| send_input(&c, SettingsUiInput::PointerDown { x, y }));
    let c = ctx.clone();
    surface.on_pointer_move(move |x, y| send_pointer_move(&c, x, y));
    let c = ctx.clone();
    surface.on_pointer_up(move |x, y| send_input(&c, SettingsUiInput::PointerUp { x, y }));
    let c = ctx.clone();
    surface.on_scroll(move |x, y, delta_x, delta_y| {
        send_input(
            &c,
            SettingsUiInput::Scroll {
                x,
                y,
                delta_x,
                delta_y,
            },
        );
    });
}

fn wire_key_and_action_callbacks(ctx: &BridgeContext, surface: &PluginSettingsSurface<'_>) {
    let c = ctx.clone();
    surface.on_key_down(move |text, ctrl, shift, alt, meta| {
        let mods = SettingsUiKeyModifiers {
            ctrl,
            shift,
            alt,
            meta,
        };
        if let Some(input) = map_key_event(text.as_str(), true, mods) {
            send_input(&c, input);
        }
    });
    let c = ctx.clone();
    surface.on_key_up(move |text, ctrl, shift, alt, meta| {
        let mods = SettingsUiKeyModifiers {
            ctrl,
            shift,
            alt,
            meta,
        };
        if let Some(input) = map_key_event(text.as_str(), false, mods) {
            send_input(&c, input);
        }
    });
    wire_chrome_callbacks(ctx, surface);
}

fn wire_chrome_callbacks(ctx: &BridgeContext, surface: &PluginSettingsSurface<'_>) {
    let c = ctx.clone();
    surface.on_send_paste(move |text| handle_paste(&c, text.to_string()));
    let c = ctx.clone();
    surface.on_open_external_url(move || open_pending_url(&c));
    let c = ctx.clone();
    surface.on_dismiss_external_url(move || clear_pending_url(&c));
    let c = ctx.clone();
    surface.on_open_raw_form(move || switch_to_raw_form(&c));
    let c = ctx.clone();
    surface.on_close(move || {
        if let Some(ui) = c.window() {
            close_surface(&c, &ui);
        }
    });
}

/// Attempts to open the plugin's live `openSettings` UI, falling back automatically to the
/// generic preference form if the plugin has no `openSettings` dialog or fails to open.
pub(crate) fn open_surface_or_fallback(ctx: &BridgeContext, file: String) {
    let Some(ui) = ctx.window() else {
        return;
    };
    abandon_previous_session(ctx);
    let ticket = ctx.issue_ticket(RequestKind::PluginSettings);
    let scale = ui.window().scale_factor().clamp(1.0, 2.0);
    let spec = SettingsUiOpenSpec {
        width: SURFACE_WIDTH,
        height: SURFACE_HEIGHT,
        scale,
    };
    reset_surface_ui(&ui, &file);
    ctx.session.borrow_mut().settings_surface = PluginSettingsSurfaceState {
        file_name: file.clone(),
        ticket: Some(ticket),
        ..PluginSettingsSurfaceState::default()
    };
    let services = ctx.owned_services();
    let sender = ctx.sender();
    spawn_work("plugin-settings-ui-open", move || {
        let opened = open_on_worker(&services, file, spec);
        sender.send(UiEvent::PluginSettingsUiOpened(ticket, Box::new(opened)));
    });
}

fn open_on_worker(
    services: &UiServices,
    file_name: String,
    spec: SettingsUiOpenSpec,
) -> OpenedSettingsSurface {
    let extension = services
        .extensions
        .installed()
        .ok()
        .and_then(|list| list.into_iter().find(|item| item.file_name == file_name));
    let Some(ext) = extension else {
        return OpenedSettingsSurface {
            file_name,
            extension: None,
            outcome: Err("that plugin is no longer installed".to_owned()),
        };
    };
    let outcome = services
        .extensions
        .open_plugin_settings_ui(&ext, spec)
        .map_err(|error| error.to_string());
    OpenedSettingsSurface {
        file_name,
        extension: Some(ext),
        outcome,
    }
}

/// Handles the worker reply from opening a live settings surface.
pub(crate) fn show_surface_opened(
    ctx: &BridgeContext,
    ui: &CloudStream,
    opened: OpenedSettingsSurface,
) {
    let update = match opened.outcome {
        Ok(update) if update.open && update.mode != SettingsUiMode::None => update,
        Ok(_) => {
            tracing::debug!(file = %opened.file_name, "plugin has no live settings UI; falling back to form");
            hide_surface_only(ctx, ui);
            open_form_for(ctx, opened.file_name);
            return;
        }
        Err(error) => {
            tracing::warn!(file = %opened.file_name, %error, "live settings UI failed; falling back to form");
            hide_surface_only(ctx, ui);
            open_form_for(ctx, opened.file_name);
            return;
        }
    };
    let surface = ui.global::<PluginSettingsSurface>();
    if let Some(ext) = &opened.extension {
        surface.set_plugin_name(ext.internal_name.clone().into());
    }
    surface.set_loading(false);
    {
        let mut session = ctx.session.borrow_mut();
        session.settings_surface.extension = opened.extension;
        session.settings_surface.session_id = Some(update.session_id.clone());
    }
    apply_update(ctx, ui, update);
}

/// Handles a live frame/state update from an input or animation poll.
pub(crate) fn show_surface_update(
    ctx: &BridgeContext,
    ui: &CloudStream,
    outcome: Result<SettingsUiUpdate, String>,
) {
    let pending_move = {
        let mut session = ctx.session.borrow_mut();
        session.settings_surface.in_flight = false;
        session.settings_surface.pending_move.take()
    };
    match outcome {
        Ok(update) => {
            apply_update(ctx, ui, update);
            if let Some((x, y)) = pending_move {
                send_pointer_move(ctx, x, y);
            }
        }
        Err(error) => {
            tracing::warn!(%error, "live plugin settings UI update failed");
            close_surface(ctx, ui);
        }
    }
}

fn apply_update(ctx: &BridgeContext, ui: &CloudStream, update: SettingsUiUpdate) {
    let surface = ui.global::<PluginSettingsSurface>();
    if let Some(frame) = update.frame.as_ref().and_then(frame_to_image) {
        surface.set_frame(frame);
    }
    if let Some(toast) = update.toast {
        surface.set_toast_text(toast.into());
    }
    if let Some(url) = update.external_url {
        apply_external_url(ctx, &surface, url);
    }
    let dirty = {
        let mut session = ctx.session.borrow_mut();
        session.settings_surface.dirty |= update.dirty;
        session.settings_surface.dirty
    };
    if !update.open {
        finish_self_dismissed(ctx, ui, dirty);
        return;
    }
    if update.has_more_frames {
        schedule_poll(ctx);
    }
}

fn apply_external_url(ctx: &BridgeContext, surface: &PluginSettingsSurface<'_>, url: String) {
    if let Some(host) = host_of_http_url(&url) {
        ctx.session.borrow_mut().settings_surface.external_url = Some(url);
        surface.set_external_url_host(host.into());
    }
}

fn finish_self_dismissed(ctx: &BridgeContext, ui: &CloudStream, dirty: bool) {
    let extension = ctx.session.borrow_mut().settings_surface.extension.take();
    hide_surface_only(ctx, ui);
    if dirty {
        if let Some(ext) = extension {
            reload_modified_extension(ctx, ext);
        }
    }
}

fn send_pointer_move(ctx: &BridgeContext, x: f32, y: f32) {
    let busy = {
        let mut session = ctx.session.borrow_mut();
        if session.settings_surface.in_flight {
            session.settings_surface.pending_move = Some((x, y));
            true
        } else {
            false
        }
    };
    if !busy {
        send_input(ctx, SettingsUiInput::PointerMove { x, y });
    }
}

fn send_input(ctx: &BridgeContext, input: SettingsUiInput) {
    let (session_id, ticket) = {
        let mut session = ctx.session.borrow_mut();
        let (Some(id), Some(ticket)) = (
            session.settings_surface.session_id.clone(),
            session.settings_surface.ticket,
        ) else {
            return;
        };
        session.settings_surface.in_flight = true;
        (id, ticket)
    };
    let services = ctx.owned_services();
    let sender = ctx.sender();
    spawn_work("plugin-settings-ui-input", move || {
        let outcome = services
            .extensions
            .input_plugin_settings_ui(&session_id, &input)
            .map_err(|error| error.to_string());
        sender.send(UiEvent::PluginSettingsUiUpdated(ticket, outcome));
    });
}

fn schedule_poll(ctx: &BridgeContext) {
    let should_schedule = {
        let mut session = ctx.session.borrow_mut();
        if session.settings_surface.poll_scheduled || session.settings_surface.session_id.is_none()
        {
            false
        } else {
            session.settings_surface.poll_scheduled = true;
            true
        }
    };
    if !should_schedule {
        return;
    }
    let c = ctx.clone();
    Timer::single_shot(Duration::from_millis(ANIMATION_POLL_MS), move || {
        run_scheduled_poll(&c);
    });
}

fn run_scheduled_poll(ctx: &BridgeContext) {
    let (session_id, ticket) = {
        let mut session = ctx.session.borrow_mut();
        session.settings_surface.poll_scheduled = false;
        if session.settings_surface.in_flight {
            return;
        }
        let (Some(id), Some(ticket)) = (
            session.settings_surface.session_id.clone(),
            session.settings_surface.ticket,
        ) else {
            return;
        };
        session.settings_surface.in_flight = true;
        (id, ticket)
    };
    let services = ctx.owned_services();
    let sender = ctx.sender();
    spawn_work("plugin-settings-ui-poll", move || {
        let outcome = services
            .extensions
            .poll_plugin_settings_ui(&session_id)
            .map_err(|error| error.to_string());
        sender.send(UiEvent::PluginSettingsUiUpdated(ticket, outcome));
    });
}

fn handle_paste(ctx: &BridgeContext, text: String) {
    let Some(ui) = ctx.window() else {
        return;
    };
    let surface = ui.global::<PluginSettingsSurface>();
    surface.set_paste_draft("".into());
    surface.set_paste_bar_open(false);
    if !text.is_empty() {
        send_input(ctx, SettingsUiInput::Paste(text));
    }
}

fn open_pending_url(ctx: &BridgeContext) {
    let url = ctx
        .session
        .borrow_mut()
        .settings_surface
        .external_url
        .take();
    if let Some(ui) = ctx.window() {
        ui.global::<PluginSettingsSurface>()
            .set_external_url_host("".into());
    }
    if let Some(url) = url {
        if host_of_http_url(&url).is_some() {
            if let Err(error) = open::that(&url) {
                tracing::warn!(%error, "could not open plugin settings URL in browser");
            }
        }
    }
}

fn clear_pending_url(ctx: &BridgeContext) {
    ctx.session.borrow_mut().settings_surface.external_url = None;
    if let Some(ui) = ctx.window() {
        ui.global::<PluginSettingsSurface>()
            .set_external_url_host("".into());
    }
}

fn switch_to_raw_form(ctx: &BridgeContext) {
    let Some(ui) = ctx.window() else {
        return;
    };
    let file = ctx.session.borrow().settings_surface.file_name.clone();
    close_surface(ctx, &ui);
    if !file.is_empty() {
        open_form_for(ctx, file);
    }
}

/// Closes the live settings UI surface and flushes/reloads if the plugin changed preferences.
pub(crate) fn close_surface(ctx: &BridgeContext, ui: &CloudStream) {
    let (session_id, extension, was_dirty) = {
        let mut session = ctx.session.borrow_mut();
        session.tickets.cancel(RequestKind::PluginSettings);
        let state = std::mem::take(&mut session.settings_surface);
        (state.session_id, state.extension, state.dirty)
    };
    clear_surface_ui(ui);
    let Some(id) = session_id else {
        return;
    };
    let services = ctx.owned_services();
    let sender = ctx.sender();
    spawn_work("plugin-settings-ui-close", move || {
        let close_dirty = services
            .extensions
            .close_plugin_settings_ui(&id)
            .map(|u| u.dirty)
            .unwrap_or(false);
        if (was_dirty || close_dirty) && extension.is_some() {
            if let Some(ext) = extension {
                reload_on_worker(&services, &sender, ext);
            }
        }
    });
}

fn reload_modified_extension(ctx: &BridgeContext, extension: InstalledExtension) {
    let services = ctx.owned_services();
    let sender = ctx.sender();
    spawn_work("plugin-settings-ui-reload", move || {
        reload_on_worker(&services, &sender, extension);
    });
}

fn reload_on_worker(
    services: &UiServices,
    sender: &crate::background_work::UiSender,
    extension: InstalledExtension,
) {
    match services.extensions.reload_after_settings_ui(&extension) {
        Ok(()) => sender.send(UiEvent::ExtensionChanged {
            message: format!("Saved the settings of {}", extension.internal_name),
            watch_repositories: false,
            update_notes: Vec::new(),
        }),
        Err(error) => {
            tracing::warn!(extension = %extension.file_name, %error, "plugin reload after settings failed");
            sender.send(UiEvent::Notice(format!(
                "Settings saved, but {} could not be reloaded: {error}",
                extension.internal_name
            )));
        }
    }
}

fn abandon_previous_session(ctx: &BridgeContext) {
    let previous = ctx.session.borrow_mut().settings_surface.session_id.take();
    if let Some(id) = previous {
        let services = ctx.owned_services();
        spawn_work("plugin-settings-ui-abandon", move || {
            let _ = services.extensions.close_plugin_settings_ui(&id);
        });
    }
}

fn hide_surface_only(ctx: &BridgeContext, ui: &CloudStream) {
    ctx.session.borrow_mut().settings_surface = PluginSettingsSurfaceState::default();
    clear_surface_ui(ui);
}

fn reset_surface_ui(ui: &CloudStream, file: &str) {
    let surface = ui.global::<PluginSettingsSurface>();
    surface.set_plugin_name(file.trim_end_matches(".cs3").into());
    surface.set_frame(Image::default());
    surface.set_surface_width(SURFACE_WIDTH as f32);
    surface.set_surface_height(SURFACE_HEIGHT as f32);
    surface.set_paste_bar_open(false);
    surface.set_paste_draft("".into());
    surface.set_external_url_host("".into());
    surface.set_toast_text("".into());
    surface.set_loading(true);
    surface.set_open(true);
}

fn clear_surface_ui(ui: &CloudStream) {
    let surface = ui.global::<PluginSettingsSurface>();
    surface.set_open(false);
    surface.set_loading(false);
    surface.set_frame(Image::default());
    surface.set_paste_bar_open(false);
    surface.set_paste_draft("".into());
    surface.set_external_url_host("".into());
    surface.set_toast_text("".into());
}

/// While the live settings surface is open, it owns all navigation keys; "back" forwards Back.
pub(crate) fn surface_takes_key(ctx: &BridgeContext, ui: &CloudStream, key: &str) -> bool {
    if !ui.global::<PluginSettingsSurface>().get_open() {
        return false;
    }
    if key == "back" {
        if ui.global::<PluginSettingsSurface>().get_loading() {
            close_surface(ctx, ui);
        } else {
            send_input(ctx, SettingsUiInput::Back);
        }
    }
    true
}

#[cfg(test)]
#[path = "plugin_settings_surface_tests.rs"]
mod tests;

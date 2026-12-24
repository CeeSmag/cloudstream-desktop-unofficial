//! Shows the windows a plugin opens for its settings (`Plugin.openSettings`,
//! docs/PLUGIN_SETTINGS.md) and brings the viewer's clicks and keys to them. The plugin is driven
//! on a thread of its own (`settings_ui_worker`); this is the UI thread's side of it. A plugin that
//! shows nothing gets the form with its stored values instead (`plugin_settings_dialog`).

use std::collections::HashMap;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};

use app_services::UiServices;
use core_model::{
    InstalledExtension, SettingsUiInput, SettingsUiKeyModifiers, SettingsUiMode,
    SettingsUiOpenSpec, SettingsUiScreen, SettingsUiUpdate,
};
use slint::{ComponentHandle, Image};

use crate::background_work::{spawn_work, UiSender};
use crate::request_tickets::{RequestKind, Ticket};
use crate::settings_ui_place::{
    is_on_screen, part_place, point_on_screen, screen_place, AppWindow, DrawnPart, Place,
};
use crate::settings_ui_worker::{run_session, Answer, SettingsUiCalls};
use crate::ui_events::UiEvent;
use crate::{CloudStream, PluginSettingsSurface};

use super::bridge_context::BridgeContext;
use super::plugin_settings_dialog::open_form_for;
use super::plugin_settings_input::{frame_to_image, host_of_http_url, key_use};

/// The settings screen that is open, and what outlives it.
#[derive(Default)]
pub(crate) struct PluginSettingsSurfaceState {
    session: Option<OpenSession>,
    /// One turn at a time for each plugin file, see `settings_ui_worker`.
    turns: HashMap<String, Arc<Mutex<()>>>,
    /// The page the plugin wants to open, until the viewer decides.
    web_page: Option<String>,
}

struct OpenSession {
    file_name: String,
    /// Letting go of this closes the plugin's windows.
    inputs: Sender<SettingsUiInput>,
    /// The plugin has shown a window.
    has_shown: bool,
    screen: SettingsUiScreen,
    part: DrawnPart,
    /// Where the whole screen is in the app's window.
    place: Place,
    is_pressed: bool,
}

/// Connects every callback on [`PluginSettingsSurface`].
pub(crate) fn wire_plugin_settings_surface(ctx: &BridgeContext, ui: &CloudStream) {
    let surface = ui.global::<PluginSettingsSurface>();
    wire_pointer_callbacks(ctx, &surface);
    wire_key_callbacks(ctx, &surface);
    wire_answers(ctx, &surface);
}

fn wire_pointer_callbacks(ctx: &BridgeContext, surface: &PluginSettingsSurface<'_>) {
    let c = ctx.clone();
    surface.on_pointer_down(move |x, y| press(&c, x, y));
    let c = ctx.clone();
    surface.on_pointer_move(move |x, y| drag(&c, x, y, false));
    let c = ctx.clone();
    surface.on_pointer_up(move |x, y| drag(&c, x, y, true));
    let c = ctx.clone();
    surface.on_scroll(move |x, y, delta_x, delta_y| {
        let Some((x, y)) = on_screen(&c, x, y) else {
            return;
        };
        let input = SettingsUiInput::Scroll {
            x,
            y,
            delta_x,
            delta_y,
        };
        send_input(&c, input);
    });
    let c = ctx.clone();
    surface.on_resized(move |width, height| resize(&c, width, height));
}

fn wire_key_callbacks(ctx: &BridgeContext, surface: &PluginSettingsSurface<'_>) {
    let modifiers = |ctrl, shift, alt, meta| SettingsUiKeyModifiers {
        ctrl,
        shift,
        alt,
        meta,
    };
    let c = ctx.clone();
    surface.on_key_down(move |text, ctrl, shift, alt, meta| {
        send_key(&c, &text, true, modifiers(ctrl, shift, alt, meta))
    });
    let c = ctx.clone();
    surface.on_key_up(move |text, ctrl, shift, alt, meta| {
        send_key(&c, &text, false, modifiers(ctrl, shift, alt, meta));
    });
    let c = ctx.clone();
    surface.on_typed(move |text| send_text(&c, &text, SettingsUiInput::Text));
    let c = ctx.clone();
    surface.on_pasted(move |text| send_text(&c, &text, SettingsUiInput::Paste));
}

fn wire_answers(ctx: &BridgeContext, surface: &PluginSettingsSurface<'_>) {
    let c = ctx.clone();
    surface.on_open_web_page(move || open_web_page(&c));
    let c = ctx.clone();
    surface.on_dismiss_web_page(move || drop(take_web_page(&c)));
    let c = ctx.clone();
    surface.on_give_clipboard(move |text| {
        stop_asking_for_clipboard(&c);
        send_text(&c, &text, SettingsUiInput::Clipboard);
    });
    let c = ctx.clone();
    surface.on_keep_clipboard(move || stop_asking_for_clipboard(&c));
    let c = ctx.clone();
    surface.on_close(move || {
        if let Some(ui) = c.window() {
            close_surface(&c, &ui);
        }
    });
}

/// Opens a plugin's settings, closing those that are open.
pub(crate) fn open_surface_or_fallback(ctx: &BridgeContext, file: String) {
    let Some(ui) = ctx.window() else {
        return;
    };
    let ticket = ctx.issue_ticket(RequestKind::PluginSettings);
    let (inputs, waiting) = mpsc::channel();
    let turn = {
        let mut session = ctx.session.borrow_mut();
        let state = &mut session.settings_surface;
        state.web_page = None;
        state.session = Some(OpenSession {
            file_name: file.clone(),
            inputs,
            has_shown: false,
            screen: SettingsUiScreen::default(),
            part: DrawnPart::default(),
            place: Place::default(),
            is_pressed: false,
        });
        Arc::clone(state.turns.entry(file.clone()).or_default())
    };
    show_opening(&ui, &file);
    let window = app_window(&ui);
    let work = SettingsWork {
        services: ctx.owned_services(),
        sender: ctx.sender(),
        ticket,
        spec: SettingsUiOpenSpec {
            width: window.width.round() as u32,
            height: window.height.round() as u32,
            scale: window.scale,
        },
    };
    spawn_work("plugin-settings-ui", move || {
        match installed(&work.services, &file) {
            Ok(extension) => {
                let calls = PluginCalls { work, extension };
                run_session(&calls, &turn, &waiting, &|answer| calls.work.show(answer));
            }
            Err(error) => work.show(Err(error)),
        }
    });
}

/// What the thread of a session needs from the app.
struct SettingsWork {
    services: UiServices,
    sender: UiSender,
    ticket: Ticket,
    spec: SettingsUiOpenSpec,
}

impl SettingsWork {
    fn show(&self, answer: Answer) {
        let event = UiEvent::PluginSettingsUiUpdated(self.ticket, Box::new(answer));
        self.sender.send(event);
    }
}

fn installed(services: &UiServices, file: &str) -> Result<InstalledExtension, String> {
    let list = services.extensions.installed();
    let known = list.map_err(|error| error.to_string())?.into_iter();
    known
        .into_iter()
        .find(|item| item.file_name == file)
        .ok_or_else(|| "that plugin is no longer installed".to_owned())
}

/// The calls of a session, made on one plugin.
struct PluginCalls {
    work: SettingsWork,
    extension: InstalledExtension,
}

impl SettingsUiCalls for PluginCalls {
    fn open(&self) -> Answer {
        let extensions = &self.work.services.extensions;
        let opened = extensions.open_plugin_settings_ui(&self.extension, self.work.spec);
        opened.map_err(|error| error.to_string())
    }

    fn input(&self, session_id: &str, input: &SettingsUiInput) -> Answer {
        let extensions = &self.work.services.extensions;
        let answer = extensions.input_plugin_settings_ui(session_id, input);
        answer.map_err(|error| error.to_string())
    }

    fn poll(&self, session_id: &str) -> Answer {
        let extensions = &self.work.services.extensions;
        let answer = extensions.poll_plugin_settings_ui(session_id);
        answer.map_err(|error| error.to_string())
    }

    fn close(&self, session_id: &str) -> Answer {
        let extensions = &self.work.services.extensions;
        let answer = extensions.close_plugin_settings_ui(session_id);
        answer.map_err(|error| error.to_string())
    }

    fn reload(&self) {
        let name = &self.extension.internal_name;
        let extensions = &self.work.services.extensions;
        let event = match extensions.reload_after_settings_ui(&self.extension) {
            Ok(()) => UiEvent::ExtensionChanged {
                message: format!("Saved the settings of {name}"),
                watch_repositories: false,
                update_notes: Vec::new(),
            },
            Err(error) => {
                tracing::warn!(extension = %self.extension.file_name, %error, "plugin reload after settings failed");
                UiEvent::Notice(format!(
                    "Settings saved, but {name} could not be reloaded: {error}"
                ))
            }
        };
        self.work.sender.send(event);
    }
}

/// Shows what the plugin answered (the dispatcher checked that its session is still the open one).
pub(crate) fn show_answer(ctx: &BridgeContext, ui: &CloudStream, answer: Answer) {
    let update = match answer {
        Ok(update) => update,
        Err(error) => return show_failure(ctx, ui, &error),
    };
    show_messages(ctx, ui, &update);
    if !update.open {
        show_ended(ctx, ui, &update);
    } else if update.mode == SettingsUiMode::Waiting {
        hide_between_windows(ctx, ui);
    } else {
        show_windows(ctx, ui, &update);
    }
}

fn show_failure(ctx: &BridgeContext, ui: &CloudStream, error: &str) {
    tracing::warn!(%error, "a plugin's settings screen failed");
    let Some(session) = end_session(ctx, ui) else {
        return;
    };
    if session.has_shown {
        ui.set_notice(format!("The settings closed because the plugin failed: {error}").into());
    } else {
        open_form_for(ctx, session.file_name);
    }
}

fn show_ended(ctx: &BridgeContext, ui: &CloudStream, update: &SettingsUiUpdate) {
    let Some(session) = end_session(ctx, ui) else {
        return;
    };
    let has_spoken = update.toast.is_some() || update.external_url.is_some() || update.restart;
    if !session.has_shown && !has_spoken {
        tracing::debug!(file = %session.file_name, "the plugin shows no settings of its own; showing its stored values");
        open_form_for(ctx, session.file_name);
    }
}

/// A plugin closed a window and may open the next one: the app is seen, but nothing is over.
fn hide_between_windows(ctx: &BridgeContext, ui: &CloudStream) {
    let has_shown = {
        let mut session = ctx.session.borrow_mut();
        let open = session.settings_surface.session.as_mut();
        open.is_some_and(|open| {
            open.is_pressed = false;
            open.has_shown
        })
    };
    if has_shown {
        hide_overlay(ui);
    }
}

fn show_windows(ctx: &BridgeContext, ui: &CloudStream, update: &SettingsUiUpdate) {
    let window = app_window(ui);
    let part = {
        let mut session = ctx.session.borrow_mut();
        let Some(open) = session.settings_surface.session.as_mut() else {
            return;
        };
        open.has_shown = true;
        open.screen = update.screen;
        if let Some(frame) = &update.frame {
            open.part = DrawnPart::from(frame);
        }
        open.place = screen_place(open.screen, window);
        part_place(open.part, open.screen, open.place)
    };
    let surface = ui.global::<PluginSettingsSurface>();
    if let Some(picture) = update.frame.as_ref().and_then(frame_to_image) {
        surface.set_frame(picture);
    }
    place_picture(&surface, part);
    surface.set_backdrop(update.screen.backdrop);
    surface.set_loading(false);
    surface.set_open(true);
}

fn place_picture(surface: &PluginSettingsSurface<'_>, part: Place) {
    surface.set_frame_x(part.x);
    surface.set_frame_y(part.y);
    surface.set_frame_width(part.width);
    surface.set_frame_height(part.height);
}

/// What the plugin says and asks besides its windows.
fn show_messages(ctx: &BridgeContext, ui: &CloudStream, update: &SettingsUiUpdate) {
    let surface = ui.global::<PluginSettingsSurface>();
    if let Some(toast) = &update.toast {
        surface.set_toast_text(toast.into());
        surface.set_toast_count(surface.get_toast_count().wrapping_add(1));
    }
    if let Some(copied) = &update.copied {
        surface.set_copied_text(copied.into());
        surface.set_copied_count(surface.get_copied_count().wrapping_add(1));
    }
    if let Some(url) = &update.external_url {
        if let Some(host) = host_of_http_url(url) {
            ctx.session.borrow_mut().settings_surface.web_page = Some(url.clone());
            surface.set_web_host(host.into());
        }
    }
    if update.wants_clipboard {
        surface.set_asks_clipboard(true);
    }
}

/// A click beside the phone screen goes back, as a tap beside a window does on a phone.
fn press(ctx: &BridgeContext, x: f32, y: f32) {
    let input = {
        let mut session = ctx.session.borrow_mut();
        let Some(open) = shown_session(&mut session.settings_surface) else {
            return;
        };
        open.is_pressed = is_on_screen(open.place, x, y);
        if open.is_pressed {
            let (x, y) = point_on_screen(open.place, x, y);
            SettingsUiInput::PointerDown { x, y }
        } else {
            SettingsUiInput::Back
        }
    };
    send_input(ctx, input);
}

fn drag(ctx: &BridgeContext, x: f32, y: f32, is_over: bool) {
    let input = {
        let mut session = ctx.session.borrow_mut();
        let open = shown_session(&mut session.settings_surface);
        let Some(open) = open.filter(|open| open.is_pressed) else {
            return;
        };
        open.is_pressed = !is_over;
        let (x, y) = point_on_screen(open.place, x, y);
        if is_over {
            SettingsUiInput::PointerUp { x, y }
        } else {
            SettingsUiInput::PointerMove { x, y }
        }
    };
    send_input(ctx, input);
}

fn shown_session(state: &mut PluginSettingsSurfaceState) -> Option<&mut OpenSession> {
    state.session.as_mut().filter(|open| open.has_shown)
}

/// A point of the app's window on the plugin's screen, if it is on it.
fn on_screen(ctx: &BridgeContext, x: f32, y: f32) -> Option<(f32, f32)> {
    let mut session = ctx.session.borrow_mut();
    let place = shown_session(&mut session.settings_surface)?.place;
    is_on_screen(place, x, y).then(|| point_on_screen(place, x, y))
}

/// The app's window changed: the picture moves at once, the plugin draws for the new size soon.
fn resize(ctx: &BridgeContext, width: f32, height: f32) {
    let Some(ui) = ctx.window() else {
        return;
    };
    let window = AppWindow {
        width,
        height,
        scale: ui.window().scale_factor(),
    };
    let part = {
        let mut session = ctx.session.borrow_mut();
        let Some(open) = session.settings_surface.session.as_mut() else {
            return;
        };
        open.place = screen_place(open.screen, window);
        part_place(open.part, open.screen, open.place)
    };
    place_picture(&ui.global::<PluginSettingsSurface>(), part);
    let spec = SettingsUiOpenSpec {
        width: width.round() as u32,
        height: height.round() as u32,
        scale: window.scale,
    };
    send_input(ctx, SettingsUiInput::Resize(spec));
}

/// Brings a key to the plugin; false when it types something, which arrives as text.
fn send_key(
    ctx: &BridgeContext,
    text: &str,
    down: bool,
    modifiers: SettingsUiKeyModifiers,
) -> bool {
    let Some(ui) = ctx.window() else {
        return false;
    };
    if ui.global::<PluginSettingsSurface>().get_loading() {
        if down && text == "\u{001b}" {
            close_surface(ctx, &ui);
        }
        return true;
    }
    let Some(input) = key_use(text, down, modifiers) else {
        return false;
    };
    send_input(ctx, input);
    true
}

fn send_text(ctx: &BridgeContext, text: &str, as_input: fn(String) -> SettingsUiInput) {
    if !text.is_empty() {
        send_input(ctx, as_input(text.to_owned()));
    }
}

fn send_input(ctx: &BridgeContext, input: SettingsUiInput) {
    let session = ctx.session.borrow();
    if let Some(open) = &session.settings_surface.session {
        // The thread is gone when the session just ended; the answer that says so is on its way.
        let _ = open.inputs.send(input);
    }
}

fn open_web_page(ctx: &BridgeContext) {
    let page = take_web_page(ctx).filter(|url| host_of_http_url(url).is_some());
    if let Some(Err(error)) = page.map(open::that) {
        tracing::warn!(%error, "could not open a plugin's page in the browser");
    }
}

fn take_web_page(ctx: &BridgeContext) -> Option<String> {
    if let Some(ui) = ctx.window() {
        ui.global::<PluginSettingsSurface>().set_web_host("".into());
    }
    ctx.session.borrow_mut().settings_surface.web_page.take()
}

fn stop_asking_for_clipboard(ctx: &BridgeContext) {
    if let Some(ui) = ctx.window() {
        ui.global::<PluginSettingsSurface>()
            .set_asks_clipboard(false);
    }
}

/// Closes the plugin's windows. Its thread saves what changed and loads the plugin anew.
pub(crate) fn close_surface(ctx: &BridgeContext, ui: &CloudStream) {
    let ended = end_session(ctx, ui);
    if ended.is_some() {
        let mut session = ctx.session.borrow_mut();
        session.tickets.cancel(RequestKind::PluginSettings);
    }
}

fn end_session(ctx: &BridgeContext, ui: &CloudStream) -> Option<OpenSession> {
    let ended = ctx.session.borrow_mut().settings_surface.session.take();
    hide_overlay(ui);
    let surface = ui.global::<PluginSettingsSurface>();
    surface.set_frame(Image::default());
    surface.set_asks_clipboard(false);
    ended
}

fn hide_overlay(ui: &CloudStream) {
    let surface = ui.global::<PluginSettingsSurface>();
    surface.set_loading(false);
    if surface.get_open() {
        surface.set_open(false);
        ui.invoke_focus_main();
    }
}

fn show_opening(ui: &CloudStream, file: &str) {
    let surface = ui.global::<PluginSettingsSurface>();
    surface.set_plugin_name(file.trim_end_matches(".cs3").into());
    surface.set_frame(Image::default());
    surface.set_web_host("".into());
    surface.set_toast_text("".into());
    surface.set_asks_clipboard(false);
    surface.set_loading(true);
    surface.set_open(true);
}

fn app_window(ui: &CloudStream) -> AppWindow {
    let scale = ui.window().scale_factor();
    let size = ui.window().size().to_logical(scale);
    AppWindow {
        width: size.width,
        height: size.height,
        scale,
    }
}

/// While a plugin's windows are open the app's own navigation rests; "back" goes to the plugin.
pub(crate) fn surface_takes_key(ctx: &BridgeContext, ui: &CloudStream, key: &str) -> bool {
    let surface = ui.global::<PluginSettingsSurface>();
    if !surface.get_open() {
        return false;
    }
    if key == "back" {
        if surface.get_loading() {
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

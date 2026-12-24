//! The plugin settings modal (docs/PLUGIN_SETTINGS.md): reads a plugin's settings off the UI
//! thread, keeps what the viewer types, saves it and has the plugin reloaded. Answers carry a
//! `PluginSettings` ticket; closing the dialog or opening it for another plugin makes older
//! answers stale.

use app_services::{form_changes, FieldInput, SettingField, SettingsForm, UiServices};
use core_model::InstalledExtension;
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::background_work::spawn_work;
use crate::request_tickets::RequestKind;
use crate::ui_events::UiEvent;
use crate::{CloudStream, PluginSettingRow, PluginSettingsDialog};

use super::bridge_context::BridgeContext;
use super::extension_changes::show_change_done;
use super::plugin_settings_surface::{close_surface, open_surface_or_fallback};

/// A plugin's settings, read for the dialog.
#[derive(Debug)]
pub(crate) struct ListedSettings {
    pub(crate) extension: InstalledExtension,
    pub(crate) form: SettingsForm,
}

/// The dialog's state on the UI thread.
#[derive(Default)]
pub(crate) struct PluginSettingsState {
    extension: Option<InstalledExtension>,
    fields: Vec<SettingField>,
    /// What each field holds now, in field order.
    edited: Vec<String>,
}

/// Connects the dialog's callbacks.
pub(crate) fn wire_plugin_settings_dialog(ctx: &BridgeContext, ui: &CloudStream) {
    let dialog = ui.global::<PluginSettingsDialog>();
    let c = ctx.clone();
    dialog.on_open_for(move |file| open_for(&c, file.to_string()));
    let c = ctx.clone();
    dialog.on_open_stored(move |file| {
        if let Some(ui) = c.window() {
            close_surface(&c, &ui);
            open_form_for(&c, file.to_string());
        }
    });
    let c = ctx.clone();
    dialog.on_edited(move |index, text| {
        let mut session = c.session.borrow_mut();
        let slot = usize::try_from(index)
            .ok()
            .and_then(|index| session.plugin_settings.edited.get_mut(index));
        if let Some(slot) = slot {
            *slot = text.to_string();
        }
    });
    let c = ctx.clone();
    dialog.on_save(move || save(&c));
    let c = ctx.clone();
    dialog.on_cancel(move || {
        if let Some(ui) = c.window() {
            close(&c, &ui);
        }
    });
}

pub(crate) fn open_for(ctx: &BridgeContext, file: String) {
    open_surface_or_fallback(ctx, file);
}

/// Opens the form with the values a plugin stores: when it shows no settings of its own, or the
/// viewer asks for it in the plugin's menu.
pub(crate) fn open_form_for(ctx: &BridgeContext, file: String) {
    let Some(ui) = ctx.window() else {
        return;
    };
    let ticket = ctx.issue_ticket(RequestKind::PluginSettings);
    ctx.session.borrow_mut().plugin_settings = PluginSettingsState::default();
    let dialog = ui.global::<PluginSettingsDialog>();
    dialog.set_plugin_name(file.trim_end_matches(".cs3").into());
    dialog.set_fields(ModelRc::default());
    dialog.set_message("".into());
    dialog.set_hidden_text("".into());
    dialog.set_saving(false);
    dialog.set_loading(true);
    dialog.set_open(true);
    let services = ctx.owned_services();
    let sender = ctx.sender();
    spawn_work("plugin-settings", move || {
        let listed = list_settings(&services, &file);
        sender.send(UiEvent::PluginSettingsListed(ticket, listed));
    });
}

fn list_settings(services: &UiServices, file: &str) -> Result<ListedSettings, String> {
    let extension = services
        .extensions
        .installed()
        .map_err(|error| error.to_string())?
        .into_iter()
        .find(|known| known.file_name == file)
        .ok_or_else(|| "that plugin is no longer installed".to_owned())?;
    let form = services
        .extensions
        .plugin_settings(&extension)
        .map_err(|error| error.to_string())?;
    Ok(ListedSettings { extension, form })
}

/// Shows a plugin's settings when they arrive (the ticket was checked by the dispatcher).
pub(crate) fn show_listed(
    ctx: &BridgeContext,
    ui: &CloudStream,
    listed: Result<ListedSettings, String>,
) {
    let dialog = ui.global::<PluginSettingsDialog>();
    dialog.set_loading(false);
    let listed = match listed {
        Ok(listed) => listed,
        Err(error) => {
            dialog.set_message(format!("The settings could not be read: {error}").into());
            return;
        }
    };
    dialog.set_plugin_name(listed.extension.internal_name.clone().into());
    dialog.set_hidden_text(hidden_text(listed.form.hidden).into());
    dialog.set_message(empty_text(&listed.form).into());
    let rows: Vec<PluginSettingRow> = listed.form.fields.iter().map(row_of).collect();
    dialog.set_fields(ModelRc::new(VecModel::from(rows)));
    let edited = listed
        .form
        .fields
        .iter()
        .map(|field| field.value.clone())
        .collect();
    ctx.session.borrow_mut().plugin_settings = PluginSettingsState {
        extension: Some(listed.extension),
        fields: listed.form.fields,
        edited,
    };
}

fn save(ctx: &BridgeContext) {
    let Some(ui) = ctx.window() else {
        return;
    };
    let dialog = ui.global::<PluginSettingsDialog>();
    if dialog.get_saving() || dialog.get_loading() {
        return;
    }
    let (extension, changes) = {
        let session = ctx.session.borrow();
        let state = &session.plugin_settings;
        (
            state.extension.clone(),
            form_changes(&state.fields, &state.edited),
        )
    };
    let Some(extension) = extension else {
        return;
    };
    let changes = match changes {
        Ok(changes) if changes.is_empty() => return close(ctx, &ui),
        Ok(changes) => changes,
        Err(error) => return dialog.set_message(error.to_string().into()),
    };
    let ticket = ctx.issue_ticket(RequestKind::PluginSettings);
    dialog.set_message("".into());
    dialog.set_saving(true);
    let services = ctx.owned_services();
    let sender = ctx.sender();
    spawn_work("plugin-settings-save", move || {
        let outcome = services
            .extensions
            .save_plugin_settings(&extension, &changes)
            .map(|()| format!("Saved the settings of {}", extension.internal_name))
            .map_err(|error| error.to_string());
        sender.send(UiEvent::PluginSettingsSaved(ticket, outcome));
    });
}

/// A save finished: closes the dialog and refreshes the plugin lists, or says why it failed.
pub(crate) fn show_saved(ctx: &BridgeContext, ui: &CloudStream, outcome: Result<String, String>) {
    let dialog = ui.global::<PluginSettingsDialog>();
    dialog.set_saving(false);
    match outcome {
        Ok(message) => {
            close(ctx, ui);
            show_change_done(ctx, ui, message, false);
        }
        Err(error) => {
            tracing::warn!(%error, "plugin settings were not saved");
            dialog.set_message(format!("Not saved: {error}").into());
        }
    }
}

fn close(ctx: &BridgeContext, ui: &CloudStream) {
    let dialog = ui.global::<PluginSettingsDialog>();
    if dialog.get_saving() {
        // The save runs on; its answer refreshes the lists when it lands.
        return;
    }
    ctx.session
        .borrow_mut()
        .tickets
        .cancel(RequestKind::PluginSettings);
    ctx.session.borrow_mut().plugin_settings = PluginSettingsState::default();
    dialog.set_open(false);
    dialog.set_fields(ModelRc::default());
}

/// The dialog takes every key while it is open; "back" closes it.
pub(crate) fn dialog_takes_key(ctx: &BridgeContext, ui: &CloudStream, key: &str) -> bool {
    if !ui.global::<PluginSettingsDialog>().get_open() {
        return false;
    }
    if key == "back" {
        close(ctx, ui);
    }
    true
}

fn row_of(field: &SettingField) -> PluginSettingRow {
    PluginSettingRow {
        label: field.label.clone().into(),
        help: field.help.clone().into(),
        placeholder: field.placeholder.clone().into(),
        input: input_name(field.input).into(),
        value: field.value.clone().into(),
    }
}

/// The `input` name the Slint row understands.
fn input_name(input: FieldInput) -> &'static str {
    match input {
        FieldInput::Text => "text",
        FieldInput::Secret => "secret",
        FieldInput::Switch => "switch",
        FieldInput::Number => "number",
        FieldInput::List => "list",
    }
}

/// The line under the form about values the plugin keeps for itself.
fn hidden_text(hidden: usize) -> String {
    match hidden {
        0 => String::new(),
        1 => "1 value the plugin keeps for itself (a sign-in, cookies, a cache) is not shown.".to_owned(),
        many => format!("{many} values the plugin keeps for itself (a sign-in, cookies, a cache) are not shown."),
    }
}

fn empty_text(form: &SettingsForm) -> &'static str {
    if form.fields.is_empty() {
        "This plugin has no settings the app can show. A plugin that signs in through its own web page cannot be set up here yet."
    } else {
        ""
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_values_are_counted_in_words() {
        assert_eq!(hidden_text(0), "");
        assert!(hidden_text(1).starts_with("1 value "));
        assert!(hidden_text(3).starts_with("3 values "));
    }

    #[test]
    fn an_empty_form_says_why() {
        assert!(!empty_text(&SettingsForm::default()).is_empty());
    }

    #[test]
    fn every_input_has_a_name_the_dialog_draws() {
        let names: Vec<&str> = [
            FieldInput::Text,
            FieldInput::Secret,
            FieldInput::Switch,
            FieldInput::Number,
            FieldInput::List,
        ]
        .into_iter()
        .map(input_name)
        .collect();
        assert_eq!(names, ["text", "secret", "switch", "number", "list"]);
    }
}

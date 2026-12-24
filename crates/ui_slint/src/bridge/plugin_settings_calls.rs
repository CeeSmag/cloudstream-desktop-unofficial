//! What the thread of an open plugin settings screen does with the plugin runtime and with the
//! browser of the plugin's web pages (`plugin_settings_surface` is the UI thread's side).

use std::sync::mpsc::Receiver;
use std::sync::Mutex;

use app_services::UiServices;
use core_model::{InstalledExtension, PageCommand, PageEvent, SettingsUiInput, SettingsUiOpenSpec};
use plugin_pages::{PageBrowser, PageOrder};

use crate::background_work::UiSender;
use crate::request_tickets::Ticket;
use crate::settings_ui_worker::{run_session, Answer, SettingsUiCalls};
use crate::ui_events::UiEvent;

/// What the thread of a session needs from the app.
pub(super) struct SettingsWork {
    pub(super) services: UiServices,
    pub(super) sender: UiSender,
    pub(super) ticket: Ticket,
    pub(super) spec: SettingsUiOpenSpec,
    /// Shows the plugin's web pages; letting go of it closes them.
    pub(super) browser: Option<PageBrowser>,
}

impl SettingsWork {
    /// Opens the settings of the plugin `file` and stays until they are closed.
    pub(super) fn run(self, file: &str, turn: &Mutex<()>, inputs: &Receiver<SettingsUiInput>) {
        match installed(&self.services, file) {
            Ok(extension) => {
                let calls = PluginCalls {
                    work: self,
                    extension,
                };
                run_session(&calls, turn, inputs, &|answer| calls.work.show(answer));
            }
            Err(error) => self.show(Err(error)),
        }
    }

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

    fn browse(&self, commands: Vec<PageCommand>) {
        if let Some(orders) = self.work.browser.as_ref().map(PageBrowser::orders) {
            let wishes = commands.into_iter().map(PageOrder::Plugin);
            wishes.for_each(|wish| orders.give(wish));
        }
    }

    fn page_events(&self) -> Vec<PageEvent> {
        let events = self.work.browser.as_ref().map(PageBrowser::events);
        let events = events.unwrap_or_default();
        if !events.is_empty() {
            let seen = UiEvent::PluginPagesMoved(self.work.ticket, events.clone());
            self.work.sender.send(seen);
        }
        events
    }
}

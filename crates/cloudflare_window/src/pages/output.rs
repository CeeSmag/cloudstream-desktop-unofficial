//! What the app is told: one line each on the program's output.

use std::io::Write;

use core_model::PageEvent;
use plugin_pages::write_event;

pub(super) struct Output;

impl Output {
    pub(super) fn send(&self, event: &PageEvent) {
        let line = match write_event(event) {
            Ok(line) => line,
            Err(error) => return tracing::warn!(%error, ?event, "could not write an event"),
        };
        let mut out = std::io::stdout().lock();
        if let Err(error) = out.write_all(line.as_bytes()).and_then(|()| out.flush()) {
            // The app is gone; this program ends with its input.
            tracing::debug!(%error, "nobody reads the page browser's events");
        }
    }
}

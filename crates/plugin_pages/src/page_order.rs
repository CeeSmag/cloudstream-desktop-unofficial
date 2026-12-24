//! The lines between the app and the page browser: one JSON object each.

use core_model::{PageCommand, PageEvent};
use serde::{Deserialize, Serialize};

/// Where a page is shown on the app's window. Everything is in real pixels.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PagePlace {
    /// The web view.
    pub page: u32,
    /// Its left edge, from the left edge of the app's window without its frame.
    pub left: i32,
    /// Its top edge, from the top edge of the app's window without its frame.
    pub top: i32,
    /// Its width.
    pub width: u32,
    /// Its height.
    pub height: u32,
    /// How large pages are drawn; 1 is a browser's usual size.
    pub zoom: f32,
}

/// What the app asks of the page browser.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PageOrder {
    /// A wish of the plugin.
    Plugin(PageCommand),
    /// Shows this page there and hides the others; `None` hides all of them. Only the app says
    /// where pages are.
    Show(Option<PagePlace>),
}

/// The line for `order`, with its end.
pub fn write_order(order: &PageOrder) -> serde_json::Result<String> {
    line(order)
}

/// Reads a line of [`write_order`]; the error does not quote it, it may hold a cookie.
pub fn read_order(line: &str) -> Result<PageOrder, String> {
    serde_json::from_str(line).map_err(|error| describe(&error))
}

/// The line for `event`, with its end.
pub fn write_event(event: &PageEvent) -> serde_json::Result<String> {
    line(event)
}

/// Reads a line of the browser's output. `None` for its log, which is text; the error does not
/// quote the line, it may hold a cookie.
pub fn read_event(line: &str) -> Option<Result<PageEvent, String>> {
    line.starts_with('{')
        .then(|| serde_json::from_str(line).map_err(|error| describe(&error)))
}

/// JSON has no line breaks of its own, so one object is one line.
fn line(value: &impl Serialize) -> serde_json::Result<String> {
    serde_json::to_string(value).map(|text| text + "\n")
}

fn describe(error: &serde_json::Error) -> String {
    format!("{:?} error at column {}", error.classify(), error.column())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orders_and_events_survive_the_trip() {
        let place = PagePlace {
            page: 2,
            left: -5,
            top: 40,
            width: 300,
            height: 500,
            zoom: 1.25,
        };
        let html = PageCommand::ShowHtml {
            page: 2,
            base_url: None,
            html: "<p>\nä</p>".into(),
            settings: core_model::PageSettings::default(),
        };
        for order in [
            PageOrder::Plugin(html),
            PageOrder::Show(Some(place)),
            PageOrder::Show(None),
        ] {
            let line = write_order(&order).expect("a line");
            assert_eq!(line.matches('\n').count(), 1, "{line}");
            assert_eq!(read_order(line.trim_end()), Ok(order));
        }
        let event = PageEvent::Started {
            page: 2,
            url: "https://site.test/".into(),
        };
        let line = write_event(&event).expect("a line");
        assert_eq!(read_event(line.trim_end()), Some(Ok(event)));
    }

    #[test]
    fn log_lines_are_not_events() {
        assert_eq!(read_event("2026-01-01  INFO page browser ready"), None);
        assert_eq!(read_event(""), None);
    }

    #[test]
    fn an_unreadable_line_is_not_quoted() {
        let error = read_order(r#"{"plugin":{"kind":"setCookie","cookie":"s3cret"}}"#)
            .expect_err("no cookie");
        assert!(!error.contains("s3cret"), "{error}");
        let error = read_event(r#"{"kind":"cookies","cookies":"s3cret"}"#).expect("an event");
        assert!(!error.expect_err("no cookies").contains("s3cret"));
    }
}

//! The browser's further reports about a check's page, listened to only for the detailed log.
//!
//! They come from the DevTools domains the check uses anyway; nothing is switched on for them, and
//! the page cannot tell. `page_notes` reduces each one to what may be logged.

use std::time::SystemTime;

use windows_webview::ProcessFailedKind;

use super::*;
use crate::page_notes::{PageNote, Traffic, NETWORK_EVENTS};

/// Listens in; the check goes on without the reports when that fails.
pub(super) fn listen(native: &WebViewHost, observer: &Rc<Observer>) {
    if let Err(error) = subscribe(native, observer) {
        tracing::debug!(%error, "the detailed log lacks what the browser reports of its requests");
    }
}

fn subscribe(native: &WebViewHost, observer: &Rc<Observer>) -> windows_webview::Result<()> {
    let site = observer.source.target.host_str().unwrap_or_default();
    let traffic = Rc::new(RefCell::new(Traffic::new(site)));
    for name in NETWORK_EVENTS {
        let (traffic, observer) = (Rc::clone(&traffic), Rc::clone(observer));
        let heard = native
            .webview()
            .on_dev_tools_protocol_event(name, move |args| {
                let Ok(event) = serde_json::from_str(&args.parameter_object_as_json()) else {
                    return;
                };
                let frame = observer.frame.borrow();
                let note = traffic
                    .borrow_mut()
                    .hear(name, &event, &frame, SystemTime::now());
                if let Some(note) = note {
                    observer.source.send(BrowserEvent::Note(note));
                }
            })?;
        native.retain_all([heard]);
    }
    let source = observer.source.clone();
    native.retain_all([native.webview().on_process_failed(move |args| {
        let what = process_words(args.kind()).to_owned();
        source.send(BrowserEvent::Note(PageNote::ProcessEnded(what)));
    })?]);
    Ok(())
}

fn process_words(kind: ProcessFailedKind) -> &'static str {
    match kind {
        ProcessFailedKind::BrowserProcessExited => "the whole browser",
        ProcessFailedKind::RenderProcessExited => "the page's",
        ProcessFailedKind::RenderProcessUnresponsive => "the page's, which no longer responds",
        ProcessFailedKind::FrameRenderProcessExited => "that of a frame in the page",
        ProcessFailedKind::GpuProcessExited => "the drawing one",
        _ => "a helper of the browser",
    }
}

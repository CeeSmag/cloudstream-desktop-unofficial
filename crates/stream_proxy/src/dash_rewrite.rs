//! Rewrites MPEG-DASH MPD manifests so every media, initialization, segment-template, and
//! license URL goes through the local proxy. Pure text-in / text-out (no I/O).

use std::collections::HashSet;
use std::io::Cursor;

use quick_xml::events::{BytesEnd, BytesStart, BytesText, Event};
use quick_xml::{Reader, Writer};

use crate::dash_template::DashTemplate;
use crate::entry_kind::EntryKind;
use crate::hls_rewrite::RewriteError;
use crate::resolve_reference::resolve_reference;
use crate::url_parts::is_http;

/// Registers a static address or a `DashTemplate` and returns its proxied address.
pub(crate) trait DashRegistrar {
    fn register_static(&mut self, url: &str, kind: EntryKind) -> Option<String>;
    fn register_template(&mut self, template: DashTemplate) -> Option<String>;
}

/// Rewrites an MPD XML document against `base` (the manifest's final URL after redirects).
pub(crate) fn rewrite_mpd(
    xml: &str,
    base: &str,
    registrar: &mut dyn DashRegistrar,
) -> Result<String, RewriteError> {
    if !is_http(base) {
        return Err(RewriteError::BadBase);
    }
    let has_child_segments = scan_segment_containers(xml)?;
    let mut reader = Reader::from_str(xml);
    let mut writer = Writer::new(Cursor::new(Vec::with_capacity(xml.len())));
    let mut state = RewriteState::new(base, has_child_segments);
    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Eof) => break,
            Ok(event) => handle_event(event, &mut state, registrar, &mut writer)?,
            Err(_) => return Err(RewriteError::NotAPlaylist),
        }
        buf.clear();
    }
    if !state.saw_mpd_root {
        return Err(RewriteError::NotAPlaylist);
    }
    String::from_utf8(writer.into_inner().into_inner()).map_err(|_| RewriteError::NotAPlaylist)
}

/// Pass 1: returns the element IDs of containers (`MPD`, `Period`, `AdaptationSet`,
/// `Representation`) that contain a `<SegmentTemplate>` or `<SegmentList>` anywhere beneath them.
fn scan_segment_containers(xml: &str) -> Result<HashSet<usize>, RewriteError> {
    let mut reader = Reader::from_str(xml);
    let mut stack: Vec<(usize, bool)> = Vec::new();
    let mut has_segments = HashSet::new();
    let mut next_id = 0usize;
    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Eof) => break,
            Ok(Event::Start(ref start)) => {
                let id = next_id;
                next_id += 1;
                let name = local_name_string(start.name().as_ref());
                let seg = is_segment_holder(&name);
                if seg {
                    for (ancestor, _) in &stack {
                        has_segments.insert(*ancestor);
                    }
                    has_segments.insert(id);
                }
                stack.push((id, seg));
            }
            Ok(Event::Empty(ref start)) => {
                let name = local_name_string(start.name().as_ref());
                if is_segment_holder(&name) {
                    for (ancestor, _) in &stack {
                        has_segments.insert(*ancestor);
                    }
                }
            }
            Ok(Event::End(_)) => {
                stack.pop();
            }
            Ok(_) => {}
            Err(_) => return Err(RewriteError::NotAPlaylist),
        }
        buf.clear();
    }
    Ok(has_segments)
}

fn is_segment_holder(local_name: &str) -> bool {
    matches!(local_name, "SegmentTemplate" | "SegmentList")
}

fn is_base_scope(local_name: &str) -> bool {
    matches!(
        local_name,
        "MPD" | "Period" | "AdaptationSet" | "Representation"
    )
}

struct ScopeFrame {
    id: usize,
    name: String,
    base_url: String,
}

enum TextCapture {
    BaseUrl(String),
    LicenseUrl { tag: String, text: String },
}

struct RewriteState {
    scopes: Vec<ScopeFrame>,
    root_base: String,
    has_child_segments: HashSet<usize>,
    next_id: usize,
    saw_mpd_root: bool,
    in_content_protection: usize,
    capture: Option<TextCapture>,
}

impl RewriteState {
    fn new(base: &str, has_child_segments: HashSet<usize>) -> Self {
        Self {
            scopes: Vec::new(),
            root_base: base.to_owned(),
            has_child_segments,
            next_id: 0,
            saw_mpd_root: false,
            in_content_protection: 0,
            capture: None,
        }
    }

    fn current_base(&self) -> &str {
        self.scopes
            .last()
            .map_or(self.root_base.as_str(), |scope| scope.base_url.as_str())
    }

    fn current_scope_is_leaf_media(&self) -> bool {
        self.scopes.last().is_some_and(|scope| {
            scope.name == "Representation" && !self.has_child_segments.contains(&scope.id)
        })
    }
}

fn handle_event(
    event: Event<'_>,
    state: &mut RewriteState,
    registrar: &mut dyn DashRegistrar,
    writer: &mut Writer<Cursor<Vec<u8>>>,
) -> Result<(), RewriteError> {
    match event {
        Event::Start(start) => handle_start(start, state, registrar, writer),
        Event::Empty(empty) => handle_empty(empty, state, registrar, writer),
        Event::End(end) => handle_end(end, state, registrar, writer),
        Event::Text(text) => handle_text(text, state, writer),
        Event::CData(cdata) => handle_cdata(cdata, state, writer),
        other => write_event(writer, other),
    }
}

fn handle_start(
    start: BytesStart<'_>,
    state: &mut RewriteState,
    registrar: &mut dyn DashRegistrar,
    writer: &mut Writer<Cursor<Vec<u8>>>,
) -> Result<(), RewriteError> {
    let id = state.next_id;
    state.next_id += 1;
    let raw_name = String::from_utf8_lossy(start.name().as_ref()).into_owned();
    let local = local_name_string(start.name().as_ref());
    if !state.saw_mpd_root && local == "MPD" {
        state.saw_mpd_root = true;
    }
    if local == "BaseURL" {
        state.capture = Some(TextCapture::BaseUrl(String::new()));
        return Ok(());
    }
    if state.in_content_protection > 0 && local.eq_ignore_ascii_case("laurl") {
        state.capture = Some(TextCapture::LicenseUrl {
            tag: raw_name,
            text: String::new(),
        });
        return Ok(());
    }
    if local == "ContentProtection" {
        state.in_content_protection += 1;
    }
    if is_base_scope(&local) {
        let base_url = state.current_base().to_owned();
        state.scopes.push(ScopeFrame {
            id,
            name: local.clone(),
            base_url,
        });
    }
    let rewritten = rewrite_element_attrs(&start, &local, state.current_base(), registrar)?;
    write_event(writer, Event::Start(rewritten))
}

fn handle_empty(
    empty: BytesStart<'_>,
    state: &mut RewriteState,
    registrar: &mut dyn DashRegistrar,
    writer: &mut Writer<Cursor<Vec<u8>>>,
) -> Result<(), RewriteError> {
    let local = local_name_string(empty.name().as_ref());
    if !state.saw_mpd_root && local == "MPD" {
        state.saw_mpd_root = true;
    }
    let rewritten = rewrite_element_attrs(&empty, &local, state.current_base(), registrar)?;
    write_event(writer, Event::Empty(rewritten))
}

fn handle_end(
    end: BytesEnd<'_>,
    state: &mut RewriteState,
    registrar: &mut dyn DashRegistrar,
    writer: &mut Writer<Cursor<Vec<u8>>>,
) -> Result<(), RewriteError> {
    let local = local_name_string(end.name().as_ref());
    if let Some(captured) = state.capture.take() {
        return finish_captured_text(captured, state, registrar, writer);
    }
    if local == "ContentProtection" {
        state.in_content_protection = state.in_content_protection.saturating_sub(1);
    }
    if is_base_scope(&local) {
        state.scopes.pop();
    }
    write_event(writer, Event::End(end))
}

fn finish_captured_text(
    captured: TextCapture,
    state: &mut RewriteState,
    registrar: &mut dyn DashRegistrar,
    writer: &mut Writer<Cursor<Vec<u8>>>,
) -> Result<(), RewriteError> {
    match captured {
        TextCapture::BaseUrl(text) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                return Ok(());
            }
            let resolved = resolve_http_url(state.current_base(), trimmed)?;
            if let Some(scope) = state.scopes.last_mut() {
                scope.base_url = resolved.clone();
            }
            if state.current_scope_is_leaf_media() {
                let proxied = register_maybe_template(&resolved, EntryKind::Segment, registrar)?;
                write_text_element(writer, "BaseURL", &proxied)?;
            }
            Ok(())
        }
        TextCapture::LicenseUrl { tag, text } => {
            let trimmed = text.trim();
            let value = if trimmed.is_empty() {
                String::new()
            } else {
                let resolved = resolve_http_url(state.current_base(), trimmed)?;
                register_static_url(&resolved, EntryKind::Key, registrar)?
            };
            write_text_element(writer, &tag, &value)
        }
    }
}

fn handle_text(
    text: BytesText<'_>,
    state: &mut RewriteState,
    writer: &mut Writer<Cursor<Vec<u8>>>,
) -> Result<(), RewriteError> {
    if let Some(capture) = state.capture.as_mut() {
        let raw = text
            .xml_content(quick_xml::XmlVersion::default())
            .map_err(|_| RewriteError::NotAPlaylist)?;
        let decoded = quick_xml::escape::unescape(&raw).map_err(|_| RewriteError::NotAPlaylist)?;
        match capture {
            TextCapture::BaseUrl(buf) | TextCapture::LicenseUrl { text: buf, .. } => {
                buf.push_str(&decoded);
            }
        }
        return Ok(());
    }
    write_event(writer, Event::Text(text))
}

fn handle_cdata(
    cdata: quick_xml::events::BytesCData<'_>,
    state: &mut RewriteState,
    writer: &mut Writer<Cursor<Vec<u8>>>,
) -> Result<(), RewriteError> {
    if let Some(capture) = state.capture.as_mut() {
        let decoded = String::from_utf8_lossy(cdata.as_ref());
        match capture {
            TextCapture::BaseUrl(buf) | TextCapture::LicenseUrl { text: buf, .. } => {
                buf.push_str(&decoded);
            }
        }
        return Ok(());
    }
    write_event(writer, Event::CData(cdata))
}

fn rewrite_element_attrs(
    element: &BytesStart<'_>,
    local: &str,
    base: &str,
    registrar: &mut dyn DashRegistrar,
) -> Result<BytesStart<'static>, RewriteError> {
    let name_bytes = element.name().as_ref().to_vec();
    let name_str = String::from_utf8_lossy(&name_bytes).into_owned();
    let mut rebuilt = BytesStart::new(name_str);
    for attr in element.attributes() {
        let attr = attr.map_err(|_| RewriteError::NotAPlaylist)?;
        let key = String::from_utf8_lossy(attr.key.as_ref()).into_owned();
        let value = attr
            .normalized_value(quick_xml::XmlVersion::default())
            .map_err(|_| RewriteError::NotAPlaylist)?
            .into_owned();
        let new_val = match attr_kind_to_rewrite(local, &key) {
            Some(AttrRule::Template(kind)) => {
                let resolved = resolve_http_url(base, value.trim())?;
                register_maybe_template(&resolved, kind, registrar)?
            }
            Some(AttrRule::Static(kind)) => {
                let resolved = resolve_http_url(base, value.trim())?;
                register_static_url(&resolved, kind, registrar)?
            }
            None => value,
        };
        rebuilt.push_attribute((key.as_str(), new_val.as_str()));
    }
    Ok(rebuilt)
}

enum AttrRule {
    Template(EntryKind),
    Static(EntryKind),
}

fn attr_kind_to_rewrite(element_local: &str, attr_key: &str) -> Option<AttrRule> {
    let key_local = attr_key.rsplit(':').next().unwrap_or(attr_key);
    match (element_local, key_local) {
        ("SegmentTemplate", "media") => Some(AttrRule::Template(EntryKind::Segment)),
        ("SegmentTemplate", "initialization") => Some(AttrRule::Template(EntryKind::Init)),
        ("SegmentURL", "media" | "index") => Some(AttrRule::Static(EntryKind::Segment)),
        ("Initialization" | "RepresentationIndex", "sourceURL") => {
            Some(AttrRule::Static(EntryKind::Init))
        }
        ("ContentProtection", key) if key.eq_ignore_ascii_case("licenseUrl") => {
            Some(AttrRule::Static(EntryKind::Key))
        }
        _ => None,
    }
}

fn resolve_http_url(base: &str, reference: &str) -> Result<String, RewriteError> {
    let resolved = resolve_reference(base, reference)
        .ok_or_else(|| RewriteError::UnsupportedAddress(reference.to_owned()))?;
    if !is_http(&resolved) {
        return Err(RewriteError::UnsupportedAddress(resolved));
    }
    Ok(resolved)
}

fn register_static_url(
    url: &str,
    kind: EntryKind,
    registrar: &mut dyn DashRegistrar,
) -> Result<String, RewriteError> {
    registrar
        .register_static(url, kind)
        .ok_or(RewriteError::TooManyAddresses)
}

fn register_maybe_template(
    url: &str,
    kind: EntryKind,
    registrar: &mut dyn DashRegistrar,
) -> Result<String, RewriteError> {
    match DashTemplate::parse(url, kind)? {
        Some(template) => registrar
            .register_template(template)
            .ok_or(RewriteError::TooManyAddresses),
        None => register_static_url(url, kind, registrar),
    }
}

fn write_text_element(
    writer: &mut Writer<Cursor<Vec<u8>>>,
    tag: &str,
    text: &str,
) -> Result<(), RewriteError> {
    write_event(writer, Event::Start(BytesStart::new(tag)))?;
    write_event(writer, Event::Text(BytesText::new(text)))?;
    write_event(writer, Event::End(BytesEnd::new(tag)))
}

fn write_event(writer: &mut Writer<Cursor<Vec<u8>>>, event: Event<'_>) -> Result<(), RewriteError> {
    writer
        .write_event(event)
        .map_err(|_| RewriteError::NotAPlaylist)
}

fn local_name_string(raw: &[u8]) -> String {
    let text = String::from_utf8_lossy(raw);
    text.rsplit(':').next().unwrap_or(&text).to_owned()
}

#[cfg(test)]
#[path = "dash_rewrite_tests.rs"]
mod tests;

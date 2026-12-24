//! JSON-lines RPC codecs and bounded zlib-RGBA frame decoding for live plugin settings UIs.

use std::io::Read;
use std::path::Path;
use std::time::Duration;

use core_model::{
    PageCommand, PageView, SettingsUiFrame, SettingsUiInput, SettingsUiMode, SettingsUiOpenSpec,
    SettingsUiScreen, SettingsUiUpdate,
};
use extension_api::GatewayError;
use flate2::read::ZlibDecoder;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::base64_decode::decode_base64;
use crate::{RpcProviderGateway, RpcTransport};

/// Maximum physical width or height accepted from a sidecar frame (prevents oversized allocations).
const MAX_FRAME_DIMENSION: u32 = 1920;
/// Maximum decompressed RGBA8888 payload accepted (`1920 * 1920 * 4` ≈ 14.7 MiB).
const MAX_RGBA_BYTES: usize = 16 * 1024 * 1024;
/// Screen pixels per logical pixel of the app's window that make sense.
const MIN_SCALE: f32 = 0.25;
const MAX_SCALE: f32 = 4.0;
/// Timeout for opening a settings UI (allows first-time Skiko/Compose init).
const SETTINGS_UI_OPEN_TIMEOUT: Duration = Duration::from_secs(30);
/// Timeout for a single UI input, poll, or close call.
const SETTINGS_UI_STEP_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireFrame {
    #[serde(default)]
    x: u32,
    #[serde(default)]
    y: u32,
    width: u32,
    height: u32,
    zlib_rgba_base64: String,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct WireUpdate {
    #[serde(default)]
    session_id: String,
    #[serde(default)]
    mode: String,
    #[serde(default)]
    open: bool,
    #[serde(default)]
    dirty: bool,
    #[serde(default)]
    has_more_frames: bool,
    #[serde(default)]
    screen_width: u32,
    #[serde(default)]
    screen_height: u32,
    #[serde(default)]
    scale: f32,
    #[serde(default)]
    backdrop: f32,
    #[serde(default)]
    frame: Option<WireFrame>,
    #[serde(default)]
    toast: Option<String>,
    #[serde(default)]
    external_url: Option<String>,
    #[serde(default)]
    copied: Option<String>,
    #[serde(default)]
    wants_clipboard: bool,
    #[serde(default)]
    restart: bool,
    #[serde(default)]
    pages: Vec<Value>,
    #[serde(default)]
    page_view: Option<PageView>,
}

impl<T: RpcTransport> RpcProviderGateway<T> {
    pub(crate) fn open_settings_ui_rpc(
        &self,
        path: &Path,
        spec: SettingsUiOpenSpec,
    ) -> Result<SettingsUiUpdate, GatewayError> {
        let params = json!({
            "path": path.to_string_lossy(),
            "width": spec.width,
            "height": spec.height,
            "scale": spec.scale,
            "showsPages": spec.shows_pages,
        });
        let wire: WireUpdate =
            self.call_typed("open_plugin_settings_ui", params, SETTINGS_UI_OPEN_TIMEOUT)?;
        decode_update("open_plugin_settings_ui", wire)
    }

    pub(crate) fn input_settings_ui_rpc(
        &self,
        session_id: &str,
        input: &SettingsUiInput,
    ) -> Result<SettingsUiUpdate, GatewayError> {
        let params = encode_input(session_id, input);
        let wire: WireUpdate =
            self.call_typed("input_plugin_settings_ui", params, SETTINGS_UI_STEP_TIMEOUT)?;
        decode_update("input_plugin_settings_ui", wire)
    }

    pub(crate) fn poll_settings_ui_rpc(
        &self,
        session_id: &str,
    ) -> Result<SettingsUiUpdate, GatewayError> {
        let params = json!({ "sessionId": session_id });
        let wire: WireUpdate =
            self.call_typed("poll_plugin_settings_ui", params, SETTINGS_UI_STEP_TIMEOUT)?;
        decode_update("poll_plugin_settings_ui", wire)
    }

    pub(crate) fn close_settings_ui_rpc(
        &self,
        session_id: &str,
    ) -> Result<SettingsUiUpdate, GatewayError> {
        let params = json!({ "sessionId": session_id });
        let wire: WireUpdate =
            self.call_typed("close_plugin_settings_ui", params, SETTINGS_UI_STEP_TIMEOUT)?;
        decode_update("close_plugin_settings_ui", wire)
    }
}

pub(crate) fn encode_input(session_id: &str, input: &SettingsUiInput) -> Value {
    match input {
        SettingsUiInput::PointerDown { x, y } => encode_pointer(session_id, "pointer_down", *x, *y),
        SettingsUiInput::PointerMove { x, y } => encode_pointer(session_id, "pointer_move", *x, *y),
        SettingsUiInput::PointerUp { x, y } => encode_pointer(session_id, "pointer_up", *x, *y),
        SettingsUiInput::Scroll {
            x,
            y,
            delta_x,
            delta_y,
        } => json!({
            "sessionId": session_id, "kind": "scroll",
            "x": x, "y": y, "deltaX": delta_x, "deltaY": delta_y
        }),
        SettingsUiInput::KeyDown { .. } | SettingsUiInput::KeyUp { .. } => {
            encode_key(session_id, input)
        }
        SettingsUiInput::Text(text) => {
            json!({ "sessionId": session_id, "kind": "text", "text": text })
        }
        SettingsUiInput::Paste(text) => {
            json!({ "sessionId": session_id, "kind": "paste", "text": text })
        }
        SettingsUiInput::Clipboard(text) => {
            json!({ "sessionId": session_id, "kind": "clipboard", "text": text })
        }
        SettingsUiInput::Back => json!({ "sessionId": session_id, "kind": "back" }),
        SettingsUiInput::Resize(spec) => json!({
            "sessionId": session_id, "kind": "resize",
            "width": spec.width, "height": spec.height, "scale": spec.scale
        }),
        SettingsUiInput::Pages(events) => {
            json!({ "sessionId": session_id, "kind": "pages", "events": events })
        }
    }
}

fn encode_pointer(session_id: &str, kind: &str, x: f32, y: f32) -> Value {
    json!({ "sessionId": session_id, "kind": kind, "x": x, "y": y })
}

fn encode_key(session_id: &str, input: &SettingsUiInput) -> Value {
    let (kind, key, text, modifiers) = match input {
        SettingsUiInput::KeyDown {
            key,
            text,
            modifiers,
        } => ("key_down", key.as_str(), text.as_str(), *modifiers),
        SettingsUiInput::KeyUp {
            key,
            text,
            modifiers,
        } => ("key_up", key.as_str(), text.as_str(), *modifiers),
        _ => return Value::Null,
    };
    json!({
        "sessionId": session_id,
        "kind": kind,
        "key": key,
        "text": text,
        "ctrl": modifiers.ctrl,
        "shift": modifiers.shift,
        "alt": modifiers.alt,
        "meta": modifiers.meta,
    })
}

fn decode_update(method: &str, wire: WireUpdate) -> Result<SettingsUiUpdate, GatewayError> {
    let screen = decode_screen(&wire);
    let page_view = wire.page_view.and_then(|view| decode_view(view, screen));
    let frame = wire
        .frame
        .map(|f| decode_frame(method, screen, f))
        .transpose()?;
    Ok(SettingsUiUpdate {
        session_id: wire.session_id,
        mode: parse_mode(&wire.mode),
        open: wire.open,
        dirty: wire.dirty,
        has_more_frames: wire.has_more_frames,
        screen,
        frame,
        toast: wire.toast.filter(|t| !t.trim().is_empty()),
        external_url: wire.external_url.filter(|u| !u.trim().is_empty()),
        copied: wire.copied.filter(|text| !text.is_empty()),
        wants_clipboard: wire.wants_clipboard,
        restart: wire.restart,
        pages: wire.pages.into_iter().filter_map(decode_page).collect(),
        page_view,
    })
}

fn decode_page(command: Value) -> Option<PageCommand> {
    serde_json::from_value(command)
        .map_err(|_| tracing::warn!("a plugin's wish for its web page was not understood"))
        .ok()
}

/// The part of the page's place that is on the screen.
fn decode_view(view: PageView, screen: SettingsUiScreen) -> Option<PageView> {
    let width = view.width.min(screen.width.saturating_sub(view.x));
    let height = view.height.min(screen.height.saturating_sub(view.y));
    let zoom = if view.zoom.is_finite() {
        view.zoom
    } else {
        1.0
    };
    (width > 0 && height > 0).then_some(PageView {
        width,
        height,
        zoom: zoom.clamp(MIN_SCALE, MAX_SCALE),
        ..view
    })
}

/// The screen's numbers, made harmless: they place and darken things in the app's window.
fn decode_screen(wire: &WireUpdate) -> SettingsUiScreen {
    let or = |value: f32, instead: f32| if value.is_finite() { value } else { instead };
    SettingsUiScreen {
        width: wire.screen_width.min(MAX_FRAME_DIMENSION),
        height: wire.screen_height.min(MAX_FRAME_DIMENSION),
        scale: or(wire.scale, 1.0).clamp(MIN_SCALE, MAX_SCALE),
        backdrop: or(wire.backdrop, 0.0).clamp(0.0, 1.0),
    }
}

fn parse_mode(mode: &str) -> SettingsUiMode {
    match mode {
        "compose" => SettingsUiMode::Compose,
        "views" => SettingsUiMode::Views,
        "waiting" => SettingsUiMode::Waiting,
        _ => SettingsUiMode::None,
    }
}

fn decode_frame(
    method: &str,
    screen: SettingsUiScreen,
    wire: WireFrame,
) -> Result<SettingsUiFrame, GatewayError> {
    let expected = expected_rgba_len(method, wire.width, wire.height)?;
    let is_on_screen = wire.x.saturating_add(wire.width) <= screen.width
        && wire.y.saturating_add(wire.height) <= screen.height;
    if !is_on_screen {
        return Err(GatewayError::Decode {
            method: method.to_owned(),
            reason: "the frame reaches out of its screen".to_owned(),
        });
    }
    let compressed =
        decode_base64(&wire.zlib_rgba_base64).map_err(|reason| GatewayError::Decode {
            method: method.to_owned(),
            reason: format!("invalid frame base64: {reason}"),
        })?;
    let rgba = inflate_bounded(method, &compressed, expected)?;
    Ok(SettingsUiFrame {
        x: wire.x,
        y: wire.y,
        width: wire.width,
        height: wire.height,
        rgba,
    })
}

fn expected_rgba_len(method: &str, width: u32, height: u32) -> Result<usize, GatewayError> {
    if width == 0 || height == 0 || width > MAX_FRAME_DIMENSION || height > MAX_FRAME_DIMENSION {
        return Err(GatewayError::Decode {
            method: method.to_owned(),
            reason: format!("frame dimensions out of bounds: {width}x{height}"),
        });
    }
    let pixels = (width as usize)
        .checked_mul(height as usize)
        .and_then(|count| count.checked_mul(4))
        .filter(|bytes| *bytes <= MAX_RGBA_BYTES)
        .ok_or_else(|| GatewayError::Decode {
            method: method.to_owned(),
            reason: format!("frame byte size exceeds cap for {width}x{height}"),
        })?;
    Ok(pixels)
}

fn inflate_bounded(
    method: &str,
    compressed: &[u8],
    expected: usize,
) -> Result<Vec<u8>, GatewayError> {
    let limit = u64::try_from(expected.saturating_add(1)).unwrap_or(u64::MAX);
    let mut decoder = ZlibDecoder::new(compressed).take(limit);
    let mut rgba = Vec::with_capacity(expected);
    decoder
        .read_to_end(&mut rgba)
        .map_err(|source| GatewayError::Decode {
            method: method.to_owned(),
            reason: format!("failed to inflate settings frame: {source}"),
        })?;
    if rgba.len() != expected {
        return Err(GatewayError::Decode {
            method: method.to_owned(),
            reason: format!(
                "inflated settings frame size {} did not match expected {expected}",
                rgba.len()
            ),
        });
    }
    Ok(rgba)
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::write::ZlibEncoder;
    use flate2::Compression;
    use std::io::Write;

    const LARGE: SettingsUiScreen = SettingsUiScreen {
        width: MAX_FRAME_DIMENSION,
        height: MAX_FRAME_DIMENSION,
        scale: 1.0,
        backdrop: 0.0,
    };

    fn encode_b64(bytes: &[u8]) -> String {
        const TABLE: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        let mut i = 0;
        while i < bytes.len() {
            let b0 = bytes[i];
            let b1 = if i + 1 < bytes.len() { bytes[i + 1] } else { 0 };
            let b2 = if i + 2 < bytes.len() { bytes[i + 2] } else { 0 };
            out.push(TABLE[(b0 >> 2) as usize] as char);
            out.push(TABLE[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
            if i + 1 < bytes.len() {
                out.push(TABLE[(((b1 & 0x0f) << 2) | (b2 >> 6)) as usize] as char);
            } else {
                out.push('=');
            }
            if i + 2 < bytes.len() {
                out.push(TABLE[(b2 & 0x3f) as usize] as char);
            } else {
                out.push('=');
            }
            i += 3;
        }
        out
    }

    fn zlib_b64(raw: &[u8]) -> String {
        let mut enc = ZlibEncoder::new(Vec::new(), Compression::fast());
        enc.write_all(raw).expect("write");
        let compressed = enc.finish().expect("finish");
        encode_b64(&compressed)
    }

    #[test]
    fn decode_update_inflates_valid_frame_and_maps_fields() {
        let pixels = vec![0x11, 0x22, 0x33, 0xff, 0x44, 0x55, 0x66, 0xff];
        let wire = WireUpdate {
            session_id: "ui-7".to_owned(),
            mode: "compose".to_owned(),
            open: true,
            dirty: true,
            has_more_frames: true,
            screen_width: 10,
            screen_height: 20,
            scale: 1.5,
            backdrop: 0.6,
            frame: Some(WireFrame {
                x: 8,
                y: 19,
                width: 2,
                height: 1,
                zlib_rgba_base64: zlib_b64(&pixels),
            }),
            toast: Some("Saved".to_owned()),
            external_url: Some("https://example.test/login".to_owned()),
            copied: Some("backup".to_owned()),
            wants_clipboard: true,
            restart: true,
            pages: Vec::new(),
            page_view: None,
        };
        let update = decode_update("open_plugin_settings_ui", wire).expect("decode");
        assert_eq!(update.session_id, "ui-7");
        assert_eq!(update.mode, SettingsUiMode::Compose);
        assert!(update.open && update.dirty && update.has_more_frames);
        let screen = SettingsUiScreen {
            width: 10,
            height: 20,
            scale: 1.5,
            backdrop: 0.6,
        };
        assert_eq!(update.screen, screen);
        let frame = update.frame.expect("frame");
        assert_eq!((frame.x, frame.y, frame.rgba), (8, 19, pixels));
        assert_eq!(update.copied.as_deref(), Some("backup"));
        assert!(update.wants_clipboard && update.restart);
        assert_eq!(update.toast.as_deref(), Some("Saved"));
        assert_eq!(
            update.external_url.as_deref(),
            Some("https://example.test/login")
        );
    }

    #[test]
    fn decode_frame_rejects_oversized_dimensions_and_zip_bombs() {
        let oversized = WireFrame {
            x: 0,
            y: 0,
            width: 4000,
            height: 4000,
            zlib_rgba_base64: String::new(),
        };
        assert!(decode_frame("poll_plugin_settings_ui", LARGE, oversized).is_err());

        // Compressed payload expands to 64 bytes while header claims 1x1 (4 bytes).
        let bomb = WireFrame {
            x: 0,
            y: 0,
            width: 1,
            height: 1,
            zlib_rgba_base64: zlib_b64(&[0u8; 64]),
        };
        assert!(decode_frame("poll_plugin_settings_ui", LARGE, bomb).is_err());
    }

    #[test]
    fn a_frame_that_reaches_out_of_its_screen_is_refused() {
        let at = |x, y| WireFrame {
            x,
            y,
            width: 2,
            height: 1,
            zlib_rgba_base64: zlib_b64(&[0u8; 8]),
        };
        let screen = SettingsUiScreen {
            width: 4,
            height: 4,
            ..LARGE
        };
        assert!(decode_frame("poll", screen, at(2, 3)).is_ok());
        assert!(decode_frame("poll", screen, at(3, 3)).is_err());
        assert!(decode_frame("poll", screen, at(2, 4)).is_err());
        assert!(decode_frame("poll", screen, at(u32::MAX, 0)).is_err());
    }

    #[test]
    fn a_screen_with_senseless_numbers_is_made_harmless() {
        let screen = decode_screen(&WireUpdate {
            screen_width: 90_000,
            screen_height: 3,
            scale: f32::NAN,
            backdrop: 7.0,
            ..WireUpdate::default()
        });
        let harmless = SettingsUiScreen {
            width: MAX_FRAME_DIMENSION,
            height: 3,
            scale: 1.0,
            backdrop: 1.0,
        };
        assert_eq!(screen, harmless);
    }

    #[test]
    fn every_mode_the_sidecar_names_is_known() {
        assert_eq!(parse_mode("views"), SettingsUiMode::Views);
        assert_eq!(parse_mode("waiting"), SettingsUiMode::Waiting);
        assert_eq!(parse_mode("none"), SettingsUiMode::None);
    }

    #[test]
    fn encode_input_serializes_scroll_paste_and_resize() {
        let scroll = encode_input(
            "ui-1",
            &SettingsUiInput::Scroll {
                x: 10.0,
                y: 20.0,
                delta_x: 0.0,
                delta_y: -3.0,
            },
        );
        assert_eq!(scroll["kind"], "scroll");
        assert_eq!(scroll["deltaY"], -3.0);

        let paste = encode_input("ui-1", &SettingsUiInput::Paste("tok".to_owned()));
        assert_eq!(paste["kind"], "paste");
        assert_eq!(paste["text"], "tok");

        let handed = encode_input("ui-1", &SettingsUiInput::Clipboard("tok".to_owned()));
        assert_eq!(
            (&handed["kind"], &handed["text"]),
            (&json!("clipboard"), &json!("tok"))
        );

        let resize = encode_input(
            "ui-1",
            &SettingsUiInput::Resize(SettingsUiOpenSpec {
                width: 600,
                height: 800,
                scale: 1.5,
                ..SettingsUiOpenSpec::default()
            }),
        );
        assert_eq!(resize["kind"], "resize");
        assert_eq!(resize["width"], 600);
    }

    #[test]
    fn the_place_of_a_page_stays_on_the_screen() {
        let screen = SettingsUiScreen {
            width: 400,
            height: 800,
            ..LARGE
        };
        let view = |x, height, zoom| PageView {
            page: 1,
            x,
            y: 100,
            width: 400,
            height,
            zoom,
        };
        let seen =
            decode_view(view(10, 9000, f32::NAN), screen).map(|it| (it.width, it.height, it.zoom));
        assert_eq!(seen, Some((390, 700, 1.0)));
        assert_eq!(decode_view(view(400, 10, 1.0), screen), None);
        assert_eq!(decode_view(view(u32::MAX, u32::MAX, 1.0), screen), None);
        let near = decode_view(view(0, 10, 99.0), screen).map(|it| it.zoom);
        assert_eq!(near, Some(MAX_SCALE));
    }
}

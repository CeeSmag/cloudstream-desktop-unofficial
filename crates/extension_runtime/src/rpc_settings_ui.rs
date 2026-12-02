//! JSON-lines RPC codecs and bounded zlib-RGBA frame decoding for live plugin settings UIs.

use std::io::Read;
use std::path::Path;
use std::time::Duration;

use core_model::{
    SettingsUiFrame, SettingsUiInput, SettingsUiMode, SettingsUiOpenSpec, SettingsUiUpdate,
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
/// Timeout for opening a settings UI (allows first-time Skiko/Compose init).
const SETTINGS_UI_OPEN_TIMEOUT: Duration = Duration::from_secs(30);
/// Timeout for a single UI input, poll, or close call.
const SETTINGS_UI_STEP_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireFrame {
    width: u32,
    height: u32,
    zlib_rgba_base64: String,
}

#[derive(Deserialize)]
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
    frame: Option<WireFrame>,
    #[serde(default)]
    toast: Option<String>,
    #[serde(default)]
    external_url: Option<String>,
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
        SettingsUiInput::Back => json!({ "sessionId": session_id, "kind": "back" }),
        SettingsUiInput::Resize(spec) => json!({
            "sessionId": session_id, "kind": "resize",
            "width": spec.width, "height": spec.height, "scale": spec.scale
        }),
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
    let frame = wire.frame.map(|f| decode_frame(method, f)).transpose()?;
    Ok(SettingsUiUpdate {
        session_id: wire.session_id,
        mode: parse_mode(&wire.mode),
        open: wire.open,
        dirty: wire.dirty,
        has_more_frames: wire.has_more_frames,
        frame,
        toast: wire.toast.filter(|t| !t.trim().is_empty()),
        external_url: wire.external_url.filter(|u| !u.trim().is_empty()),
    })
}

fn parse_mode(mode: &str) -> SettingsUiMode {
    match mode {
        "compose" => SettingsUiMode::Compose,
        "views" => SettingsUiMode::Views,
        _ => SettingsUiMode::None,
    }
}

fn decode_frame(method: &str, wire: WireFrame) -> Result<SettingsUiFrame, GatewayError> {
    let expected = expected_rgba_len(method, wire.width, wire.height)?;
    let compressed =
        decode_base64(&wire.zlib_rgba_base64).map_err(|reason| GatewayError::Decode {
            method: method.to_owned(),
            reason: format!("invalid frame base64: {reason}"),
        })?;
    let rgba = inflate_bounded(method, &compressed, expected)?;
    Ok(SettingsUiFrame {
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
            frame: Some(WireFrame {
                width: 2,
                height: 1,
                zlib_rgba_base64: zlib_b64(&pixels),
            }),
            toast: Some("Saved".to_owned()),
            external_url: Some("https://example.test/login".to_owned()),
        };
        let update = decode_update("open_plugin_settings_ui", wire).expect("decode");
        assert_eq!(update.session_id, "ui-7");
        assert_eq!(update.mode, SettingsUiMode::Compose);
        assert!(update.open && update.dirty && update.has_more_frames);
        assert_eq!(update.frame.expect("frame").rgba, pixels);
        assert_eq!(update.toast.as_deref(), Some("Saved"));
        assert_eq!(
            update.external_url.as_deref(),
            Some("https://example.test/login")
        );
    }

    #[test]
    fn decode_frame_rejects_oversized_dimensions_and_zip_bombs() {
        let oversized = WireFrame {
            width: 4000,
            height: 4000,
            zlib_rgba_base64: String::new(),
        };
        assert!(decode_frame("poll_plugin_settings_ui", oversized).is_err());

        // Compressed payload expands to 64 bytes while header claims 1x1 (4 bytes).
        let bomb = WireFrame {
            width: 1,
            height: 1,
            zlib_rgba_base64: zlib_b64(&[0u8; 64]),
        };
        assert!(decode_frame("poll_plugin_settings_ui", bomb).is_err());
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

        let resize = encode_input(
            "ui-1",
            &SettingsUiInput::Resize(SettingsUiOpenSpec {
                width: 600,
                height: 800,
                scale: 1.5,
            }),
        );
        assert_eq!(resize["kind"], "resize");
        assert_eq!(resize["width"], 600);
    }
}

//! Forwards libmpv's own warnings and errors into the app's log, so a failure such as a subtitle
//! file that cannot be opened is explained in the player's own words.
#![allow(unsafe_code)]

use std::ffi::{c_char, c_int, c_void, CStr, CString};

use core_model::redact_urls_in_text;
use libloading::Library;
use player_api::PlayerError;

use crate::hwdec_problem::{classify_log, HwdecProblem};
use crate::mpv_api::symbol;

type RequestLogFn = unsafe extern "C" fn(*mut c_void, *const c_char) -> c_int;

/// `mpv_event_log_message`.
#[repr(C)]
struct RawLogMessage {
    prefix: *const c_char,
    level: *const c_char,
    text: *const c_char,
    log_level: c_int,
}

/// The mpv log level to ask for: warnings and errors, or everything at `verbose` and worse when
/// `CS_MPV_LOG` (or an explicit `set_verbose_log(true)`) is on.
pub(crate) fn log_level(verbose: bool) -> &'static str {
    if verbose {
        "v"
    } else {
        "warn"
    }
}

/// The entry point that asks mpv to deliver its log messages as events.
pub(crate) struct LogApi {
    request: RequestLogFn,
}

impl LogApi {
    pub(crate) fn load(library: &Library) -> Result<Self, PlayerError> {
        // SAFETY: the name and type match `mpv_request_log_messages` in libmpv's `client.h`.
        let request = unsafe { symbol(library, b"mpv_request_log_messages\0")? };
        Ok(Self { request })
    }

    /// Asks for messages of `level` and worse (`warn`, `error`, ...); returns mpv's result code.
    pub(crate) fn request(&self, raw: *mut c_void, level: &str) -> c_int {
        let Ok(level) = CString::new(level) else {
            return -1;
        };
        // SAFETY: `raw` is a live handle and `level` a valid C string for the call.
        unsafe { (self.request)(raw, level.as_ptr()) }
    }
}

fn text_of(pointer: *const c_char) -> String {
    if pointer.is_null() {
        return String::new();
    }
    // SAFETY: mpv passes NUL-terminated strings that stay valid until the next event call.
    unsafe { CStr::from_ptr(pointer) }
        .to_string_lossy()
        .trim_end()
        .to_owned()
}

/// Lines mpv calls errors although nothing is wrong. The first two come once per player: a surface
/// without a window of its own has no screen to ask about, and ANGLE has no Direct3D 9 surfaces to
/// share (mpv then takes the Direct3D 11 way, which is the one wanted). The others come for most
/// pictures of a Matroska film while `sound_copy` copies the cache, of which only the sound is
/// used; missing sound is noticed there by its length.
const HARMLESS: &[&str] = &[
    "Failed to query swap chain's output information",
    "Failed to create EGL surface",
    "Failed writing packet",
    "matroska: Application provided invalid, non monotonically increasing dts",
];

/// Writes one mpv log event into the app's log at the matching level, and says whether the line
/// reports a hardware-decoder problem (the event thread then logs what it means for the stream).
///
/// # Safety
/// `data` must be the payload of an `MPV_EVENT_LOG_MESSAGE` event, valid for this call.
pub(crate) unsafe fn forward(data: *mut c_void) -> Option<HwdecProblem> {
    // SAFETY: guaranteed by the caller (see above).
    let message = unsafe { &*data.cast::<RawLogMessage>() };
    let (prefix, level, text) = (
        text_of(message.prefix),
        text_of(message.level),
        text_of(message.text),
    );
    // mpv names the stream it opens in full; stream addresses carry signatures and tokens.
    let shown = redact_urls_in_text(&text);
    match level.as_str() {
        _ if HARMLESS.iter().any(|line| text.starts_with(line)) => {
            tracing::debug!(source = %prefix, "mpv: {shown}");
        }
        "fatal" | "error" => tracing::error!(source = %prefix, "mpv: {shown}"),
        "warn" => tracing::warn!(source = %prefix, "mpv: {shown}"),
        _ => tracing::debug!(source = %prefix, %level, "mpv: {shown}"),
    }
    classify_log(&text)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs `forward` on a message built the way mpv builds one.
    fn forwarded(level: &str, text: &str) -> Option<HwdecProblem> {
        let (prefix, level, text) = (
            CString::new("vo/gpu").expect("no NUL"),
            CString::new(level).expect("no NUL"),
            CString::new(text).expect("no NUL"),
        );
        let mut message = RawLogMessage {
            prefix: prefix.as_ptr(),
            level: level.as_ptr(),
            text: text.as_ptr(),
            log_level: 0,
        };
        // SAFETY: `message` is a valid `mpv_event_log_message` and the strings outlive the call.
        unsafe { forward((&raw mut message).cast()) }
    }

    #[test]
    fn quiet_log_level_is_warn_and_verbose_is_v() {
        assert_eq!(log_level(false), "warn");
        assert_eq!(log_level(true), "v");
    }

    #[test]
    fn forward_device_lost_line_returns_device_lost() {
        assert_eq!(
            forwarded("error", "Direct3D device lost! Resetting.\n"),
            Some(HwdecProblem::DeviceLost)
        );
    }

    #[test]
    fn lines_that_only_sound_like_errors_are_not_logged_as_such() {
        for line in HARMLESS {
            let ((), logged) = log_capture::captured(|| {
                forwarded("error", &format!("{line}\n"));
            });
            assert!(logged.nothing_above(tracing::Level::DEBUG), "{logged:?}");
        }
        let ((), logged) = log_capture::captured(|| {
            forwarded("error", "Failed to open the file\n");
        });
        assert!(!logged.nothing_above(tracing::Level::DEBUG), "{logged:?}");
    }

    /// mpv names the stream it opens in full, and stream addresses carry signatures and tokens.
    #[test]
    fn forward_signed_stream_address_logs_only_host_and_fingerprint() {
        let line = "Opening https://bucket.test/hub/d138?X-Amz-Signature=deadbeef42";
        let ((), logged) = log_capture::captured(|| {
            forwarded("v", line);
        });
        assert!(logged.text.contains("Opening bucket.test#"), "{logged:?}");
        for secret in ["X-Amz-Signature", "deadbeef42", "/hub/d138"] {
            assert!(
                !logged.text.contains(secret),
                "the log leaks {secret}: {logged:?}"
            );
        }
    }

    #[test]
    fn forward_ordinary_line_returns_none() {
        assert_eq!(forwarded("warn", "Using software decoding."), None);
    }
}

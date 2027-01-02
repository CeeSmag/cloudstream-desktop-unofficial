//! The log line written when a stream is handed to mpv.

use core_model::redact_url;
use player_api::{describe_languages, PlaybackRequest};

/// Logs the stream mpv is about to open, as `host#fingerprint`: stream addresses carry tokens and
/// signatures (`X-Amz-Signature=...`) that must never reach a log file.
pub(crate) fn log_loadfile(request: &PlaybackRequest) {
    tracing::info!(
        stream = %redact_url(&request.url),
        audio_files = request.audio_files.len(),
        subtitle_files = request.subtitles.len(),
        subtitle_languages = %describe_languages(&request.subtitles),
        "mpv loadfile"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_loadfile_signed_stream_address_logs_only_host_and_fingerprint() {
        let url = "https://bucket.r2.cloudflarestorage.com/hub/d138?X-Amz-Algorithm=AWS4-HMAC-SHA256&X-Amz-Signature=deadbeef42";
        let request = PlaybackRequest {
            url: url.to_owned(),
            ..PlaybackRequest::default()
        };
        let ((), logged) = log_capture::captured(|| log_loadfile(&request));
        let logged = logged.text;
        assert!(logged.contains("mpv loadfile"), "{logged}");
        assert!(logged.contains(&redact_url(url)), "{logged}");
        for secret in ["X-Amz-Signature", "deadbeef42", "/hub/d138"] {
            assert!(!logged.contains(secret), "the log leaks {secret}: {logged}");
        }
    }
}

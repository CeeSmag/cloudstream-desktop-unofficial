//! Plain data types for provider video interceptors (`MainAPI.getVideoInterceptor`) and
//! keep-alive verifier jobs (`MainAPI.extractorVerifierJob`).

/// Opaque handle to an open provider `OkHttp` video interceptor inside a plugin worker.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct VideoInterceptorId(pub String);

impl VideoInterceptorId {
    /// Raw handle identifier sent over the gateway protocol.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Opaque handle to an open HTTP response body returned by an intercepted fetch.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct InterceptedBodyId(pub String);

impl InterceptedBodyId {
    /// Raw handle identifier sent over the gateway protocol.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Opaque handle to a running `MainAPI.extractorVerifierJob` coroutine inside a plugin worker.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct VerifierJobId(pub String);

impl VerifierJobId {
    /// Raw handle identifier sent over the gateway protocol.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// One HTTP GET request to execute through an open video interceptor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InterceptedRequest {
    /// Upstream URL to request.
    pub url: String,
    /// HTTP headers to send on this hop.
    pub headers: Vec<(String, String)>,
    /// Optional HTTP `Range` header value.
    pub range: Option<String>,
}

/// Status, headers, and readable body handle returned by an intercepted fetch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InterceptedResponseHead {
    /// HTTP status code returned by the origin (or modified by the interceptor).
    pub status: u16,
    /// Response headers in wire order.
    pub headers: Vec<(String, String)>,
    /// Streaming body handle to read with `read_intercepted_body` and close with `close_intercepted_body`.
    pub body_id: InterceptedBodyId,
}

/// One chunk of bytes read from an open intercepted response body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InterceptedBodyChunk {
    /// Decoded body bytes (empty when `eof` is true).
    pub bytes: Vec<u8>,
    /// True once the upstream body has reached end-of-stream and its handle was closed.
    pub eof: bool,
}

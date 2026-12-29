//! Main-document response fields from WebView2's DevTools protocol.

use serde::Deserialize;
use url::Url;

use crate::page_notes::Gate;
use crate::verification::MainResponse;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PausedResponse {
    pub(super) request_id: String,
    pub(super) network_id: Option<String>,
    pub(super) frame_id: String,
    request: RequestUrl,
    response_status_code: Option<u16>,
    response_headers: Option<Vec<Header>>,
}

#[derive(Deserialize)]
struct RequestUrl {
    url: String,
}

#[derive(Deserialize)]
struct Header {
    name: String,
    value: String,
}

impl PausedResponse {
    pub(super) fn response(&self) -> Option<MainResponse> {
        self.response_headers.as_deref()?;
        Some(MainResponse::from_headers(
            Url::parse(&self.request.url).ok()?,
            self.response_status_code?,
            |key| self.header(key),
        ))
    }

    /// What Cloudflare's gate wrote on the answer, for the detailed log.
    pub(super) fn gate(&self) -> Gate {
        Gate::from_headers(|key| self.header(key))
    }

    fn header(&self, key: &str) -> Option<String> {
        let mut headers = self.response_headers.as_deref()?.iter();
        headers
            .find(|header| header.name.eq_ignore_ascii_case(key))
            .map(|header| header.value.clone())
    }
}

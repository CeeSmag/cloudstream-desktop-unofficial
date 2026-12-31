use std::path::Path;
use std::time::{Duration, Instant};

use core_model::{
    redact_url, DiscoveredRepository, HomePage, LinkSearchCursor, LinkSearchUpdate, LoadDetails,
    MainPageEntry, PlayableLink, PlayableLinks, PluginSetting, PluginSettingChange, ProviderInfo,
    SearchPage, SettingsUiInput, SettingsUiOpenSpec, SettingsUiUpdate,
};
use extension_api::{
    GatewayError, InterceptedBodyChunk, InterceptedBodyId, InterceptedRequest,
    InterceptedResponseHead, ProviderGateway, VerifierJobId, VideoInterceptorId,
};
use serde::de::DeserializeOwned;
use serde_json::{json, Value};

use crate::call_timeouts::{EXTENSION_LOAD_TIMEOUT, LINK_RESOLVE_TIMEOUT, PROVIDER_CALL_TIMEOUT};
use crate::load_reply_audit::audit_load_reply;
use crate::plugin_setting_reply::{into_settings, PluginSettingsReply};
use crate::sidecar_replies as replies;
use crate::RpcTransport;

/// `ProviderGateway` that speaks the sidecar JSON protocol over any `RpcTransport`.
pub struct RpcProviderGateway<T: RpcTransport> {
    transport: T,
}

impl<T: RpcTransport> RpcProviderGateway<T> {
    /// Wraps a transport.
    pub fn new(transport: T) -> Self {
        Self { transport }
    }

    pub(crate) fn call_raw(
        &self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, GatewayError> {
        let target = call_target(&params);
        let started = Instant::now();
        let outcome = self.transport.call(method, params, timeout);
        log_call(method, &target, started.elapsed(), &outcome);
        outcome
    }

    /// Asks for the plugin and allows the sidecar to answer `null`: it converted the plugin, none of
    /// whose code has run, and holds hundreds of megabytes for it that a JVM never gives back.
    fn load_or_convert(
        &self,
        path: &Path,
        trusted: bool,
    ) -> Result<Option<replies::LoadExtensionReply>, GatewayError> {
        let params =
            json!({ "path": path.to_string_lossy(), "trusted": trusted, "mayStartAfresh": true });
        self.call_typed("load_extension", params, EXTENSION_LOAD_TIMEOUT)
    }

    pub(crate) fn call_typed<R: DeserializeOwned>(
        &self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<R, GatewayError> {
        let target = call_target(&params);
        let reply = self.call_raw(method, params, timeout)?;
        decode_reply(method, &target, reply)
    }
}

pub(crate) fn decode_reply<R: DeserializeOwned>(
    method: &str,
    target: &str,
    reply: Value,
) -> Result<R, GatewayError> {
    serde_json::from_value(reply).map_err(|source| {
        let reason = source.to_string();
        tracing::warn!(method, target, %reason, "failed to decode extension reply");
        GatewayError::Decode {
            method: method.to_owned(),
            reason,
        }
    })
}

/// A call that takes longer than this is reported as slow.
const SLOW_CALL: Duration = Duration::from_secs(10);

/// What a call is about, for the log: the provider, the extension file, a hook handle, or a
/// redacted host (never a full stream URL with tokens).
pub(crate) fn call_target(params: &Value) -> String {
    let field = |name: &str| params.get(name).and_then(Value::as_str);
    if let Some(target) = field("provider").or_else(|| field("path")) {
        return target
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(target)
            .to_owned();
    }
    if let Some(handle) = field("id")
        .or_else(|| field("bodyId"))
        .or_else(|| field("sessionId"))
    {
        return handle.to_owned();
    }
    if let Some(source) = params
        .get("link")
        .and_then(|link| link.get("source"))
        .and_then(Value::as_str)
    {
        return source.to_owned();
    }
    field("url").map(redact_url).unwrap_or_default()
}

/// Calls made in bulk or on a timer (home page rows, the poll for added repositories, streaming
/// body reads); they are only logged at debug level unless they fail or are slow.
fn is_background_poll(method: &str) -> bool {
    matches!(
        method,
        "main_page"
            | "take_added_repositories"
            | "poll_link_search"
            | "intercepted_fetch"
            | "read_body"
            | "close_body"
            | "input_plugin_settings_ui"
            | "poll_plugin_settings_ui"
    )
}

/// Leaves a trace of every call: how long it took and whether it worked.
fn log_call(method: &str, target: &str, elapsed: Duration, outcome: &Result<Value, GatewayError>) {
    let elapsed_ms = elapsed.as_millis();
    match outcome {
        Err(error) => tracing::warn!(method, target, elapsed_ms, %error, "extension call failed"),
        Ok(_) if elapsed >= SLOW_CALL => {
            tracing::warn!(method, target, elapsed_ms, "extension call was slow");
        }
        Ok(_) if is_background_poll(method) => {
            tracing::debug!(method, target, elapsed_ms, "extension call finished");
        }
        Ok(_) => tracing::info!(method, target, elapsed_ms, "extension call finished"),
    }
}

impl<T: RpcTransport> ProviderGateway for RpcProviderGateway<T> {
    fn load_extension(
        &self,
        path: &Path,
        trusted: bool,
    ) -> Result<Vec<ProviderInfo>, GatewayError> {
        let params = json!({ "path": path.to_string_lossy(), "trusted": trusted });
        let providers = match self.load_or_convert(path, trusted)? {
            Some(providers) => providers,
            None => {
                tracing::info!(path = %path.display(), "plugin converted; loading it in a fresh sidecar");
                self.transport.start_afresh();
                self.call_typed::<replies::LoadExtensionReply>(
                    "load_extension",
                    params.clone(),
                    EXTENSION_LOAD_TIMEOUT,
                )?
            }
        };
        // A restarted runtime starts empty; have the transport load this extension again.
        self.transport
            .remember_for_restart("load_extension", params, EXTENSION_LOAD_TIMEOUT);
        Ok(providers)
    }

    fn unload_extension(&self, path: &Path) -> Result<(), GatewayError> {
        let params = json!({ "path": path.to_string_lossy() });
        self.call_typed::<Value>("unload_extension", params.clone(), PROVIDER_CALL_TIMEOUT)
            .map(drop)?;
        // An uninstalled plugin must not come back if the sidecar restarts.
        self.transport.forget_for_restart("load_extension", &params);
        Ok(())
    }

    fn plugin_settings(&self, path: &Path) -> Result<Vec<PluginSetting>, GatewayError> {
        let params = json!({ "path": path.to_string_lossy() });
        self.call_typed::<PluginSettingsReply>("plugin_settings", params, PROVIDER_CALL_TIMEOUT)
            .map(into_settings)
    }

    fn save_plugin_settings(
        &self,
        path: &Path,
        changes: &[PluginSettingChange],
    ) -> Result<(), GatewayError> {
        let params = json!({ "path": path.to_string_lossy(), "changes": changes });
        self.call_typed::<Value>("save_plugin_settings", params, PROVIDER_CALL_TIMEOUT)
            .map(drop)
    }

    fn open_settings_ui(
        &self,
        path: &Path,
        spec: SettingsUiOpenSpec,
    ) -> Result<SettingsUiUpdate, GatewayError> {
        self.open_settings_ui_rpc(path, spec)
    }

    fn input_settings_ui(
        &self,
        session_id: &str,
        input: &SettingsUiInput,
    ) -> Result<SettingsUiUpdate, GatewayError> {
        self.input_settings_ui_rpc(session_id, input)
    }

    fn poll_settings_ui(&self, session_id: &str) -> Result<SettingsUiUpdate, GatewayError> {
        self.poll_settings_ui_rpc(session_id)
    }

    fn close_settings_ui(&self, session_id: &str) -> Result<SettingsUiUpdate, GatewayError> {
        self.close_settings_ui_rpc(session_id)
    }

    fn search(&self, provider: &str, query: &str, page: u32) -> Result<SearchPage, GatewayError> {
        let params = json!({ "provider": provider, "query": query, "page": page });
        self.call_typed::<replies::SearchReply>("search", params, PROVIDER_CALL_TIMEOUT)
    }

    fn main_page(
        &self,
        provider: &str,
        page: u32,
        entry: &MainPageEntry,
    ) -> Result<Option<HomePage>, GatewayError> {
        let params = json!({
            "provider": provider, "page": page, "name": entry.name,
            "data": entry.data, "horizontal": entry.horizontal_images,
        });
        self.call_typed::<replies::MainPageReply>("main_page", params, PROVIDER_CALL_TIMEOUT)
    }

    fn load(&self, provider: &str, url: &str) -> Result<Option<LoadDetails>, GatewayError> {
        let params = json!({ "provider": provider, "url": url });
        let raw = self.call_raw("load", params, PROVIDER_CALL_TIMEOUT)?;
        let decoded: replies::LoadReply = decode_reply("load", provider, raw.clone())?;
        audit_load_reply(provider, &raw, decoded.as_ref());
        Ok(decoded)
    }

    fn load_links(&self, provider: &str, data: &str) -> Result<PlayableLinks, GatewayError> {
        let params = json!({ "provider": provider, "data": data });
        self.call_typed::<replies::LinksReply>("load_links", params, LINK_RESOLVE_TIMEOUT)
    }

    fn start_link_search(&self, provider: &str, data: &str) -> Result<String, GatewayError> {
        let params = json!({ "provider": provider, "data": data });
        self.call_typed::<replies::StartLinkSearchReply>(
            "start_link_search",
            params,
            PROVIDER_CALL_TIMEOUT,
        )
    }

    fn poll_link_search(
        &self,
        id: &str,
        cursor: LinkSearchCursor,
        wait: Duration,
    ) -> Result<LinkSearchUpdate, GatewayError> {
        let params = json!({
            "id": id,
            "fromLink": cursor.links,
            "fromSubtitle": cursor.subtitles,
            "waitMs": wait.as_millis(),
        });
        self.call_typed::<replies::PollLinkSearchReply>(
            "poll_link_search",
            params,
            wait + PROVIDER_CALL_TIMEOUT,
        )
    }

    fn cancel_link_search(&self, id: &str) -> Result<(), GatewayError> {
        let params = json!({ "id": id });
        self.call_typed::<Value>("cancel_link_search", params, PROVIDER_CALL_TIMEOUT)
            .map(drop)
    }

    fn extract(&self, url: &str, referer: Option<&str>) -> Result<PlayableLinks, GatewayError> {
        let params = json!({ "url": url, "referer": referer });
        self.call_typed::<replies::LinksReply>("extract", params, PROVIDER_CALL_TIMEOUT)
    }

    fn take_added_repositories(&self) -> Result<Vec<DiscoveredRepository>, GatewayError> {
        self.call_typed::<replies::AddedRepositoriesReply>(
            "take_added_repositories",
            json!({}),
            PROVIDER_CALL_TIMEOUT,
        )
    }

    fn extend_call_deadline(&self, extra: Duration) {
        self.transport.extend_call_deadline(extra);
    }

    fn shutdown(&self) {
        self.transport.shutdown();
    }

    fn set_debug_logging(&self, enabled: bool) -> Result<(), GatewayError> {
        let params = json!({ "enabled": enabled });
        // A restarted runtime starts with debug logging off; the choice is sent again.
        self.transport.remember_setting_for_restart(
            "set_debug_logging",
            params.clone(),
            PROVIDER_CALL_TIMEOUT,
        );
        self.call_typed::<Value>("set_debug_logging", params, PROVIDER_CALL_TIMEOUT)
            .map(drop)
    }

    fn open_video_interceptor(
        &self,
        link: &PlayableLink,
    ) -> Result<Option<VideoInterceptorId>, GatewayError> {
        self.rpc_open_video_interceptor(link)
    }

    fn open_direct_tls_client(&self) -> Result<Option<VideoInterceptorId>, GatewayError> {
        self.rpc_open_direct_tls_client()
    }

    fn intercepted_fetch(
        &self,
        id: &VideoInterceptorId,
        request: &InterceptedRequest,
    ) -> Result<InterceptedResponseHead, GatewayError> {
        self.rpc_intercepted_fetch(id, request)
    }

    fn read_intercepted_body(
        &self,
        body_id: &InterceptedBodyId,
        max_bytes: usize,
    ) -> Result<InterceptedBodyChunk, GatewayError> {
        self.rpc_read_intercepted_body(body_id, max_bytes)
    }

    fn close_intercepted_body(&self, body_id: &InterceptedBodyId) -> Result<(), GatewayError> {
        self.rpc_close_intercepted_body(body_id)
    }

    fn close_video_interceptor(&self, id: &VideoInterceptorId) -> Result<(), GatewayError> {
        self.rpc_close_video_interceptor(id)
    }

    fn start_verifier_job(
        &self,
        link: &PlayableLink,
    ) -> Result<Option<VerifierJobId>, GatewayError> {
        self.rpc_start_verifier_job(link)
    }

    fn cancel_verifier_job(&self, id: &VerifierJobId) -> Result<(), GatewayError> {
        self.rpc_cancel_verifier_job(id)
    }
}

#[cfg(test)]
#[path = "rpc_provider_gateway_tests.rs"]
mod tests;

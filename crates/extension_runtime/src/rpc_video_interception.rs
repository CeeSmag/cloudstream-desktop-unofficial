//! Sidecar RPC adapters for video interceptors and extractor verifier jobs.

use core_model::PlayableLink;
use extension_api::{
    GatewayError, InterceptedBodyChunk, InterceptedBodyId, InterceptedRequest,
    InterceptedResponseHead, VerifierJobId, VideoInterceptorId,
};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::base64_decode::decode_base64;
use crate::call_timeouts::{
    INTERCEPTED_IO_TIMEOUT, INTERCEPTOR_CLOSE_TIMEOUT, PROVIDER_CALL_TIMEOUT,
};
use crate::{RpcProviderGateway, RpcTransport};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct HandleReply {
    id: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct HeaderReply {
    name: String,
    value: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ResponseHeadReply {
    status: u16,
    #[serde(default)]
    headers: Vec<HeaderReply>,
    body_id: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BodyChunkReply {
    #[serde(default)]
    data: String,
    #[serde(default)]
    eof: bool,
}

impl<T: RpcTransport> RpcProviderGateway<T> {
    pub(crate) fn rpc_open_video_interceptor(
        &self,
        link: &PlayableLink,
    ) -> Result<Option<VideoInterceptorId>, GatewayError> {
        let params = json!({ "link": link });
        let reply: Option<HandleReply> =
            self.call_typed("open_video_interceptor", params, PROVIDER_CALL_TIMEOUT)?;
        Ok(reply.map(|handle| VideoInterceptorId(handle.id)))
    }

    pub(crate) fn rpc_open_direct_tls_client(
        &self,
    ) -> Result<Option<VideoInterceptorId>, GatewayError> {
        let reply: Option<HandleReply> =
            self.call_typed("open_direct_tls_client", json!({}), PROVIDER_CALL_TIMEOUT)?;
        Ok(reply.map(|handle| VideoInterceptorId(handle.id)))
    }

    pub(crate) fn rpc_intercepted_fetch(
        &self,
        id: &VideoInterceptorId,
        request: &InterceptedRequest,
    ) -> Result<InterceptedResponseHead, GatewayError> {
        let headers: Vec<Value> = request
            .headers
            .iter()
            .map(|(name, value)| json!({ "name": name, "value": value }))
            .collect();
        let params = json!({
            "id": id.as_str(),
            "url": request.url,
            "headers": headers,
            "range": request.range,
        });
        let reply: ResponseHeadReply =
            self.call_typed("intercepted_fetch", params, INTERCEPTED_IO_TIMEOUT)?;
        Ok(InterceptedResponseHead {
            status: reply.status,
            headers: reply
                .headers
                .into_iter()
                .map(|pair| (pair.name, pair.value))
                .collect(),
            body_id: InterceptedBodyId(reply.body_id),
        })
    }

    pub(crate) fn rpc_read_intercepted_body(
        &self,
        body_id: &InterceptedBodyId,
        max_bytes: usize,
    ) -> Result<InterceptedBodyChunk, GatewayError> {
        let params = json!({ "bodyId": body_id.as_str(), "max": max_bytes });
        let reply: BodyChunkReply = self.call_typed("read_body", params, INTERCEPTED_IO_TIMEOUT)?;
        let bytes = decode_base64(&reply.data).map_err(|reason| GatewayError::Decode {
            method: "read_body".to_owned(),
            reason: reason.to_owned(),
        })?;
        Ok(InterceptedBodyChunk {
            bytes,
            eof: reply.eof,
        })
    }

    pub(crate) fn rpc_close_intercepted_body(
        &self,
        body_id: &InterceptedBodyId,
    ) -> Result<(), GatewayError> {
        let params = json!({ "bodyId": body_id.as_str() });
        self.call_typed::<Value>("close_body", params, INTERCEPTOR_CLOSE_TIMEOUT)
            .map(drop)
    }

    pub(crate) fn rpc_close_video_interceptor(
        &self,
        id: &VideoInterceptorId,
    ) -> Result<(), GatewayError> {
        let params = json!({ "id": id.as_str() });
        self.call_typed::<Value>("close_video_interceptor", params, INTERCEPTOR_CLOSE_TIMEOUT)
            .map(drop)
    }

    pub(crate) fn rpc_start_verifier_job(
        &self,
        link: &PlayableLink,
    ) -> Result<Option<VerifierJobId>, GatewayError> {
        let params = json!({ "link": link });
        let reply: Option<HandleReply> =
            self.call_typed("start_verifier_job", params, PROVIDER_CALL_TIMEOUT)?;
        Ok(reply.map(|handle| VerifierJobId(handle.id)))
    }

    pub(crate) fn rpc_cancel_verifier_job(&self, id: &VerifierJobId) -> Result<(), GatewayError> {
        let params = json!({ "id": id.as_str() });
        self.call_typed::<Value>("cancel_verifier_job", params, INTERCEPTOR_CLOSE_TIMEOUT)
            .map(drop)
    }
}

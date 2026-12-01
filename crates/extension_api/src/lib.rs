//! Traits and error types the app uses to talk to extension providers.
#![forbid(unsafe_code)]

mod gateway_error;
mod provider_gateway;
mod video_interception;

pub use gateway_error::GatewayError;
pub use provider_gateway::ProviderGateway;
pub use video_interception::{
    InterceptedBodyChunk, InterceptedBodyId, InterceptedRequest, InterceptedResponseHead,
    VerifierJobId, VideoInterceptorId,
};

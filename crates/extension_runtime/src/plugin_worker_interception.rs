//! Video interceptor and extractor verifier job routing for [`PluginWorkerPool`].

use std::path::Path;

use core_model::PlayableLink;
use extension_api::{
    GatewayError, InterceptedBodyChunk, InterceptedBodyId, InterceptedRequest,
    InterceptedResponseHead, VerifierJobId, VideoInterceptorId,
};

use crate::plugin_worker_pool::PluginWorkerPool;

impl PluginWorkerPool {
    pub(crate) fn open_video_interceptor_for(
        &self,
        link: &PlayableLink,
    ) -> Result<Option<VideoInterceptorId>, GatewayError> {
        if !self.lock_maps().has_provider(&link.source) {
            return Ok(None);
        }
        let lease = self.live_worker_for_provider(&link.source)?;
        let opened = lease.worker().open_video_interceptor(link)?;
        if let Some(ref id) = opened {
            // Remember before the lease drops so the worker stays pinned continuously.
            self.lock_maps()
                .remember_interceptor(id.as_str().to_owned(), lease.path().to_path_buf());
        }
        Ok(opened)
    }

    pub(crate) fn open_direct_tls_client_for(
        &self,
    ) -> Result<Option<VideoInterceptorId>, GatewayError> {
        let Some((worker, path)) = self.lock_maps().lease_any_live() else {
            return Ok(None);
        };
        let lease = self.lease(path, worker);
        let opened = lease.worker().open_direct_tls_client()?;
        if let Some(ref id) = opened {
            // Remember before the lease drops so the worker stays pinned until closed.
            self.lock_maps()
                .remember_interceptor(id.as_str().to_owned(), lease.path().to_path_buf());
        }
        Ok(opened)
    }

    pub(crate) fn intercepted_fetch_for(
        &self,
        id: &VideoInterceptorId,
        request: &InterceptedRequest,
    ) -> Result<InterceptedResponseHead, GatewayError> {
        let (worker, path) = self.lock_maps().lease_interceptor(id.as_str())?;
        let lease = self.lease(path, worker);
        match lease.worker().intercepted_fetch(id, request) {
            Ok(head) => {
                self.lock_maps().remember_body(
                    head.body_id.as_str().to_owned(),
                    id.as_str().to_owned(),
                    lease.path().to_path_buf(),
                );
                Ok(head)
            }
            Err(error) => {
                if matches!(error, GatewayError::Transport(_)) {
                    self.lock_maps().forget_interceptor(id.as_str());
                }
                Err(error)
            }
        }
    }

    pub(crate) fn read_intercepted_body_for(
        &self,
        body_id: &InterceptedBodyId,
        max_bytes: usize,
    ) -> Result<InterceptedBodyChunk, GatewayError> {
        let (worker, path) = self.lock_maps().lease_body(body_id.as_str())?;
        let lease = self.lease(path, worker);
        let outcome = lease.worker().read_intercepted_body(body_id, max_bytes);
        match &outcome {
            Ok(chunk) if chunk.eof => self.lock_maps().forget_body(body_id.as_str()),
            Err(GatewayError::Transport(_)) => self.lock_maps().forget_body(body_id.as_str()),
            _ => {}
        }
        outcome
    }

    pub(crate) fn close_intercepted_body_for(
        &self,
        body_id: &InterceptedBodyId,
    ) -> Result<(), GatewayError> {
        let worker = {
            let mut maps = self.lock_maps();
            let found = maps.worker_for_body(body_id.as_str());
            maps.forget_body(body_id.as_str());
            found
        };
        let outcome = match worker {
            Some(worker) => worker.close_intercepted_body(body_id),
            None => Ok(()),
        };
        self.enforce_resident_limit(Path::new(""));
        outcome
    }

    pub(crate) fn close_video_interceptor_for(
        &self,
        id: &VideoInterceptorId,
    ) -> Result<(), GatewayError> {
        let worker = {
            let mut maps = self.lock_maps();
            let found = maps.worker_for_interceptor(id.as_str());
            maps.forget_interceptor(id.as_str());
            found
        };
        let outcome = match worker {
            Some(worker) => worker.close_video_interceptor(id),
            None => Ok(()),
        };
        self.enforce_resident_limit(Path::new(""));
        outcome
    }

    pub(crate) fn start_verifier_job_for(
        &self,
        link: &PlayableLink,
    ) -> Result<Option<VerifierJobId>, GatewayError> {
        if link.extractor_data.is_none() || !self.lock_maps().has_provider(&link.source) {
            return Ok(None);
        }
        let lease = self.live_worker_for_provider(&link.source)?;
        let started = lease.worker().start_verifier_job(link)?;
        if let Some(ref id) = started {
            self.lock_maps()
                .remember_verifier(id.as_str().to_owned(), lease.path().to_path_buf());
        }
        Ok(started)
    }

    pub(crate) fn cancel_verifier_job_for(&self, id: &VerifierJobId) -> Result<(), GatewayError> {
        let worker = {
            let mut maps = self.lock_maps();
            let found = maps.worker_for_verifier(id.as_str());
            maps.forget_verifier(id.as_str());
            found
        };
        let outcome = match worker {
            Some(worker) => worker.cancel_verifier_job(id),
            None => Ok(()),
        };
        self.enforce_resident_limit(Path::new(""));
        outcome
    }
}

#[cfg(test)]
#[path = "plugin_worker_interception_tests.rs"]
mod tests;

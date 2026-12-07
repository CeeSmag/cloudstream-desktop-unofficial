//! One download or disk hit for a queued poster job.

use std::sync::Arc;

use crate::artwork_ephemeral_cache::DiskCacheTier;
use crate::artwork_loader::{ArtworkResult, Shared};
use crate::artwork_queue::Job;
use crate::{decode_artwork_bounds, ArtworkError, DecodedArtwork};

pub(crate) fn load(shared: &Shared, job: &Job) -> ArtworkResult {
    if !shared.is_job_live(&job.key, job.id) {
        return Err(ArtworkError::Cancelled);
    }
    match from_disk(shared, job) {
        Ok(Some(artwork)) => return Ok(artwork),
        Err(ArtworkError::Cancelled) => return Err(ArtworkError::Cancelled),
        Ok(None) | Err(_) => {}
    }
    from_network(shared, job)
}

fn from_disk(shared: &Shared, job: &Job) -> Result<Option<Arc<DecodedArtwork>>, ArtworkError> {
    let (max_w, max_h) = job.size.max_bounds();
    if job.disk_tier == DiskCacheTier::Persistent {
        if let Some(artwork) = shared
            .disk
            .as_ref()
            .and_then(|disk| disk.load_decoded(&job.key, max_w, max_h))
        {
            return Ok(Some(Arc::new(artwork)));
        }
    }
    let bytes = match job.disk_tier {
        DiskCacheTier::None => None,
        DiskCacheTier::Persistent => shared.disk.as_ref().and_then(|disk| disk.load(&job.url)),
        DiskCacheTier::Ephemeral => job
            .ephemeral_epoch
            .and_then(|epoch| shared.ephemeral.load(epoch, &job.url)),
    };
    let Some(bytes) = bytes else {
        return Ok(None);
    };
    if !shared.is_job_live(&job.key, job.id) {
        return Err(ArtworkError::Cancelled);
    }
    shared.record_decode();
    match decode_artwork_bounds(&bytes, max_w, max_h) {
        Ok(artwork) => {
            if job.disk_tier == DiskCacheTier::Persistent {
                if let Some(disk) = &shared.disk {
                    disk.save_decoded(&job.key, &artwork);
                }
            }
            Ok(Some(Arc::new(artwork)))
        }
        Err(error) => {
            tracing::debug!(%error, "a saved poster was unreadable; downloading it again");
            Ok(None)
        }
    }
}

fn from_network(shared: &Shared, job: &Job) -> ArtworkResult {
    match shared.fetcher.fetch(&job.url, &job.headers) {
        Ok(bytes) => decode_fetched(shared, job, bytes),
        Err(error) => fail(job, error),
    }
}

fn decode_fetched(shared: &Shared, job: &Job, bytes: Vec<u8>) -> ArtworkResult {
    if !shared.is_job_live(&job.key, job.id) {
        return Err(ArtworkError::Cancelled);
    }
    let (max_w, max_h) = job.size.max_bounds();
    shared.record_decode();
    match decode_artwork_bounds(&bytes, max_w, max_h) {
        Ok(artwork) => {
            save_to_tier(shared, job, &bytes, &artwork);
            Ok(Arc::new(artwork))
        }
        Err(error) => fail(job, error),
    }
}

fn save_to_tier(shared: &Shared, job: &Job, bytes: &[u8], artwork: &DecodedArtwork) {
    match job.disk_tier {
        DiskCacheTier::None => {}
        DiskCacheTier::Persistent => {
            if let Some(disk) = &shared.disk {
                disk.save_decoded(&job.key, artwork);
            }
        }
        DiskCacheTier::Ephemeral => {
            if let Some(epoch) = job.ephemeral_epoch {
                let _ = shared.ephemeral.save_if_current(epoch, &job.url, bytes);
            }
        }
    }
}

fn fail(job: &Job, error: ArtworkError) -> ArtworkResult {
    let host = core_model::redact_url(&job.url);
    tracing::warn!(%host, %error, "a poster could not be loaded; the tile shows a placeholder");
    Err(error)
}

//! Which streams the proxy currently serves: the newest group and, until the next one opens, the
//! group it replaced. A group is a video and the separate files the player opens with it (audio
//! tracks); they are opened, replaced and revoked together.
//!
//! The replaced stream stays valid on purpose. When the viewer switches source the player is still
//! reading the old one until it has accepted the new address; cutting the old stream first would
//! make that read fail, and a failed read looks like a broken source and starts the fallback.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use crate::proxy_error::ProxyError;
use crate::session_token::new_token;
use crate::stream_session::StreamSession;
use crate::stream_spec::{StreamGroupSpec, StreamSpec};
use crate::url_parts::is_http;

/// Streams opened together: the main one first, then its extras.
#[derive(Debug)]
struct StreamGroup {
    sessions: Vec<Arc<StreamSession>>,
}

impl StreamGroup {
    fn revoke(&self) {
        for session in &self.sessions {
            session.revoke();
        }
    }

    fn replaced(&self) {
        for session in &self.sessions {
            session.replaced();
        }
    }

    fn find(&self, token: &str) -> Option<&Arc<StreamSession>> {
        self.sessions
            .iter()
            .find(|session| session.token() == token)
    }
}

#[derive(Debug, Default)]
struct Slots {
    current: Option<Arc<StreamGroup>>,
    previous: Option<Arc<StreamGroup>>,
}

/// The sessions of a group just opened: the main stream and its extras, in order.
#[derive(Debug)]
pub(crate) struct OpenedGroup {
    pub(crate) main: Arc<StreamSession>,
    pub(crate) extras: Vec<Arc<StreamSession>>,
}

/// The open streams. Opening, closing and looking up are each one step under one lock.
#[derive(Debug)]
pub(crate) struct SessionRegistry {
    slots: Mutex<Slots>,
    opened: AtomicU64,
    /// How long a stream waits for a lost connection.
    patience: Duration,
}

#[cfg(test)]
impl Default for SessionRegistry {
    fn default() -> Self {
        Self::new(Duration::from_secs(30))
    }
}

impl SessionRegistry {
    pub(crate) fn new(patience: Duration) -> Self {
        Self {
            slots: Mutex::default(),
            opened: AtomicU64::default(),
            patience,
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Slots> {
        self.slots.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Opens a single stream (a group without extras).
    #[cfg(test)]
    pub(crate) fn open(&self, spec: &StreamSpec) -> Result<Arc<StreamSession>, ProxyError> {
        let group = StreamGroupSpec {
            main: spec.clone(),
            extras: Vec::new(),
        };
        self.open_group(&group).map(|opened| opened.main)
    }

    /// Opens a group: it becomes the newest, the newest becomes the replaced one, and the one
    /// replaced before is revoked. Every address must be `http` or `https`, or nothing opens.
    pub(crate) fn open_group(&self, spec: &StreamGroupSpec) -> Result<OpenedGroup, ProxyError> {
        let every_http = std::iter::once(&spec.main)
            .chain(&spec.extras)
            .all(|stream| is_http(&stream.url));
        if !every_http {
            return Err(ProxyError::UnsupportedAddress);
        }
        let opened = OpenedGroup {
            main: self.new_session(&spec.main),
            extras: spec
                .extras
                .iter()
                .map(|extra| self.new_session(extra))
                .collect(),
        };
        let sessions = std::iter::once(&opened.main)
            .chain(&opened.extras)
            .cloned()
            .collect();
        let group = Arc::new(StreamGroup { sessions });
        let mut slots = self.lock();
        if let Some(oldest) = slots.previous.take() {
            oldest.revoke();
        }
        slots.previous = slots.current.replace(group);
        if let Some(replaced) = &slots.previous {
            replaced.replaced();
        }
        Ok(opened)
    }

    fn new_session(&self, spec: &StreamSpec) -> Arc<StreamSession> {
        let counter = self.opened.fetch_add(1, Ordering::Relaxed);
        Arc::new(StreamSession::new(new_token(counter), spec, self.patience))
    }

    /// The live stream with this token, if there is one.
    pub(crate) fn lookup(&self, token: &str) -> Option<Arc<StreamSession>> {
        let slots = self.lock();
        let found = [&slots.current, &slots.previous]
            .into_iter()
            .flatten()
            .find_map(|group| group.find(token))
            .cloned();
        found
    }

    /// Revokes every stream; what they are still sending stops at the next chunk.
    pub(crate) fn close(&self) {
        let mut slots = self.lock();
        for group in [slots.current.take(), slots.previous.take()]
            .into_iter()
            .flatten()
        {
            group.revoke();
        }
    }
}

#[cfg(test)]
#[path = "session_registry_tests.rs"]
mod tests;

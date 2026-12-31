//! Coordinates queued and active `WebViewResolver` windows and cleans up throwaway profiles.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use cloudflare_bridge::HelperStatus;
use cloudflare_window::resolve_queue::{CancelState, ResolveQueue, WaitingPage};
use tao::event_loop::{EventLoopProxy, EventLoopWindowTarget};

use crate::browser_view::BrowserContext;
use crate::helper_events::HelperEvent;
use crate::outbox::Outbox;
use crate::page_resolve::{PageResolve, ResolveOpenParts};
use crate::resolve_view::{try_remove_profile_dir, ResolveProfiles};

/// How long to retry removing a locked throwaway profile folder (WebView2 subprocess shutdown).
const CLEANUP_RETRY_WINDOW: Duration = Duration::from_secs(15);

/// Borrowed event-loop and output handles passed into [`ResolveManager`] operations.
pub(crate) struct ResolveHost<'a> {
    pub(crate) site_windows: usize,
    pub(crate) target: &'a EventLoopWindowTarget<HelperEvent>,
    pub(crate) context: &'a BrowserContext,
    pub(crate) proxy: &'a EventLoopProxy<HelperEvent>,
    pub(crate) out: &'a Outbox,
}

pub(crate) struct ResolveManager {
    profiles: ResolveProfiles,
    max_windows: usize,
    queue: ResolveQueue,
    active: HashMap<String, PageResolve>,
    pending_cleanup: Vec<(PathBuf, Instant)>,
}

impl ResolveManager {
    pub(crate) fn new(profiles: ResolveProfiles, max_windows: usize) -> Self {
        sweep_stale_profiles(&profiles.root);
        Self {
            profiles,
            max_windows: max_windows.max(1),
            queue: ResolveQueue::default(),
            active: HashMap::new(),
            pending_cleanup: Vec::new(),
        }
    }

    pub(crate) fn needs_fast_tick(&self) -> bool {
        !self.active.is_empty() || !self.pending_cleanup.is_empty()
    }

    pub(crate) fn enqueue(&mut self, page: WaitingPage, host: ResolveHost<'_>) {
        if self.queue.enqueue(page) {
            self.promote(host);
        }
    }

    pub(crate) fn cancel(&mut self, id: &str, host: ResolveHost<'_>) {
        match self.queue.cancel(id) {
            CancelState::WasQueued => {
                host.out.status(&HelperStatus::ResolveDone {
                    id: id.to_owned(),
                    gone: false,
                    reason: Some("cancelled".to_owned()),
                });
            }
            CancelState::WasActive => {
                if let Some(mut resolve) = self.active.remove(id) {
                    resolve.cancel(host.out);
                    let dir = resolve.profile_dir.clone();
                    drop(resolve);
                    self.schedule_cleanup(dir);
                }
                self.promote(host);
            }
            CancelState::Unknown => {}
        }
    }

    pub(crate) fn on_browser_event(&mut self, id: &str, host: ResolveHost<'_>) {
        let finished = self
            .active
            .get_mut(id)
            .is_some_and(|resolve| resolve.drain_browser(host.out));
        if finished {
            self.remove_finished(id);
            self.promote(host);
        }
    }

    pub(crate) fn tick(&mut self, host: ResolveHost<'_>) {
        let ids: Vec<String> = self.active.keys().cloned().collect();
        let mut any_finished = false;
        for id in ids {
            let done = self
                .active
                .get_mut(&id)
                .is_some_and(|resolve| resolve.tick(host.out));
            if done {
                self.remove_finished(&id);
                any_finished = true;
            }
        }
        if !any_finished
            && self
                .queue
                .wants_a_place(host.site_windows, self.max_windows)
        {
            self.end_a_turn(host.out);
        }
        if any_finished || self.queue.has_work() {
            self.promote(host);
        }
        self.retry_cleanup();
    }

    /// Closes one page that had its turn, for the page that waits.
    fn end_a_turn(&mut self, out: &Outbox) {
        let had_turn = self
            .active
            .iter_mut()
            .find_map(|(id, resolve)| resolve.give_way(out).then(|| id.clone()));
        if let Some(id) = had_turn {
            tracing::debug!(%id, "a hidden page that found nothing gives way to the next one");
            self.remove_finished(&id);
        }
    }

    pub(crate) fn promote(&mut self, host: ResolveHost<'_>) {
        let ready = self.queue.take_ready(host.site_windows, self.max_windows);
        for WaitingPage { id, clearance } in ready {
            let has_pass = clearance.is_some();
            let parts = ResolveOpenParts {
                target: host.target,
                context: host.context,
                proxy: host.proxy.clone(),
                outbox: host.out,
                profiles: &self.profiles,
                clearance,
            };
            match PageResolve::open(&id, parts) {
                Some(resolve) => {
                    tracing::debug!(%id, active = self.active.len() + 1, has_pass, "opened hidden resolve window");
                    self.active.insert(id, resolve);
                }
                None => self.queue.finish(&id),
            }
        }
    }

    pub(crate) fn shutdown(&mut self, out: &Outbox) {
        let dirs: Vec<PathBuf> = self
            .active
            .drain()
            .map(|(_, mut resolve)| {
                resolve.cancel(out);
                resolve.profile_dir.clone()
            })
            .collect();
        for dir in dirs {
            let _ = try_remove_profile_dir(&dir);
        }
        self.retry_cleanup();
    }

    fn remove_finished(&mut self, id: &str) {
        self.queue.finish(id);
        if let Some(resolve) = self.active.remove(id) {
            let dir = resolve.profile_dir.clone();
            drop(resolve);
            self.schedule_cleanup(dir);
        }
    }

    fn schedule_cleanup(&mut self, dir: PathBuf) {
        if !try_remove_profile_dir(&dir) {
            self.pending_cleanup
                .push((dir, Instant::now() + CLEANUP_RETRY_WINDOW));
        }
    }

    fn retry_cleanup(&mut self) {
        let now = Instant::now();
        self.pending_cleanup
            .retain(|(dir, deadline)| !try_remove_profile_dir(dir) && now < *deadline);
    }
}

fn sweep_stale_profiles(root: &Path) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        // Another window of the app may be using it: Windows does not rename a folder that is open.
        let old = path.with_extension("old");
        if path.is_dir() && std::fs::rename(&path, &old).is_ok() {
            let _ = std::fs::remove_dir_all(&old);
        }
    }
}

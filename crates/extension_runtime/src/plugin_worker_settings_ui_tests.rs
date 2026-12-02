use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Barrier};

use core_model::{
    HomePage, LoadDetails, MainPageEntry, PlayableLinks, ProviderInfo, SearchPage, SettingsUiInput,
    SettingsUiMode, SettingsUiOpenSpec, SettingsUiUpdate,
};
use extension_api::{GatewayError, ProviderGateway};

use crate::PluginWorkerPool;

struct ScriptedSettingsWorker {
    name: String,
    shut_down: AtomicBool,
    polls: AtomicUsize,
}

impl ScriptedSettingsWorker {
    fn new(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            shut_down: AtomicBool::new(false),
            polls: AtomicUsize::new(0),
        }
    }
}

impl ProviderGateway for ScriptedSettingsWorker {
    fn load_extension(&self, path: &Path, _: bool) -> Result<Vec<ProviderInfo>, GatewayError> {
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.name.clone());
        Ok(vec![ProviderInfo {
            name: stem,
            ..ProviderInfo::default()
        }])
    }

    fn search(&self, _: &str, _: &str, _: u32) -> Result<SearchPage, GatewayError> {
        Ok(SearchPage::default())
    }

    fn main_page(
        &self,
        _: &str,
        _: u32,
        _: &MainPageEntry,
    ) -> Result<Option<HomePage>, GatewayError> {
        Ok(None)
    }

    fn load(&self, _: &str, _: &str) -> Result<Option<LoadDetails>, GatewayError> {
        Ok(None)
    }

    fn load_links(&self, _: &str, _: &str) -> Result<PlayableLinks, GatewayError> {
        Ok(PlayableLinks::default())
    }

    fn extract(&self, _: &str, _: Option<&str>) -> Result<PlayableLinks, GatewayError> {
        Ok(PlayableLinks::default())
    }

    fn open_settings_ui(
        &self,
        path: &Path,
        _: SettingsUiOpenSpec,
    ) -> Result<SettingsUiUpdate, GatewayError> {
        Ok(SettingsUiUpdate {
            session_id: format!("s-{}", path.display()),
            mode: SettingsUiMode::Compose,
            open: true,
            ..SettingsUiUpdate::default()
        })
    }

    fn input_settings_ui(
        &self,
        session_id: &str,
        input: &SettingsUiInput,
    ) -> Result<SettingsUiUpdate, GatewayError> {
        let closing = matches!(input, SettingsUiInput::Back);
        Ok(SettingsUiUpdate {
            session_id: session_id.to_owned(),
            mode: SettingsUiMode::Compose,
            open: !closing,
            dirty: closing,
            ..SettingsUiUpdate::default()
        })
    }

    fn poll_settings_ui(&self, session_id: &str) -> Result<SettingsUiUpdate, GatewayError> {
        self.polls.fetch_add(1, Ordering::SeqCst);
        if self.shut_down.load(Ordering::SeqCst) {
            return Err(GatewayError::Transport("worker was shut down".to_owned()));
        }
        Ok(SettingsUiUpdate {
            session_id: session_id.to_owned(),
            mode: SettingsUiMode::Compose,
            open: true,
            ..SettingsUiUpdate::default()
        })
    }

    fn close_settings_ui(&self, session_id: &str) -> Result<SettingsUiUpdate, GatewayError> {
        Ok(SettingsUiUpdate {
            session_id: session_id.to_owned(),
            mode: SettingsUiMode::None,
            open: false,
            dirty: true,
            ..SettingsUiUpdate::default()
        })
    }

    fn shutdown(&self) {
        self.shut_down.store(true, Ordering::SeqCst);
    }
}

#[test]
fn active_settings_ui_pins_worker_under_resident_limit_until_closed() {
    let spawned = Arc::new(AtomicUsize::new(0));
    let spawned_clone = Arc::clone(&spawned);
    let pool = PluginWorkerPool::with_spawn(Arc::new(move |_| {
        let idx = spawned_clone.fetch_add(1, Ordering::SeqCst);
        Arc::new(ScriptedSettingsWorker::new(&format!("w{idx}")))
    }));
    pool.set_resident_worker_limit(Some(1));

    let alpha = Path::new("/ext/Alpha.cs3");
    let beta = Path::new("/ext/Beta.cs3");
    pool.load_extension(alpha, false).expect("load alpha");
    let opened = pool
        .open_settings_ui(alpha, SettingsUiOpenSpec::default())
        .expect("open ui");
    assert!(opened.open);

    // Loading Beta under resident_limit=1 must NOT park Alpha while Alpha's settings UI is open.
    pool.load_extension(beta, false).expect("load beta");
    let polled = pool
        .poll_settings_ui(&opened.session_id)
        .expect("alpha worker stayed alive while pinned");
    assert!(polled.open);

    // Closing unpins Alpha and enforces resident_limit=1.
    let closed = pool
        .close_settings_ui(&opened.session_id)
        .expect("close ui");
    assert!(!closed.open && closed.dirty);
    assert!(
        pool.poll_settings_ui(&opened.session_id).is_err(),
        "closed session must be forgotten"
    );
}

#[test]
fn race_settings_ui_open_poll_and_other_plugin_searches_never_park_pinned_worker() {
    let pool = Arc::new(PluginWorkerPool::with_spawn(Arc::new(|_| {
        Arc::new(ScriptedSettingsWorker::new("race"))
    })));
    pool.set_resident_worker_limit(Some(1));

    let alpha = Path::new("/ext/Alpha.cs3");
    let beta = Path::new("/ext/Beta.cs3");
    pool.load_extension(alpha, false).expect("load alpha");
    pool.load_extension(beta, false).expect("load beta");

    let opened = pool
        .open_settings_ui(alpha, SettingsUiOpenSpec::default())
        .expect("open alpha ui");
    let session_id = opened.session_id;
    let barrier = Arc::new(Barrier::new(4));

    let mut handles = Vec::new();
    for worker_idx in 0..4 {
        let pool_c = Arc::clone(&pool);
        let barrier_c = Arc::clone(&barrier);
        let sid = session_id.clone();
        handles.push(std::thread::spawn(move || {
            barrier_c.wait();
            for _ in 0..150 {
                if worker_idx % 2 == 0 {
                    // Alpha's pinned settings UI must never fail due to parking.
                    let reply = pool_c.poll_settings_ui(&sid).expect("pinned poll succeeds");
                    assert!(reply.open);
                } else {
                    // Concurrent Beta searches try to enforce resident_limit=1.
                    let _ = pool_c.search("Beta", "query", 1);
                }
            }
        }));
    }
    for handle in handles {
        handle.join().expect("thread finished without panic");
    }

    // Back input self-dismisses and releases the pin cleanly.
    let dismissed = pool
        .input_settings_ui(&session_id, &SettingsUiInput::Back)
        .expect("back dismiss");
    assert!(!dismissed.open && dismissed.dirty);
    assert!(pool.poll_settings_ui(&session_id).is_err());
}

//! The `cloudstream` executable.
#![forbid(unsafe_code)]
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

use app_shell::{
    build_services, build_webview, install_panic_hook, page_program, prepare_window_graphics,
    purge_ephemeral_caches_on_startup, request_wipe, spawn_wipe_helper, start_cloudflare_watch,
    start_logging, start_storage_cleanup, validate_wipe_target, wants_own_check_window,
    wipe_if_requested, AppPaths, RetryPlan, ServiceOptions,
};
use ui_slint::{run_desktop_app_with, AppExtras, KeepAwakeSwitch, WipeRequest};

fn main() -> anyhow::Result<()> {
    let launched_at = Instant::now();
    let paths = AppPaths::from_environment()?;
    // First of all: a fallback start-up wipe runs before anything is opened.
    let wipe = wipe_if_requested(paths.data_dir(), RetryPlan::default());
    let debug_logs = start_logging(&paths.log_file());
    // From here a panic anywhere is written to the log (the app has no console to print it).
    install_panic_hook();
    wipe.log();
    tracing::info!(data_dir = %paths.data_dir().display(), "cloudstream starting");
    let services = build_services(&paths, &ServiceOptions::default())?;
    purge_ephemeral_caches_on_startup(&services);
    let cleanup = start_storage_cleanup(paths.data_dir(), &services, &debug_logs);
    let wipe_on_exit = Arc::new(AtomicBool::new(false));
    // Verification windows open only for sites the viewer allowed (Verify in the app).
    let cloudflare = Some(start_cloudflare_watch(paths.data_dir(), &services.settings));
    let display_awake = Arc::new(display_awake::DisplayAwake::start(
        "CloudStream",
        "Playing video",
    ));
    let extras = AppExtras {
        cloudflare,
        own_check_window: wants_own_check_window(),
        data_dir: Some(paths.data_dir().to_path_buf()),
        request_wipe: Some(wipe_request(
            paths.data_dir().to_path_buf(),
            Arc::clone(&wipe_on_exit),
        )),
        debug_logs: Some(Box::new(move |enabled| debug_logs.set_enabled(enabled))),
        cleanup: Some(cleanup.handle()),
        webview: Some(build_webview(paths.data_dir())),
        keep_awake: Some(keep_awake_switch(&display_awake)),
        video_host: prepare_window_graphics(paths.data_dir()),
        page_browser: page_program(paths.data_dir()),
        launched_at: Some(launched_at),
    };
    let result = run_desktop_app_with(services, extras)
        .map_err(|error| anyhow::anyhow!("window failed: {error}"));
    // Release any active OS display/sleep wake lock before tearing down workers or wiping data.
    drop(display_awake);
    // Stop the background cleanup worker before checking for a post-exit data wipe.
    drop(cleanup);
    // Services, sidecar JVMs, SQLite, and cloudstream-verify are dropped now; finish the wipe.
    if wipe_on_exit.load(Ordering::SeqCst) {
        run_post_exit_wipe(paths.data_dir());
    }
    result
}

/// Connects the UI's keep-awake policy to the dedicated OS wake-lock worker.
fn keep_awake_switch(display_awake: &Arc<display_awake::DisplayAwake>) -> KeepAwakeSwitch {
    let awake = Arc::clone(display_awake);
    Box::new(move |active| awake.set_active(active))
}

/// "Delete all saved data": validates the folder, writes the fallback marker, and signals exit wipe.
fn wipe_request(data_dir: PathBuf, wipe_on_exit: Arc<AtomicBool>) -> WipeRequest {
    Box::new(move || {
        let portable_exe = std::env::var_os("CS_PORTABLE_EXE").map(PathBuf::from);
        let current_exe = std::env::current_exe().ok();
        validate_wipe_target(&data_dir, portable_exe.as_deref(), current_exe.as_deref())?;
        request_wipe(&data_dir)?;
        wipe_on_exit.store(true, Ordering::SeqCst);
        Ok(())
    })
}

/// Removes the Windows AppContainer profile and starts the detached `%TEMP%` helper so `data_dir`
/// (including unpacked portable `runtime-*`) is deleted completely once this process exits.
fn run_post_exit_wipe(data_dir: &Path) {
    if let Err(error) = extension_runtime::delete_sidecar_app_container() {
        tracing::warn!(%error, "could not remove sidecar AppContainer profile");
    }
    if let Err(error) = spawn_wipe_helper(data_dir) {
        tracing::error!(
            data_dir = %data_dir.display(),
            %error,
            "could not start post-exit data wipe helper; next launch will wipe via marker"
        );
    }
}

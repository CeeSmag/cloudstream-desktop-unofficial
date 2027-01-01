//! Starts the Cloudflare verification watcher and finds its helper program, which also shows the web
//! pages of plugins' settings.

use std::path::{Path, PathBuf};

use app_services::SettingsService;
use cloudflare_bridge::{
    spawn_watcher, AllowedHosts, ExchangeFolders, HelperLaunch, SavedPasses, WatchConfig,
    WatchHandle,
};
use extension_runtime::PluginFolders;
use plugin_pages::PageProgram;

/// Overrides where the verification helper is (for development builds).
const HELPER_VARIABLE: &str = "CS_VERIFY_HELPER";

/// `own` opens site checks in windows of their own instead of on the app's card, for finding a problem.
const WINDOW_VARIABLE: &str = "CS_VERIFY_WINDOW";

/// True when site checks are to open in windows of their own.
pub fn wants_own_check_window() -> bool {
    std::env::var_os(WINDOW_VARIABLE).is_some_and(|value| value == "own")
}

/// The helper's file name next to the app's program.
fn helper_file_name() -> &'static str {
    if cfg!(windows) {
        "cloudstream-verify.exe"
    } else {
        "cloudstream-verify"
    }
}

/// Where plugins ask for site checks: in a folder of their own data folder each kind.
fn exchange_folders(folders: &PluginFolders) -> [PathBuf; 2] {
    [folders.untrusted(), folders.trusted()].map(|folder| folder.join("cloudflare"))
}

/// Starts watching the folders plugins ask in, with the sites the viewer allowed before.
pub fn start_cloudflare_watch(data_dir: &Path, settings: &SettingsService) -> WatchHandle {
    let asked_in = exchange_folders(&PluginFolders::new(data_dir));
    let [untrusted, trusted] = asked_in.clone();
    let exchange = ExchangeFolders::new(untrusted, Some(trusted));
    exchange.clear();
    let saved = settings.cloudflare_allowed_hosts().unwrap_or_else(|error| {
        tracing::warn!(%error, "could not read the allowed Cloudflare sites; asking again");
        Vec::new()
    });
    let helper = find_helper().map(|program| HelperLaunch {
        program,
        args: helper_args(
            &asked_in,
            &data_dir.join("cloudflare_browser"),
            &data_dir.join("webview_resolver"),
        ),
    });
    if helper.is_none() {
        tracing::warn!(
            "no Cloudflare verification helper next to the program; such sites cannot be verified"
        );
    }
    let watch = spawn_watcher(WatchConfig {
        exchange,
        allowed: AllowedHosts::new(saved),
        helper,
        passes: saved_passes(data_dir),
    });
    let idle = settings
        .helper_idle()
        .map(memory_budget::HelperIdle::as_duration)
        .unwrap_or_else(|error| {
            tracing::warn!(%error, "verification helper idle time not read; keeping it open");
            None
        });
    watch.set_helper_idle(idle);
    let ask = settings.ask_before_check().unwrap_or_else(|error| {
        tracing::warn!(%error, "the choice to ask before site checks was not read; asking");
        true
    });
    watch.set_ask_first(ask);
    match settings.helper_windows() {
        Ok(windows) => watch.set_helper_windows(windows.count()),
        Err(error) => {
            tracing::warn!(%error, "verification window limit not read; the helper uses its own");
        }
    }
    watch
}

/// Shows the web pages of plugins' settings, with the same program. What pages store stays outside
/// `<data>/sidecar`, where plugins can read. Only Windows lets a program place its window on
/// another one's; elsewhere pages open in the viewer's browser.
pub fn page_program(data_dir: &Path) -> Option<PageProgram> {
    let program = find_helper().filter(|_| cfg!(windows))?;
    Some(PageProgram {
        program,
        folder: data_dir.join("plugin_browser"),
    })
}

/// Passes kept in `<data>/cloudflare_passes`, outside `<data>/sidecar` (the only part of the data folder a
/// plugin's sandbox may read). Without the folder every request is checked in the window, as before.
fn saved_passes(data_dir: &Path) -> Option<SavedPasses> {
    SavedPasses::on_disk(passes_dir(data_dir))
        .map_err(|error| {
            tracing::warn!(%error, "saved Cloudflare passes are off: every site is checked again");
        })
        .ok()
}

/// Where saved passes live: beside the sidecar's folder, never inside it.
fn passes_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("cloudflare_passes")
}

fn helper_args(
    [untrusted, trusted]: &[PathBuf; 2],
    profile: &Path,
    resolve_profiles: &Path,
) -> Vec<String> {
    vec![
        "--exchange".to_owned(),
        untrusted.to_string_lossy().into_owned(),
        "--trusted-exchange".to_owned(),
        trusted.to_string_lossy().into_owned(),
        "--profile".to_owned(),
        profile.to_string_lossy().into_owned(),
        "--resolve-profiles".to_owned(),
        resolve_profiles.to_string_lossy().into_owned(),
    ]
}

/// `CS_VERIFY_HELPER`, else `cloudstream-verify` next to the running program.
fn find_helper() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os(HELPER_VARIABLE).map(PathBuf::from) {
        return path.is_file().then_some(path);
    }
    let program = std::env::current_exe().ok()?;
    let helper = program.parent()?.join(helper_file_name());
    helper.is_file().then_some(helper)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_passes_live_beside_the_sandboxed_sidecar_folder_not_inside_it() {
        let data = Path::new("/d");
        let passes = passes_dir(data);
        assert_eq!(passes, Path::new("/d/cloudflare_passes"));
        assert!(!passes.starts_with(data.join("sidecar")));
        assert!(!passes.starts_with(data.join("sidecar_trusted")));
    }

    #[test]
    fn each_kind_of_plugin_asks_in_its_own_data_folder() {
        let [untrusted, trusted] = exchange_folders(&PluginFolders::new(Path::new("/d")));
        assert_eq!(untrusted, Path::new("/d/sidecar/cloudflare"));
        assert_eq!(trusted, Path::new("/d/sidecar_trusted/cloudflare"));
    }

    #[test]
    fn saved_passes_open_a_private_folder_and_report_a_blocked_one() {
        let data = std::env::temp_dir().join(format!("cs_wiring_passes_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        std::fs::create_dir_all(&data).expect("data");
        assert!(saved_passes(&data).is_some());
        assert!(data.join("cloudflare_passes").is_dir());
        let blocked = data.join("file");
        std::fs::write(&blocked, "x").expect("file");
        assert!(
            saved_passes(&blocked).is_none(),
            "a data folder that is a file turns the feature off"
        );
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn helper_args_name_all_folders() {
        let args = helper_args(
            &["/d/one/cloudflare", "/d/other/cloudflare"].map(PathBuf::from),
            Path::new("/d/cloudflare_browser"),
            Path::new("/d/webview_resolver"),
        );
        assert_eq!(
            args,
            [
                "--exchange",
                "/d/one/cloudflare",
                "--trusted-exchange",
                "/d/other/cloudflare",
                "--profile",
                "/d/cloudflare_browser",
                "--resolve-profiles",
                "/d/webview_resolver",
            ]
        );
    }
}

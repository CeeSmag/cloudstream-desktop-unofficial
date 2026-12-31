//! How the process of a plugin is started: untrusted ones inside the sandbox, trusted ones outside it, each
//! kind with a data folder of its own.

use std::path::Path;
use std::sync::Arc;

use extension_api::GatewayError;

use crate::converted_code::delete_converted;
use crate::plugin_data_process::DataProcesses;
use crate::plugin_folders::{PluginFolders, Side};
use crate::plugin_homes::PluginHomes;
use crate::plugin_worker_maps::Worker;
use crate::{RpcProviderGateway, SidecarLaunchConfig, SidecarProcessTransport};

/// The two ways plugin processes are started.
#[derive(Clone)]
pub struct PluginLaunches {
    untrusted: SidecarLaunchConfig,
    trusted: SidecarLaunchConfig,
    /// None: the processes keep nothing on disk (scripted ones in tests).
    kept: Option<Kept>,
}

/// Where the plugins' data are.
#[derive(Clone)]
struct Kept {
    folders: PluginFolders,
    homes: Arc<PluginHomes>,
}

impl PluginLaunches {
    /// The app's plugins, which keep their data in `folders`. Every process is forked on one spawner thread
    /// that lives as long as these settings.
    pub fn in_folders(config: SidecarLaunchConfig, folders: &PluginFolders) -> Self {
        let config = with_own_spawner(config);
        let mut launches = Self {
            untrusted: config.clone().with_data_dir(&folders.untrusted()),
            trusted: for_trusted(config, &folders.trusted()),
            kept: None,
        };
        let processes = Box::new(DataProcesses::new(launches.clone()));
        launches.kept = Some(Kept {
            folders: folders.clone(),
            homes: Arc::new(PluginHomes::new(folders.homes(), processes)),
        });
        launches
    }

    /// Processes that keep nothing on disk, as scripted ones.
    pub fn without_data(config: SidecarLaunchConfig) -> Self {
        let config = with_own_spawner(config);
        Self {
            trusted: config.clone(),
            untrusted: config,
            kept: None,
        }
    }

    /// How a process of `side` is started.
    pub(crate) fn of(&self, side: Side) -> &SidecarLaunchConfig {
        match side {
            Side::Untrusted => &self.untrusted,
            Side::Trusted => &self.trusted,
        }
    }

    /// A process for the plugin at `path`, started with its first call. What the plugin has stored is in that
    /// process's folder from here on, and stays there as long as the process may run.
    pub(crate) fn worker(&self, path: &Path, trusted: bool) -> Result<Worker, GatewayError> {
        let side = Side::of(trusted);
        let transport = SidecarProcessTransport::new(self.of(side).clone());
        let transport = match &self.kept {
            Some(kept) => transport.holding(kept.homes.settle(path, side)?),
            None => transport,
        };
        Ok(Arc::new(RpcProviderGateway::new(transport)))
    }

    /// The plugin at `path` does not run any more and is about to be removed.
    pub(crate) fn clear_up_after(&self, path: &Path) {
        let Some(kept) = &self.kept else {
            return;
        };
        kept.homes.tidy(path);
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        for folder in [kept.folders.untrusted(), kept.folders.trusted()] {
            delete_converted(&folder, &name);
        }
    }
}

/// Trusted plugins skip AppContainer and Landlock and keep the limits on memory and processes.
fn for_trusted(config: SidecarLaunchConfig, folder: &Path) -> SidecarLaunchConfig {
    let config = config.with_data_dir(folder).without_os_fs_sandbox();
    #[cfg(target_os = "linux")]
    let config = with_own_temp_folder(config, folder);
    config
}

/// Libraries unpack their native code into the folder for temporary files and load it from there. On Linux
/// that is `/tmp`, where the sandbox lets untrusted plugins write.
#[cfg(target_os = "linux")]
fn with_own_temp_folder(mut config: SidecarLaunchConfig, folder: &Path) -> SidecarLaunchConfig {
    let temp = folder.join("tmp");
    if let Err(error) = std::fs::create_dir_all(&temp) {
        tracing::warn!(%error, folder = %temp.display(), "no folder for temporary files of trusted plugins");
    }
    config.add_java_option(&format!("-Djava.io.tmpdir=\"{}\"", temp.display()));
    config
}

/// Gives `config` a spawner thread unless it has one; without a thread the workers are forked on
/// the calling thread, which on Linux kills them when that thread ends (logged, still usable).
fn with_own_spawner(config: SidecarLaunchConfig) -> SidecarLaunchConfig {
    if config.spawner.is_some() {
        return config;
    }
    match crate::SidecarSpawner::start() {
        Ok(spawner) => config.with_spawner(Arc::new(spawner)),
        Err(error) => {
            tracing::warn!(%error, "no sidecar spawner thread; sidecars start on the calling thread");
            config
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_kind_of_plugin_gets_a_data_folder_of_its_own() {
        let folders = PluginFolders::new(Path::new("/data"));
        let config = SidecarLaunchConfig::for_install(Path::new("h"), None);
        let launches = PluginLaunches::in_folders(config, &folders);
        let options = |side| {
            let environment = &launches.of(side).environment;
            environment
                .iter()
                .find(|(name, _)| name == "JAVA_OPTS")
                .map(|(_, value)| value.clone())
                .expect("options")
        };
        let folder = |path: std::path::PathBuf| format!("\"{}\"", path.display());
        let (untrusted, trusted) = (options(Side::Untrusted), options(Side::Trusted));
        assert!(untrusted.contains(&folder(folders.untrusted())));
        assert!(trusted.contains(&folder(folders.trusted())));
        assert!(
            !trusted.contains(&folder(folders.untrusted()))
                && !trusted.contains(&folder(folders.untrusted().join("skiko"))),
            "a trusted plugin is pointed at a folder untrusted ones write to: {trusted}"
        );
        assert!(launches.of(Side::Untrusted).os_fs_sandbox);
        assert!(!launches.of(Side::Trusted).os_fs_sandbox);
    }
}

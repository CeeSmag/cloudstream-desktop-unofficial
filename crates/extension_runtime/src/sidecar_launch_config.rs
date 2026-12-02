use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::Arc;

use extension_api::GatewayError;

use crate::jvm_crash_report::crash_report_options;
use crate::SidecarSpawner;

/// Environment variable holding the sidecar install directory.
const SIDECAR_HOME_VARIABLE: &str = "CS_SIDECAR_HOME";
/// Environment variable holding the JDK 21 home the sidecar must run on.
const SIDECAR_JAVA_HOME_VARIABLE: &str = "CS_SIDECAR_JAVA_HOME";
/// Maximum JVM heap size for the sidecar process so untrusted plugins cannot exhaust host RAM.
const SIDECAR_MAX_HEAP_OPTION: &str = "-Xmx512m";
/// Shrinks HotSpot's default 1 GiB compressed-class reservation so Linux `RLIMIT_AS` can apply.
const SIDECAR_COMPRESSED_CLASS_OPTION: &str = "-XX:CompressedClassSpaceSize=256m";
/// Plugins (e.g. MultiSource) use Swing dispatchers; without this Linux tries X11 and dies.
#[cfg(target_os = "linux")]
const SIDECAR_HEADLESS_OPTION: &str = "-Djava.awt.headless=true";

/// How to start the sidecar process.
#[derive(Debug, Clone)]
pub struct SidecarLaunchConfig {
    /// Executable to start.
    pub program: PathBuf,
    /// Arguments passed to it.
    pub args: Vec<String>,
    /// Extra environment variables for the child process.
    pub environment: Vec<(String, String)>,
    /// When true (default with `with_data_dir`), use AppContainer / Landlock.
    /// Trusted plugins clear this so they skip the FS jail while keeping heap and Job/rlimit.
    pub os_fs_sandbox: bool,
    /// The long-lived thread that forks the sidecar; None forks on the calling thread (tests).
    pub spawner: Option<Arc<SidecarSpawner>>,
}

impl SidecarLaunchConfig {
    /// Builds the config for an installed sidecar (`<home>/bin/cs-sidecar[.bat]`).
    pub fn for_install(home: &Path, java_home: Option<&Path>) -> Self {
        let script = if cfg!(windows) {
            "cs-sidecar.bat"
        } else {
            "cs-sidecar"
        };
        let environment = java_home
            .map(|path| vec![("JAVA_HOME".to_owned(), path.to_string_lossy().into_owned())])
            .unwrap_or_default();
        Self {
            program: home.join("bin").join(script),
            args: Vec::new(),
            environment,
            os_fs_sandbox: false,
            spawner: None,
        }
    }

    /// Forks every sidecar on `spawner`'s thread (see [`SidecarSpawner`] for why).
    pub fn with_spawner(mut self, spawner: Arc<SidecarSpawner>) -> Self {
        self.spawner = Some(spawner);
        self
    }

    /// Starts `command` on the spawner thread when there is one, else on this thread.
    pub(crate) fn spawn_child(&self, mut command: Command) -> std::io::Result<Child> {
        match &self.spawner {
            Some(spawner) => spawner.spawn(command),
            None => command.spawn(),
        }
    }

    /// Makes the sidecar keep the files extensions write (their settings and key/value data)
    /// inside `data_dir` instead of in the user's profile, and caps the JVM heap size.
    pub fn with_data_dir(mut self, data_dir: &Path) -> Self {
        let option = format!("-Dcloudstream.data.dir=\"{}\"", data_dir.display());
        self.add_java_option(&option);
        self.add_java_option(SIDECAR_MAX_HEAP_OPTION);
        // Linux Landlock path also sets RLIMIT_AS; without this the JVM reserves 1 GiB CCS and dies.
        self.add_java_option(SIDECAR_COMPRESSED_CLASS_OPTION);
        #[cfg(target_os = "linux")]
        self.add_java_option(SIDECAR_HEADLESS_OPTION);
        // Everything the sidecar prints is read as UTF-8, whatever the Windows code page is.
        self.add_java_option(
            "-Dstdout.encoding=UTF-8 -Dstderr.encoding=UTF-8 -Dfile.encoding=UTF-8",
        );
        // AppContainer cannot open HKCU\Software\JavaSoft\Prefs; keep prefs in memory.
        self.add_java_option("-Djava.util.prefs.PreferencesFactory=sidecar.NoOpPreferencesFactory");
        // Keep Skiko's native raster extraction cache inside the sandbox's writable data_dir (never $HOME).
        // Note: `skiko.library.path` expects a pre-extracted DLL; `skiko.data.path` is the extraction/cache dir.
        let skiko_dir = data_dir.join("skiko");
        let skiko_option = format!("-Dskiko.data.path=\"{}\"", skiko_dir.display());
        self.add_java_option(&skiko_option);
        // A crash report belongs where the sandbox can write and someone looks (`jvm_crash_report.rs`).
        self.add_java_option(&crash_report_options(data_dir));
        self.os_fs_sandbox = true;
        self
    }

    /// Trusted plugins: keep `data.dir` and heap caps, but do not use AppContainer / Landlock.
    pub fn without_os_fs_sandbox(mut self) -> Self {
        self.os_fs_sandbox = false;
        self
    }

    /// On Windows, makes the sidecar trust the certificates Windows trusts and fetch missing
    /// intermediate certificates. The bundled JVM only knows its own short list, so sites that
    /// every browser accepts would otherwise fail with "unable to find valid certification path".
    pub fn with_system_trust_store(mut self) -> Self {
        if cfg!(windows) {
            self.add_java_option("-Djavax.net.ssl.trustStoreType=Windows-ROOT");
            self.add_java_option("-Dcom.sun.security.enableAIAcaIssuers=true");
        }
        self
    }

    pub(crate) fn add_java_option(&mut self, option: &str) {
        let existing = self
            .environment
            .iter_mut()
            .find(|(name, _)| name == "JAVA_OPTS");
        match existing {
            Some((_, value)) => {
                value.push(' ');
                value.push_str(option);
            }
            None => self
                .environment
                .push(("JAVA_OPTS".to_owned(), option.to_owned())),
        }
    }

    /// Reads `CS_SIDECAR_HOME` and optionally `CS_SIDECAR_JAVA_HOME`.
    pub fn from_environment() -> Result<Self, GatewayError> {
        let home = std::env::var_os(SIDECAR_HOME_VARIABLE).ok_or_else(|| {
            GatewayError::Unavailable(format!(
                "{SIDECAR_HOME_VARIABLE} is not set; run scripts/setup_sidecar.ps1 first"
            ))
        })?;
        let java_home = std::env::var_os(SIDECAR_JAVA_HOME_VARIABLE).map(PathBuf::from);
        Ok(Self::for_install(Path::new(&home), java_home.as_deref()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn for_install_points_at_script_inside_bin() {
        let config = SidecarLaunchConfig::for_install(Path::new("/opt/sidecar"), None);
        assert!(
            config.program.starts_with("/opt/sidecar/bin")
                || config.program.starts_with("/opt/sidecar\\bin")
        );
        assert!(config.environment.is_empty());
    }

    #[test]
    fn with_data_dir_passes_the_folder_as_a_quoted_jvm_property() {
        let config = SidecarLaunchConfig::for_install(Path::new("h"), None)
            .with_data_dir(Path::new("/my data/sidecar"));
        let (name, value) = &config.environment[0];
        assert_eq!(name, "JAVA_OPTS");
        assert!(value.starts_with("-Dcloudstream.data.dir=\"") && value.contains("my data"));
        assert!(value.contains("-Xmx512m"), "heap cap must be present");
        assert!(
            value.contains("-XX:CompressedClassSpaceSize=256m"),
            "compressed class space must be capped for Linux RLIMIT_AS"
        );
        assert_eq!(
            value.contains("-Djava.awt.headless=true"),
            cfg!(target_os = "linux"),
            "headless AWT only on Linux (Windows keeps a real toolkit)"
        );
        assert!(
            value.contains("PreferencesFactory=sidecar.NoOpPreferencesFactory"),
            "AppContainer-safe prefs factory must be set"
        );
        let expected_skiko = Path::new("/my data/sidecar").join("skiko");
        assert!(
            value.contains(&format!(
                "-Dskiko.data.path=\"{}\"",
                expected_skiko.display()
            )),
            "Skiko extraction cache path must stay inside data_dir: {value}"
        );
    }

    #[test]
    fn with_data_dir_writes_a_jvm_crash_report_inside_the_data_dir() {
        let config = SidecarLaunchConfig::for_install(Path::new("h"), None)
            .with_data_dir(Path::new("/my data/sidecar"));
        let (_, value) = &config.environment[0];
        let report = Path::new("/my data/sidecar").join("hs_err_pid%p.log");
        assert!(
            value.contains(&format!("-XX:ErrorFile=\"{}\"", report.display())),
            "the crash report goes to the data dir the sandbox can write, quoted: {value}"
        );
    }

    #[test]
    fn java_options_are_combined_into_one_variable() {
        let config = SidecarLaunchConfig::for_install(Path::new("h"), None)
            .with_data_dir(Path::new("/d"))
            .with_system_trust_store();
        let options: Vec<&String> = config
            .environment
            .iter()
            .filter(|(name, _)| name == "JAVA_OPTS")
            .map(|(_, value)| value)
            .collect();
        assert_eq!(options.len(), 1, "one JAVA_OPTS entry");
        assert!(options[0].contains("cloudstream.data.dir"));
        assert_eq!(
            options[0].contains("Windows-ROOT"),
            cfg!(windows),
            "trust store option only on Windows"
        );
    }

    #[test]
    fn for_install_sets_java_home_when_given() {
        let config = SidecarLaunchConfig::for_install(Path::new("h"), Some(Path::new("/jdk21")));
        assert_eq!(
            config.environment,
            vec![("JAVA_HOME".to_owned(), "/jdk21".to_owned())]
        );
        assert!(!config.os_fs_sandbox);
    }

    #[test]
    fn with_data_dir_enables_os_fs_sandbox_until_cleared() {
        let sandboxed =
            SidecarLaunchConfig::for_install(Path::new("h"), None).with_data_dir(Path::new("/d"));
        assert!(sandboxed.os_fs_sandbox);
        assert!(!sandboxed.without_os_fs_sandbox().os_fs_sandbox);
    }
}

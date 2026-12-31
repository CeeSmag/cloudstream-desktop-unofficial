//! What the sidecar made from a plugin's file: its code converted for the desktop's Java, with stamps. When the
//! plugin is removed it goes too, from both data folders; what the plugin stored is kept for a reinstall.

use std::fs;
use std::io;
use std::path::Path;
use std::thread;
use std::time::Duration;

/// Where converted plugins lie in a data folder.
const CONVERTED: [&str; 2] = ["cache", "plugins"];
/// A process that has just been ended can hold its files for a moment.
const ATTEMPTS: u32 = 20;
const PAUSE: Duration = Duration::from_millis(25);
/// The digits of a time in milliseconds, which stands in the name of a file made beside one in use.
const TIME_DIGITS: usize = 13;

/// Deletes what was made from the plugin called `plugin` (its file's name without `.cs3`) in `data_dir`.
pub(crate) fn delete_converted(data_dir: &Path, plugin: &str) {
    let folder = CONVERTED
        .iter()
        .fold(data_dir.to_path_buf(), |path, name| path.join(name));
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    for entry in entries {
        if !is_made_from(&entry.file_name().to_string_lossy(), plugin) {
            continue;
        }
        if let Err(error) = delete(&entry.path()) {
            tracing::warn!(plugin, %error, "a removed plugin's converted code could not be deleted");
        }
    }
}

fn delete(file: &Path) -> io::Result<()> {
    let mut outcome = fs::remove_file(file);
    for _ in 1..ATTEMPTS {
        if !matches!(&outcome, Err(error) if error.kind() == io::ErrorKind::PermissionDenied) {
            break;
        }
        thread::sleep(PAUSE);
        outcome = fs::remove_file(file);
    }
    outcome
}

fn is_made_from(name: &str, plugin: &str) -> bool {
    let Some(rest) = name.strip_prefix(plugin) else {
        return false;
    };
    let ends = ["-jvm.jar", "-secure.jar", ".d2j_failed"];
    if ends.iter().any(|end| rest.starts_with(end)) {
        return true;
    }
    let Some(timed) = rest.strip_prefix('_') else {
        return false;
    };
    let after = timed.trim_start_matches(|c: char| c.is_ascii_digit());
    timed.len() - after.len() >= TIME_DIGITS && after.starts_with("-secure.jar")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_was_made_from_this_plugin_is_deleted() {
        let data = std::env::temp_dir().join(format!("cs_converted_{}", std::process::id()));
        let _ = fs::remove_dir_all(&data);
        let folder = data.join("cache").join("plugins");
        fs::create_dir_all(&folder).expect("folder");
        let made = [
            "Sample-jvm.jar",
            "Sample-jvm.jar.sha256",
            "Sample-secure.jar",
            "Sample-secure.jar.sha256",
            "Sample.d2j_failed",
            "Sample_1767000000000-secure.jar",
        ];
        let others = [
            "Sample_2-secure.jar",
            "SampleCine-jvm.jar",
            "Sample-Cine-jvm.jar",
            "OtherSample-jvm.jar",
        ];
        for name in made.iter().chain(&others) {
            fs::write(folder.join(name), "x").expect("file");
        }
        delete_converted(&data, "Sample");
        delete_converted(&data.join("missing"), "Sample");
        let left = |name: &&&str| folder.join(name).exists();
        assert_eq!(made.iter().filter(left).count(), 0);
        assert_eq!(others.iter().filter(left).count(), others.len());
        let _ = fs::remove_dir_all(&data);
    }
}

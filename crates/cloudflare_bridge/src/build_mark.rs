//! Tells two builds of one version apart in the logs.

use std::path::Path;
use std::time::UNIX_EPOCH;

/// The folder a portable build unpacks itself to starts with this; its end is the build's own mark.
const PACKAGE_FOLDER: &str = "runtime-";

/// The running program's size and time (seconds since 1970), as its file shows them, and for a
/// portable build the name of its folder. No other folder is named: it may say who the user is.
pub fn build_mark() -> String {
    std::env::current_exe().map_or_else(|_| "unknown".to_owned(), |program| mark_of(&program))
}

fn mark_of(program: &Path) -> String {
    let folder = program
        .parent()
        .and_then(Path::file_name)
        .and_then(|name| name.to_str())
        .filter(|name| name.starts_with(PACKAGE_FOLDER))
        .map(|name| format!("{name} "))
        .unwrap_or_default();
    let file = std::fs::metadata(program).ok();
    let size = file.as_ref().map_or(0, std::fs::Metadata::len);
    let time = file
        .and_then(|file| file.modified().ok())
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |since| since.as_secs());
    let folder: String = folder
        .chars()
        .filter(|c| !c.is_control() && *c != '"' && *c != '\\')
        .collect();
    format!("{folder}{size} bytes of {time}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mark_names_the_package_and_no_other_folder() {
        let root = std::env::temp_dir().join(format!("cs_build_mark_{}", std::process::id()));
        for (folder, is_named) in [("runtime-1.2.3-abc", true), ("Private Person", false)] {
            let dir = root.join(folder);
            std::fs::create_dir_all(&dir).expect("folder");
            let program = dir.join("app.exe");
            std::fs::write(&program, b"12345").expect("program");
            let mark = mark_of(&program);
            assert_eq!(mark.contains(folder), is_named, "{mark}");
            assert!(mark.contains("5 bytes of 1"), "{mark}");
        }
        assert_eq!(mark_of(&root.join("gone.exe")), "0 bytes of 0");
        let _ = std::fs::remove_dir_all(root);
    }
}

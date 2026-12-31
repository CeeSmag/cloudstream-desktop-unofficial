//! Where a plugin's browser keeps what its pages store: a folder of its own. In older versions all
//! plugins were profiles in one shared folder; a plugin takes its profile along from there once.

use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use std::{fs, process, thread};

use serde_json::{json, Value};

/// WebView2's own folder in the one it is given, and what it puts before the names of profiles there.
const INSIDE: &str = "EBWebView";
const PROFILE: &str = "WV2Profile_";
/// Has the key that the cookies are written with.
const STATE: &str = "Local State";
/// A browser that still has the profile open may just be closing.
const PATIENCE: Duration = Duration::from_secs(2);

/// The folder to start a plugin's browser in, with the sign-ins of the shared one.
pub fn own_folder(shared: &Path, profile: &str) -> PathBuf {
    settle(shared, profile, PATIENCE)
}

/// Deletes everything that the plugin's pages stored.
pub(crate) fn forget(shared: &Path, profile: &str) -> io::Result<()> {
    let old = profile_in(shared, profile);
    for folder in [shared.join(profile), meanwhile(shared, profile), old] {
        remove(&folder)?;
    }
    remove_if_left(shared)
}

fn settle(shared: &Path, profile: &str, patience: Duration) -> PathBuf {
    let end = Instant::now() + patience;
    while let Err(error) = take_along(shared, profile) {
        if Instant::now() >= end {
            tracing::warn!(%error, "a plugin's sign-ins stay in the shared folder until next time");
            return meanwhile(shared, profile);
        }
        thread::sleep(Duration::from_millis(50));
    }
    if let Err(error) = remove_if_left(shared) {
        tracing::warn!(%error, "the old browser folder of all plugins could not be removed yet");
    }
    shared.join(profile)
}

/// The profile moves in one step, last: before it everything is as it was, after it all is done.
fn take_along(shared: &Path, profile: &str) -> io::Result<()> {
    let own = shared.join(profile);
    let (from, to) = (profile_in(shared, profile), profile_in(&own, profile));
    if to.try_exists()? || !from.try_exists()? {
        return Ok(());
    }
    fs::create_dir_all(own.join(INSIDE))?;
    hand_over_key(&shared.join(INSIDE), &own.join(INSIDE))?;
    fs::rename(from, to) // when another window of the app was faster, the next try finds that out
}

/// Only the key: the file also names the profiles of the other plugins.
fn hand_over_key(from: &Path, to: &Path) -> io::Result<()> {
    let state = match fs::read(from.join(STATE)) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()), // nothing to read with it
        state => serde_json::from_slice::<Value>(&state?).unwrap_or_default(),
    };
    let key = json!({"os_crypt": state.get("os_crypt").unwrap_or(&json!({}))});
    let whole = to.join(format!(
        "{STATE} {} {:?}",
        process::id(),
        thread::current().id()
    ));
    fs::write(&whole, key.to_string())?;
    fs::rename(whole, to.join(STATE))
}

fn profile_in(folder: &Path, profile: &str) -> PathBuf {
    folder.join(INSIDE).join(format!("{PROFILE}{profile}"))
}

/// For visits while the sign-ins cannot be taken along; the next one tries again.
fn meanwhile(shared: &Path, profile: &str) -> PathBuf {
    shared.join(format!("{profile}-meanwhile"))
}

/// Removes the shared folder once no plugin has a profile in it.
fn remove_if_left(shared: &Path) -> io::Result<()> {
    let inside = shared.join(INSIDE);
    if !inside.try_exists()? {
        return Ok(());
    }
    for entry in fs::read_dir(&inside)? {
        if entry?.file_name().to_string_lossy().starts_with(PROFILE) {
            return Ok(());
        }
    }
    remove(&inside)
}

fn remove(folder: &Path) -> io::Result<()> {
    match fs::remove_dir_all(folder) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        removed => removed,
    }
}

#[cfg(test)]
#[path = "own_folder_tests.rs"]
mod tests;

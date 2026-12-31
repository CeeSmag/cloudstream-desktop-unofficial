//! Brings what a plugin has stored from one side to the other: copied first, deleted only when the copy is
//! complete and on the disk.
//!
//! | Step | If the app ends right after it |
//! |---|---|
//! | 1. note: the other side holds something unfinished | the data counts where it was; the next start cleans the other side and copies again |
//! | 2. copy | the same |
//! | 3. note: the data counts on the new side | the copy is complete; the next start only cleans the old side |
//! | 4. delete on the old side | the same |
//! | 5. note: nothing is left behind | done |
//!
//! Every note is written whole or not at all, so there is no state in which half a copy counts.

use std::path::Path;
use std::thread;

use extension_api::GatewayError;
use serde_json::Value;

use crate::plugin_folders::Side;
use crate::plugin_homes::{Home, HomeNote};

/// More pages than any plugin's data has; an export that does not end is given up.
const MAX_PAGES: usize = 100_000;

/// Some of what a plugin has stored. The app passes it on and does not look into it: it comes from where
/// any untrusted plugin can write.
pub(crate) struct DataPage(pub(crate) Value);

impl DataPage {
    fn is_last(&self) -> Result<bool, GatewayError> {
        let done = self.0.get("done").and_then(Value::as_bool);
        done.ok_or_else(|| GatewayError::Decode {
            method: "export_plugin_data".to_owned(),
            reason: "a page does not say whether it is the last".to_owned(),
        })
    }
}

/// What one plugin has stored on one side.
pub(crate) trait StoredData: Send + Sync {
    /// Has everything ready, so the first call does not wait for it.
    fn prepare(&self) {}

    /// The next page, from the beginning when `first`. `with_unknown`: also settings nobody is known to own.
    fn export(&self, first: bool, with_unknown: bool) -> Result<DataPage, GatewayError>;

    /// Takes in a page. It is on the disk when the last one has been taken in.
    fn import(&self, first: bool, page: DataPage) -> Result<(), GatewayError>;

    /// Deletes all that only this plugin uses.
    fn delete(&self) -> Result<(), GatewayError>;
}

/// Opens what a plugin has stored on either side.
pub(crate) trait DataSides: Send + Sync {
    fn open(&self, side: Side, plugin: &Path) -> Box<dyn StoredData>;
}

/// Sees to it that the plugin's data counts on `side` and is gone from the other one. The caller holds the
/// only lock on `note`.
pub(crate) fn bring(
    note: &HomeNote,
    sides: &dyn DataSides,
    plugin: &Path,
    side: Side,
) -> Result<(), GatewayError> {
    let before = note.read();
    let other = sides.open(side.other(), plugin);
    if before.side != side {
        copy(
            note,
            before,
            other.as_ref(),
            sides.open(side, plugin).as_ref(),
        )?;
        tracing::info!(plugin = %plugin.display(), to = ?side, "a plugin's data went along with the change of its trust");
    }
    if let Err(error) = other.delete() {
        tracing::warn!(plugin = %plugin.display(), %error, "a plugin's old data could not be deleted yet; its next start tries again");
        return Ok(());
    }
    note.write(Home {
        side,
        leftovers: false,
    })
}

/// Steps 1 to 3: afterwards the data counts at `to`.
fn copy(
    note: &HomeNote,
    before: Home,
    from: &dyn StoredData,
    to: &dyn StoredData,
) -> Result<(), GatewayError> {
    prepare_both(from, to);
    if before.leftovers {
        to.delete()?;
    }
    note.write(Home {
        leftovers: true,
        ..before
    })?;
    // Trusted plugins may read everything anyway. The other way nothing goes along that may be another's.
    pass_on(from, to, before.side == Side::Untrusted)?;
    note.write(Home {
        side: before.side.other(),
        leftovers: true,
    })
}

fn pass_on(
    from: &dyn StoredData,
    to: &dyn StoredData,
    with_unknown: bool,
) -> Result<(), GatewayError> {
    for number in 0..MAX_PAGES {
        let is_first = number == 0;
        let page = from.export(is_first, with_unknown)?;
        let is_last = page.is_last()?;
        to.import(is_first, page)?;
        if is_last {
            return Ok(());
        }
    }
    Err(GatewayError::Unavailable(
        "what the plugin has stored does not end".to_owned(),
    ))
}

/// Side by side, since each starts a process.
fn prepare_both(from: &dyn StoredData, to: &dyn StoredData) {
    thread::scope(|both| {
        let beside = thread::Builder::new()
            .name("plugin-data".to_owned())
            .spawn_scoped(both, || to.prepare());
        from.prepare();
        if let Err(error) = beside {
            tracing::debug!(%error, "no thread to start the second process on; its first call starts it");
        }
    });
}

#[cfg(test)]
#[path = "plugin_data_move_tests.rs"]
pub(crate) mod tests;

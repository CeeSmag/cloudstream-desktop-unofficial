//! Whether an installed plugin has a newer version in its repository (`docs/PLUGIN_UPDATES.md`).
//! Pure: the catalog is read elsewhere.
//!
//! The rule is the official app's (`PluginManager.OnlinePluginData.isOutdated`): the listing's
//! version is higher than the installed one, or it is [`ALWAYS_UPDATE_VERSION`]. Unlike the
//! official app, nothing is updated by itself: the viewer is told and presses Update (an
//! intentional difference the owner chose).

use core_model::InstalledExtension;

use crate::extension_content::listing_of;
use crate::PluginHit;

/// A listing version that means "always offer an update" (official `PLUGIN_VERSION_ALWAYS_UPDATE`).
pub const ALWAYS_UPDATE_VERSION: i64 = -1;
/// A listing status that means the plugin is down (official `PROVIDER_STATUS_DOWN`): never
/// offered as an update.
pub const STATUS_DOWN: i32 = 0;

/// What the catalog says about one installed plugin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginUpdate {
    /// Its repository offers the same or an older version.
    UpToDate,
    /// Its repository offers a newer version.
    Outdated {
        /// The version offered.
        latest: i64,
        /// The listing to install it from.
        hit: Box<PluginHit>,
    },
    /// It could not be checked: no repository recorded, or its repository does not list it (or
    /// could not be read).
    Unknown,
}

/// The update state of `installed` against the plugins its repositories offer.
pub fn plugin_update(installed: &InstalledExtension, catalog: &[PluginHit]) -> PluginUpdate {
    let Some(hit) = listing_of(catalog, installed) else {
        return PluginUpdate::Unknown;
    };
    let listing = &hit.plugin;
    let is_newer = listing.version > installed.version || listing.version == ALWAYS_UPDATE_VERSION;
    if is_newer && listing.status != Some(STATUS_DOWN) {
        PluginUpdate::Outdated {
            latest: listing.version,
            hit: Box::new(hit.clone()),
        }
    } else {
        PluginUpdate::UpToDate
    }
}

/// The installed plugins that have a newer version, each with the listing to install, in the
/// order given.
pub fn outdated_plugins<'a>(
    installed: &'a [InstalledExtension],
    catalog: &[PluginHit],
) -> Vec<(&'a InstalledExtension, PluginHit)> {
    installed
        .iter()
        .filter_map(|extension| match plugin_update(extension, catalog) {
            PluginUpdate::Outdated { hit, .. } => Some((extension, *hit)),
            PluginUpdate::UpToDate | PluginUpdate::Unknown => None,
        })
        .collect()
}

#[cfg(test)]
#[path = "plugin_updates_tests.rs"]
mod tests;

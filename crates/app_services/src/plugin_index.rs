//! Every extension of every saved repository, kept in memory.

use core_model::PluginListing;
use serde::{Deserialize, Serialize};

/// One repository with the extensions it offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexedRepository {
    /// Address of the repository's `repo.json`.
    pub url: String,
    /// Display name.
    pub name: String,
    /// Address of the repository's icon, when it has one.
    pub icon_url: Option<String>,
    /// The extensions it offers that the app supports (video plugins).
    pub plugins: Vec<PluginListing>,
    /// The extensions it offers that the app does not support (not video plugins). Never shown or
    /// installed; kept so installed extensions can be matched to their listing.
    pub refused: Vec<PluginListing>,
    /// False when one of its lists could not be read, so plugins may be missing.
    pub(crate) is_complete: bool,
    /// When its lists were asked for, as a number that only grows (`plugin_catalog`).
    pub(crate) asked_at: u64,
    /// When their answers were in, by the same count.
    pub(crate) read_at: u64,
}

impl IndexedRepository {
    /// Its first entry for the plugin `internal_name`, whether the app supports that plugin or not.
    pub(crate) fn entry(&self, internal_name: &str) -> Option<PluginHit> {
        self.plugins
            .iter()
            .chain(&self.refused)
            .find(|plugin| plugin.internal_name == internal_name)
            .map(|plugin| self.hit(plugin))
    }

    fn hit(&self, plugin: &PluginListing) -> PluginHit {
        PluginHit {
            repository_url: self.url.clone(),
            repository_name: self.name.clone(),
            repository_icon_url: self.icon_url.clone(),
            plugin: plugin.clone(),
        }
    }

    /// This reading, with the plugins of `earlier` it lacks when it could not read every list: a
    /// list that cannot be reached must not take its plugins away.
    fn filled_from(&self, earlier: &Self) -> Self {
        let mut filled = self.clone();
        if !self.is_complete {
            let is_missing = |plugin: &&PluginListing| self.entry(&plugin.internal_name).is_none();
            let plugins = earlier.plugins.iter().filter(is_missing);
            filled.plugins.extend(plugins.cloned());
            let refused = earlier.refused.iter().filter(is_missing);
            filled.refused.extend(refused.cloned());
        }
        filled
    }
}

/// An extension together with the repository that offers it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginHit {
    /// Address of the repository's `repo.json`.
    pub repository_url: String,
    /// Display name of the repository.
    pub repository_name: String,
    /// Address of the repository's icon, when it has one.
    pub repository_icon_url: Option<String>,
    /// The extension.
    pub plugin: PluginListing,
}

/// The extensions of all repositories.
#[derive(Debug, Clone, Default)]
pub struct PluginIndex {
    repositories: Vec<IndexedRepository>,
}

impl PluginIndex {
    /// Builds the index over `repositories`, in the order they are listed.
    pub fn new(repositories: Vec<IndexedRepository>) -> Self {
        Self { repositories }
    }

    /// This index with `fresh` in place of that repository's earlier reading. `None` when the
    /// repository is not in it, or `fresh` was asked for before the reading there was in: then
    /// nothing says which of the two is newer, and a list must never go back to an older one.
    pub(crate) fn with_reading(&self, fresh: &IndexedRepository) -> Option<Self> {
        let mut newer = self.clone();
        let place = newer
            .repositories
            .iter_mut()
            .find(|place| place.url == fresh.url && place.read_at < fresh.asked_at)?;
        *place = fresh.filled_from(place);
        Some(newer)
    }

    /// How many extensions are indexed (one that several repositories offer counts once for each).
    pub(crate) fn plugin_count(&self) -> usize {
        self.repositories
            .iter()
            .map(|repository| repository.plugins.len())
            .sum()
    }

    /// How many listings were left out because the app does not support them.
    pub(crate) fn refused_count(&self) -> usize {
        self.repositories
            .iter()
            .map(|repository| repository.refused.len())
            .sum()
    }

    /// Every supported extension with its repository, repository by repository in the order they
    /// are listed.
    pub fn all(&self) -> Vec<PluginHit> {
        self.hits(|repository| &repository.plugins)
    }

    /// Every listing the app does not support, with its repository (same order as [`Self::all`]).
    pub fn refused(&self) -> Vec<PluginHit> {
        self.hits(|repository| &repository.refused)
    }

    fn hits(&self, listings: impl Fn(&IndexedRepository) -> &Vec<PluginListing>) -> Vec<PluginHit> {
        self.repositories
            .iter()
            .flat_map(|repository| {
                listings(repository)
                    .iter()
                    .map(|plugin| repository.hit(plugin))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plugin(name: &str) -> PluginListing {
        PluginListing {
            name: name.to_owned(),
            internal_name: name.replace(' ', ""),
            ..PluginListing::default()
        }
    }

    fn repository(name: &str, plugins: Vec<PluginListing>) -> IndexedRepository {
        IndexedRepository {
            url: format!("https://{name}/repo.json"),
            name: name.to_owned(),
            icon_url: Some(format!("https://{name}/icon.png")),
            plugins,
            refused: vec![plugin("Game")],
            is_complete: true,
            asked_at: 1,
            read_at: 2,
        }
    }

    #[test]
    fn all_lists_every_extension_with_its_repository_in_order() {
        let index = PluginIndex::new(vec![
            repository("Alpha", vec![plugin("One"), plugin("Two")]),
            repository("Beta", vec![plugin("Two")]),
        ]);
        let hits = index.all();
        let listed: Vec<(&str, &str)> = hits
            .iter()
            .map(|hit| (hit.repository_name.as_str(), hit.plugin.name.as_str()))
            .collect();
        assert_eq!(
            listed,
            [("Alpha", "One"), ("Alpha", "Two"), ("Beta", "Two")]
        );
        assert_eq!(hits[2].repository_url, "https://Beta/repo.json");
        assert_eq!(
            hits[0].repository_icon_url.as_deref(),
            Some("https://Alpha/icon.png")
        );
    }

    #[test]
    fn the_count_adds_up_the_extensions_of_all_repositories() {
        let index = PluginIndex::new(vec![
            repository("A", vec![plugin("x"), plugin("y")]),
            repository("B", vec![plugin("z")]),
        ]);
        assert_eq!(index.plugin_count(), 3);
        assert_eq!(PluginIndex::default().plugin_count(), 0);
        assert!(PluginIndex::default().all().is_empty());
    }

    #[test]
    fn refused_listings_are_kept_apart_and_never_listed_as_offered() {
        let index = PluginIndex::new(vec![
            repository("A", vec![plugin("x")]),
            repository("B", vec![]),
        ]);
        assert_eq!(index.refused_count(), 2);
        assert!(index.all().iter().all(|hit| hit.plugin.name != "Game"));
        let refused: Vec<String> = index
            .refused()
            .into_iter()
            .map(|hit| hit.repository_name)
            .collect();
        assert_eq!(refused, ["A", "B"]);
    }
}

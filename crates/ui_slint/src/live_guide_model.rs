//! The Guide list's groups and numbered channels, built from a live provider's Home rows and the
//! viewer's favourites (`docs/LIVE_TV.md`). Pure: no window, no services.

use std::collections::HashMap;

use core_model::{Bookmark, SearchResult};

/// The first group: the channels the viewer marked.
pub(crate) const FAVOURITES_TITLE: &str = "★ Favourites";
/// Shown when the favourites group is empty.
pub(crate) const NO_FAVOURITES_TEXT: &str =
    "No favourites yet. Pick a channel and press F or “Add to favourites”.";
/// Shown when a group has no channels.
pub(crate) const EMPTY_GROUP_TEXT: &str = "No channels in this group.";

/// One channel of a group, with its number in the whole guide (0 when it has none: a favourite
/// the provider no longer lists) and the provider's row it is listed in.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct GuideChannel {
    pub(crate) number: usize,
    pub(crate) group: String,
    pub(crate) result: SearchResult,
}

/// One group of the guide: favourites, or one of the provider's Home rows.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct GuideGroup {
    pub(crate) title: String,
    pub(crate) channels: Vec<GuideChannel>,
}

/// The groups of the guide: favourites first, then every Home row in order. Channels are
/// numbered from 1 across the rows; a channel listed in several rows (one per category, say)
/// keeps the number of its first listing, and a favourite keeps the number of its channel.
pub(crate) fn guide_groups(
    rows: &[(String, Vec<SearchResult>)],
    favourites: &[SearchResult],
) -> Vec<GuideGroup> {
    let mut numbers: HashMap<String, usize> = HashMap::new();
    let row_groups: Vec<GuideGroup> = rows
        .iter()
        .map(|(title, items)| GuideGroup {
            title: title.clone(),
            channels: items
                .iter()
                .map(|result| GuideChannel {
                    number: channel_number(&mut numbers, &result.url),
                    group: title.clone(),
                    result: result.clone(),
                })
                .collect(),
        })
        .collect();
    let favourite_group = GuideGroup {
        title: FAVOURITES_TITLE.to_owned(),
        channels: favourites
            .iter()
            .map(|result| {
                let listed = listed_channel(&row_groups, &result.url);
                GuideChannel {
                    number: listed.map_or(0, |channel| channel.number),
                    group: listed.map_or_else(
                        || FAVOURITES_TITLE.to_owned(),
                        |channel| channel.group.clone(),
                    ),
                    result: result.clone(),
                }
            })
            .collect(),
    };
    std::iter::once(favourite_group).chain(row_groups).collect()
}

/// The number of the channel at `url`: the one it already has, or the next free one.
fn channel_number(numbers: &mut HashMap<String, usize>, url: &str) -> usize {
    let next = numbers.len() + 1;
    *numbers.entry(url.to_owned()).or_insert(next)
}

fn listed_channel<'a>(groups: &'a [GuideGroup], url: &str) -> Option<&'a GuideChannel> {
    groups
        .iter()
        .flat_map(|group| &group.channels)
        .find(|channel| channel.result.url == url)
}

/// The channels of every group whose name or group holds every word of `query` (any case), in
/// guide order, each once. The favourites group (the first) is skipped: its channels are in the
/// provider's rows too. An empty query finds nothing.
pub(crate) fn search_channels(groups: &[GuideGroup], query: &str) -> Vec<GuideChannel> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    if words.is_empty() {
        return Vec::new();
    }
    let mut seen = std::collections::HashSet::new();
    groups
        .iter()
        .skip(1)
        .flat_map(|group| &group.channels)
        .filter(|channel| {
            let text = format!("{} {}", channel.result.name, channel.group).to_lowercase();
            words.iter().all(|word| text.contains(word.as_str()))
        })
        .filter(|channel| seen.insert(channel.result.url.clone()))
        .cloned()
        .collect()
}

/// Shown when a search finds no channel.
pub(crate) fn no_match_text(query: &str) -> String {
    format!("No channel matches “{}”.", query.trim())
}

/// The channel list's title while searching.
pub(crate) fn search_title(query: &str) -> String {
    format!("Search: “{}”", query.trim())
}

/// The viewer's favourites of `provider`, newest first, as the provider's own search results.
/// A live-only provider has nothing but channels, so every bookmark of it is a channel.
pub(crate) fn favourite_results(bookmarks: &[Bookmark], provider: &str) -> Vec<SearchResult> {
    let mut mine: Vec<&Bookmark> = bookmarks
        .iter()
        .filter(|bookmark| bookmark.provider == provider)
        .collect();
    mine.sort_by_key(|bookmark| std::cmp::Reverse(bookmark.added_at_ms));
    mine.into_iter()
        .map(|bookmark| SearchResult {
            name: bookmark.name.clone(),
            url: bookmark.url.clone(),
            api_name: bookmark.provider.clone(),
            media_type: bookmark.media_type.clone(),
            poster_url: bookmark.poster_url.clone(),
            ..SearchResult::default()
        })
        .collect()
}

/// `7` -> `"07"`; nothing for a channel without a number.
pub(crate) fn number_label(number: usize) -> String {
    if number == 0 {
        String::new()
    } else {
        format!("{number:02}")
    }
}

/// The channel `delta` places from `current` in a list of `count`, wrapping at both ends; `None`
/// for an empty list.
pub(crate) fn wrapped_index(count: usize, current: usize, delta: i32) -> Option<usize> {
    let count = i64::try_from(count).ok().filter(|count| *count > 0)?;
    let current = i64::try_from(current).ok()?.min(count - 1);
    usize::try_from((current + i64::from(delta)).rem_euclid(count)).ok()
}

/// Keeps a remembered place inside a list that may have shrunk.
pub(crate) fn clamped_index(count: usize, wanted: usize) -> usize {
    wanted.min(count.saturating_sub(1))
}

#[cfg(test)]
#[path = "live_guide_model_tests.rs"]
mod tests;

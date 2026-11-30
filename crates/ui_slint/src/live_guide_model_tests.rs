use super::*;

fn channel(name: &str) -> SearchResult {
    SearchResult {
        name: name.to_owned(),
        url: format!("https://live.example/#{name}"),
        api_name: "SampleLive".to_owned(),
        media_type: Some("Live".to_owned()),
        ..SearchResult::default()
    }
}

fn rows() -> Vec<(String, Vec<SearchResult>)> {
    vec![
        ("Country A".to_owned(), vec![channel("One"), channel("Two")]),
        ("Country B".to_owned(), vec![channel("Three")]),
    ]
}

fn bookmark(name: &str, provider: &str, added_at_ms: i64) -> Bookmark {
    Bookmark {
        provider: provider.to_owned(),
        url: format!("https://live.example/#{name}"),
        name: name.to_owned(),
        added_at_ms,
        ..Bookmark::default()
    }
}

#[test]
fn guide_groups_favourites_first_then_rows_in_order() {
    let groups = guide_groups(&rows(), &[]);
    let titles: Vec<&str> = groups.iter().map(|group| group.title.as_str()).collect();
    assert_eq!(titles, [FAVOURITES_TITLE, "Country A", "Country B"]);
    assert!(groups
        .first()
        .is_some_and(|group| group.channels.is_empty()));
}

#[test]
fn guide_groups_numbers_channels_across_rows() {
    let groups = guide_groups(&rows(), &[]);
    let numbers: Vec<usize> = groups
        .iter()
        .flat_map(|group| &group.channels)
        .map(|channel| channel.number)
        .collect();
    assert_eq!(numbers, [1, 2, 3]);
}

#[test]
fn guide_groups_favourite_keeps_its_channel_number() {
    let groups = guide_groups(&rows(), &[channel("Three"), channel("Gone")]);
    let favourites = groups
        .first()
        .map(|group| group.channels.clone())
        .unwrap_or_default();
    let numbers: Vec<usize> = favourites.iter().map(|channel| channel.number).collect();
    assert_eq!(
        numbers,
        [3, 0],
        "a channel the provider no longer lists has no number"
    );
}

#[test]
fn favourite_results_only_this_provider_newest_first() {
    let bookmarks = [
        bookmark("One", "SampleLive", 10),
        bookmark("Film", "SampleCine", 30),
        bookmark("Two", "SampleLive", 20),
    ];
    let names: Vec<String> = favourite_results(&bookmarks, "SampleLive")
        .into_iter()
        .map(|result| result.name)
        .collect();
    assert_eq!(names, ["Two", "One"]);
}

#[test]
fn number_label_pads_and_hides_zero() {
    assert_eq!(number_label(7), "07");
    assert_eq!(number_label(123), "123");
    assert_eq!(number_label(0), "");
}

#[test]
fn wrapped_index_wraps_at_both_ends() {
    assert_eq!(wrapped_index(3, 2, 1), Some(0));
    assert_eq!(wrapped_index(3, 0, -1), Some(2));
    assert_eq!(wrapped_index(3, 1, 1), Some(2));
    assert_eq!(
        wrapped_index(3, 9, 1),
        Some(0),
        "a place past the end counts as the last"
    );
}

#[test]
fn wrapped_index_empty_list_returns_none() {
    assert_eq!(wrapped_index(0, 0, 1), None);
}

#[test]
fn clamped_index_keeps_place_inside_a_shrunk_list() {
    assert_eq!(clamped_index(3, 1), 1);
    assert_eq!(clamped_index(3, 7), 2);
    assert_eq!(clamped_index(0, 4), 0);
}

fn rows_for_search() -> Vec<(String, Vec<SearchResult>)> {
    vec![
        (
            "Country A".to_owned(),
            vec![channel("News One"), channel("Sport Max")],
        ),
        (
            "Country B".to_owned(),
            vec![channel("News Two"), channel("Kids")],
        ),
    ]
}

fn names(found: &[GuideChannel]) -> Vec<&str> {
    found
        .iter()
        .map(|channel| channel.result.name.as_str())
        .collect()
}

#[test]
fn search_channels_finds_in_every_group_in_guide_order() {
    let groups = guide_groups(&rows_for_search(), &[]);
    assert_eq!(
        names(&search_channels(&groups, "news")),
        ["News One", "News Two"]
    );
}

#[test]
fn search_channels_any_case_and_every_word() {
    let groups = guide_groups(&rows_for_search(), &[]);
    assert_eq!(names(&search_channels(&groups, "NEWS  two")), ["News Two"]);
}

#[test]
fn search_channels_matches_the_group_name() {
    let groups = guide_groups(&rows_for_search(), &[]);
    assert_eq!(
        names(&search_channels(&groups, "country b")),
        ["News Two", "Kids"]
    );
}

#[test]
fn search_channels_favourites_are_not_listed_twice() {
    let groups = guide_groups(&rows_for_search(), &[channel("Kids")]);
    let found = search_channels(&groups, "kids");
    assert_eq!(names(&found), ["Kids"]);
    assert_eq!(found.first().map(|channel| channel.number), Some(4));
}

#[test]
fn search_channels_empty_query_finds_nothing() {
    let groups = guide_groups(&rows_for_search(), &[]);
    assert!(search_channels(&groups, "   ").is_empty());
}

#[test]
fn guide_groups_every_channel_knows_its_group() {
    let groups = guide_groups(&rows(), &[channel("Three"), channel("Gone")]);
    let favourites: Vec<&str> = groups
        .first()
        .map(|group| {
            group
                .channels
                .iter()
                .map(|channel| channel.group.as_str())
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(favourites, ["Country B", FAVOURITES_TITLE]);
}

/// One row per category: "Two" is in both "News" and "Kids".
fn category_rows() -> Vec<(String, Vec<SearchResult>)> {
    vec![
        ("News".to_owned(), vec![channel("One"), channel("Two")]),
        ("Kids".to_owned(), vec![channel("Two"), channel("Three")]),
    ]
}

#[test]
fn guide_groups_channel_in_two_rows_keeps_one_number() {
    let groups = guide_groups(&category_rows(), &[]);
    let numbers: Vec<(String, usize)> = groups
        .iter()
        .flat_map(|group| &group.channels)
        .map(|channel| (channel.result.name.clone(), channel.number))
        .collect();
    let expected: Vec<(String, usize)> = [("One", 1), ("Two", 2), ("Two", 2), ("Three", 3)]
        .into_iter()
        .map(|(name, number)| (name.to_owned(), number))
        .collect();
    assert_eq!(numbers, expected);
}

#[test]
fn guide_groups_favourite_listed_twice_takes_its_first_listing() {
    let groups = guide_groups(&category_rows(), &[channel("Two")]);
    let favourite = groups
        .first()
        .and_then(|group| group.channels.first().cloned());
    assert_eq!(
        favourite.map(|channel| (channel.number, channel.group)),
        Some((2, "News".to_owned()))
    );
}

#[test]
fn search_channels_finds_a_channel_listed_twice_once_by_either_group() {
    let groups = guide_groups(&category_rows(), &[]);
    for query in ["news two", "kids two", "two"] {
        let found: Vec<String> = search_channels(&groups, query)
            .into_iter()
            .map(|channel| channel.result.name)
            .collect();
        assert_eq!(found, ["Two"], "query {query:?}");
    }
}

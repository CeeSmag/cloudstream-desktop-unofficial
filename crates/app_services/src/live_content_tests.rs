use super::*;

fn labels(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

#[test]
fn is_live_provider_only_live_returns_true() {
    assert!(is_live_provider(&labels(&["Live"])));
}

#[test]
fn is_live_provider_tv_channel_alias_returns_true() {
    assert!(is_live_provider(&labels(&["TvChannel"])));
}

#[test]
fn is_live_provider_case_and_spacing_are_ignored() {
    assert!(is_live_provider(&labels(&["  live "])));
    assert!(is_live_provider(&labels(&["LIVE", "Live"])));
}

#[test]
fn is_live_provider_mixed_with_films_returns_false() {
    assert!(!is_live_provider(&labels(&["Live", "Movie"])));
    assert!(!is_live_provider(&labels(&["Movie,Live"])));
}

#[test]
fn is_live_provider_empty_or_unknown_returns_false() {
    assert!(!is_live_provider(&[]));
    assert!(!is_live_provider(&labels(&["Nonsense"])));
    assert!(!is_live_provider(&labels(&[""])));
}

#[test]
fn is_live_provider_unknown_label_next_to_live_returns_true() {
    assert!(is_live_provider(&labels(&["Live", "Nonsense"])));
}

#[test]
fn is_live_media_reads_one_title() {
    assert!(is_live_media(Some("Live")));
    assert!(is_live_media(Some("tvchannel")));
    assert!(!is_live_media(Some("Movie")));
    assert!(!is_live_media(Some("")));
    assert!(!is_live_media(None));
}

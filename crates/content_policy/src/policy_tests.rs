use super::*;
use crate::review_list::ReviewedPlugin;

// Made-up repositories and plugins: real names stay out of the repository (RULES.md).
const GAMES: &str =
    "https://raw.githubusercontent.com/example-owner/example-games/builds/repo.json";
const VIDEOS: &str =
    "https://raw.githubusercontent.com/example-owner/example-videos/refs/heads/builds/repo.json";
const AGGREGATOR: &str =
    "https://raw.githubusercontent.com/example-owner/example-aggregator/builds/repo.json";
const ANY: &str = "https://example.org/repo.json";

/// ExampleTube of VIDEOS (a video site that declares `Others`) and ExampleRepos of AGGREGATOR
/// (no content), as the standard list holds real plugins like them.
static SAMPLE: &[ReviewedPlugin] = &[
    ReviewedPlugin {
        key: 0xd52d_265b_5c2d_9bf0,
        reason: "Videos from a made-up site",
        non_content: false,
    },
    ReviewedPlugin {
        key: AGGREGATOR_KEY,
        reason: crate::NON_CONTENT_REASON,
        non_content: true,
    },
];
const AGGREGATOR_KEY: u64 = 0x633d_64f3_51ed_d620;
const GAME_KEY: u64 = 0x24da_a282_f93c_922f;

fn labels(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn judge(repository_url: &str, internal_name: &str, types: &[&str]) -> Verdict {
    let declared_types = labels(types);
    ContentPolicy::with_reviewed(SAMPLE).judge(&PluginFacts {
        repository_url,
        internal_name,
        declared_types: &declared_types,
    })
}

#[test]
fn any_video_type_makes_a_video_plugin() {
    let verdict = judge(ANY, "Mixed", &["Movie", "Others", "Music"]);
    assert_eq!(
        verdict,
        Verdict::Video(Allowed::ByTypes(vec![MediaType::Movie]))
    );
    for single in [
        "Movie",
        "AnimeMovie",
        "TvSeries",
        "Cartoon",
        "Anime",
        "OVA",
        "Documentary",
        "AsianDrama",
        "Video",
        "Live",
        "Torrent",
        "NSFW",
    ] {
        assert!(judge(ANY, "P", &[single]).is_video(), "{single}");
    }
}

#[test]
fn normalised_spellings_count_as_video() {
    assert!(judge(ANY, "ExampleSerien", &["Series"]).is_video());
    assert!(judge(ANY, "ExampleTamil", &["Movies"]).is_video());
    assert!(judge(ANY, "ExampleBinge", &["Movies", "TV Series", "Anime"]).is_video());
    assert!(judge(ANY, "Packed", &["Movie,Anime,Cartoon"]).is_video());
}

#[test]
fn games_audio_and_tools_are_not_video() {
    let game = judge(GAMES, "ExampleGame", &["Others"]);
    assert_eq!(
        game,
        Verdict::NotVideo(Refusal {
            types: vec![MediaType::Others],
            unrecognised: vec![]
        })
    );
    for types in [
        &["Music"][..],
        &["AudioBook"],
        &["Podcast"],
        &["Audio"],
        &["CustomMedia"],
    ] {
        assert!(!judge(ANY, "P", types).is_video(), "{types:?}");
    }
}

#[test]
fn no_or_unreadable_types_are_not_video() {
    assert_eq!(
        judge(ANY, "ExampleSync", &[]),
        Verdict::NotVideo(Refusal {
            types: vec![],
            unrecognised: vec![]
        })
    );
    assert_eq!(
        judge(ANY, "ExampleOrganizer", &["All"]),
        Verdict::NotVideo(Refusal {
            types: vec![],
            unrecognised: vec!["All".to_owned()]
        })
    );
}

#[test]
fn reviewed_plugins_are_allowed_whatever_they_declare() {
    assert!(matches!(
        judge(VIDEOS, "ExampleTube", &["Others"]),
        Verdict::Video(Allowed::Reviewed(_))
    ));
    assert!(matches!(
        judge(AGGREGATOR, "ExampleRepos", &[]),
        Verdict::Video(Allowed::Reviewed(_))
    ));
    // The same name in another repository is judged by its types.
    assert!(!judge(GAMES, "ExampleTube", &["Others"]).is_video());
}

#[test]
fn the_reviewed_list_is_injected() {
    static ONLY_GAME: &[ReviewedPlugin] = &[ReviewedPlugin {
        key: GAME_KEY,
        reason: "test entry",
        non_content: false,
    }];
    let policy = ContentPolicy::with_reviewed(ONLY_GAME);
    let game = policy.judge(&PluginFacts {
        repository_url: GAMES,
        internal_name: "ExampleGame",
        declared_types: &[],
    });
    assert_eq!(game, Verdict::Video(Allowed::Reviewed("test entry")));
    let tube = policy.judge(&PluginFacts {
        repository_url: VIDEOS,
        internal_name: "ExampleTube",
        declared_types: &labels(&["Others"]),
    });
    assert!(!tube.is_video(), "the other list is not consulted");
}

#[test]
fn refusals_explain_themselves() {
    let text = |v: Verdict| match v {
        Verdict::NotVideo(refusal) => refusal.to_string(),
        Verdict::Video(_) => panic!("expected a refusal"),
    };
    assert_eq!(
        text(judge(GAMES, "ExampleGame", &["Others"])),
        "not a video plugin (it declares Others)"
    );
    assert_eq!(
        text(judge(ANY, "S", &["All"])),
        "not a video plugin (it declares only \"All\")"
    );
    assert_eq!(
        text(judge(ANY, "S", &[])),
        "not a video plugin (it declares no content type)"
    );
}

#[test]
fn providers_follow_their_plugin_and_their_own_types() {
    let policy = ContentPolicy::with_reviewed(SAMPLE);
    let by_types = judge(ANY, "ExampleMixed", &["Movie", "Music"]);
    assert!(policy.shows_provider(&by_types, &labels(&["Movie"])));
    assert!(
        policy.shows_provider(&by_types, &[]),
        "no types: follows the plugin"
    );
    assert!(
        !policy.shows_provider(&by_types, &labels(&["Music"])),
        "a music provider is hidden"
    );

    let reviewed = judge(VIDEOS, "ExampleTube", &["Others"]);
    assert!(
        policy.shows_provider(&reviewed, &labels(&["Others"])),
        "reviewed plugin's providers stay"
    );

    let refused = judge(GAMES, "ExampleGame", &["Others"]);
    assert!(
        !policy.shows_provider(&refused, &labels(&["Movie"])),
        "a refused plugin shows nothing"
    );
}

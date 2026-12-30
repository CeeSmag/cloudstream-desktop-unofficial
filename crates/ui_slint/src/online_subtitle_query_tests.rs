use player_api::{all_languages, find_language, ENGLISH};

use super::*;

fn series<'a>() -> OpenTitle<'a> {
    OpenTitle {
        name: "Sample Show",
        media_type: "TvSeries",
        episodes: 20,
        season: Some(2),
        episode: Some(5),
        ..OpenTitle::default()
    }
}

#[test]
fn query_for_an_episode_says_which_one() {
    let query = query_for(&series()).expect("query");
    assert_eq!(
        query.place,
        Place::Episode {
            season: Some(2),
            episode: 5
        }
    );
    let absolute = OpenTitle {
        season: None,
        ..series()
    };
    let query = query_for(&absolute).expect("query");
    assert_eq!(
        query.place,
        Place::Episode {
            season: None,
            episode: 5
        }
    );
}

#[test]
fn query_for_an_episode_without_a_number_there_is_none() {
    for episode in [None, Some(0), Some(-1)] {
        let unknown = OpenTitle {
            episode,
            ..series()
        };
        assert_eq!(query_for(&unknown), None, "{episode:?}");
    }
}

#[test]
fn query_for_a_film_listed_as_one_episode_is_a_film() {
    let film = OpenTitle {
        media_type: "AnimeMovie",
        episodes: 1,
        episode: Some(1),
        ..series()
    };
    assert_eq!(query_for(&film).map(|q| q.place), Some(Place::Film));
    let short_series = OpenTitle {
        episodes: 1,
        ..series()
    };
    assert_ne!(query_for(&short_series).map(|q| q.place), Some(Place::Film));
}

#[test]
fn query_for_what_nobody_else_should_hear_of_there_is_none() {
    let title = OpenTitle {
        media_type: "NSFW",
        episodes: 0,
        ..series()
    };
    assert_eq!(query_for(&title), None);
}

#[test]
fn may_ask_unasked_a_clips_name_stays_in_the_app() {
    let clip = OpenTitle {
        media_type: "Others",
        episodes: 0,
        ..series()
    };
    let query = query_for(&clip).expect("the viewer may ask for it");
    assert!(!may_ask_unasked(&clip, &query));

    let ids = ExternalIds::new(Some("tt1234567"), None, None);
    let known = OpenTitle {
        ids: Some(&ids),
        ..clip
    };
    let query = query_for(&known).expect("query");
    assert!(may_ask_unasked(&known, &query), "an id says it is a title");
    let query = query_for(&series()).expect("query");
    assert!(may_ask_unasked(&series(), &query));
}

#[test]
fn query_for_asks_by_the_anime_id_first() {
    let ids = ExternalIds::new(Some("tt1234567"), Some("42"), Some("21"));
    let title = OpenTitle {
        ids: Some(&ids),
        ..series()
    };
    let wanted = [
        TitleId::mal("21"),
        TitleId::imdb("tt1234567"),
        TitleId::tmdb("42"),
    ];
    let ids = query_for(&title).expect("query").ids;
    assert_eq!(ids, wanted.into_iter().flatten().collect::<Vec<_>>());
}

#[test]
fn playing_video_reads_the_release_from_the_files_name() {
    let link = PlayableLink {
        name: "ExampleTube 1080p".to_owned(),
        url: "https://cdn.test/a/Sample%20Film%202010%201080p%20BluRay%20x264-GROUP.mkv?t=1"
            .to_owned(),
        ..PlayableLink::default()
    };
    let video = playing_video(Some(&link), 5_400_900);
    assert_eq!(video.length_s, Some(5_400));
    assert_eq!(
        video.release,
        "Sample Film 2010 1080p BluRay x264-GROUP.mkv"
    );
    assert_eq!(playing_video(None, 0), PlayingVideo::default());
}

#[test]
fn language_code_every_language_of_the_app_has_one() {
    let arabic = find_language("ara").expect("Arabic");
    assert_eq!(
        language_code(&arabic).map(|c| c.to_string()),
        Some("ar".into())
    );
    assert_eq!(
        language_code(&ENGLISH).map(|c| c.to_string()),
        Some("en".into())
    );
    let without: Vec<_> = all_languages()
        .iter()
        .filter(|language| language_code(language).is_none())
        .map(|language| language.name)
        .collect();
    assert!(without.is_empty(), "{without:?}");
}

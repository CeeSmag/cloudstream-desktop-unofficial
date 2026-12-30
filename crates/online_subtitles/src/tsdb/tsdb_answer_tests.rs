//! Answers in the shape of the real ones (looked at on 29 December 2026), with made-up titles.

use proptest::prelude::*;

use super::*;

fn arabic() -> LanguageCode {
    LanguageCode::new("ar").expect("a language")
}

const FILES: &str = r#"{
  "title": {"imdb":"tt1234567","tmdb_id":42,"media_type":"movie","name":"Sample Film","year":2010,
    "subtitle_count":1045,"original_title":"Örnek Film","translated_titles":["فيلم المثال",null,"Ejemplo"],
    "subtitle_languages":{"en":159,"ar":80}},
  "subtitles": {"total":80,"limit":3,"offset":0,"items":[
    {"id":1610994176,"language":"ar","format":"srt","cues":1667,"duration_s":8440,"bytes":136647,
     "encoding":"utf-8","release_name":" Sample.Film.2010.1080p.BrRip.x264.GRP.ar","hearing_impaired":false,
     "fps":23.976,"added_at":"2021-02-03T16:20:00Z","uploader":"somebody","ai_transcribed":false,"ai":null,
     "download_url":"https://api.thesubtitledb.org/get/G2UXEiZhRCTn9i3bHAOBYw"},
    {"id":2,"language":"ar","format":"sub","cues":1291,"duration_s":0,"fps":null,"hearing_impaired":true,
     "ai":"translated","download_url":"https://api.thesubtitledb.org/get/7YVc6re1QGgtCCiMBb86yw"},
    {"id":3,"language":"fa","format":"srt","cues":10,"download_url":"https://api.thesubtitledb.org/get/7YVc6re1QGgtCCiMBb86yw"},
    {"id":4,"language":"ar","format":"srt","cues":10,"download_url":"https://other.test/get/7YVc6re1QGgtCCiMBb86yw"},
    {"id":5,"language":"ar","cues":"many"},
    "nonsense"]}}"#;

#[test]
fn read_files_the_title_comes_with_its_other_names() {
    let answer = read_files(FILES.as_bytes(), arabic()).expect("readable");
    let title = answer.title.expect("a title");
    assert_eq!(
        (title.name.as_str(), title.year),
        ("Sample Film", Some(2010))
    );
    assert_eq!(title.other_names, ["Örnek Film", "فيلم المثال", "Ejemplo"]);
    assert_eq!(title.kind, TitleKind::Film);
}

#[test]
fn read_files_the_useful_ones_come_out_and_odd_ones_are_left_out() {
    let answer = read_files(FILES.as_bytes(), arabic()).expect("readable");
    let [first, second] = answer.files.as_slice() else {
        panic!("two files: {:?}", answer.files);
    };
    assert_eq!(
        first.address,
        "https://api.thesubtitledb.org/get/G2UXEiZhRCTn9i3bHAOBYw"
    );
    assert_eq!(first.release, "Sample.Film.2010.1080p.BrRip.x264.GRP.ar");
    assert_eq!(
        (first.length_s, first.lines, first.fps_milli),
        (Some(8440), 1667, Some(23_976))
    );
    assert!(!first.machine_made && !first.hearing_impaired);
    assert!(
        second.is_converted && second.address.ends_with("?format=vtt"),
        "the site turns it into a form we read"
    );
    assert_eq!((second.length_s, second.fps_milli), (None, None));
    assert!(second.machine_made && second.hearing_impaired);
}

#[test]
fn read_files_without_a_list_or_title_is_an_empty_answer() {
    for body in ["{}", r#"{"title":null,"subtitles":{}}"#] {
        let answer = read_files(body.as_bytes(), arabic()).expect("readable");
        assert!(answer.is_title_known && answer.title.is_none() && answer.files.is_empty());
    }
}

#[test]
fn read_titles_a_title_without_id_or_kind_is_left_out() {
    let body = r#"{"query":{},"total":3,"results":[
      {"imdb":"tt1234567","tmdb_id":42,"media_type":"tv","kind":"episode","name":"Sample Show","year":2011,
       "original_title":"Sample Show","season":null,"subtitle_count":3012},
      {"imdb":"tt7654321","tmdb_id":null,"media_type":"movie","name":"Only There","year":null},
      {"imdb":null,"tmdb_id":null,"media_type":"movie","name":"No Id"},
      {"imdb":"tt7654321","media_type":"person","name":"No Kind"}]}"#;
    let titles = read_titles(body.as_bytes()).expect("readable");
    let ids: Vec<_> = titles.iter().map(|title| title.id.clone()).collect();
    assert_eq!(
        ids,
        [TitleId::tmdb("42"), TitleId::imdb("tt7654321")].map(|id| id.expect("an id"))
    );
    assert_eq!(titles[0].kind, TitleKind::Series);
    assert_eq!(titles[1].year, None);
    assert_eq!((titles[0].file_count, titles[1].file_count), (3_012, 0));
}

#[test]
fn read_what_is_no_answer_is_an_error_without_its_text() {
    for body in ["<html>secret</html>", "", "[]", "{\"subtitles\":4}"] {
        let error = read_files(body.as_bytes(), arabic()).expect_err("unreadable");
        assert!(!error.to_string().contains("secret"), "{error}");
    }
}

#[test]
fn is_only_the_episode_missing_tells_the_two_refusals_apart() {
    let refusal = |message: &str| format!(r#"{{"error":"not_found","message":"{message}"}}"#);
    let is_episode = |message| is_only_the_episode_missing(refusal(message).as_bytes());
    assert!(is_episode("no episode S6E99 for this title"));
    assert!(!is_episode("no title for imdb id 99999999"));
    assert!(!is_only_the_episode_missing(b"<html>"));
}

proptest! {
    #[test]
    fn read_files_any_bytes_never_crash(body in proptest::collection::vec(any::<u8>(), 0..400)) {
        let _ = read_files(&body, arabic());
        let _ = read_titles(&body);
    }

    #[test]
    fn read_files_odd_numbers_never_crash(duration in any::<f64>(), fps in any::<f64>(), cues in any::<i64>()) {
        let body = format!(
            r#"{{"subtitles":{{"items":[{{"language":"ar","cues":{cues},"duration_s":{duration:e},"fps":{fps:e},
            "download_url":"https://api.thesubtitledb.org/get/G2UXEiZhRCTn9i3bHAOBYw"}}]}}}}"#
        );
        let _ = read_files(body.as_bytes(), arabic());
    }
}

use std::sync::atomic::AtomicU64;
use std::sync::Arc;
use std::time::Duration;

use super::*;

fn sub(lang: &str, url: &str) -> SubtitleSource {
    SubtitleSource {
        url: url.to_owned(),
        language: lang.to_owned(),
    }
}

fn audio(url: &str) -> AudioSource {
    AudioSource {
        url: url.to_owned(),
        headers: Vec::new(),
    }
}

fn embedded(id: i64, kind: TrackKind, selected: bool) -> MediaTrack {
    MediaTrack {
        id,
        kind,
        language: "eng".to_owned(),
        title: String::new(),
        selected,
        external: false,
    }
}

fn mpv_external(id: i64, kind: TrackKind, selected: bool) -> MediaTrack {
    MediaTrack {
        id,
        kind,
        language: String::new(),
        title: "Attached".to_owned(),
        selected,
        external: true,
    }
}

#[test]
fn virtual_id_round_trips_and_never_matches_real_mpv_ids() {
    assert_eq!(virtual_index(-1), None);
    assert_eq!(virtual_index(0), None);
    assert_eq!(virtual_index(1), None);
    assert_eq!(virtual_index(VIRTUAL_TRACK_BASE - 1), None);
    for idx in [0, 1, 7, 40] {
        assert_eq!(virtual_index(virtual_id(idx)), Some(idx));
    }
}

#[test]
fn merged_tracks_lists_all_external_entries_with_only_active_selected() {
    let tracks = ExternalTracks::default();
    let generation = AtomicU64::new(0);
    let gen = tracks.reset_for_stream(
        &generation,
        vec![sub("English", "/tmp/en.vtt"), sub("Arabic", "/tmp/ar.vtt")],
        vec![audio("https://a.test/1.m4a"), audio("https://a.test/2.m4a")],
    );
    assert!(tracks.set_active_subtitle(gen, Some(1)));
    assert!(tracks.set_active_audio(gen, Some(0)));

    let mpv = [
        embedded(1, TrackKind::Audio, false),
        mpv_external(2, TrackKind::Audio, true),
        mpv_external(1, TrackKind::Subtitle, true),
    ];
    let merged = tracks.merged_tracks(gen, &mpv);
    let subs: Vec<_> = merged
        .iter()
        .filter(|t| t.kind == TrackKind::Subtitle)
        .collect();
    assert_eq!(subs.len(), 2);
    assert!(!subs[0].selected && subs[0].title == "English");
    assert!(subs[1].selected && subs[1].title == "Arabic");

    let audios: Vec<_> = merged
        .iter()
        .filter(|t| t.kind == TrackKind::Audio)
        .collect();
    assert_eq!(audios.len(), 3, "1 embedded + 2 external");
    assert!(!audios[0].external && !audios[0].selected);
    assert!(audios[1].external && audios[1].selected && audios[1].title == "Audio 1");
    assert!(audios[2].external && !audios[2].selected && audios[2].title == "Audio 2");
}

#[test]
fn add_subtitles_deduplicates_by_url_and_marks_dirty() {
    let tracks = ExternalTracks::default();
    let generation = AtomicU64::new(0);
    let gen = tracks.reset_for_stream(&generation, vec![sub("English", "/tmp/1.vtt")], Vec::new());
    let _ = tracks.take_dirty();
    tracks.add_subtitles(&[sub("English", "/tmp/1.vtt")]);
    assert!(!tracks.take_dirty(), "duplicate does not dirty");
    tracks.add_subtitles(&[sub("Arabic", "/tmp/2.vtt")]);
    assert!(tracks.take_dirty());
    assert_eq!(tracks.subtitle_count(gen), 2);
}

#[test]
fn stale_generation_cannot_read_or_activate_newer_streams_tracks() {
    let tracks = ExternalTracks::default();
    let generation = AtomicU64::new(0);
    let old = tracks.reset_for_stream(
        &generation,
        vec![sub("English", "/tmp/old.vtt")],
        Vec::new(),
    );
    let new = tracks.reset_for_stream(
        &generation,
        vec![sub("Arabic", "/tmp/new.vtt")],
        vec![audio("https://a.test/new.m4a")],
    );
    assert!(!tracks.set_active_subtitle(old, Some(0)));
    assert!(!tracks.set_active_audio(old, Some(0)));
    assert!(tracks.subtitle_at(old, 0).is_none());
    assert_eq!(tracks.subtitle_id(old, "/tmp/new.vtt"), None);
    assert_eq!(tracks.subtitle_id(new, "/tmp/old.vtt"), None);
    assert_eq!(tracks.subtitle_id(new, "/tmp/new.vtt"), Some(virtual_id(0)));
    assert!(tracks.audio_at(old, 0).is_none());
    assert!(tracks.merged_tracks(old, &[]).is_empty());
    assert_eq!(
        tracks.subtitle_at(new, 0).map(|s| s.language),
        Some("Arabic".to_owned())
    );
}

#[test]
fn clear_for_stop_drops_every_track_and_bumps_generation() {
    let tracks = ExternalTracks::default();
    let generation = AtomicU64::new(0);
    let playing = tracks.reset_for_stream(
        &generation,
        vec![sub("English", "/tmp/1.vtt")],
        vec![audio("https://a.test/1.m4a")],
    );
    let stopped = tracks.clear_for_stop(&generation);
    assert!(stopped > playing);
    assert_eq!(tracks.subtitle_count(playing), 0);
    assert_eq!(tracks.subtitle_count(stopped), 0);
    assert!(tracks.merged_tracks(stopped, &[]).is_empty());
}

fn run_stress_reader(tracks: &ExternalTracks, generation: &AtomicU64) {
    for _ in 0..4_000 {
        let gen = generation.load(Ordering::SeqCst);
        let merged = tracks.merged_tracks(gen, &[]);
        let titles: Vec<&str> = merged
            .iter()
            .filter(|t| t.kind == TrackKind::Subtitle)
            .map(|t| t.title.as_str())
            .collect();
        if let Some(first) = titles.first() {
            assert!(
                titles.iter().all(|t| t == first),
                "mixed stream generations in one track snapshot: {titles:?}"
            );
        }
        let _ = tracks.set_active_audio(gen, Some(0));
    }
}

#[test]
fn stress_concurrent_stream_switches_and_selections_never_cross_generations() {
    let tracks = Arc::new(ExternalTracks::default());
    let generation = Arc::new(AtomicU64::new(0));
    let switcher = {
        let (tracks, generation) = (Arc::clone(&tracks), Arc::clone(&generation));
        std::thread::spawn(move || {
            for round in 0..2_000_u64 {
                let tag = format!("stream-{round}");
                let gen = tracks.reset_for_stream(
                    &generation,
                    vec![sub(&tag, &format!("/tmp/{tag}.vtt"))],
                    vec![audio(&format!("https://a.test/{tag}.m4a"))],
                );
                tracks.add_subtitles(&[sub(&tag, &format!("/tmp/{tag}-2.vtt"))]);
                let _ = tracks.set_active_subtitle(gen, Some(0));
            }
            let _ = tracks.clear_for_stop(&generation);
        })
    };
    let readers: Vec<_> = (0..3)
        .map(|_| {
            let (tracks, generation) = (Arc::clone(&tracks), Arc::clone(&generation));
            std::thread::spawn(move || run_stress_reader(&tracks, &generation))
        })
        .collect();
    switcher.join().expect("switcher");
    for reader in readers {
        join_within(reader, Duration::from_secs(10));
    }
    assert!(tracks
        .merged_tracks(generation.load(Ordering::SeqCst), &[])
        .is_empty());
}

fn join_within(handle: std::thread::JoinHandle<()>, limit: Duration) {
    let (done, finished) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = done.send(handle.join());
    });
    finished
        .recv_timeout(limit)
        .expect("worker finished in time")
        .expect("worker did not panic");
}

#[test]
fn a_separate_audio_file_may_bring_sound_until_it_fails() {
    let (tracks, generation) = (ExternalTracks::default(), AtomicU64::new(0));
    let silent = tracks.reset_for_stream(&generation, Vec::new(), Vec::new());
    assert!(!tracks.may_bring_sound(silent), "there is no file");
    let files = vec![audio("https://a.test/1"), audio("https://a.test/2")];
    let playing = tracks.reset_for_stream(&generation, Vec::new(), files);
    assert!(tracks.may_bring_sound(playing), "on its way");
    assert!(tracks.set_active_audio(playing, Some(0)));
    tracks.note_audio_failed(playing, 1);
    assert!(tracks.may_bring_sound(playing), "that one is not wanted");
    tracks.note_audio_failed(playing, 0);
    assert!(!tracks.may_bring_sound(playing));
    assert!(tracks.set_active_audio(playing, Some(1)));
    assert!(tracks.may_bring_sound(playing), "the viewer tries another");
}

#[test]
fn a_file_that_fails_late_says_nothing_about_the_next_stream() {
    let (tracks, generation) = (ExternalTracks::default(), AtomicU64::new(0));
    let files = || vec![audio("https://a.test/1")];
    let first = tracks.reset_for_stream(&generation, Vec::new(), files());
    assert!(tracks.set_active_audio(first, Some(0)));
    let second = tracks.reset_for_stream(&generation, Vec::new(), files());
    assert!(tracks.set_active_audio(second, Some(0)));
    tracks.note_audio_failed(first, 0);
    assert!(tracks.may_bring_sound(second));
    assert!(
        tracks.may_bring_sound(first),
        "nobody asks about it any more"
    );
}

/// Race test: files of one stream fail on background threads while streams follow each other. A
/// failure is never put down to a stream whose own file has not failed.
#[test]
fn race_failures_of_old_streams_never_silence_the_new_one() {
    let (tracks, generation) = (ExternalTracks::default(), AtomicU64::new(0));
    let (tracks, generation) = (&tracks, &generation);
    std::thread::scope(|scope| {
        for _ in 0..500 {
            let files = vec![audio("https://a.test/1")];
            let playing = tracks.reset_for_stream(generation, Vec::new(), files);
            tracks.set_active_audio(playing, Some(0));
            assert!(tracks.may_bring_sound(playing), "stream {playing}");
            // Fails at any moment, often only once the next stream plays.
            scope.spawn(move || tracks.note_audio_failed(playing, 0));
        }
    });
}

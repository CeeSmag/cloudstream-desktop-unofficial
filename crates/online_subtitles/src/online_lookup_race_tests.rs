//! Several threads asking at once: the player that opens an episode while the last one's search is
//! still under way, and the panel while the automatic search runs.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;

use super::*;
use crate::test_site::{answer, file, language, tmdb, TestSite};

fn film(id: u32) -> VideoQuery {
    VideoQuery {
        ids: vec![tmdb(&id.to_string())],
        name: String::new(),
        year: None,
        place: Place::Film,
    }
}

/// Without the turn (or with the memory looked at before waiting for it) both threads find nothing
/// remembered and the site is asked twice.
#[test]
fn race_the_same_question_at_once_reaches_the_site_once() {
    for round in 0..40 {
        let site = TestSite {
            delay: Duration::from_millis(1),
            ..TestSite::with_files(|_| Ok(answer(vec![file("A", 5_600)])))
        }
        .shared();
        let lookup = OnlineSubtitles::new(Arc::clone(&site) as Arc<dyn SubtitleSite>);
        std::thread::scope(|scope| {
            for _ in 0..6 {
                scope.spawn(|| {
                    let found = lookup.find(
                        &film(round),
                        language("ar"),
                        &PlayingVideo::default(),
                        &|| true,
                    );
                    assert!(matches!(found, Ok(Found::Files(files)) if files.len() == 1));
                });
            }
        });
        assert_eq!(site.asked().len(), 1);
    }
}

/// A search waiting for its turn is given up before it asks anything when the video was left.
#[test]
fn race_a_waiting_search_that_is_no_longer_wanted_asks_nothing() {
    let is_first_asking = Arc::new(AtomicBool::new(false));
    let may_answer = Arc::new(AtomicBool::new(false));
    let (asking, gate) = (Arc::clone(&is_first_asking), Arc::clone(&may_answer));
    let site = TestSite::with_files(move |_| {
        asking.store(true, Ordering::SeqCst);
        while !gate.load(Ordering::SeqCst) {
            std::thread::yield_now();
        }
        Ok(answer(vec![file("A", 5_600)]))
    })
    .shared();
    let lookup = OnlineSubtitles::new(Arc::clone(&site) as Arc<dyn SubtitleSite>);
    let is_wanted = AtomicBool::new(true);
    std::thread::scope(|scope| {
        let first = scope
            .spawn(|| lookup.find(&film(1), language("ar"), &PlayingVideo::default(), &|| true));
        while !is_first_asking.load(Ordering::SeqCst) {
            std::thread::yield_now();
        }
        let second = scope.spawn(|| {
            let keep_going = || is_wanted.load(Ordering::SeqCst);
            lookup.find(
                &film(2),
                language("ar"),
                &PlayingVideo::default(),
                &keep_going,
            )
        });
        is_wanted.store(false, Ordering::SeqCst); // the viewer opens another video
        may_answer.store(true, Ordering::SeqCst);
        assert!(first.join().expect("first").is_ok());
        assert_eq!(second.join().expect("second"), Err(FindError::Stopped));
    });
    assert_eq!(site.asked().len(), 1);
}

/// Many threads, few titles, a memory that is too small for all: every answer belongs to its
/// question, and nobody waits forever.
#[test]
fn race_answers_never_get_mixed_up() {
    let site = TestSite::with_files(|request| {
        Ok(answer(vec![file(
            &format!("Of {}", request.title.text()),
            5_600,
        )]))
    });
    let lookup = OnlineSubtitles::new(site.shared());
    let answered = AtomicU32::new(0);
    std::thread::scope(|scope| {
        for thread in 0..8 {
            let (lookup, answered) = (&lookup, &answered);
            scope.spawn(move || {
                for step in 0..150 {
                    let id = (thread * 7 + step) % 60;
                    let found =
                        lookup.find(&film(id), language("ar"), &PlayingVideo::default(), &|| {
                            true
                        });
                    let Ok(Found::Files(files)) = found else {
                        panic!("files: {found:?}");
                    };
                    assert_eq!(files[0].file.release, format!("Of {id}"));
                    answered.fetch_add(1, Ordering::SeqCst);
                }
            });
        }
    });
    assert_eq!(answered.load(Ordering::SeqCst), 8 * 150);
}

/// Two downloads of one file at once may both ask, but what is kept is always whole.
#[test]
fn race_downloads_keep_whole_files() {
    let bodies = (0..20_u8)
        .map(|n| (format!("https://sub.test/{n}"), vec![n; 90_000]))
        .collect();
    let lookup = OnlineSubtitles::new(
        TestSite {
            bodies,
            ..TestSite::default()
        }
        .shared(),
    );
    std::thread::scope(|scope| {
        for _ in 0..6 {
            scope.spawn(|| {
                for n in (0..20_u8).cycle().take(100) {
                    let body = lookup
                        .download(&format!("https://sub.test/{n}"))
                        .expect("a file");
                    assert_eq!(body, vec![n; 90_000]);
                }
            });
        }
    });
}

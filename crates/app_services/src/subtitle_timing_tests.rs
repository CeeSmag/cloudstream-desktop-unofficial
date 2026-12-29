use std::sync::{Arc, Barrier};
use std::thread;
use std::time::{Duration, Instant};

use core_model::PlayableLink;
use player_api::Seeking;
use storage::{Database, ResumeStore, WatchProgressStore};

use super::*;
use crate::playback_types::{PlaybackKind, StreamSelection};
use crate::test_support::{FakePlayer, FixedClock};

fn rig() -> (Arc<PlaybackService>, Arc<FakePlayer>) {
    let player = Arc::new(FakePlayer::default());
    let database = Arc::new(Database::open_in_memory().expect("memory db"));
    let service = PlaybackService::new(
        Arc::clone(&player) as Arc<dyn VideoPlayer>,
        WatchProgressStore::new(Arc::clone(&database)),
        ResumeStore::new(database),
        Arc::new(FixedClock::at(1_000)),
    );
    (Arc::new(service), player)
}

fn episode(provider: &str, media_key: &str) -> PlaybackItem {
    PlaybackItem {
        provider: provider.to_owned(),
        media_key: media_key.to_owned(),
        title: "Example Show".to_owned(),
        detail_url: "https://show.test/1".to_owned(),
        poster_url: None,
        season: None,
        episode: None,
        next_episode: None,
        kind: PlaybackKind::Title,
    }
}

fn play(service: &PlaybackService, item: PlaybackItem, url: &str) {
    let link = PlayableLink {
        url: url.to_owned(),
        ..PlayableLink::default()
    };
    let stream = StreamSelection {
        link: &link,
        subtitles: &[],
        start_position_ms: 0,
        seeking: Seeking::Anywhere,
    };
    service.start_at(item, &stream).expect("plays");
}

/// Every delay the player was told, in order.
fn told(player: &FakePlayer) -> Vec<i64> {
    player
        .calls
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .filter_map(|call| call.strip_prefix("subtitle delay "))
        .map(|ms| ms.parse().expect("a number"))
        .collect()
}

#[test]
fn steps_and_exact_values_reach_the_player_at_once() {
    let (service, player) = rig();
    play(&service, episode("P", "ep1"), "https://cdn.test/a");
    assert_eq!(service.move_subtitles(100).expect("step").ms(), 100);
    assert_eq!(service.move_subtitles(-1_000).expect("step").ms(), -900);
    service
        .set_subtitle_delay(SubtitleDelay::from_ms(250))
        .expect("exact");
    assert_eq!(service.subtitle_delay().ms(), 250);
    assert_eq!(told(&player), [100, -900, 250]);
}

#[test]
fn the_delay_stays_for_another_source_of_the_same_video() {
    let (service, player) = rig();
    play(&service, episode("P", "ep1"), "https://cdn.test/a");
    service.move_subtitles(300).expect("step");
    play(&service, episode("P", "ep1"), "https://other.test/b");
    assert_eq!(service.subtitle_delay().ms(), 300);
    assert_eq!(told(&player), [300], "the player keeps it by itself");
}

#[test]
fn the_delay_goes_with_the_next_episode_and_with_the_same_key_of_another_provider() {
    for next in [episode("P", "ep2"), episode("Q", "ep1")] {
        let (service, player) = rig();
        play(&service, episode("P", "ep1"), "https://cdn.test/a");
        service.move_subtitles(300).expect("step");
        play(&service, next, "https://cdn.test/b");
        assert_eq!(service.subtitle_delay(), SubtitleDelay::NONE);
        assert_eq!(told(&player), [300, 0]);
    }
}

#[test]
fn the_delay_goes_when_playback_stops_also_for_the_same_video_opened_again() {
    let (service, player) = rig();
    play(&service, episode("P", "ep1"), "https://cdn.test/a");
    service.move_subtitles(300).expect("step");
    service.stop().expect("stops");
    assert_eq!(service.subtitle_delay(), SubtitleDelay::NONE);
    play(&service, episode("P", "ep1"), "https://cdn.test/a");
    assert_eq!(service.subtitle_delay(), SubtitleDelay::NONE);
    assert_eq!(told(&player), [300, 0]);
}

#[test]
fn a_delay_the_player_refuses_is_reported_and_not_kept() {
    let (service, player) = rig();
    play(&service, episode("P", "ep1"), "https://cdn.test/a");
    service.move_subtitles(300).expect("step");
    *player
        .failing
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Some("no".to_owned());
    assert!(service.move_subtitles(100).is_err());
    assert_eq!(service.subtitle_delay().ms(), 300);
    play(&service, episode("P", "ep2"), "https://cdn.test/b");
    assert_eq!(
        service.subtitle_delay().ms(),
        300,
        "what the player still does is what is shown"
    );
}

/// Joins with a time limit: a deadlock fails the test instead of hanging it.
fn join_all(handles: Vec<thread::JoinHandle<()>>) {
    let deadline = Instant::now() + Duration::from_secs(30);
    for handle in handles {
        while !handle.is_finished() {
            assert!(Instant::now() < deadline, "a thread never came back");
            thread::sleep(Duration::from_millis(1));
        }
        handle.join().expect("no panic");
    }
}

#[test]
fn steps_pressed_together_are_all_counted() {
    const THREADS: i64 = 8;
    const PRESSES: i64 = 200;
    let (service, player) = rig();
    let barrier = Arc::new(Barrier::new(8));
    let handles = (0..THREADS)
        .map(|_| {
            let (service, barrier) = (Arc::clone(&service), Arc::clone(&barrier));
            thread::spawn(move || {
                barrier.wait();
                for _ in 0..PRESSES {
                    service.move_subtitles(100).expect("step");
                }
            })
        })
        .collect();
    join_all(handles);
    assert_eq!(service.subtitle_delay().ms(), THREADS * PRESSES * 100);
    assert_eq!(
        told(&player).last(),
        Some(&service.subtitle_delay().ms()),
        "the player shows what the app says"
    );
}

/// The viewer keeps pressing the key while videos and sources change under them: whatever the
/// order, the player always has the delay the app shows, and a video that starts after the last
/// press has none.
#[test]
fn a_new_video_while_the_key_is_pressed_never_leaves_player_and_app_apart() {
    let (service, player) = rig();
    for round in 0..300 {
        let barrier = Arc::new(Barrier::new(3));
        let presser = |step: i64| {
            let (service, barrier) = (Arc::clone(&service), Arc::clone(&barrier));
            thread::spawn(move || {
                barrier.wait();
                for _ in 0..5 {
                    service.move_subtitles(step).expect("step");
                }
            })
        };
        let opener = {
            let (service, barrier) = (Arc::clone(&service), Arc::clone(&barrier));
            thread::spawn(move || {
                barrier.wait();
                let item = episode("P", &format!("ep{round}"));
                play(&service, item.clone(), "https://cdn.test/a");
                play(&service, item, "https://cdn.test/b");
            })
        };
        join_all(vec![presser(100), presser(-1_000), opener]);
        let shown = service.subtitle_delay().ms();
        assert_eq!(told(&player).last().copied().unwrap_or(0), shown);
        play(&service, episode("P", "after"), "https://cdn.test/c");
        assert_eq!(service.subtitle_delay(), SubtitleDelay::NONE);
        assert_eq!(told(&player).last().copied().unwrap_or(0), 0);
    }
}

/// A sync that ends in the same moment as a cancel or a move by the viewer: what came last counts,
/// and the player was told what the app shows. Without the number that `finish_sync` compares
/// under the lock, the found delay lands on top now and then.
#[test]
fn race_a_synced_delay_never_lands_after_what_ended_its_sync() {
    for _ in 0..1_500 {
        let (told_before, told_after) = race_with_a_result(SubtitleTiming::end_sync_and_count);
        assert_eq!(told_before, told_after.len(), "told after the cancel");
        let (_, told_after) = race_with_a_result(SubtitleTiming::move_and_count);
        assert_eq!(told_after.last(), Some(&100), "the viewer's move counts");
        // The found delay stretches the times of the file that showed until now.
        let (told_before, told_after) = race_with_a_result(SubtitleTiming::change_file_and_count);
        assert_eq!(told_before, told_after.len(), "told after the change");
        assert!(matches!(told_after.last(), None | Some(0)), "none is left");
    }
}

impl SubtitleTiming {
    fn end_sync_and_count(&self, player: &FakePlayer) -> usize {
        self.end_sync();
        told(player).len()
    }

    fn change_file_and_count(&self, player: &FakePlayer) -> usize {
        self.change_subtitle(player);
        told(player).len()
    }

    fn move_and_count(&self, player: &FakePlayer) -> usize {
        let moved = self.change(player, |_| SubtitleDelay::from_ms(100));
        assert!(moved.is_ok());
        told(player).len()
    }
}

/// Lets `act` run against the result of a sync. Returns what `act` counted and every delay the
/// player was told in the end.
fn race_with_a_result(act: fn(&SubtitleTiming, &FakePlayer) -> usize) -> (usize, Vec<i64>) {
    let (timing, player) = (SubtitleTiming::default(), FakePlayer::default());
    let found = FoundDelay {
        ticket: timing.begin_sync(),
        delay: SubtitleDelay::from_ms(7_000).at_speed(25.0 / 24.0),
        unseen_ms: 0,
    };
    let start = Barrier::new(2);
    let counted = thread::scope(|scope| {
        scope.spawn(|| {
            start.wait();
            assert!(timing.finish_sync(&player, found).is_ok());
        });
        start.wait();
        act(&timing, &player)
    });
    assert_eq!(
        told(&player).last().copied().unwrap_or(0),
        timing.delay().ms(),
        "the player and the app agree"
    );
    (counted, told(&player))
}

//! A sync against a player that holds made-up speech, and everything that may come in between.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Barrier, Mutex};
use std::thread;

use core_model::PlayableLink;
use player_api::{
    PlaybackRequest, PlaybackStatus, PlayerError, Seeking, SubtitleSource, TimeRange, TrackKind,
    VideoPlayer,
};
use storage::{Database, ResumeStore, WatchProgressStore};
use subtitle_sync::made_up_speech;

use super::*;
use crate::playback_types::{PlaybackItem, PlaybackKind, StreamSelection};
use crate::test_support::FixedClock;

/// Where in the film the sound starts that the player holds.
const HELD_FROM_MS: i64 = 600_000;

/// Nothing is waited for longer than a test may take.
const QUICK: SyncPace = SyncPace {
    stopped_for: Duration::from_millis(400),
    stalled_after: Duration::from_millis(60),
    look_every: Duration::from_millis(2),
};

/// Numbers that look random and are the same in every run.
fn roll(seed: &mut u64, from: i64, to: i64) -> i64 {
    *seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
    from + i64::try_from((*seed >> 33) % u64::try_from(to - from).expect("a range")).expect("small")
}

/// Half an hour of dialogue.
fn dialogue(mut seed: u64) -> Vec<Span> {
    let (mut lines, mut at) = (Vec::new(), 1_000);
    while at < 1_800_000 {
        let end = at + roll(&mut seed, 800, 3_500);
        lines.push(Span {
            start_ms: at,
            end_ms: end,
        });
        at = end + roll(&mut seed, 200, 4_000);
    }
    lines
}

fn srt_time(ms: i64) -> String {
    let (seconds, ms) = (ms / 1000, ms % 1000);
    format!(
        "{:02}:{:02}:{:02},{ms:03}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    )
}

/// A subtitle file of its own, gone with this.
struct File(PathBuf);

impl File {
    /// The lines of `film`, shown `late_ms` later than they are said.
    fn of(film: &[Span], late_ms: i64) -> Self {
        let text: String = film
            .iter()
            .map(|line| {
                let (start, end) = (line.start_ms + late_ms, line.end_ms + late_ms);
                format!("{} --> {}\nقال شيئًا\n\n", srt_time(start), srt_time(end))
            })
            .collect();
        Self::with(&text)
    }

    fn with(text: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let name = format!(
            "cs_auto_sync_{}_{}.srt",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let path = std::env::temp_dir().join(name);
        std::fs::write(&path, text).expect("written");
        Self(path)
    }
}

impl Drop for File {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Called while the sound is copied, before the answer.
type Meanwhile = Box<dyn FnMut() + Send>;

/// A player that holds some of a film's sound.
#[derive(Default)]
struct HoldingPlayer {
    film: Vec<Span>,
    shown: Mutex<Option<PathBuf>>,
    first: PathBuf,
    held_ms: Mutex<i64>,
    /// How far the viewer has jumped from where they were.
    jumped_ms: AtomicI64,
    /// What it holds once it was asked to read on.
    more_ms: i64,
    reads_ahead: Mutex<Vec<Option<i64>>>,
    delays: Mutex<Vec<i64>>,
    /// From where to where sound was asked for.
    asked_from: Mutex<Vec<i64>>,
    copies: AtomicU64,
    meanwhile: Mutex<Option<Meanwhile>>,
}

impl HoldingPlayer {
    fn held(&self) -> TimeRange {
        let start_ms = HELD_FROM_MS + self.jumped_ms.load(Ordering::SeqCst);
        TimeRange {
            start_ms,
            end_ms: start_ms + *self.held_ms.lock().expect("held"),
        }
    }

    fn holds(&self, ms: i64) {
        *self.held_ms.lock().expect("held") = ms;
    }
}

impl VideoPlayer for HoldingPlayer {
    fn play(&self, _: &PlaybackRequest) -> Result<(), PlayerError> {
        Ok(())
    }
    fn set_paused(&self, _: bool) -> Result<(), PlayerError> {
        Ok(())
    }
    fn seek_to(&self, _: i64) -> Result<(), PlayerError> {
        Ok(())
    }
    fn stop(&self) -> Result<(), PlayerError> {
        Ok(())
    }
    /// Subtitle 1 is the file the test is about.
    fn select_track(&self, kind: TrackKind, id: Option<i64>) -> Result<(), PlayerError> {
        if kind == TrackKind::Subtitle {
            let mut shown = self.shown.lock().expect("shown");
            *shown = id.map(|id| match id {
                1 => self.first.clone(),
                _ => PathBuf::from(format!("{id}.srt")),
            });
        }
        Ok(())
    }
    fn set_subtitle_delay(&self, delay: SubtitleDelay) -> Result<(), PlayerError> {
        self.delays.lock().expect("delays").push(delay.ms());
        Ok(())
    }
    fn shown_subtitle_file(&self) -> Option<SubtitleSource> {
        let shown = self.shown.lock().expect("shown");
        shown.as_ref().map(|path| SubtitleSource {
            url: path.to_string_lossy().into_owned(),
            language: "Arabic".to_owned(),
        })
    }
    fn status(&self) -> PlaybackStatus {
        let held = self.held();
        PlaybackStatus {
            state: PlaybackState::Paused,
            position_ms: held.start_ms,
            downloaded: vec![held],
            ..PlaybackStatus::default()
        }
    }
    fn read_ahead(&self, ahead_ms: Option<i64>) -> Result<(), PlayerError> {
        self.reads_ahead.lock().expect("reads").push(ahead_ms);
        if ahead_ms.is_some() {
            let mut held = self.held_ms.lock().expect("held");
            *held = self.more_ms.max(*held);
        }
        Ok(())
    }
    fn copy_sound(
        &self,
        from_ms: i64,
        longest_ms: i64,
        keep_going: &dyn Fn() -> bool,
    ) -> Result<SoundCopy, PlayerError> {
        self.copies.fetch_add(1, Ordering::SeqCst);
        self.asked_from.lock().expect("asked").push(from_ms);
        if let Some(meanwhile) = self.meanwhile.lock().expect("meanwhile").as_mut() {
            meanwhile();
        }
        let held = self.held();
        let start_ms = held.start_ms.max(from_ms);
        let end_ms = held.end_ms.min(start_ms + longest_ms);
        if !keep_going() || start_ms >= end_ms {
            return Err(PlayerError::Unavailable("nothing".to_owned()));
        }
        Ok(SoundCopy {
            start_ms,
            samples: made_up_speech(&self.film, start_ms, end_ms),
        })
    }
}

struct Rig {
    service: Arc<PlaybackService>,
    player: Arc<HoldingPlayer>,
    file: File,
}

fn rig_with(mut player: HoldingPlayer, file: File) -> Rig {
    player.first.clone_from(&file.0);
    *player.shown.lock().expect("shown") = Some(file.0.clone());
    let player = Arc::new(player);
    let database = Arc::new(Database::open_in_memory().expect("memory db"));
    let service = PlaybackService::new(
        Arc::clone(&player) as Arc<dyn VideoPlayer>,
        WatchProgressStore::new(Arc::clone(&database)),
        ResumeStore::new(database),
        Arc::new(FixedClock::at(1_000)),
    );
    let rig = Rig {
        service: Arc::new(service),
        player,
        file,
    };
    play(&rig.service, "s1e1", PlaybackKind::Title);
    rig
}

/// Three minutes of a film are held and its subtitles show `late_ms` too late.
fn rig(late_ms: i64) -> Rig {
    let film = dialogue(1);
    let file = File::of(&film, late_ms);
    let player = HoldingPlayer {
        film,
        held_ms: Mutex::new(180_000),
        ..HoldingPlayer::default()
    };
    rig_with(player, file)
}

fn play(service: &PlaybackService, media_key: &str, kind: PlaybackKind) {
    let item = PlaybackItem {
        provider: "ExampleTube".to_owned(),
        media_key: media_key.to_owned(),
        title: "Example Show".to_owned(),
        detail_url: "https://show.test/1".to_owned(),
        poster_url: None,
        season: None,
        episode: None,
        next_episode: None,
        kind,
    };
    let stream = StreamSelection {
        link: &PlayableLink::default(),
        subtitles: &[],
        start_position_ms: 0,
        seeking: Seeking::Anywhere,
    };
    service.start_at(item, &stream).expect("plays");
}

impl Rig {
    fn sync(&self) -> SyncOutcome {
        self.sync_as(self.service.begin_subtitle_sync())
    }

    fn sync_as(&self, ticket: SyncTicket) -> SyncOutcome {
        self.sync_with(ticket, &|_| {})
    }

    fn sync_with(&self, ticket: SyncTicket, on_stage: &dyn Fn(SyncStage)) -> SyncOutcome {
        let run = SyncRun {
            service: &self.service,
            ticket,
            file: &self.file.0,
            on_stage,
            pace: QUICK,
        };
        run.to_the_end()
    }

    /// Syncs, and has `act` happen `after` the video goes on, again and again until the end.
    fn sync_and_watch(&self, act: impl Fn(&HoldingPlayer) + Sync) -> SyncOutcome {
        let ticket = self.service.begin_subtitle_sync();
        let (goes_on, is_over) = (AtomicBool::new(false), AtomicBool::new(false));
        thread::scope(|scope| {
            scope.spawn(|| {
                while !is_over.load(Ordering::SeqCst) {
                    if goes_on.load(Ordering::SeqCst) {
                        act(&self.player);
                    }
                    thread::sleep(Duration::from_millis(1));
                }
            });
            let outcome = self.sync_with(ticket, &|stage| {
                goes_on.store(stage == SyncStage::WhileWatching, Ordering::SeqCst);
            });
            is_over.store(true, Ordering::SeqCst);
            outcome
        })
    }

    /// Has `act` happen while the sound is copied, every time.
    fn meanwhile(&self, act: impl Fn(&PlaybackService) + Send + 'static) {
        let service = Arc::downgrade(&self.service);
        *self.player.meanwhile.lock().expect("meanwhile") = Some(Box::new(move || {
            act(&service.upgrade().expect("the service lives"));
        }));
    }

    fn delay_ms(&self) -> i64 {
        self.service.subtitle_delay().ms()
    }
}

fn moved_ms(outcome: SyncOutcome) -> i64 {
    match outcome {
        SyncOutcome::Moved(delay) => delay.ms(),
        other => panic!("not moved: {other:?}"),
    }
}

#[test]
fn subtitles_are_moved_to_the_voices_and_then_are_in_time() {
    for late_ms in [-42_000, -700, 1_300, 58_000] {
        let rig = rig(late_ms);
        let moved = moved_ms(rig.sync());
        assert!((moved + late_ms).abs() <= 100, "{late_ms}: {moved}");
        assert_eq!(rig.delay_ms(), moved, "the steps go on from there");
        assert_eq!(rig.sync(), SyncOutcome::InTime);
        assert_eq!(*rig.player.delays.lock().expect("delays"), [moved]);
    }
}

#[test]
fn a_delay_the_viewer_set_before_does_not_disturb_the_answer() {
    let rig = rig(5_000);
    rig.service.move_subtitles(9_000).expect("moved");
    let moved = moved_ms(rig.sync());
    assert!((moved + 5_000).abs() <= 100, "{moved}");
}

#[test]
fn more_of_the_film_is_listened_to_when_the_first_part_is_too_short() {
    let film = dialogue(2);
    let file = File::of(&film, 3_000);
    let player = HoldingPlayer {
        film,
        held_ms: Mutex::new(20_000),
        more_ms: 200_000,
        ..HoldingPlayer::default()
    };
    let rig = rig_with(player, file);
    let moved = moved_ms(rig.sync());
    assert!((moved + 3_000).abs() <= 100, "{moved}");
    let reads = rig.player.reads_ahead.lock().expect("reads").clone();
    assert_eq!(reads, [Some(LONGEST_MS), None], "and then as usual");
}

/// A film with a high bit rate fills the cache before a whole minute more is held.
#[test]
fn what_came_in_before_the_cache_was_full_is_listened_to_before_the_video_goes_on() {
    let film = dialogue(1);
    let file = File::of(&film, 2_000);
    let player = HoldingPlayer {
        film,
        held_ms: Mutex::new(35_000),
        more_ms: 75_000,
        ..HoldingPlayer::default()
    };
    let rig = rig_with(player, file);
    let outcome = rig.sync_with(rig.service.begin_subtitle_sync(), &|stage| {
        assert_ne!(stage, SyncStage::WhileWatching);
    });
    let moved = moved_ms(outcome);
    assert!((moved + 2_000).abs() <= 100, "{moved}");
    assert_eq!(rig.player.copies.load(Ordering::SeqCst), 2);
}

#[test]
fn the_video_goes_on_and_each_new_part_is_listened_to_until_the_answer_is_certain() {
    let rig = rig(-8_000);
    rig.player.holds(20_000);
    let stages = Mutex::new(Vec::new());
    let outcome = rig.sync_with(rig.service.begin_subtitle_sync(), &|stage| {
        stages.lock().expect("stages").push(stage);
        if stage == SyncStage::WhileWatching {
            let reads = rig.player.reads_ahead.lock().expect("reads").clone();
            assert_eq!(reads.last(), Some(&None), "reads as usual while watching");
            rig.player.holds(200_000);
        }
    });
    let moved = moved_ms(outcome);
    assert!((moved - 8_000).abs() <= 100, "{moved}");
    assert_eq!(
        *stages.lock().expect("stages"),
        [
            SyncStage::Listening,
            SyncStage::ListeningToMore,
            SyncStage::WhileWatching
        ]
    );
    let asked = rig.player.asked_from.lock().expect("asked").clone();
    assert_eq!(asked.len(), 2);
    let gone_on_ms = asked[1] - HELD_FROM_MS;
    assert!(
        (19_900..=20_000).contains(&gone_on_ms),
        "only what is new: {asked:?}"
    );
}

/// Half a minute at one place and half a minute at another prove it together.
#[test]
fn a_jump_to_another_place_does_not_start_the_sync_over() {
    let rig = rig(2_000);
    rig.player.holds(35_000);
    let moved = moved_ms(rig.sync_and_watch(|player| {
        player.jumped_ms.store(400_000, Ordering::SeqCst);
        player.holds(61_000);
    }));
    assert!((moved + 2_000).abs() <= 100, "{moved}");
    let asked = rig.player.asked_from.lock().expect("asked").clone();
    assert_eq!(asked, [HELD_FROM_MS, HELD_FROM_MS + 400_000]);
}

#[test]
fn a_file_for_another_speed_is_stretched_and_goes_with_the_next_subtitle() {
    let film = dialogue(6);
    let speed = 25.0 / 23.976;
    let slower = |ms: i64| (ms as f64 / speed) as i64;
    let lines: Vec<Span> = film
        .iter()
        .map(|line| Span {
            start_ms: slower(line.start_ms),
            end_ms: slower(line.end_ms),
        })
        .collect();
    let player = HoldingPlayer {
        film,
        held_ms: Mutex::new(500_000),
        ..HoldingPlayer::default()
    };
    let rig = rig_with(player, File::of(&lines, 0));
    let SyncOutcome::Moved(delay) = rig.sync() else {
        panic!("not moved");
    };
    assert!(delay.ms().abs() <= 100, "{delay:?}");
    assert!((delay.speed() - speed).abs() < 1e-6, "{delay:?}");
    assert_eq!(rig.sync(), SyncOutcome::InTime);
    let select = |kind, id| rig.service.select_track(kind, Some(id)).expect("selected");
    select(TrackKind::Audio, 2);
    assert_eq!(
        rig.service.subtitle_delay(),
        delay,
        "another sound changes nothing"
    );
    let off = rig.service.select_track(TrackKind::Subtitle, None);
    off.expect("subtitles off");
    select(TrackKind::Subtitle, 1);
    assert_eq!(rig.service.subtitle_delay(), delay, "off and on again");
    select(TrackKind::Subtitle, 3);
    assert_eq!(rig.service.subtitle_delay(), SubtitleDelay::NONE);
    rig.service.move_subtitles(300).expect("moved");
    select(TrackKind::Subtitle, 4);
    assert_eq!(rig.delay_ms(), 300, "a plain delay stays");
}

/// An hour of nothing to compare: it gives up, and the subtitles stay.
#[test]
fn a_sync_that_proves_nothing_ends_by_itself() {
    let rig = rig_with(
        HoldingPlayer {
            held_ms: Mutex::new(20_000),
            ..HoldingPlayer::default()
        },
        File::of(&dialogue(1), 0),
    );
    let outcome = rig.sync_and_watch(|player| {
        // Watched so far that nothing before it is held any more.
        player.jumped_ms.fetch_add(60_000, Ordering::SeqCst);
        player.holds(60_000);
    });
    assert_eq!(outcome, SyncOutcome::Refused(SyncRefusal::NoSpeech));
    assert_eq!(
        rig.player.copies.load(Ordering::SeqCst) as usize,
        MOST_LOOKS
    );
    assert_eq!(rig.delay_ms(), 0);
}

#[test]
fn another_films_subtitles_are_left_as_they_are() {
    let rig = rig_with(
        HoldingPlayer {
            film: dialogue(3),
            held_ms: Mutex::new(300_000),
            ..HoldingPlayer::default()
        },
        File::of(&dialogue(4), 0),
    );
    rig.service.move_subtitles(400).expect("moved");
    assert_eq!(rig.sync(), SyncOutcome::Refused(SyncRefusal::DoesNotFit));
    assert_eq!(rig.delay_ms(), 400);
}

#[test]
fn a_file_without_lines_is_refused_with_its_reason() {
    let empty = rig_with(HoldingPlayer::default(), File::with("nothing here"));
    assert_eq!(empty.sync(), SyncOutcome::Refused(SyncRefusal::NoLines));
    let missing = rig(0);
    std::fs::remove_file(&missing.file.0).expect("removed");
    assert_eq!(missing.sync(), SyncOutcome::Refused(SyncRefusal::NoLines));
}

#[test]
fn a_sync_pressed_before_anything_is_loaded_waits_for_the_sound() {
    let rig = rig(1_500);
    rig.player.holds(0);
    let moved = moved_ms(rig.sync_and_watch(|player| player.holds(180_000)));
    assert!((moved + 1_500).abs() <= 100, "{moved}");
}

/// Cancelled, or another subtitle chosen, long after the video goes on.
#[test]
fn a_sync_that_goes_on_while_watching_ends_with_what_makes_it_worthless() {
    let acts: [fn(&PlaybackService); 3] = [
        PlaybackService::stop_subtitle_sync,
        |s| drop(s.move_subtitles(100)),
        |s| drop(s.select_track(TrackKind::Subtitle, None)),
    ];
    for act in acts {
        let rig = rig(1_500);
        rig.player.holds(20_000);
        let copies = || rig.player.copies.load(Ordering::SeqCst);
        let before = AtomicU64::new(0);
        let outcome = rig.sync_with(rig.service.begin_subtitle_sync(), &|stage| {
            if stage == SyncStage::WhileWatching {
                before.store(copies(), Ordering::SeqCst);
                act(&rig.service);
                rig.player.holds(180_000);
            }
        });
        assert_eq!(outcome, SyncOutcome::Stopped);
        assert_eq!(copies(), before.load(Ordering::SeqCst), "it listened on");
    }
}

#[test]
fn a_live_channel_is_refused_without_listening() {
    let rig = rig(0);
    play(&rig.service, "channel", PlaybackKind::LiveChannel);
    assert_eq!(rig.sync(), SyncOutcome::Refused(SyncRefusal::Live));
    assert_eq!(rig.player.copies.load(Ordering::SeqCst), 0);
}

#[test]
fn whatever_happens_meanwhile_wins_over_the_sync() {
    /// What happens while the film is listened to, and the delay after it.
    type Case = (&'static str, fn(&PlaybackService), i64);
    let cases: [Case; 6] = [
        ("cancel", PlaybackService::stop_subtitle_sync, 200),
        ("a step", |s| drop(s.move_subtitles(100)), 300),
        (
            "reset",
            |s| drop(s.set_subtitle_delay(SubtitleDelay::NONE)),
            0,
        ),
        (
            "another source",
            |s| play(s, "s1e1", PlaybackKind::Title),
            200,
        ),
        (
            "another episode",
            |s| play(s, "s1e2", PlaybackKind::Title),
            0,
        ),
        ("the player closes", |s| drop(s.stop()), 0),
    ];
    for (what, act, expected) in cases {
        let rig = rig(4_000);
        rig.service.move_subtitles(200).expect("moved");
        let has_happened = AtomicU64::new(0);
        rig.meanwhile(move |service| {
            if has_happened.fetch_add(1, Ordering::SeqCst) == 0 {
                act(service);
            }
        });
        assert_eq!(rig.sync(), SyncOutcome::Stopped, "{what}");
        assert_eq!(rig.delay_ms(), expected, "{what}");
        let reads = rig.player.reads_ahead.lock().expect("reads").clone();
        assert_eq!(reads.last(), Some(&None), "{what}: reads as usual again");
    }
}

#[test]
fn another_subtitle_that_shows_meanwhile_is_not_moved() {
    let rig = rig(4_000);
    let player = Arc::downgrade(&rig.player);
    *rig.player.meanwhile.lock().expect("meanwhile") = Some(Box::new(move || {
        let player = player.upgrade().expect("the player lives");
        *player.shown.lock().expect("shown") = Some(PathBuf::from("other.srt"));
    }));
    assert_eq!(rig.sync(), SyncOutcome::Stopped);
    assert_eq!(rig.delay_ms(), 0);
}

#[test]
fn of_two_presses_only_the_second_counts_and_both_end() {
    let rig = Arc::new(rig(4_000));
    let (entered, is_entered) = mpsc::channel();
    let gate = Arc::new(Barrier::new(2));
    let at_gate = Arc::clone(&gate);
    let copies = AtomicU64::new(0);
    rig.meanwhile(move |_| {
        if copies.fetch_add(1, Ordering::SeqCst) == 0 {
            entered.send(()).expect("told");
            at_gate.wait();
        }
    });
    let first = {
        let rig = Arc::clone(&rig);
        thread::spawn(move || rig.sync())
    };
    is_entered.recv().expect("the first listens");
    let second = {
        let (rig, ticket) = (Arc::clone(&rig), rig.service.begin_subtitle_sync());
        thread::spawn(move || rig.sync_as(ticket))
    };
    gate.wait();
    assert_eq!(first.join().expect("ends"), SyncOutcome::Stopped);
    let moved = moved_ms(second.join().expect("ends"));
    assert_eq!(rig.delay_ms(), moved);
    assert_eq!(rig.player.delays.lock().expect("delays").len(), 1);
}

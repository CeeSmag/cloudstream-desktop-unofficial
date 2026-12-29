//! T4: automatic subtitle sync through the whole stack: a film from a web server, the real libmpv, the
//! real voice detector, and the delay the player ends up with.
//!
//! The film is made up here (no recordings in this repository):
//! `CS_LIBMPV_PATH=... cargo test -p app_shell --test t4_subtitle_sync -- --ignored --nocapture`.
//! With `CS_SYNC_VIDEO` (an address) and `CS_SYNC_SUBTITLE` (its subtitle file, in time) also for a
//! real film; `CS_SYNC_AT` is where it is paused, in seconds (default 300).
#![allow(clippy::expect_used, clippy::panic, clippy::print_stdout)] // test code: failing fast is the point

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use app_services::{
    PlaybackItem, PlaybackService, StreamSelection, SyncOutcome, SyncRefusal, SyncStage, UiServices,
};
use app_shell::{build_services, AppPaths, ServiceOptions};
use core_model::{PlayableLink, SubtitleTrack};
use player_api::{PlaybackState, Seeking, SubtitleDelay, TrackKind};
use subtitle_store::{read_subtitle_lines, SubtitleLine};
use subtitle_sync::{made_up_speech, Span};
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};

use film_server::serve;

mod film_server;

const FILM_MS: i64 = 900_000;
/// How far a subtitle may still be off after a sync that says it worked.
const RIGHT_MS: i64 = 200;

/// Dialogue without a rhythm; another `seed` is another film.
fn dialogue(mut seed: i64) -> Vec<SubtitleLine> {
    let mut roll = |from: i64, to: i64| {
        seed = (seed * 1_103_515_245 + 12_345) % 2_147_483_648;
        from + (seed >> 8) % (to - from)
    };
    let (mut lines, mut at) = (Vec::new(), 1_000);
    while at < FILM_MS {
        let end = at + roll(800, 3_500);
        lines.push(SubtitleLine {
            start_ms: at,
            end_ms: end,
            text: "أين كنت؟".to_owned(),
        });
        at = end + roll(200, 4_000);
    }
    lines
}

fn write_subtitle(path: &Path, lines: &[SubtitleLine], late_ms: i64) {
    let time = |ms: i64| {
        let ms = ms.max(0);
        let (minutes, seconds) = (ms / 60_000, ms / 1000 % 60);
        format!(
            "{:02}:{:02}:{seconds:02},{:03}",
            minutes / 60,
            minutes % 60,
            ms % 1000
        )
    };
    let cue = |line: &SubtitleLine| {
        let (start, end) = (line.start_ms + late_ms, line.end_ms + late_ms);
        // mpv takes a file for SRT only with numbers.
        format!("1\n{} --> {}\n{}\n\n", time(start), time(end), line.text)
    };
    let text: String = lines
        .iter()
        .filter(|l| l.start_ms + late_ms >= 0)
        .map(cue)
        .collect();
    std::fs::write(path, text).expect("subtitle written");
}

/// The film's sound as a WAV file.
fn film(lines: &[SubtitleLine]) -> Vec<u8> {
    let spans: Vec<Span> = lines
        .iter()
        .map(|line| Span {
            start_ms: line.start_ms,
            end_ms: line.end_ms,
        })
        .collect();
    let samples = made_up_speech(&spans, 0, FILM_MS);
    let size = u32::try_from(samples.len() * 2).expect("small");
    let mut file = b"RIFF".to_vec();
    file.extend((size + 36).to_le_bytes());
    file.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    file.extend(16_000_u32.to_le_bytes());
    file.extend(32_000_u32.to_le_bytes());
    file.extend(b"\x02\0\x10\0data");
    file.extend(size.to_le_bytes());
    file.extend(samples.iter().flat_map(|sample| sample.to_le_bytes()));
    file
}

/// What this program needed while something ran.
struct Cost {
    cpu_ms: u64,
    memory: Option<MemoryWatch>,
}

/// Looks at the memory a hundred times a second, which costs more processor time than a sync.
struct MemoryWatch {
    before: u64,
    stop: Arc<AtomicBool>,
    watcher: JoinHandle<u64>,
}

/// Processor time spent in milliseconds, and bytes of memory held, by this program so far.
fn spent(system: &mut System) -> (u64, u64) {
    let own = sysinfo::get_current_pid().expect("a process");
    let wanted = ProcessRefreshKind::nothing().with_cpu().with_memory();
    system.refresh_processes_specifics(ProcessesToUpdate::Some(&[own]), true, wanted);
    let process = system.process(own).expect("this process");
    (process.accumulated_cpu_time(), process.memory())
}

fn watch_memory() -> MemoryWatch {
    let mut system = System::new().expect("system facts");
    let before = spent(&mut system).1;
    let stop = Arc::new(AtomicBool::new(false));
    let is_over = Arc::clone(&stop);
    let watcher = std::thread::spawn(move || {
        let mut most = before;
        while !is_over.load(Ordering::SeqCst) {
            most = most.max(spent(&mut system).1);
            std::thread::sleep(Duration::from_millis(10));
        }
        most
    });
    MemoryWatch {
        before,
        stop,
        watcher,
    }
}

impl Cost {
    fn watch(with_memory: bool) -> Self {
        Self {
            memory: with_memory.then(watch_memory),
            cpu_ms: spent(&mut System::new().expect("system facts")).0,
        }
    }

    fn print(self) {
        let (cpu_ms, _) = spent(&mut System::new().expect("system facts"));
        match self.memory {
            None => println!("cost: {} ms of processor time", cpu_ms - self.cpu_ms),
            Some(watch) => {
                watch.stop.store(true, Ordering::SeqCst);
                let most = watch.watcher.join().expect("watched");
                let more = most.saturating_sub(watch.before) >> 20;
                println!("cost: {more} MiB more at the most");
            }
        }
    }
}

/// The app's services in a folder of their own, gone with this.
struct App {
    services: UiServices,
    folder: PathBuf,
}

impl App {
    fn new(label: &str) -> Self {
        let _ = tracing_subscriber::fmt()
            .with_env_filter("player_mpv=info,app_services=info")
            .with_test_writer()
            .try_init();
        let folder =
            std::env::temp_dir().join(format!("cs_t4_sync_{label}_{}", std::process::id()));
        let options = ServiceOptions {
            headless_player: true,
            ..ServiceOptions::default()
        };
        let services = build_services(&AppPaths::for_directory(folder.clone()), &options);
        Self {
            services: services.expect("services build"),
            folder,
        }
    }

    fn playback(&self) -> &PlaybackService {
        self.services.playback.as_ref().expect("libmpv")
    }

    /// Plays `url` with the subtitle `file` in the language `lang` from `at_ms`.
    fn play(&self, url: &str, (lang, file): (&str, &Path), at_ms: i64) {
        let link = PlayableLink {
            url: url.to_owned(),
            ..PlayableLink::default()
        };
        let stream = StreamSelection {
            link: &link,
            subtitles: &[subtitle(lang, file)],
            start_position_ms: at_ms,
            seeking: Seeking::Anywhere,
        };
        let playback = self.playback();
        playback.start_at(item(), &stream).expect("plays");
        wait_for("the film plays", || {
            let status = playback.status();
            status.state == PlaybackState::Playing && status.position_ms > at_ms
        });
    }

    /// Plays `url` with the subtitle `file` and stops at `at_ms`.
    fn play_paused(&self, url: &str, file: &Path, at_ms: i64) {
        self.play(url, ("Arabic", file), at_ms);
        let playback = self.playback();
        playback.set_paused(true).expect("paused");
        let track = |selected: bool| {
            let mut tracks = playback.tracks().into_iter();
            tracks.find(|t| t.kind == TrackKind::Subtitle && (t.selected || !selected))
        };
        let id = track(false).expect("the subtitle is offered").id;
        playback
            .select_track(TrackKind::Subtitle, Some(id))
            .expect("chosen");
        wait_for("the subtitle shows", || track(true).is_some());
    }

    /// Syncs a subtitle that shows `late_ms` too late; returns what came out.
    fn sync(&self, url: &str, lines: &[SubtitleLine], (late_ms, at_ms): (i64, i64)) -> SyncOutcome {
        let file = self.folder.join("film.srt");
        write_subtitle(&file, lines, late_ms);
        self.play_paused(url, &file, at_ms);
        let playback = self.playback();
        let cost = Cost::watch(late_ms == 0);
        let started = Instant::now();
        let ticket = playback.begin_subtitle_sync();
        let outcome = playback.sync_subtitles(ticket, &file, &|stage| {
            println!("  {stage:?} after {:?}", started.elapsed());
            if stage == SyncStage::WhileWatching {
                playback.set_paused(false).expect("goes on");
            }
        });
        println!(
            "{late_ms} ms late: {outcome:?} after {:?}",
            started.elapsed()
        );
        cost.print();
        outcome
    }
}

impl Drop for App {
    fn drop(&mut self) {
        let _ = self.playback().stop();
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn subtitle(lang: &str, file: &Path) -> SubtitleTrack {
    SubtitleTrack {
        lang: lang.to_owned(),
        url: file.to_string_lossy().into_owned(),
        ..SubtitleTrack::default()
    }
}

fn item() -> PlaybackItem {
    PlaybackItem {
        provider: "ExampleTube".to_owned(),
        media_key: "film".to_owned(),
        title: "Example Film".to_owned(),
        ..PlaybackItem::default()
    }
}

fn wait_for(what: &str, is_so: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !is_so() {
        assert!(Instant::now() < deadline, "never: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Every shift is found and no copy of the sound is left behind.
fn check_shifts(app: &App, url: &str, (lines, at_ms): (&[SubtitleLine], i64)) {
    for late_ms in [-42_000, -1_500, 0, 700, 31_000] {
        let present = match app.sync(url, lines, (late_ms, at_ms)) {
            SyncOutcome::Moved(delay) => delay,
            SyncOutcome::InTime => SubtitleDelay::NONE,
            other => panic!("{late_ms}: {other:?}"),
        };
        assert_eq!(app.playback().subtitle_delay(), present);
        assert!(
            (present.ms() + late_ms).abs() <= RIGHT_MS,
            "{late_ms}: {present:?}"
        );
        app.playback().stop().expect("stopped");
    }
    let copies = std::fs::read_dir(app.folder.join("cache").join("sound"));
    assert_eq!(
        copies.expect("it was used").count(),
        0,
        "copies left behind"
    );
}

#[test]
#[ignore = "needs libmpv (set CS_LIBMPV_PATH)"]
fn subtitles_of_a_made_up_film_are_moved_to_its_voices() {
    let app = App::new("made_up");
    let lines = dialogue(1);
    let film_file = app.folder.join("film.wav");
    std::fs::write(&film_file, film(&lines)).expect("film written");
    let url = serve(&film_file);
    check_shifts(&app, &url, (&lines, 300_000));
    let other = app.sync(&url, &dialogue(2), (0, 300_000));
    assert_eq!(other, SyncOutcome::Refused(SyncRefusal::DoesNotFit));
    assert_eq!(app.playback().subtitle_delay(), SubtitleDelay::NONE);
}

/// The speed found for a file goes with it: not when another source shows it again, but as soon as
/// the player goes on to a language the viewer likes better, which came late.
#[test]
#[ignore = "needs libmpv (set CS_LIBMPV_PATH)"]
fn the_speed_found_for_a_file_never_reaches_another_one() {
    let app = App::new("speed");
    let (lines, speed) = (dialogue(1), 25.0 / 24.0);
    let film_file = app.folder.join("film.wav");
    std::fs::write(&film_file, film(&lines)).expect("film written");
    let url = serve(&film_file);
    let faster = |line: &SubtitleLine| SubtitleLine {
        start_ms: (line.start_ms as f64 / speed) as i64,
        end_ms: (line.end_ms as f64 / speed) as i64,
        text: line.text.clone(),
    };
    let made_faster: Vec<SubtitleLine> = lines.iter().map(faster).collect();
    let SyncOutcome::Moved(found) = app.sync(&url, &made_faster, (0, 300_000)) else {
        panic!("not moved");
    };
    assert!((found.speed() - speed).abs() < 1e-6, "{found:?}");

    let playback = app.playback();
    let language = |code| player_api::find_language(code).expect("known");
    playback.set_preferred_subtitles(&[language("ara"), language("eng")]);
    let shows = |file: &Path| {
        wait_for("the subtitle shows", || {
            playback.tick();
            let shown = playback.shown_subtitle_file();
            shown.is_some_and(|shown| Path::new(&shown.url) == file)
        });
        playback.tick();
        playback.subtitle_delay()
    };
    let file = app.folder.join("film.srt");
    app.play(&url, ("English", &file), 310_000);
    assert_eq!(shows(&file), found, "the same file from another source");
    let better = app.folder.join("better.srt");
    write_subtitle(&better, &lines, 0);
    playback.add_subtitles(&[subtitle("Arabic", &better)]);
    assert_eq!(shows(&better), SubtitleDelay::NONE);
}

#[test]
#[ignore = "needs libmpv, CS_SYNC_VIDEO and CS_SYNC_SUBTITLE"]
fn subtitles_of_a_real_film_are_moved_to_its_voices() {
    let url = std::env::var("CS_SYNC_VIDEO").expect("CS_SYNC_VIDEO");
    let file = std::env::var("CS_SYNC_SUBTITLE").expect("CS_SYNC_SUBTITLE");
    let at = std::env::var("CS_SYNC_AT")
        .ok()
        .and_then(|at| at.parse().ok());
    let lines = read_subtitle_lines(Path::new(&file)).expect("read");
    let app = App::new("real");
    check_shifts(&app, &url, (&lines, at.unwrap_or(300) * 1_000));
}

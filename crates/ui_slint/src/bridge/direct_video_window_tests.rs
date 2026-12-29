use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use player_api::{DirectVideoHost, PlaybackRequest, PlaybackStatus, PlayerError, VideoPlayer};

use super::*;
use crate::bridge::player_exit::exit_player;
use crate::bridge::player_polling::show_latest_frame;
use crate::bridge::test_bridge::TestBridge;

const WINDOW: Option<isize> = Some(77);

/// A player with a surface of its own, until it is given up.
#[derive(Default)]
struct SurfacePlayer {
    target: Arc<Target>,
}

#[derive(Default)]
struct Target {
    has_surface: AtomicBool,
    is_smaller: AtomicBool,
    given_up: Mutex<Option<String>>,
}

impl Target {
    fn reason(&self) -> Option<String> {
        self.given_up.lock().expect("reason").clone()
    }
}

impl DirectVideoTarget for Target {
    fn surface(&self) -> Option<PlayerSurface> {
        let is_there = self.has_surface.load(Ordering::SeqCst);
        is_there.then(|| PlayerSurface::new("the surface"))
    }
    fn enlargement(&self) -> f32 {
        if self.is_smaller.load(Ordering::SeqCst) {
            1.5
        } else {
            1.0
        }
    }
    fn give_up(&self, reason: &str) {
        *self.given_up.lock().expect("reason") = Some(reason.to_owned());
    }
}

impl VideoPlayer for SurfacePlayer {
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
    fn status(&self) -> PlaybackStatus {
        PlaybackStatus::default()
    }
    fn direct_target(&self) -> Option<Arc<dyn DirectVideoTarget>> {
        if self.target.reason().is_some() {
            return None;
        }
        let target = Arc::clone(&self.target);
        Some(target)
    }
}

/// Counts what is shown and hidden; refuses when told to.
#[derive(Default)]
struct Screen {
    shown: AtomicUsize,
    hidden: AtomicUsize,
    refuses: AtomicBool,
    enlarged: Mutex<Vec<f32>>,
}

struct ScreenHost(Rc<Screen>);

impl DirectVideoHost for ScreenHost {
    fn is_usable(&self) -> bool {
        !self.0.refuses.load(Ordering::SeqCst)
    }
    fn show(&self, window: isize, surface: &PlayerSurface) -> Result<(), PlayerError> {
        assert_eq!(Some(window), WINDOW);
        assert_eq!(surface.get::<&str>(), Some(&"the surface"));
        if self.0.refuses.load(Ordering::SeqCst) {
            return Err(PlayerError::Unavailable("no composition".to_owned()));
        }
        self.0.shown.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
    fn enlarge(&self, times: f32) {
        self.0.enlarged.lock().expect("enlarged").push(times);
    }
    fn hide(&self) {
        self.0.hidden.fetch_add(1, Ordering::SeqCst);
    }
}

struct Rig {
    bridge: TestBridge,
    target: Arc<Target>,
    screen: Rc<Screen>,
}

fn rig(label: &str) -> Rig {
    let player = SurfacePlayer::default();
    let target = Arc::clone(&player.target);
    let bridge = TestBridge::with_player(label, Arc::new(player));
    let screen = Rc::new(Screen::default());
    bridge.ctx.extras.borrow_mut().video_host = Some(Box::new(ScreenHost(Rc::clone(&screen))));
    bridge.ui.set_player_open(true);
    Rig {
        bridge,
        target,
        screen,
    }
}

impl Rig {
    fn show(&self, window: Option<isize>) {
        let surface = PlayerSurface::new("the surface");
        let place = (window, &surface);
        show_surface(&self.bridge.ctx, &self.bridge.ui, &*self.target, place);
    }

    fn is_see_through(&self) -> bool {
        self.bridge.ui.global::<DirectVideo>().get_shown()
    }
}

#[test]
fn the_window_stays_closed_until_the_player_has_a_surface() {
    let rig = rig("direct_waits");
    show_latest_frame(&rig.bridge.ctx, &rig.bridge.ui);
    assert!(!rig.is_see_through());
    assert_eq!(rig.target.reason(), None, "it is still being made");
}

#[test]
fn leaving_the_player_takes_the_surface_away_once() {
    let rig = rig("direct_leave");
    rig.show(WINDOW);
    assert!(rig.is_see_through());
    show_latest_frame(&rig.bridge.ctx, &rig.bridge.ui);
    assert_eq!(rig.screen.shown.load(Ordering::SeqCst), 1, "not every tick");

    exit_player(&rig.bridge.ctx, &rig.bridge.ui, None);
    assert!(!rig.is_see_through(), "the page below is not see-through");
    hide_direct_video(&rig.bridge.ctx, &rig.bridge.ui);
    assert_eq!(rig.screen.hidden.load(Ordering::SeqCst), 1);
}

#[test]
fn smaller_pictures_are_enlarged_once_and_full_ones_shown_as_they_are() {
    let rig = rig("direct_enlarged");
    let tick = || show_latest_frame(&rig.bridge.ctx, &rig.bridge.ui);
    let told = || rig.screen.enlarged.lock().expect("enlarged").clone();
    rig.show(WINDOW);
    tick();
    assert!(told().is_empty(), "full pictures need nothing");
    rig.target.is_smaller.store(true, Ordering::SeqCst);
    tick();
    tick();
    assert_eq!(told(), [1.5]);
    // The surface of the next video starts as it is drawn, whatever the last one was.
    rig.show(WINDOW);
    tick();
    assert_eq!(told(), [1.5, 1.5]);
    rig.target.is_smaller.store(false, Ordering::SeqCst);
    tick();
    assert_eq!(told(), [1.5, 1.5, 1.0]);
}

#[test]
fn a_surface_the_system_refuses_moves_the_player_to_another_way() {
    let rig = rig("direct_refused");
    rig.screen.refuses.store(true, Ordering::SeqCst);
    rig.show(WINDOW);
    assert!(!rig.is_see_through());
    assert!(rig.target.reason().is_some());
}

#[test]
fn a_window_without_a_handle_moves_the_player_to_another_way() {
    let rig = rig("direct_no_window");
    rig.show(None);
    assert!(!rig.is_see_through());
    assert!(rig.target.reason().is_some());
}

#[test]
fn a_surface_given_up_while_shown_closes_the_window_again() {
    let rig = rig("direct_given_up");
    rig.show(WINDOW);
    rig.target.give_up("mpv lost its output");
    show_latest_frame(&rig.bridge.ctx, &rig.bridge.ui);
    assert!(!rig.is_see_through());
    assert_eq!(rig.screen.hidden.load(Ordering::SeqCst), 1);
}

#[test]
fn direct_video_is_offered_only_when_the_window_lets_it_through() {
    let rig = rig("direct_offer");
    let offered = || rig.bridge.ctx.services.direct_video.load(Ordering::SeqCst);
    enable_direct_video(&rig.bridge.ctx);
    assert!(offered());
    rig.screen.refuses.store(true, Ordering::SeqCst);
    enable_direct_video(&rig.bridge.ctx);
    assert!(!offered());
}

#[test]
fn direct_video_that_was_given_up_stays_off_when_the_window_starts_drawing_anew() {
    let rig = rig("direct_stays_off");
    enable_direct_video(&rig.bridge.ctx);
    let switch = Arc::clone(&rig.bridge.ctx.services.direct_video);
    // The player turns the switch off on a thread of its own when its surface never comes, while
    // the window may be starting to draw anew.
    let player = std::thread::spawn({
        let switch = Arc::clone(&switch);
        move || switch.store(false, Ordering::SeqCst)
    });
    while !player.is_finished() {
        enable_direct_video(&rig.bridge.ctx);
    }
    player.join().expect("player");
    for _ in 0..1_000 {
        enable_direct_video(&rig.bridge.ctx);
        assert!(!switch.load(Ordering::SeqCst), "until the app starts again");
    }
}

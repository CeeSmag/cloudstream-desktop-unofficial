//! The shared surface path on a real (headless) window: off screen means nothing held and stale
//! loads, stored pictures shown at once, delivered pictures filed only while their surface holds
//! them, including while other threads keep delivering.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use asset_residency::WindowBounds;
use slint::{Rgb8Pixel, SharedPixelBuffer};

use super::*;
use crate::bridge::asset_store::{seed_pooled, tile_key, AssetKey};
use crate::bridge::test_bridge::TestBridge;
use crate::bridge::view_surface::ApplyPicture;
use crate::ui_events::PosterKind;

const LIBRARY: AssetHolder = AssetHolder::Posters(PosterKind::Library);
const SEARCH: AssetHolder = AssetHolder::Posters(PosterKind::Search);

fn pixels() -> StoredPixels {
    StoredPixels::Rgb8(SharedPixelBuffer::<Rgb8Pixel>::clone_from_slice(
        &[10, 20, 30],
        1,
        1,
    ))
}

fn address(index: usize) -> String {
    format!("https://img.test/{index}.jpg")
}

type Shown = Arc<Mutex<Vec<String>>>;

/// A surface whose answers the test sets; it records what it was shown.
struct FakeSurface {
    on_screen: bool,
    keep: Vec<usize>,
    missing: Vec<usize>,
    shown: Shown,
}

impl FakeSurface {
    fn new(on_screen: bool, keep: Vec<usize>, missing: Vec<usize>) -> Self {
        Self {
            on_screen,
            keep,
            missing,
            shown: Shown::default(),
        }
    }
}

impl ViewSurface for FakeSurface {
    fn holder(&self) -> AssetHolder {
        LIBRARY
    }

    fn window(&self, _ctx: &BridgeContext, _ui: &CloudStream) -> Option<WindowBounds> {
        self.on_screen.then_some(WindowBounds {
            hydrate_start: 0,
            hydrate_end: 10,
            keep_start: 0,
            keep_end: 10,
        })
    }

    fn clear_outside(&self, _ui: &CloudStream, _bounds: WindowBounds) {}

    fn clear_all(&self, _ctx: &BridgeContext, _ui: &CloudStream) {
        self.shown.lock().expect("shown").clear();
    }

    fn wanted(&self, _ctx: &BridgeContext, _ui: &CloudStream, _bounds: WindowBounds) -> Wanted {
        Wanted {
            keep: self
                .keep
                .iter()
                .map(|index| tile_key(&address(*index)))
                .collect(),
            missing: self
                .missing
                .iter()
                .map(|index| wanted(*index, &self.shown))
                .collect(),
        }
    }
}

fn wanted(index: usize, shown: &Shown) -> WantedPicture {
    let shown = Arc::clone(shown);
    let url = address(index);
    WantedPicture {
        preview: None,
        key: tile_key(&url),
        position: index,
        headers: Vec::new(),
        apply: Box::new(move |_, _| shown.lock().expect("shown").push(url)),
    }
}

fn ready(holder: AssetHolder, key: AssetKey, apply: ApplyPicture) -> ReadyPicture {
    ReadyPicture {
        holder,
        key,
        pixels: pixels(),
        apply,
    }
}

#[test]
fn an_off_screen_surface_holds_nothing_and_its_loads_go_stale() {
    let bridge = TestBridge::new("surface_off_screen");
    let ctx = &bridge.ctx;
    reconcile_surface(ctx, &FakeSurface::new(true, vec![1, 2], Vec::new()));
    let guard = ctx
        .session
        .borrow_mut()
        .surface_scopes
        .guard(LIBRARY, &ctx.services.artwork);
    assert!(ctx
        .images
        .with(|store| store.is_held_by(&LIBRARY, &tile_key(&address(1)))));

    reconcile_surface(ctx, &FakeSurface::new(false, vec![1, 2], Vec::new()));

    assert!(!ctx
        .images
        .with(|store| store.is_held(&tile_key(&address(1)))));
    assert!(!guard.is_current(), "answers still loading are dropped");
}

#[test]
fn stored_pictures_are_shown_at_once_and_stay_held() {
    let bridge = TestBridge::new("surface_stored_hit");
    let ctx = &bridge.ctx;
    seed_pooled(&ctx.images, tile_key(&address(3)), pixels());
    let surface = FakeSurface::new(true, vec![3], vec![3]);

    reconcile_surface(ctx, &surface);

    assert_eq!(*surface.shown.lock().expect("shown"), [address(3)]);
    assert!(ctx
        .images
        .with(|store| store.is_held_by(&LIBRARY, &tile_key(&address(3)))));
}

#[test]
fn a_delivered_picture_is_filed_and_shown_only_while_its_surface_holds_it() {
    let bridge = TestBridge::new("surface_delivery");
    let ctx = &bridge.ctx;
    let shown = Shown::default();
    ctx.images
        .with(|store| store.reconcile(LIBRARY, [tile_key(&address(1))]));
    ctx.images
        .with(|store| store.reconcile(SEARCH, [tile_key(&address(2))]));
    for index in [1, 2, 3] {
        let picture = wanted(index, &shown);
        let _ = ctx
            .picture_batch
            .push(ready(LIBRARY, picture.key, picture.apply));
    }

    drain_ready_pictures(&bridge.ui, &ctx.images, &ctx.picture_batch);

    assert_eq!(*shown.lock().expect("shown"), [address(1)]);
    assert!(ctx
        .images
        .with(|store| store.get(&tile_key(&address(1))).is_some()));
    assert!(ctx
        .images
        .with(|store| store.get(&tile_key(&address(2))).is_none()));
    assert!(ctx
        .images
        .with(|store| store.get(&tile_key(&address(3))).is_none()));
}

/// Pictures for keys 0..10 arrive from four threads, all claiming the Library, while the UI thread
/// keeps changing what the Library holds (Search always holds 5..10) and drains. Every picture
/// shown must be held by the Library at that moment; at the end nothing stays held by it.
#[test]
fn deliveries_racing_holder_changes_only_show_what_the_surface_holds() {
    let bridge = TestBridge::new("surface_delivery_race");
    let ctx = &bridge.ctx;
    let violations = Arc::new(Mutex::new(0_usize));
    let shown = Arc::new(Mutex::new(0_usize));
    let finished = Arc::new(AtomicUsize::new(0));
    let start = Arc::new(Barrier::new(5));
    ctx.images
        .with(|store| store.reconcile(SEARCH, (5..10).map(|i| tile_key(&address(i)))));
    let producers: Vec<_> = (0..4)
        .map(|thread_index| {
            let batch = ctx.picture_batch.clone();
            let images = ctx.images.clone();
            let violations = Arc::clone(&violations);
            let shown = Arc::clone(&shown);
            let (finished, start) = (Arc::clone(&finished), Arc::clone(&start));
            thread::spawn(move || {
                start.wait();
                for round in 0..300_usize {
                    let key = tile_key(&address((round + thread_index) % 10));
                    let checked = key.clone();
                    let (images, violations, shown) =
                        (images.clone(), Arc::clone(&violations), Arc::clone(&shown));
                    let apply: ApplyPicture = Box::new(move |_, _| {
                        if !images.with(|store| store.is_held_by(&LIBRARY, &checked)) {
                            *violations.lock().expect("violations") += 1;
                        }
                        *shown.lock().expect("shown") += 1;
                    });
                    let _ = batch.push(ready(LIBRARY, key, apply));
                }
                finished.fetch_add(1, Ordering::Release);
            })
        })
        .collect();
    start.wait();
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut round = 0_usize;
    // Keeps changing holders and draining until every producer is done (and at least 400 times).
    while finished.load(Ordering::Acquire) < 4 || round < 400 {
        assert!(Instant::now() < deadline, "producers did not finish");
        round += 1;
        let first = round % 10;
        let held: Vec<_> = (first..(first + 4).min(10))
            .map(|i| tile_key(&address(i)))
            .collect();
        ctx.images.with(|store| store.reconcile(LIBRARY, held));
        drain_ready_pictures(&bridge.ui, &ctx.images, &ctx.picture_batch);
    }
    for producer in producers {
        producer.join().expect("producer");
    }
    ctx.images.with(|store| store.release_holder(&LIBRARY));
    drain_ready_pictures(&bridge.ui, &ctx.images, &ctx.picture_batch);

    assert_eq!(*violations.lock().expect("violations"), 0);
    assert!(
        *shown.lock().expect("shown") > 0,
        "some deliveries were held and shown"
    );
    for index in 0..5 {
        assert!(!ctx
            .images
            .with(|store| store.is_held(&tile_key(&address(index)))));
    }
}

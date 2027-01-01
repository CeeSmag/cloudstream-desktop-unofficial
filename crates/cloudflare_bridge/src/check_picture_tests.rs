use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread;

use super::*;

fn header(page: u64, size: (u32, u32), part: (u32, u32, u32, u32)) -> PictureHeader {
    let (left, top, width, height) = part;
    let part = PicturePart {
        left,
        top,
        width,
        height,
    };
    PictureHeader::new(page, size, part).expect("fits")
}

fn whole(page: u64, size: (u32, u32)) -> PictureHeader {
    header(page, size, (0, 0, size.0, size.1))
}

fn filled(header: &PictureHeader, value: u8) -> Vec<u8> {
    vec![value; header.part_bytes()]
}

fn shown(picture: &CheckPicture) -> Option<PagePicture> {
    picture.newer_than(u64::MAX)?.picture
}

#[test]
fn a_changed_part_lands_in_its_place() {
    let picture = CheckPicture::default();
    let source = picture.new_source();
    let first = whole(1, (4, 3));
    source.show(&first, filled(&first, 0));
    let part = header(1, (4, 3), (1, 1, 2, 2));
    source.show(&part, (1..=12).collect());
    let rgb = shown(&picture).expect("a picture").rgb;
    let rows: Vec<&[u8]> = rgb.chunks(12).collect();
    assert_eq!(rows[0], [0; 12]);
    assert_eq!(rows[1], [0, 0, 0, 1, 2, 3, 4, 5, 6, 0, 0, 0]);
    assert_eq!(rows[2], [0, 0, 0, 7, 8, 9, 10, 11, 12, 0, 0, 0]);
}

#[test]
fn a_patch_leaves_the_pixels_alone_that_the_ui_still_draws() {
    let picture = CheckPicture::default();
    let source = picture.new_source();
    let first = whole(1, (2, 1));
    source.show(&first, filled(&first, 5));
    let drawn = shown(&picture).expect("a picture");
    source.show(&header(1, (2, 1), (1, 0, 1, 1)), vec![9; 3]);
    assert_eq!(*drawn.rgb, [5; 6]);
    assert_eq!(*shown(&picture).expect("a picture").rgb, [5, 5, 5, 9, 9, 9]);
}

#[test]
fn a_part_without_its_whole_picture_is_left_out() {
    let picture = CheckPicture::default();
    let source = picture.new_source();
    let part = header(1, (2, 2), (0, 0, 1, 1));
    source.show(&part, filled(&part, 1));
    assert_eq!(shown(&picture), None);
    let first = whole(1, (2, 2));
    source.show(&first, filled(&first, 1));
    for other in [
        header(2, (2, 2), (0, 0, 1, 1)),
        header(1, (2, 3), (0, 0, 1, 1)),
    ] {
        source.show(&other, filled(&other, 7));
    }
    source.show(&first, vec![7; 3]);
    assert_eq!(*shown(&picture).expect("a picture").rgb, [1; 12]);
}

#[test]
fn the_ui_hears_of_each_change_once() {
    let wake: Arc<OnceLock<WakeUi>> = Arc::default();
    let wakes = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&wakes);
    let _set = wake.set(Box::new(move || {
        counted.fetch_add(1, Ordering::SeqCst);
    }));
    let picture = CheckPicture::waking(wake);
    assert_eq!(picture.newer_than(0), None);
    let source = picture.new_source();
    assert_eq!(picture.newer_than(0), None, "there was none before either");
    let first = whole(1, (1, 1));
    source.show(&first, filled(&first, 1));
    let news = picture.newer_than(0).expect("news");
    assert!(news.picture.is_some());
    assert_eq!(picture.newer_than(news.serial), None);
    drop(source);
    let news = picture.newer_than(news.serial).expect("it went");
    assert_eq!(news.picture, None);
    assert_eq!(wakes.load(Ordering::SeqCst), 2);
}

#[test]
fn the_last_words_of_an_older_helper_do_not_count() {
    let picture = CheckPicture::default();
    let old = picture.new_source();
    let new = picture.new_source();
    let first = whole(1, (1, 1));
    new.show(&first, filled(&first, 1));
    old.show(&first, filled(&first, 2));
    drop(old);
    assert_eq!(*shown(&picture).expect("a picture").rgb, [1; 3]);
}

/// Every picture is of one shade, and so is every patch over the whole width. The UI must never see a
/// picture with two sizes, a page with another page's pixels, or a patch half done.
#[test]
fn race_the_ui_only_ever_sees_whole_pictures() {
    const SIZE: (u32, u32) = (64, 32);
    const ROUNDS: u64 = 2_000;
    let picture = CheckPicture::default();
    let source = picture.new_source();
    let is_over = AtomicBool::new(false);
    thread::scope(|scope| {
        for _ in 0..3 {
            scope.spawn(|| {
                let mut serial = 0;
                while !is_over.load(Ordering::SeqCst) {
                    let Some(news) = picture.newer_than(serial) else {
                        thread::yield_now();
                        continue;
                    };
                    assert!(news.serial > serial, "never back to an older one");
                    serial = news.serial;
                    let Some(seen) = news.picture else { continue };
                    let base = u8::try_from(seen.page % 100).expect("small");
                    let (top, bottom) = seen.rgb.split_at(seen.rgb.len() / 2);
                    assert!(bottom.iter().all(|byte| *byte == base));
                    let shade = top[0];
                    assert!(shade == base || shade == base + 100);
                    assert!(top.iter().all(|byte| *byte == shade), "a patch half done");
                }
            });
        }
        for page in 1..=ROUNDS {
            let base = u8::try_from(page % 100).expect("small");
            let first = whole(page, SIZE);
            source.show(&first, filled(&first, base));
            let part = header(page, SIZE, (0, 0, SIZE.0, SIZE.1 / 2));
            source.show(&part, filled(&part, base + 100));
            if page % 7 == 0 {
                source.take_away();
            }
        }
        is_over.store(true, Ordering::SeqCst);
    });
}

/// Helpers come and go: when all is quiet, the newest one's picture is there, whatever the older ones
/// did last.
#[test]
fn race_an_ending_helper_never_takes_the_next_one_s_picture_away() {
    for round in 0..500_u32 {
        let picture = CheckPicture::default();
        let old = picture.new_source();
        let first = whole(1, (1, 1));
        old.show(&first, filled(&first, 1));
        let _new = thread::scope(|scope| {
            scope.spawn(move || {
                old.show(&whole(1, (1, 1)), vec![1; 3]);
                drop(old);
            });
            let new = picture.new_source();
            let second = whole(1, (1, 1));
            new.show(&second, filled(&second, 2));
            new
        });
        let rgb = shown(&picture).expect("the new picture").rgb;
        assert_eq!(*rgb, [2; 3], "round {round}");
    }
}

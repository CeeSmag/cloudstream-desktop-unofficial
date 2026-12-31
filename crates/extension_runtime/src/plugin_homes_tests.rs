use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use super::*;
use crate::plugin_data_move::tests::{FakeDisk, FakeSides};

const PLUGIN: &str = "SampleCine.cs3";

/// The notes of one test, in a folder that is removed afterwards.
struct Notes(PathBuf);

impl Notes {
    fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("cs_homes_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        Self(folder)
    }

    /// One window of the app.
    fn window(&self, disk: &Arc<FakeDisk>, wait_ms: u64) -> PluginHomes {
        PluginHomes::new(self.0.clone(), Box::new(FakeSides(Arc::clone(disk))))
            .waiting(Duration::from_millis(wait_ms))
    }
}

impl Drop for Notes {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn an_untrusted_plugin_starts_without_anything_being_moved() {
    let notes = Notes::new("plain");
    let disk = FakeDisk::new(&[("SampleCine_login", "token")], &[]);
    let homes = notes.window(&disk, 0);
    let _lease = homes
        .settle(Path::new(PLUGIN), Side::Untrusted)
        .expect("starts");
    assert_eq!(disk.steps_done(), 0);
    assert!(!notes.0.join("SampleCine.json").exists());
}

/// How it is for a plugin that was trusted before there were two folders.
#[test]
fn the_first_start_of_a_trusted_plugin_brings_its_data_along() {
    let notes = Notes::new("first");
    let disk = FakeDisk::new(&[("SampleCine_login", "token")], &[]);
    let homes = notes.window(&disk, 0);
    for _start in 0..2 {
        let lease = homes
            .settle(Path::new(PLUGIN), Side::Trusted)
            .expect("starts");
        assert_eq!(disk.stored(Side::Trusted)["SampleCine_login"], "token");
        assert!(disk.stored(Side::Untrusted).is_empty());
        drop(lease);
    }
}

#[test]
fn data_do_not_move_while_a_process_uses_them() {
    let notes = Notes::new("in_use");
    let disk = FakeDisk::new(&[("SampleCine_login", "token")], &[]);
    let (one, other) = (notes.window(&disk, 0), notes.window(&disk, 0));
    let lease = one
        .settle(Path::new(PLUGIN), Side::Untrusted)
        .expect("starts");
    let second = other
        .settle(Path::new(PLUGIN), Side::Untrusted)
        .expect("the same plugin with the same rights");
    drop(second);
    let refused = other
        .settle(Path::new(PLUGIN), Side::Trusted)
        .expect_err("the first window still runs it");
    assert!(refused.to_string().contains("another CloudStream window"));
    assert_eq!(disk.stored(Side::Untrusted)["SampleCine_login"], "token");
    lease.release();
    other
        .settle(Path::new(PLUGIN), Side::Trusted)
        .expect("free now");
    assert_eq!(disk.stored(Side::Trusted)["SampleCine_login"], "token");
}

#[test]
fn a_note_that_cannot_be_read_says_what_a_missing_one_does() {
    let notes = Notes::new("broken");
    std::fs::create_dir_all(&notes.0).expect("folder");
    let note = HomeNote::new(notes.0.join("SampleCine.json"));
    let unmoved = note.read();
    assert_eq!(unmoved.side, Side::Untrusted);
    std::fs::write(notes.0.join("SampleCine.json"), "{\"side\":").expect("half a note");
    assert_eq!(note.read(), unmoved);
    let moved = Home {
        side: Side::Trusted,
        leftovers: true,
    };
    note.write(moved).expect("written over");
    assert_eq!(note.read(), moved);
}

#[test]
fn a_plugin_that_is_removed_leaves_no_second_copy() {
    let notes = Notes::new("removed");
    let disk = FakeDisk::new(
        &[("SampleCine_login", "old")],
        &[("SampleCine_login", "new")],
    );
    let homes = notes.window(&disk, 0);
    let home = Home {
        side: Side::Trusted,
        leftovers: true,
    };
    std::fs::create_dir_all(&notes.0).expect("folder");
    homes.note(Path::new(PLUGIN)).write(home).expect("note");
    homes.tidy(Path::new(PLUGIN));
    assert!(disk.stored(Side::Untrusted).is_empty());
    assert_eq!(disk.stored(Side::Trusted)["SampleCine_login"], "new");
    let steps = disk.steps_done();
    homes.tidy(Path::new(PLUGIN));
    assert_eq!(disk.steps_done(), steps, "nothing more to do");
}

/// Race test: several windows start the same plugin again and again, some as trusted and some not. Each
/// counts one up while it runs. No count is lost, and nobody ever finds the data missing.
#[test]
fn windows_that_disagree_about_the_trust_lose_nothing() {
    const WINDOWS: usize = 6;
    const STARTS: usize = 25;
    let notes = Notes::new("race");
    let disk = FakeDisk::new(&[("SampleCine_count", "0")], &[]);
    let running = [AtomicUsize::new(0), AtomicUsize::new(0)];
    thread::scope(|all| {
        for window in 0..WINDOWS {
            let (homes, disk, running) = (notes.window(&disk, 60_000), &disk, &running);
            all.spawn(move || {
                let side = Side::of(window % 2 == 0);
                for _ in 0..STARTS {
                    let lease = homes.settle(Path::new(PLUGIN), side).expect("starts");
                    running[usize::from(side == Side::Trusted)].fetch_add(1, Ordering::SeqCst);
                    let others = &running[usize::from(side != Side::Trusted)];
                    assert_eq!(others.load(Ordering::SeqCst), 0, "both kinds at once");
                    // Longer than a move takes, and written at the end: data moved away meanwhile are missed.
                    thread::sleep(Duration::from_millis(8));
                    disk.with(side, |stored| {
                        let count = stored.get_mut("SampleCine_count").expect("the data");
                        *count = (count.parse::<usize>().expect("number") + 1).to_string();
                    });
                    assert_eq!(others.load(Ordering::SeqCst), 0, "both kinds at once");
                    running[usize::from(side == Side::Trusted)].fetch_sub(1, Ordering::SeqCst);
                    lease.release();
                }
            });
        }
    });
    let counts: Vec<String> = [Side::Untrusted, Side::Trusted]
        .into_iter()
        .filter_map(|side| disk.stored(side).get("SampleCine_count").cloned())
        .collect();
    assert_eq!(counts, [(WINDOWS * STARTS).to_string()]);
}

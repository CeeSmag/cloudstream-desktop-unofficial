//! Tests of the kept graphics programs, race tests included.

use std::time::Instant;

use super::*;

/// A folder of the test's own, removed at its end.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("cs_programs_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        Self(path)
    }

    fn file(&self) -> PathBuf {
        self.0.join("window_programs.bin")
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn cache(file: PathBuf) -> Arc<ProgramCache> {
    let mut cache = ProgramCache::open(file);
    cache.write_after = Duration::from_millis(1);
    Arc::new(cache)
}

/// Waits until the writer has nothing left to do.
fn settle(cache: &ProgramCache) {
    let begun = Instant::now();
    while cache.lock().is_writing {
        assert!(begun.elapsed() < Duration::from_secs(20), "still writing");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn what_was_made_in_one_run_is_there_in_the_next() {
    let folder = Folder::new("next_run");
    let first = cache(folder.file());
    assert!(first.find(b"fill").is_none());
    first.keep(b"fill", b"program one");
    first.keep(b"image", b"");
    settle(&first);
    let second = cache(folder.file());
    assert_eq!(second.find(b"fill").as_deref(), Some(&b"program one"[..]));
    assert_eq!(second.find(b"image").as_deref(), Some(&b""[..]));
    assert!(second.find(b"other").is_none());
}

#[test]
fn programs_nobody_asks_for_any_more_leave_the_file() {
    let folder = Folder::new("unused");
    let old = cache(folder.file());
    old.keep(b"old driver", b"1");
    old.keep(b"both", b"2");
    settle(&old);
    let new = cache(folder.file());
    assert!(new.find(b"both").is_some());
    new.keep(b"new driver", b"3");
    settle(&new);
    let after = cache(folder.file());
    let has = |key: &[u8]| after.find(key).is_some();
    assert_eq!(
        (has(b"both"), has(b"new driver"), has(b"old driver")),
        (true, true, false)
    );
}

#[test]
fn a_damaged_file_is_ignored() {
    let folder = Folder::new("damaged");
    let first = cache(folder.file());
    first.keep(b"fill", b"program one");
    settle(&first);
    let good = std::fs::read(folder.file()).expect("written");
    let changed_at = |at: usize| {
        let mut file = good.clone();
        file[at] ^= 1;
        file
    };
    let mut damaged: Vec<Vec<u8>> = (0..good.len()).map(changed_at).collect();
    damaged.extend((0..good.len()).map(|end| good[..end].to_vec()));
    for file in damaged {
        assert!(decode(&file).is_none(), "{file:?}");
    }
    std::fs::write(folder.file(), &good[..good.len() - 1]).expect("damage");
    let next = cache(folder.file());
    assert!(next.find(b"fill").is_none());
    next.keep(b"fill", b"program two");
    settle(&next);
    let healed = cache(folder.file()).find(b"fill");
    assert_eq!(healed.as_deref(), Some(&b"program two"[..]));
}

#[test]
fn lengths_that_reach_past_the_end_are_refused() {
    for length in [u64::MAX, 9, 1 << 40] {
        let rest = [&length.to_le_bytes()[..], b"short"].concat();
        let file = [&MAGIC[..], &checksum(&rest).to_le_bytes(), &rest].concat();
        assert!(decode(&file).is_none(), "{length}");
    }
}

#[test]
fn the_cache_does_not_grow_without_end() {
    let folder = Folder::new("full");
    let cache = cache(folder.file());
    cache.keep(b"large", &vec![0; MAX_BYTES - 100]);
    cache.keep(b"one more", &[0; 200]);
    assert!(cache.find(b"large").is_some() && cache.find(b"one more").is_none());
    settle(&cache);
}

/// Race test, step by step: a program made while the file is being written is not forgotten.
#[test]
fn a_program_made_during_a_write_is_written_too() {
    let folder = Folder::new("during");
    let cache = cache(folder.file());
    cache.lock().is_writing = true; // this test is the writer
    cache.keep(b"first", b"1");
    let written = cache.take_changes().expect("the first program");
    cache.keep(b"second", b"2"); // after the snapshot, before the write is done
    write(&folder.file(), &written).expect("write");
    let written = cache.take_changes().expect("the second program");
    assert_eq!(written.len(), 2);
    assert!(cache.take_changes().is_none() && !cache.lock().is_writing);
}

/// Race test: ANGLE makes programs on several threads. Whatever the timing, the file ends up with
/// every one of them, and there is never more than one writer.
#[test]
fn no_program_is_lost_between_threads() {
    let folder = Folder::new("threads");
    let cache = cache(folder.file());
    std::thread::scope(|scope| {
        for thread in 0..6_u8 {
            let cache = &cache;
            scope.spawn(move || {
                for number in 0..60_u8 {
                    cache.keep(&[thread, number], &[number; 32]);
                    assert!(cache.find(&[thread, number]).is_some());
                    if number % 8 == 0 {
                        std::thread::sleep(Duration::from_millis(2));
                    }
                }
            });
        }
    });
    settle(&cache);
    let kept = read(&folder.file()).expect("a whole file");
    assert_eq!(kept.len(), 6 * 60);
    let left = std::fs::read_dir(&folder.0).expect("folder").count();
    assert_eq!(left, 1, "no unfinished file stays behind");
}

/// Race test: a program arrives around the moment the writer finds nothing left to do and stops.
/// Either that writer takes it or a new one starts; it never stays behind unwritten.
#[test]
fn a_program_made_as_the_writer_stops_is_written_too() {
    let folder = Folder::new("stopping");
    let mut cache = ProgramCache::open(folder.file());
    cache.write_after = Duration::ZERO;
    let cache = Arc::new(cache);
    for round in 0..250_u32 {
        cache.keep(b"first", &round.to_le_bytes());
        // From "still writing" to "long gone", in small steps.
        let begun = Instant::now();
        while begun.elapsed() < Duration::from_micros(u64::from(round) * 12) {
            std::hint::spin_loop();
        }
        cache.keep(b"second", &round.to_le_bytes());
        settle(&cache);
        let kept: HashMap<_, _> = read(&folder.file()).expect("whole").into_iter().collect();
        let second = kept.get(&b"second"[..]).map(|program| program.to_vec());
        assert_eq!(second, Some(round.to_le_bytes().to_vec()), "{round}");
    }
}

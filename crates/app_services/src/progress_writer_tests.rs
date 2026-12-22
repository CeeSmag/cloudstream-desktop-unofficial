use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Instant;

use super::*;

const SOON: Duration = Duration::from_millis(50);

/// Lets the disk move on when the test ends, also by a failed check: closing the writer waits for
/// the disk, so a test that fails would otherwise hang instead.
struct Stuck<'a>(&'a FakeDisk);

impl Drop for Stuck<'_> {
    fn drop(&mut self) {
        self.0.move_on();
    }
}

/// A disk that can be made to wait, and remembers what it was given.
#[derive(Default)]
struct FakeDisk {
    written: Mutex<Vec<(String, i64)>>,
    is_stuck: Mutex<bool>,
    moved_on: Condvar,
    is_refusing: AtomicBool,
}

impl FakeDisk {
    fn stick(&self) -> Stuck<'_> {
        *self.is_stuck.lock().expect("lock") = true;
        Stuck(self)
    }

    fn move_on(&self) {
        *self.is_stuck.lock().expect("lock") = false;
        self.moved_on.notify_all();
    }

    fn written(&self) -> Vec<(String, i64)> {
        self.written.lock().expect("lock").clone()
    }
}

impl ProgressSink for Arc<FakeDisk> {
    fn write(&self, update: &ProgressUpdate) -> Result<(), ServiceError> {
        let stuck = self.is_stuck.lock().expect("lock");
        drop(
            self.moved_on
                .wait_while(stuck, |stuck| *stuck)
                .expect("lock"),
        );
        if self.is_refusing.load(Ordering::SeqCst) {
            return Err(ServiceError::NotFound("disk".into()));
        }
        self.written.lock().expect("lock").push((
            update.progress.media_key.clone(),
            update.progress.position_ms,
        ));
        Ok(())
    }
}

fn writer() -> (ProgressWriter, Arc<FakeDisk>) {
    let disk = Arc::new(FakeDisk::default());
    (ProgressWriter::start(Box::new(Arc::clone(&disk))), disk)
}

fn update(episode: &str, position_ms: i64) -> ProgressUpdate {
    ProgressUpdate {
        progress: WatchProgress {
            provider: "P".into(),
            media_key: episode.into(),
            position_ms,
            ..WatchProgress::default()
        },
        resume: ResumeChange::Nothing,
    }
}

fn entry(episode: &str, position_ms: i64) -> (String, i64) {
    (episode.to_owned(), position_ms)
}

/// Waits until the disk is busy with the first update, so the next ones have to queue.
fn wait_until_writing(writer: &ProgressWriter) {
    let end = Instant::now() + Duration::from_secs(2);
    while !writer.shared.lock().is_writing {
        assert!(Instant::now() < end, "the writing thread never started");
        thread::yield_now();
    }
}

#[test]
fn handing_in_an_update_never_waits_for_a_stuck_disk() {
    let (writer, disk) = writer();
    let _stuck = disk.stick();
    let begun = Instant::now();
    for position in 0..100 {
        writer.submit(update("ep1", position));
    }
    assert!(begun.elapsed() < Duration::from_secs(1));
    disk.move_on();
    writer.flush();
    assert_eq!(disk.written().last(), Some(&entry("ep1", 99)));
}

#[test]
fn updates_that_wait_are_written_in_order_with_only_the_newest_of_each_episode() {
    let (writer, disk) = writer();
    let _stuck = disk.stick();
    writer.submit(update("ep1", 1));
    wait_until_writing(&writer);
    writer.submit(update("ep1", 2));
    writer.submit(update("ep2", 3));
    writer.submit(update("ep3", 4));
    writer.submit(update("ep2", 5));
    disk.move_on();
    writer.flush();
    assert_eq!(
        disk.written(),
        [
            entry("ep1", 1),
            entry("ep1", 2),
            entry("ep3", 4),
            entry("ep2", 5)
        ]
    );
}

#[test]
fn flush_returns_only_once_the_update_being_written_is_on_the_disk() {
    let (writer, disk) = writer();
    let _stuck = disk.stick();
    writer.submit(update("ep1", 7));
    wait_until_writing(&writer);
    let (done, flushed) = mpsc::channel();
    thread::scope(|scope| {
        scope.spawn(|| {
            writer.flush();
            done.send(disk.written()).expect("send");
        });
        assert!(
            flushed.recv_timeout(SOON).is_err(),
            "the queue is empty but the write is still under way"
        );
        disk.move_on();
        let written = flushed.recv_timeout(Duration::from_secs(2)).expect("done");
        assert_eq!(written, [entry("ep1", 7)]);
    });
}

#[test]
fn closing_writes_what_is_still_waiting() {
    let (writer, disk) = writer();
    let _stuck = disk.stick();
    writer.submit(update("ep1", 1));
    writer.submit(update("ep2", 2));
    let later = Arc::clone(&disk);
    let release = thread::spawn(move || {
        thread::sleep(SOON);
        later.move_on();
    });
    drop(writer);
    assert_eq!(disk.written(), [entry("ep1", 1), entry("ep2", 2)]);
    release.join().expect("joined");
}

#[test]
fn a_refused_write_is_logged_and_the_next_one_still_happens() {
    let (writer, disk) = writer();
    disk.is_refusing.store(true, Ordering::SeqCst);
    writer.submit(update("ep1", 1));
    writer.flush();
    disk.is_refusing.store(false, Ordering::SeqCst);
    writer.submit(update("ep1", 2));
    writer.flush();
    assert_eq!(disk.written(), [entry("ep1", 2)]);
}

#[test]
fn the_waiting_line_has_an_end_and_keeps_the_newest() {
    let mut queue = Queue::default();
    for episode in 0..=MAX_WAITING {
        queue.add(update(&format!("ep{episode}"), 1));
    }
    assert_eq!(queue.waiting.len(), MAX_WAITING);
    assert_eq!(queue.waiting.front(), Some(&update("ep1", 1)));
    assert_eq!(
        queue.waiting.back(),
        Some(&update(&format!("ep{MAX_WAITING}"), 1))
    );
}

#[test]
fn without_a_thread_the_caller_writes() {
    let disk = Arc::new(FakeDisk::default());
    let writer = ProgressWriter {
        shared: Arc::new(Shared {
            sink: Box::new(Arc::clone(&disk)),
            queue: Mutex::default(),
            changed: Condvar::new(),
        }),
        worker: None,
    };
    writer.submit(update("ep1", 9));
    assert_eq!(disk.written(), [entry("ep1", 9)]);
    writer.flush();
}

/// Race test: saves from several threads against flushes. After its own flush a thread always
/// finds its newest position on the disk, and an episode's position never goes back.
#[test]
fn a_flush_never_misses_the_position_saved_before_it() {
    let (writer, disk) = writer();
    thread::scope(|scope| {
        for viewer in 0..4 {
            let (writer, disk) = (&writer, &disk);
            scope.spawn(move || {
                let episode = format!("ep{viewer}");
                for position in 0..500 {
                    writer.submit(update(&episode, position));
                    if position % 5 == 0 {
                        writer.flush();
                        let written = disk.written.lock().expect("lock");
                        let newest = written.iter().rev().find(|(name, _)| *name == episode);
                        assert_eq!(newest, Some(&entry(&episode, position)));
                    }
                }
            });
        }
    });
    writer.flush();
    let written = disk.written();
    for viewer in 0..4 {
        let episode = format!("ep{viewer}");
        let positions: Vec<i64> = written
            .iter()
            .filter(|(name, _)| *name == episode)
            .map(|(_, position)| *position)
            .collect();
        assert!(positions.windows(2).all(|pair| pair[0] < pair[1]));
        assert_eq!(positions.last(), Some(&499));
    }
}

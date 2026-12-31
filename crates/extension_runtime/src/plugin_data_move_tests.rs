use std::collections::BTreeMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use serde_json::json;

use super::*;

/// What a plugin has stored: settings and files, by name.
pub(crate) type Stored = BTreeMap<String, String>;

/// When the app ends: before or after what the numbered step does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Death {
    Never,
    Before(usize),
    After(usize),
}

/// Both folders of one plugin, as they are on the disk, and the steps done on them.
pub(crate) struct FakeDisk {
    sides: Mutex<[Stored; 2]>,
    steps: AtomicUsize,
    death: Mutex<Death>,
    /// Steps fail with an error instead (a full disk, a process that does not start).
    failing: Mutex<Option<&'static str>>,
}

impl FakeDisk {
    pub(crate) fn new(untrusted: &[(&str, &str)], trusted: &[(&str, &str)]) -> Arc<Self> {
        let stored = |entries: &[(&str, &str)]| {
            entries
                .iter()
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                .collect()
        };
        Arc::new(Self {
            sides: Mutex::new([stored(untrusted), stored(trusted)]),
            steps: AtomicUsize::new(0),
            death: Mutex::new(Death::Never),
            failing: Mutex::new(None),
        })
    }

    pub(crate) fn with<R>(&self, side: Side, work: impl FnOnce(&mut Stored) -> R) -> R {
        let mut sides = self.sides.lock().unwrap_or_else(PoisonError::into_inner);
        work(&mut sides[usize::from(side == Side::Trusted)])
    }

    pub(crate) fn stored(&self, side: Side) -> Stored {
        self.with(side, |stored| stored.clone())
    }

    pub(crate) fn steps_done(&self) -> usize {
        self.steps.load(Ordering::SeqCst)
    }

    fn dies(&self, death: Death) {
        *self.death.lock().expect("death") = death;
        self.steps.store(0, Ordering::SeqCst);
    }

    /// One step of a side's process: dies or fails where the test says so.
    fn step<R>(&self, name: &'static str, work: impl FnOnce() -> R) -> Result<R, GatewayError> {
        if *self.failing.lock().expect("failing") == Some(name) {
            return Err(GatewayError::Unavailable(format!("{name} failed")));
        }
        let number = self.steps.fetch_add(1, Ordering::SeqCst) + 1;
        let death = *self.death.lock().unwrap_or_else(PoisonError::into_inner);
        assert!(death != Death::Before(number), "the app ends");
        let result = work();
        assert!(death != Death::After(number), "the app ends");
        Ok(result)
    }
}

/// One side's process. A page holds one entry, and an import shows at once, as with files.
struct FakeProcess {
    disk: Arc<FakeDisk>,
    side: Side,
    next: AtomicUsize,
}

impl StoredData for FakeProcess {
    fn export(&self, first: bool, _with_unknown: bool) -> Result<DataPage, GatewayError> {
        self.disk.step("export", || {
            if first {
                self.next.store(0, Ordering::SeqCst);
            }
            let stored = self.disk.stored(self.side);
            let number = self.next.fetch_add(1, Ordering::SeqCst);
            let entry = stored.iter().nth(number);
            DataPage(json!({ "entry": entry, "done": number + 1 >= stored.len() }))
        })
    }

    fn import(&self, _first: bool, page: DataPage) -> Result<(), GatewayError> {
        self.disk.step("import", || {
            let entry: Option<(String, String)> =
                serde_json::from_value(page.0["entry"].clone()).expect("entry");
            if let Some((name, value)) = entry {
                self.disk
                    .with(self.side, |stored| stored.insert(name, value));
            }
        })
    }

    fn delete(&self) -> Result<(), GatewayError> {
        self.disk
            .step("delete", || self.disk.with(self.side, Stored::clear))
    }
}

pub(crate) struct FakeSides(pub(crate) Arc<FakeDisk>);

impl DataSides for FakeSides {
    fn open(&self, side: Side, _plugin: &Path) -> Box<dyn StoredData> {
        Box::new(FakeProcess {
            disk: Arc::clone(&self.0),
            side,
            next: AtomicUsize::new(0),
        })
    }
}

/// A plugin with something stored, and its note in a folder that is removed afterwards.
struct Moved {
    folder: PathBuf,
    disk: Arc<FakeDisk>,
}

const LOGIN: &[(&str, &str)] = &[
    ("SampleCine_login", "token"),
    ("SampleCine_url", "https://sample.test"),
    ("files/seen.json", "[1]"),
];

impl Moved {
    fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("cs_move_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).expect("folder");
        let disk = FakeDisk::new(LOGIN, &[]);
        Self { folder, disk }
    }

    fn note(&self) -> HomeNote {
        HomeNote::new(self.folder.join("SampleCine.json"))
    }

    fn bring(&self, side: Side) -> Result<(), GatewayError> {
        let sides = FakeSides(Arc::clone(&self.disk));
        bring(&self.note(), &sides, Path::new("SampleCine.cs3"), side)
    }

    /// The data the plugin would find if it ran now.
    fn counting(&self) -> Stored {
        self.disk.stored(self.note().read().side)
    }
}

impl Drop for Moved {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn settled(side: Side) -> Home {
    Home {
        side,
        leftovers: false,
    }
}

#[test]
fn what_a_plugin_stored_goes_along_and_comes_back() {
    let plugin = Moved::new("both_ways");
    let before = plugin.counting();
    plugin.bring(Side::Trusted).expect("moves");
    assert_eq!(plugin.note().read(), settled(Side::Trusted));
    assert_eq!(plugin.counting(), before);
    assert_eq!(plugin.disk.stored(Side::Untrusted), Stored::new());
    plugin.bring(Side::Untrusted).expect("moves back");
    assert_eq!(plugin.note().read(), settled(Side::Untrusted));
    assert_eq!(plugin.counting(), before);
    assert_eq!(plugin.disk.stored(Side::Trusted), Stored::new());
}

#[test]
fn a_plugin_without_anything_stored_changes_sides_too() {
    let plugin = Moved::new("nothing");
    plugin.disk.with(Side::Untrusted, Stored::clear);
    plugin.bring(Side::Trusted).expect("moves");
    assert_eq!(plugin.note().read(), settled(Side::Trusted));
}

/// The app ends at every point of the move there is. What counts is complete each time; the plugin then
/// changes something and is started again, and all of it, and nothing old, is on the side it belongs to.
#[test]
fn the_app_may_end_at_any_step_of_a_move() {
    let mut ends = 0;
    for step in 1.. {
        let before = ends;
        for death in [Death::Before(step), Death::After(step)] {
            let plugin = Moved::new("dies");
            let stored = plugin.counting();
            plugin.disk.dies(death);
            let moved = catch_unwind(AssertUnwindSafe(|| plugin.bring(Side::Trusted)));
            ends += usize::from(moved.is_err());
            plugin.disk.dies(Death::Never);
            assert_eq!(
                plugin.counting(),
                stored,
                "half a copy counts after {death:?}"
            );
            let changed = plugin.disk.with(plugin.note().read().side, |stored| {
                stored.remove("files/seen.json");
                stored.insert("SampleCine_login".into(), "new token".into());
                stored.clone()
            });
            plugin.bring(Side::Trusted).expect("the next start");
            assert_eq!(plugin.note().read(), settled(Side::Trusted), "{death:?}");
            assert_eq!(plugin.counting(), changed, "{death:?}");
            let left = plugin.disk.stored(Side::Untrusted);
            assert_eq!(left, Stored::new(), "left behind after {death:?}");
        }
        if ends == before {
            break;
        }
    }
    assert!(ends >= 12, "the move was cut short only {ends} times");
}

#[test]
fn a_copy_that_fails_leaves_the_data_where_they_are() {
    for step in ["export", "import"] {
        let plugin = Moved::new(step);
        let before = plugin.counting();
        *plugin.disk.failing.lock().expect("failing") = Some(step);
        assert!(plugin.bring(Side::Trusted).is_err(), "{step}");
        assert_eq!(plugin.note().read().side, Side::Untrusted, "{step}");
        assert_eq!(plugin.counting(), before, "{step}");
        *plugin.disk.failing.lock().expect("failing") = None;
        plugin.bring(Side::Trusted).expect("tries again");
        assert_eq!(plugin.counting(), before, "{step}");
    }
}

#[test]
fn old_data_that_cannot_be_deleted_are_deleted_by_a_later_start() {
    let plugin = Moved::new("undeleted");
    let before = plugin.counting();
    *plugin.disk.failing.lock().expect("failing") = Some("delete");
    plugin.bring(Side::Trusted).expect("the plugin runs anyway");
    assert!(plugin.note().read().leftovers);
    assert_eq!(plugin.counting(), before);
    *plugin.disk.failing.lock().expect("failing") = None;
    plugin.bring(Side::Trusted).expect("the next start");
    assert_eq!(plugin.note().read(), settled(Side::Trusted));
    assert_eq!(plugin.disk.stored(Side::Untrusted), Stored::new());
}

#[test]
fn a_page_that_does_not_say_whether_more_follows_is_not_taken_for_the_last() {
    let said = |page| DataPage(page).is_last();
    assert_eq!(said(json!({ "done": true })).ok(), Some(true));
    assert_eq!(said(json!({ "done": false })).ok(), Some(false));
    assert!(said(json!({})).is_err());
    assert!(said(json!(null)).is_err());
}

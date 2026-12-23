//! Keeps the window's compiled graphics programs between runs.
//!
//! The interface is drawn with about forty small programs, built at every start. ANGLE has to
//! translate each for Direct3D, which held the window back by a third of a second. It offers what
//! it made for keeping; this stores that in one file and hands it back at the next start.
//!
//! The file is only ever a shortcut: one that is missing, damaged or from another version is
//! ignored, and what is missing is made again.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// First bytes of the file; the digit is the version of its layout.
const MAGIC: &[u8; 8] = b"CSPROG1\n";
/// Far more than the interface needs (about 40 programs, 150 KiB).
const MAX_BYTES: usize = 8 * 1024 * 1024;
/// Programs arrive in a burst: they are written together, away from the start of the app.
const WRITE_AFTER: Duration = Duration::from_secs(2);

/// A key and the program kept under it.
type Kept = (Vec<u8>, Arc<[u8]>);

/// The programs, in memory and in their file.
pub(crate) struct ProgramCache {
    file: PathBuf,
    write_after: Duration,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    programs: HashMap<Vec<u8>, Program>,
    /// There is something the file does not have yet.
    is_changed: bool,
    is_writing: bool,
}

struct Program {
    bytes: Arc<[u8]>,
    /// Asked for or made during this run. The others belong to an older driver or app version and
    /// are left out when the file is written again, so it cannot grow for ever.
    is_used: bool,
}

impl ProgramCache {
    /// Reads `file`; starts empty when that cannot be used.
    pub(crate) fn open(file: PathBuf) -> Self {
        let kept = match read(&file) {
            Ok(kept) => kept,
            Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(error) => {
                tracing::warn!(%error, "the window's kept programs cannot be used; making them again");
                Vec::new()
            }
        };
        tracing::info!(programs = kept.len(), "graphics programs kept from before");
        let unused = |(key, bytes)| {
            let is_used = false;
            (key, Program { bytes, is_used })
        };
        Self {
            file,
            write_after: WRITE_AFTER,
            state: Mutex::new(State {
                programs: kept.into_iter().map(unused).collect(),
                ..State::default()
            }),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The program kept under `key`.
    pub(crate) fn find(&self, key: &[u8]) -> Option<Arc<[u8]>> {
        let mut state = self.lock();
        let program = state.programs.get_mut(key)?;
        program.is_used = true;
        Some(Arc::clone(&program.bytes))
    }

    /// Keeps a program that was just made, and has the file written soon.
    pub(crate) fn keep(self: &Arc<Self>, key: &[u8], bytes: &[u8]) {
        let starts_writer = {
            let mut state = self.lock();
            let held: usize = state.programs.values().map(|kept| kept.bytes.len()).sum();
            if held + key.len() + bytes.len() > MAX_BYTES {
                return;
            }
            let (bytes, is_used) = (bytes.into(), true);
            state
                .programs
                .insert(key.to_vec(), Program { bytes, is_used });
            state.is_changed = true;
            !std::mem::replace(&mut state.is_writing, true)
        };
        if starts_writer {
            self.start_writer();
        }
    }

    fn start_writer(self: &Arc<Self>) {
        let cache = Arc::clone(self);
        let writer = std::thread::Builder::new().name("window-programs".to_owned());
        if let Err(error) = writer.spawn(move || cache.write_changes()) {
            tracing::warn!(%error, "the window's programs are not kept");
            self.lock().is_writing = false;
        }
    }

    /// Writes the file until nothing new came for a while. Only one thread does this at a time.
    fn write_changes(&self) {
        loop {
            std::thread::sleep(self.write_after);
            let Some(programs) = self.take_changes() else {
                return;
            };
            match write(&self.file, &programs) {
                Ok(()) => tracing::info!(programs = programs.len(), "graphics programs kept"),
                Err(error) => tracing::warn!(%error, "the window's programs are not kept"),
            }
        }
    }

    /// What the file should hold now; `None` ends the writer, in the same step that lets the next
    /// program start another one.
    fn take_changes(&self) -> Option<Vec<Kept>> {
        let mut state = self.lock();
        if !std::mem::take(&mut state.is_changed) {
            state.is_writing = false;
            return None;
        }
        let used = state.programs.iter().filter(|(_, program)| program.is_used);
        Some(
            used.map(|(key, program)| (key.clone(), Arc::clone(&program.bytes)))
                .collect(),
        )
    }
}

fn read(file: &Path) -> io::Result<Vec<Kept>> {
    if std::fs::metadata(file)?.len() > MAX_BYTES as u64 * 2 {
        return Err(damaged());
    }
    decode(&std::fs::read(file)?).ok_or_else(damaged)
}

fn damaged() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "the file is damaged")
}

/// Puts the whole file in place at once, so that a reader never sees half of it.
fn write(file: &Path, programs: &[Kept]) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let part = file.with_extension(format!("{}.part", std::process::id()));
    let written =
        std::fs::write(&part, encode(programs)).and_then(|()| std::fs::rename(&part, file));
    if written.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    written
}

/// The layout: [`MAGIC`], a checksum of the rest, then each key and program behind their lengths.
fn encode(programs: &[Kept]) -> Vec<u8> {
    let mut rest = Vec::new();
    for (key, bytes) in programs {
        for part in [&key[..], &bytes[..]] {
            rest.extend_from_slice(&(part.len() as u64).to_le_bytes());
            rest.extend_from_slice(part);
        }
    }
    let mut file = MAGIC.to_vec();
    file.extend_from_slice(&checksum(&rest).to_le_bytes());
    file.append(&mut rest);
    file
}

fn decode(file: &[u8]) -> Option<Vec<Kept>> {
    let (expected, mut rest) = file.strip_prefix(MAGIC)?.split_first_chunk::<8>()?;
    if checksum(rest) != u64::from_le_bytes(*expected) {
        return None;
    }
    let mut programs = Vec::new();
    while !rest.is_empty() {
        let key = next_part(&mut rest)?.to_vec();
        programs.push((key, next_part(&mut rest)?.into()));
    }
    Some(programs)
}

fn next_part<'a>(rest: &mut &'a [u8]) -> Option<&'a [u8]> {
    let (length, after) = rest.split_first_chunk::<8>()?;
    let length = usize::try_from(u64::from_le_bytes(*length)).ok()?;
    let (part, after) = after.split_at_checked(length)?;
    *rest = after;
    Some(part)
}

/// 64-bit FNV-1a: tells a damaged file from a good one; it does not protect against anybody.
fn checksum(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |sum, byte| {
        (sum ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

#[cfg(test)]
#[path = "program_cache_tests.rs"]
mod tests;

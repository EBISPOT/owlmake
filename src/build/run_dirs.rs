//! The directories a run keeps for itself while it builds.
//!
//! A build leaves on disk what its steps make and nothing of its own. What it
//! works with is in directories of the run's: the ontology one command hands
//! the next and a document an import names by its IRI, under the repository's
//! build directory ([`made_work_dir`]), and the commands a step's shell finds,
//! under the system's temporary directory ([`shims_dir`]). Each is made when it
//! is first needed and removed when the run ends ([`RunDirs`]), and none is read
//! by another run, so a build reads the same files whether or not one came
//! before it. A command line a caller of the library runs outside a build is a run
//! of its own.
//!
//! A run that is killed removes nothing. A run therefore holds a lock on a file
//! in each directory it makes, which the system releases when the process ends,
//! however it ends, and every run begins by removing the directories that no
//! process holds. `om make clean` is a run like any other, so what an
//! interrupted build left goes with it.

use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};

use anyhow::Result;

/// What the name of a run's directory under a build directory starts with.
const WORK: &str = ".owlmake-work-";
/// What the name of a run's directory under the temporary directory starts with.
pub(super) const SHIMS: &str = "owlmake-shims-";
/// The file in each directory that the run which made it holds locked.
const LOCK: &str = ".lock";

/// A directory this process made, and the lock that says it is in use.
struct Held {
    dir: PathBuf,
    /// `None` where the filesystem has no locks: the directory then holds no
    /// lock file, and no other run takes it for one that nobody holds.
    lock: Option<File>,
}

impl Held {
    fn remove(self) {
        drop(self.lock);
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[derive(Default)]
struct State {
    /// The runs under way in this process.
    runs: usize,
    held: Vec<Held>,
}

fn state() -> MutexGuard<'static, State> {
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();
    STATE.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}

/// What tells this process's directories from those of every other process,
/// one with the same number in another container among them.
fn own_suffix() -> &'static str {
    static SUFFIX: OnceLock<String> = OnceLock::new();
    SUFFIX.get_or_init(|| {
        let now = crate::time::SystemTime::now()
            .duration_since(crate::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        format!("{}-{now:x}", std::process::id())
    })
}

/// The directory this run keeps its working files in, under `base`, made if it
/// is not there. It holds a `.gitignore` that ignores everything in it: a step
/// that commits whatever the build changed commits what the build made, and not
/// what it is working with.
pub(crate) fn made_work_dir(base: &Path) -> io::Result<PathBuf> {
    let dir = base.join(format!("{WORK}{}", own_suffix()));
    make(&dir, |dir| std::fs::write(dir.join(".gitignore"), "*\n"))?;
    Ok(dir)
}

/// A file of the run's own that one step writes and nothing but that step reads:
/// no other step has the same, in this builder or in one working beside it. It
/// is removed, with its companion, when it is dropped.
pub(crate) struct StepFile(PathBuf);

impl StepFile {
    /// A path in the working directory `work` that no other step is given.
    /// `name` ends it, which says in a log what the file is.
    pub(crate) fn new(work: &Path, name: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self(work.join(format!("{}-{name}", NEXT.fetch_add(1, Ordering::Relaxed))))
    }

    /// The file, left there until the run ends.
    pub(crate) fn kept(mut self) -> PathBuf {
        std::mem::take(&mut self.0)
    }
}

impl std::ops::Deref for StepFile {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for StepFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
        if let Some(companion) = crate::io::ofncache::companion_path(&self.0) {
            let _ = std::fs::remove_file(companion);
        }
    }
}

/// The file `name` of the run's working directory under `base`, which every step
/// that asks for it shares: `write` writes it for the first, and one that asks
/// meanwhile waits, so none reads a file that is not whole.
pub(crate) fn shared_file(base: &Path, name: &str, write: impl FnOnce(&Path) -> Result<()>) -> Result<PathBuf> {
    static WRITING: Mutex<()> = Mutex::new(());
    let work = made_work_dir(base)?;
    let _writing = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    let path = work.join(name);
    if !path.exists() {
        let whole = StepFile::new(&work, name);
        write(&whole)?;
        std::fs::rename(&*whole, &path)?;
    }
    Ok(path)
}

/// Whether `path` names a file directly in a run's working directory, which
/// makes it a file one command of owlmake's hands another and no file of the
/// repository's.
pub(crate) fn is_work_file(path: &Path) -> bool {
    path.parent()
        .and_then(Path::file_name)
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with(WORK))
}

/// Whether `file` is one of the commands that a run, this one or another, has its steps'
/// shells find.
pub(crate) fn is_a_shim(file: &Path) -> bool {
    let holds = |dir: &Path| dir.file_name().and_then(|name| name.to_str()).is_some_and(|name| name.starts_with(SHIMS));
    file.is_file() && file.ancestors().any(holds)
}

/// The directory of this run's that holds the commands a step's shell finds,
/// under the temporary directory: one for each `kind` of them, given its files
/// by `fill` when it is made.
pub(crate) fn shims_dir(kind: u64, fill: impl FnOnce(&Path) -> io::Result<()>) -> io::Result<PathBuf> {
    let dir = std::env::temp_dir().join(format!("{SHIMS}{}-{kind:x}", own_suffix()));
    make(&dir, fill)?;
    Ok(dir)
}

/// Make `dir`, hold it, and have `fill` write what it opens with, unless this
/// process holds it already. One that a step has removed is made again, and one
/// that `fill` could not write is not kept.
fn make(dir: &Path, fill: impl FnOnce(&Path) -> io::Result<()>) -> io::Result<()> {
    let mut state = state();
    if state.held.iter().any(|held| held.dir == dir) {
        if dir.is_dir() {
            return Ok(());
        }
        state.held.retain(|held| held.dir != dir);
    }
    std::fs::create_dir_all(dir)?;
    let held = Held { dir: dir.to_path_buf(), lock: lock(dir) };
    if let Err(e) = fill(dir) {
        held.remove();
        return Err(e);
    }
    state.held.push(held);
    Ok(())
}

/// Lock `dir` as this process's. The file has its name only once it is locked,
/// so another run never finds a lock file that is about to be held.
fn lock(dir: &Path) -> Option<File> {
    let unnamed = dir.join(".lock.new");
    let file = File::create(&unnamed).ok()?;
    if file.try_lock().is_ok() && std::fs::rename(&unnamed, dir.join(LOCK)).is_ok() {
        return Some(file);
    }
    let _ = std::fs::remove_file(&unnamed);
    None
}

/// Remove each directory in `parent` whose name starts with `prefix` and whose
/// lock no process holds: what a run that was killed left.
fn remove_abandoned(parent: &Path, prefix: &str) {
    let Ok(entries) = std::fs::read_dir(parent) else { return };
    for entry in entries.flatten() {
        if !entry.file_name().to_str().is_some_and(|name| name.starts_with(prefix)) {
            continue;
        }
        let dir = entry.path();
        let Ok(lock) = File::options().read(true).write(true).open(dir.join(LOCK)) else { continue };
        if lock.try_lock().is_ok() {
            drop(lock);
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}

/// A run, for as long as this is held: it begins with the directories killed
/// runs left removed, and its own are removed when it ends.
pub(crate) struct RunDirs(());

impl RunDirs {
    /// Begin a run that works under each of `bases`.
    pub(crate) fn begin(bases: &[&Path]) -> Self {
        remove_abandoned(&std::env::temp_dir(), SHIMS);
        for base in bases {
            remove_abandoned(base, WORK);
        }
        Self::within()
    }

    /// A part of the run under way, or a run of its own where none is.
    pub(crate) fn within() -> Self {
        state().runs += 1;
        Self(())
    }
}

impl Drop for RunDirs {
    fn drop(&mut self) {
        let mut state = state();
        state.runs -= 1;
        if state.runs > 0 {
            return;
        }
        state.held.drain(..).for_each(Held::remove);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A directory whose lock nobody holds is removed. One whose lock is held
    /// stays, and so do one that has no lock file and one of another name.
    #[test]
    fn only_what_a_killed_run_left_is_removed() {
        let parent = crate::scratch::dir().join("run-dirs");
        let made = |name: &str| {
            let dir = parent.join(name);
            std::fs::create_dir_all(&dir).unwrap();
            dir
        };
        let (held, left) = (made(".owlmake-work-1"), made(".owlmake-work-2"));
        let (unlocked, other) = (made(".owlmake-work-3"), made("tmp"));
        let holding = lock(&held).expect("this filesystem has locks");
        drop(lock(&left));
        drop(lock(&other));
        remove_abandoned(&parent, WORK);
        assert!(held.is_dir(), "a directory in use was removed");
        assert!(!left.exists(), "what a killed run left is still there");
        assert!(unlocked.is_dir(), "a directory without a lock file was removed");
        assert!(other.is_dir(), "a directory of another name was removed");
        drop(holding);
        let _ = std::fs::remove_dir_all(&parent);
    }
}

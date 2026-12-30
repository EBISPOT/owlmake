//! What is left of a target whose recipe did not finish.
//!
//! A file that is newer than what it is made from is taken for made. A recipe that
//! stops halfway may leave such a file, and the next run would build on it. So where
//! a build says so ([`Plan::delete_on_error`](crate::plan::Plan::delete_on_error)) a
//! recipe that fails takes the file it was making with it, and whatever a build
//! says, so does a run that is interrupted.
//!
//! What goes is a regular file of the target's name, or of one the same recipe makes,
//! that the recipe has written: one it had not touched is as old as it was, and stays.
//! What the plan calls precious stays as well, and so does a directory. A file the
//! recipe wrote beside its target is nothing a later run takes for made.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::SystemTime;

/// A file a recipe makes, by the name its target has, and when it was last written as
/// the recipe began: `None` for one that was not there.
struct Made {
    name: String,
    file: PathBuf,
    before: Option<SystemTime>,
}

impl Made {
    /// Remove the file where the recipe has written it.
    fn remove(&self) {
        if written_at(&self.file).is_some_and(|now| Some(now) != self.before) {
            status!("make: deleting `{}`, which its recipe left unfinished", self.name);
            let _ = std::fs::remove_file(&self.file);
        }
    }
}

/// When the regular file `file` was last written; `None` where there is none.
fn written_at(file: &Path) -> Option<SystemTime> {
    file.metadata().ok().filter(|m| m.is_file())?.modified().ok()
}

#[derive(Default)]
struct State {
    /// The recipes that are running, each with the files it makes.
    recipes: Vec<(u64, Vec<Made>)>,
    /// The processes they have started that have not ended.
    children: Vec<u32>,
    /// How many recipes have begun.
    begun: u64,
}

fn state() -> MutexGuard<'static, State> {
    // What a command of a recipe came to is no answer once the run is to end: the
    // command may have been ended by the same signal.
    wait_for_the_end();
    locked()
}

fn locked() -> MutexGuard<'static, State> {
    static STATE: Mutex<State> = Mutex::new(State { recipes: Vec::new(), children: Vec::new(), begun: 0 });
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// A recipe that is running. An interrupt takes what it was making with it for as long
/// as this lives.
pub struct Running(u64);

impl Running {
    /// The recipe that makes `files`, each with the name its target has, is about to
    /// begin. A file that something running makes already is as it was when that began: of
    /// a target's several rules, one that fails takes what those before it wrote.
    pub fn begin(files: impl IntoIterator<Item = (String, PathBuf)>) -> Running {
        let mut state = state();
        let known = |file: &Path| {
            let running = state.recipes.iter().flat_map(|(_, made)| made);
            running.filter(|made| made.file == file).map(|made| made.before).next()
        };
        let made = files.into_iter().map(|(name, file)| {
            let before = known(&file).unwrap_or_else(|| written_at(&file));
            Made { before, name, file }
        });
        let made = made.collect();
        state.begun += 1;
        let id = state.begun;
        state.recipes.push((id, made));
        Running(id)
    }

    /// The recipe failed: remove what it was making.
    pub fn failed(self) {
        for (_, made) in state().recipes.iter().filter(|(id, _)| *id == self.0) {
            made.iter().for_each(Made::remove);
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        state().recipes.retain(|(id, _)| *id != self.0);
    }
}

/// Run `cmd` to its end, as [`Command::status`](std::process::Command::status) does. An
/// interrupt that reaches this process alone is passed on to it.
pub fn status(cmd: &mut std::process::Command) -> std::io::Result<std::process::ExitStatus> {
    let mut child = cmd.spawn()?;
    let _known = Child::of(child.id());
    child.wait().inspect(|status| ended_with_the_run(*status))
}

/// A process a recipe has started that has not ended, for as long as this lives.
pub(super) struct Child(u32);

impl Child {
    pub(super) fn of(id: u32) -> Child {
        state().children.push(id);
        Child(id)
    }
}

impl Drop for Child {
    fn drop(&mut self) {
        let mut state = state();
        if let Some(at) = state.children.iter().position(|id| *id == self.0) {
            state.children.swap_remove(at);
        }
    }
}

#[cfg(all(unix, not(target_arch = "wasm32")))]
pub use interrupts::{is_this_process, watch};
#[cfg(all(unix, not(target_arch = "wasm32")))]
pub(super) use interrupts::{ended_with_the_run, is_its_own};
#[cfg(all(unix, not(target_arch = "wasm32")))]
use interrupts::wait_for_the_end;

#[cfg(not(all(unix, not(target_arch = "wasm32"))))]
pub fn is_this_process() {}
#[cfg(not(all(unix, not(target_arch = "wasm32"))))]
pub fn watch() {}
#[cfg(not(all(unix, not(target_arch = "wasm32"))))]
fn wait_for_the_end() {}
#[cfg(not(all(unix, not(target_arch = "wasm32"))))]
pub(super) fn ended_with_the_run(_: std::process::ExitStatus) {}
#[cfg(not(all(unix, not(target_arch = "wasm32"))))]
pub(super) fn is_its_own() -> bool {
    false
}

/// A run that is interrupted. The signal is taken by a handler that does nothing but
/// hand it to a thread of its own ([`watch`]), which removes what the running recipes
/// were making and then ends the process by the same signal, so whoever started it is
/// told what ended it.
#[cfg(all(unix, not(target_arch = "wasm32")))]
mod interrupts {
    use super::{locked, Made};
    use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

    /// The signals that ask a run to end.
    const ENDING: [libc::c_int; 4] = [libc::SIGINT, libc::SIGTERM, libc::SIGHUP, libc::SIGQUIT];

    /// Whether this process is an `om` of its own, whose signals are its to take. In a
    /// process that has owlmake as a library they are that process's.
    static OWN: AtomicBool = AtomicBool::new(false);

    /// The end of the pipe a handler writes the signal it took to.
    static TAKEN: AtomicI32 = AtomicI32::new(-1);

    /// Whether a signal was taken.
    static ENDS: AtomicBool = AtomicBool::new(false);

    /// Go no further in a run that is being ended ([`end`]).
    pub(super) fn wait_for_the_end() {
        while ENDS.load(Ordering::Relaxed) {
            std::thread::park();
        }
    }

    /// Go no further where a command failed because the run is being ended. A signal
    /// sent to every process of a run may end a command before this process has taken it:
    /// one that was ended by such a signal is given a while for that, and one that failed
    /// otherwise, as a program may that catches it, a moment.
    pub fn ended_with_the_run(status: std::process::ExitStatus) {
        use std::os::unix::process::ExitStatusExt;
        if status.success() || TAKEN.load(Ordering::Relaxed) == -1 {
            return;
        }
        let by_a_signal = status.signal().is_some_and(|signal| ENDING.contains(&signal));
        for _ in 0..if by_a_signal { 100 } else { 2 } {
            wait_for_the_end();
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        wait_for_the_end();
    }

    pub fn is_this_process() {
        OWN.store(true, Ordering::Relaxed);
    }

    /// Whether this process is an `om` of its own.
    pub fn is_its_own() -> bool {
        OWN.load(Ordering::Relaxed)
    }

    extern "C" fn take(signal: libc::c_int) {
        // One more while the first is seen to says nothing new: a make that is ended ends
        // the makes it started, which the signal may have reached already.
        if ENDS.swap(true, Ordering::Relaxed) {
            return;
        }
        let byte = signal as u8;
        // SAFETY: `write` is one of the calls a handler may make, and the byte outlives it.
        unsafe { libc::write(TAKEN.load(Ordering::Relaxed), (&byte as *const u8).cast(), 1) };
    }

    /// Take the signals that ask this run to end from here on. One the process was
    /// started to ignore (`nohup`) it goes on ignoring.
    pub fn watch() {
        if !OWN.load(Ordering::Relaxed) || TAKEN.load(Ordering::Relaxed) != -1 {
            return;
        }
        let mut ends = [0 as libc::c_int; 2];
        // SAFETY: `ends` has room for the two descriptors `pipe` writes, and both are
        // this process's own from then on.
        unsafe {
            if libc::pipe(ends.as_mut_ptr()) != 0 {
                return;
            }
            ends.iter().for_each(|end| {
                libc::fcntl(*end, libc::F_SETFD, libc::FD_CLOEXEC);
            });
        }
        TAKEN.store(ends[1], Ordering::Relaxed);
        let waits = std::thread::Builder::new().name("interrupts".into()).stack_size(256 * 1024);
        let started = waits.spawn(move || {
            let mut byte = 0u8;
            // SAFETY: the descriptor is this thread's to read, into a byte of its own.
            while unsafe { libc::read(ends[0], (&mut byte as *mut u8).cast(), 1) } != 1 {}
            end(libc::c_int::from(byte));
        });
        if started.is_err() {
            return;
        }
        for signal in ENDING {
            // SAFETY: `take` makes no call a handler may not, and the actions are zeroed
            // before they are filled in.
            unsafe {
                let mut now: libc::sigaction = std::mem::zeroed();
                if libc::sigaction(signal, std::ptr::null(), &mut now) != 0 || now.sa_sigaction == libc::SIG_IGN {
                    continue;
                }
                let mut ours: libc::sigaction = std::mem::zeroed();
                ours.sa_sigaction = take as extern "C" fn(libc::c_int) as libc::sighandler_t;
                ours.sa_flags = libc::SA_RESTART;
                libc::sigemptyset(&mut ours.sa_mask);
                libc::sigaction(signal, &ours, std::ptr::null_mut());
            }
        }
    }

    /// End the process by `signal`, once what it was making is gone and the commands its
    /// recipes started have ended: one of them may be a make that has a file of its own to
    /// remove. The same signal again, once the files are gone, ends it at once.
    fn end(signal: libc::c_int) {
        let state = locked();
        // A key pressed at a terminal reaches every process of the run. This signal is
        // sent to one.
        if signal == libc::SIGTERM {
            for child in &state.children {
                // SAFETY: the process has not been waited for, so the number is still its own.
                unsafe { libc::kill(*child as libc::pid_t, signal) };
            }
        }
        state.recipes.iter().flat_map(|(_, made)| made).for_each(Made::remove);
        // SAFETY: the signal's own action is put back, and it is one that ends a process.
        unsafe { libc::signal(signal, libc::SIG_DFL) };
        // A process that has ended is there until the thread that runs its recipe, which is
        // waiting for it, has been told.
        // SAFETY: no signal is sent by this one; it asks whether there is such a process.
        let there = |child: &u32| unsafe { libc::kill(*child as libc::pid_t, 0) == 0 };
        while state.children.iter().any(there) {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        // SAFETY: the process ends here, by the signal it was sent.
        unsafe {
            libc::raise(signal);
            libc::_exit(128 + signal);
        }
    }
}

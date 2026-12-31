//! Being told what the processes of a step start, on Linux.
//!
//! A step's shell is started by this binary, which stops itself first ([`held`], [`main`]).
//! A thread of owlmake's then traces it ([`let_go`]) and lets it go on, as the shell. From
//! there on the system stops each process of the step where it has started a program and
//! has run none of it, and every process and thread the step makes is traced as the first
//! is. Nothing else of a process is looked at, so what it does takes the time it takes.
//!
//! A program that is owlmake's to serve is replaced there: the process is made to start
//! owlmake's command, by a call written where its program would have begun
//! ([`Stopped::start`]). It is the same process, with the arguments, the environment and
//! the open files it had.
//!
//! One that is owlmake itself is no longer traced. It starts the shells of its own steps in
//! the same way, and a process is traced by one other alone. Neither is one that traces what it
//! starts, as `strace` and `gdb` do.

use std::collections::{HashMap, HashSet};
use std::io;
use std::os::unix::fs::{FileExt, MetadataExt};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, OnceLock};

use anyhow::{Context, Result};

use super::started::{self, Kind, Refused, Started};

type Pid = libc::pid_t;

/// The name of a request to the system's `ptrace`, as the C library of the build has it.
#[cfg(target_env = "musl")]
type Request = libc::c_int;
#[cfg(not(target_env = "musl"))]
type Request = libc::c_uint;

/// What `om` is given ahead of a program that it is to become once it is let go on.
const HELD: &str = "__held-start";

/// Whether the system says what the processes of a step start. It does not where a container
/// forbids it, or where something is told of what this process starts already.
pub(super) fn tells() -> bool {
    static TELLS: OnceLock<bool> = OnceLock::new();
    *TELLS.get_or_init(|| {
        if !super::recipe::is_owlmake_itself() {
            return false;
        }
        let mut shell = held(&super::recipe::owlmake_exe(), Path::new("/bin/sh"));
        let Ok(mut child) = shell.args(["-c", ":"]).spawn() else { return false };
        match let_go(child.id(), Path::new(""), Path::new("")) {
            Ok(watched) => match watched.told.recv() {
                // It says that the shell was started, and lets it be looked at.
                Ok(Told::Ended { started: 1.., .. }) => true,
                Ok(Told::Ended { status, .. }) => {
                    super::unfinished::ended_with_the_run(status);
                    false
                }
                _ => false,
            },
            Err(_) => {
                let _ = ended_first(&mut child);
                false
            }
        }
    })
}

/// The command that starts `shell` and holds it back until it is let go on ([`let_go`]), by
/// the owlmake binary `exe`.
pub(super) fn held(exe: &Path, shell: &Path) -> Command {
    let mut cmd = Command::new(exe);
    cmd.arg(HELD).arg(std::process::id().to_string()).arg(shell);
    cmd
}

/// Where the arguments `args` of this process ask it to be held back and then become the
/// program they name, do so. It ends here where that program cannot be started, and where the
/// owlmake that is to let it go on, the process they name first, ends before it does.
pub fn main(mut args: impl Iterator<Item = std::ffi::OsString>) {
    if args.next().is_none_or(|first| first != HELD) {
        return;
    }
    let (Some(owlmake), Some(program)) = (args.next(), args.next()) else { return };
    // SAFETY: neither call takes a pointer. The system ends this process with the one that
    // started it, from here on.
    let is_there = unsafe {
        libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
        owlmake.to_str().and_then(|pid| pid.parse().ok()) == Some(libc::getppid())
    };
    if !is_there {
        std::process::exit(127);
    }
    // SAFETY: the signal stops this process, which nothing is running in yet. Once it goes on it
    // is the step's, and stays where owlmake ends.
    unsafe {
        libc::raise(libc::SIGSTOP);
        libc::prctl(libc::PR_SET_PDEATHSIG, 0);
    }
    let failed = Command::new(&program).args(args).exec();
    eprintln!("om: {}: {failed}", program.to_string_lossy());
    std::process::exit(127);
}

/// How `child` ended, which [`held`] started and [`let_go`] could not let go on: by a signal
/// that reached it first, an interrupt of the run. One that did not end is ended here, and
/// `None`. Where the run is being ended this does not come back.
pub(super) fn ended_first(child: &mut Child) -> io::Result<Option<ExitStatus>> {
    let ended = child.try_wait()?;
    match ended {
        Some(status) => super::unfinished::ended_with_the_run(status),
        None => {
            child.kill()?;
            child.wait()?;
        }
    }
    Ok(ended)
}

/// Wait until the process `pid`, which is to stop itself, has done so or has ended.
fn until_it_stops(pid: Pid) -> io::Result<()> {
    loop {
        // SAFETY: `is` is this function's own, and what it tells of is left to be waited for.
        let failed = unsafe {
            let mut is: libc::siginfo_t = std::mem::zeroed();
            libc::waitid(libc::P_PID, pid as libc::id_t, &mut is, libc::WSTOPPED | libc::WEXITED | libc::WNOWAIT) == -1
        };
        match io::Error::last_os_error() {
            _ if !failed => return Ok(()),
            error if error.kind() == io::ErrorKind::Interrupted => {}
            error => return Err(error),
        }
    }
}

/// A process that is let go on and whose end is waited for.
pub(super) struct Watched {
    told: Receiver<Told>,
    refused: Arc<Mutex<Option<Refused>>>,
}

/// What the thread that traces a step says of the step's shell.
enum Told {
    /// It has ended, and the processes of the step had started this many programs by then.
    Ended { status: ExitStatus, started: usize },
    /// It has become a program that is not traced, whose end is told to who started it.
    LetGo,
}

impl Watched {
    /// Wait for the end of `child`, the process this is of, and say how it ended. An error
    /// where the step was ended for what it was to start.
    pub fn wait(self, child: &mut Child) -> Result<ExitStatus> {
        let status = match self.told.recv().context("the thread that is told what a step starts ended")? {
            Told::Ended { status, .. } => status,
            Told::LetGo => child.wait()?,
        };
        match self.refused.lock().unwrap_or_else(|e| e.into_inner()).take() {
            Some(why) => Err(why.into()),
            None => Ok(status),
        }
    }
}

/// Let the process `pid` go on, which [`held`] started, and serve what it and every process
/// it leads to start from the directory `shims` of owlmake's commands. `dir` is the folder the
/// step runs in. An error where the system does not have it traced: it is then held back still.
pub(super) fn let_go(pid: u32, shims: &Path, dir: &Path) -> io::Result<Watched> {
    let pid = pid as Pid;
    let (attached, attaches) = channel();
    let (ended, told) = channel();
    let refused = Arc::new(Mutex::new(None));
    let mut step = Step {
        first: pid,
        ended: Some(ended),
        started: 0,
        processes: HashSet::from([pid]),
        given_way: HashMap::new(),
        shims: shims.to_path_buf(),
        dir: dir.to_path_buf(),
        refused: refused.clone(),
    };
    // What is traced is so by one thread, which alone is told of it. It lives for as long
    // as a process of the step does, one that the recipe leaves running behind it included.
    let thread = std::thread::Builder::new().name("started".into()).stack_size(512 * 1024);
    thread.spawn(move || {
        let is = attach(pid);
        let goes = is.is_ok();
        let _ = attached.send(is);
        if goes {
            step.follow();
        }
    })?;
    let is = attaches.recv().unwrap_or_else(|_| Err(io::ErrorKind::BrokenPipe.into()));
    is.map(|()| Watched { told, refused })
}

/// Have `pid` traced by this thread once it is held back, and let it go on.
fn attach(pid: Pid) -> io::Result<()> {
    let options = libc::PTRACE_O_TRACEFORK | libc::PTRACE_O_TRACEVFORK | libc::PTRACE_O_TRACECLONE | libc::PTRACE_O_TRACEEXEC;
    until_it_stops(pid)?;
    trace(libc::PTRACE_SEIZE, pid, 0, options as usize)?;
    // SAFETY: the process is a child of this one that has not been waited for.
    unsafe { libc::kill(pid, libc::SIGCONT) };
    Ok(())
}

/// Ask the system for `request` of the traced process `pid`.
fn trace(request: Request, pid: Pid, at: usize, data: usize) -> io::Result<()> {
    // SAFETY: the callers give an address in the traced process, or a pointer to a value of
    // their own that is of the size the request asks for.
    match unsafe { libc::ptrace(request, pid, at, data) } {
        -1 => Err(io::Error::last_os_error()),
        _ => Ok(()),
    }
}

/// The processes of a step, as the thread that is told of them has them.
struct Step {
    /// The step's shell, and who waits for its end.
    first: Pid,
    ended: Option<Sender<Told>>,
    /// How many programs its processes have started.
    started: usize,
    /// The processes and threads there are.
    processes: HashSet<Pid>,
    /// Those that are about to start owlmake's command in place of their own, by the path of
    /// the one they were to run.
    given_way: HashMap<Pid, String>,
    shims: PathBuf,
    dir: PathBuf,
    /// Why the step was ended.
    refused: Arc<Mutex<Option<Refused>>>,
}

impl Step {
    /// Be told of everything the processes of the step start, until none is left.
    fn follow(&mut self) {
        loop {
            let mut status = 0;
            // SAFETY: `status` is this function's own.
            let pid = unsafe { libc::waitpid(-1, &mut status, libc::__WALL | libc::__WNOTHREAD) };
            if pid == -1 {
                match io::Error::last_os_error().kind() {
                    io::ErrorKind::Interrupted => continue,
                    _ => return,
                }
            }
            if !libc::WIFSTOPPED(status) {
                self.processes.remove(&pid);
                self.given_way.remove(&pid);
                if pid == self.first {
                    self.tell(Told::Ended { status: ExitStatus::from_raw(status), started: self.started });
                }
                continue;
            }
            match self.stopped(pid, libc::WSTOPSIG(status), status >> 16) {
                Ok(()) => {}
                // It is gone by now, and its end is told next.
                Err(e) if matches!(e.raw_os_error(), Some(libc::ESRCH)) || e.kind() == io::ErrorKind::NotFound => {}
                // It is stopped still.
                Err(e) => self.goes_on_unseen(pid, &e),
            }
        }
    }

    /// The process `pid` has started a program that the system lets no one read, so that owlmake
    /// is told its name alone (`why`). It goes on, unless by that name it is owlmake's, or one
    /// that is to have more rights than who starts it: it has them only where nobody traces it.
    fn goes_on_unseen(&mut self, pid: Pid, why: &io::Error) {
        let name = std::fs::read_to_string(format!("/proc/{pid}/comm")).unwrap_or_default();
        let name = name.trim_end();
        let is_its_own = started::served(name).is_none() && !["sudo", "su", "doas", "pkexec"].contains(&name);
        if is_its_own && why.kind() == io::ErrorKind::PermissionDenied && trace(libc::PTRACE_CONT, pid, 0, 0).is_ok() {
            return;
        }
        self.refuse(format!(
            "a process of the step started `{name}`, which the system does not let owlmake look at, so that owlmake is \
             not told what it starts ({why})"
        ));
    }

    /// Tell whoever waits for the step's shell what has come of it.
    fn tell(&mut self, told: Told) {
        if let Some(ended) = self.ended.take() {
            let _ = ended.send(told);
        }
    }

    /// Trace `pid` no longer, which goes on as it is.
    fn let_go(&mut self, pid: Pid) -> io::Result<()> {
        trace(libc::PTRACE_DETACH, pid, 0, 0)?;
        self.processes.remove(&pid);
        if pid == self.first {
            self.tell(Told::LetGo);
        }
        Ok(())
    }

    /// `pid` has stopped, by `signal` or for the event `event`.
    fn stopped(&mut self, pid: Pid, signal: libc::c_int, event: libc::c_int) -> io::Result<()> {
        self.processes.insert(pid);
        match event {
            libc::PTRACE_EVENT_FORK | libc::PTRACE_EVENT_VFORK | libc::PTRACE_EVENT_CLONE => {
                let mut made: libc::c_ulong = 0;
                trace(libc::PTRACE_GETEVENTMSG, pid, 0, &mut made as *mut libc::c_ulong as usize)?;
                self.processes.insert(made as Pid);
            }
            libc::PTRACE_EVENT_EXEC => return self.starts(pid),
            // It is stopped as a whole, by a `^Z` or by itself, and stays so until it is told
            // to go on.
            libc::PTRACE_EVENT_STOP if signal != libc::SIGTRAP => return trace(libc::PTRACE_LISTEN, pid, 0, 0),
            0 => {
                if let Some(path) = self.given_way.remove(&pid).filter(|_| signal == libc::SIGILL) {
                    self.refuse(format!("a process of the step started `{path}`, and owlmake's could not take its place"));
                    return Ok(());
                }
                return trace(libc::PTRACE_CONT, pid, 0, signal as usize);
            }
            _ => {}
        }
        trace(libc::PTRACE_CONT, pid, 0, 0)
    }

    /// `pid` has started a program, and has run nothing of it.
    fn starts(&mut self, pid: Pid) -> io::Result<()> {
        self.given_way.remove(&pid);
        self.started += 1;
        let stopped = Stopped(pid);
        let runs = std::fs::metadata(stopped.of("exe"))?;
        if is_owlmake(&runs) {
            return self.let_go(pid);
        }
        let exe = std::fs::read_link(stopped.of("exe"))?;
        let exe = exe.file_name().unwrap_or_default().to_string_lossy();
        let (path, args) = (stopped.path()?, stopped.args()?);
        // One program may be many, each by the name it is started under.
        let called = args.first().filter(|_| exe == "busybox").map(|name| name.rsplit('/').next().unwrap_or(name));
        let exe = called.unwrap_or(&exe);
        // The file `path` names for the process.
        let file = |path: &str| stopped.of("cwd").join(path);
        let is_ours = |path: &str| file(path).canonicalize().is_ok_and(|file| super::run_dirs::is_a_shim(&file));
        if traces_others(exe) {
            // A process is traced by one other alone, so what it starts is this one's to trace.
            let Some(unseen) = self.any_there(&stopped, |kind| kind != Kind::Launcher) else { return self.let_go(pid) };
            self.refuse(format!(
                "a process of the step runs `{exe}`, which traces what it starts itself, so that owlmake is not told of \
                 it, and `{}` is there, which is not owlmake's. Remove it: a step that names it has owlmake's.",
                unseen.display()
            ));
            return Ok(());
        }
        if is_privileged(&runs, &stopped.of("exe")) {
            let is_served = |word: &str| started::served(word).filter(|_| !is_ours(word));
            // What `sudo` is to start is its first word that is no option and no assignment.
            let starts = args.iter().skip(1).position(|word| !word.starts_with('-') && !word.contains('=')).map(|at| at + 1);
            // A word may be a command line (`sudo sh -c "robot a"`).
            let words = |arg: &'_ str| arg.split([' ', '\t', '\n', ';', '&', '|', '(', ')', '\'', '"', '`', '=']).find_map(is_served);
            let named = (1..args.len()).find_map(|at| Some((at, words(&args[at])?)));
            let is_of_the_repository = |word: &String| word.contains('/') && super::recipe::is_a_program(&file(word)) && !is_ours(word);
            let unseen = match named {
                Some((at, name)) if starts == Some(at) && is_served(&args[at]).is_some() => {
                    let command = self.shims.join(name);
                    return stopped.start(None, 0, Some((at, &command))).and_then(|()| self.let_go(pid));
                }
                Some((_, name)) => Some(PathBuf::from(name)),
                None if args.iter().skip(1).any(is_of_the_repository) => self.any_there(&stopped, |_| true),
                None => None,
            };
            if let Some(unseen) = unseen {
                self.refuse(format!(
                    "a process of the step hands over to `{path}`, which has more rights than owlmake, so that owlmake is \
                     not told of what it starts, and `{}` would not be owlmake's own there.",
                    unseen.display(),
                ));
                return Ok(());
            }
            // A program that has more rights than who starts it has them only where nobody
            // traces it, so it is started once more with nobody there.
            return stopped.start(None, 0, None).and_then(|()| self.let_go(pid));
        }
        let is_script = std::fs::metadata(file(&path)).is_ok_and(|file| (file.dev(), file.ino()) != (runs.dev(), runs.ino()));
        let started = Started { path: &path, runs: exe, is_script, args: &args };
        let called = |path: &str| {
            let file = Some(file(path)).filter(|file| file.is_file())?;
            started::served(path).or_else(|| started::served(file.canonicalize().ok()?.to_str()?))
        };
        if let Some((name, at)) = started::gives_way(&started, called) {
            let replaced = if at == 0 { &path } else { &args[at] };
            if !is_ours(replaced) {
                // The commands of the build the process is of, which may have been started by
                // another.
                let own = stopped.variable("PATH").and_then(|path| Some(PathBuf::from(path.split(':').next()?)));
                let shims = own.filter(|dir| super::run_dirs::is_a_shim(&dir.join("om"))).unwrap_or_else(|| self.shims.clone());
                self.given_way.insert(pid, replaced.to_string());
                if stopped.start(Some(&shims.join(name)), at, None).is_err() {
                    self.refuse(format!("a process of the step started `{replaced}`, which owlmake cannot take the place of here"));
                    return Ok(());
                }
            }
        } else if reads_what_the_system_starts_not(exe) {
            if let Some(unstarted) = self.any_there(&stopped, |kind| kind == Kind::Unstarted) {
                self.refuse(format!(
                    "a process of the step runs `{exe}`, and `{}` is there, which is not owlmake's and names no program \
                     that is to run it: `{exe}` would read it by itself, where owlmake is not told of it. Remove it, or have \
                     it begin with a `#!` line.",
                    unstarted.display()
                ));
                return Ok(());
            }
        }
        trace(libc::PTRACE_CONT, pid, 0, 0)
    }

    /// A program that is called as one of owlmake's is and is of a kind that `is_one` says, in
    /// the repository or in a folder of the `PATH` of `process`.
    fn any_there(&self, process: &Stopped, is_one: fn(Kind) -> bool) -> Option<PathBuf> {
        static HELD: OnceLock<Vec<(PathBuf, Kind)>> = OnceLock::new();
        let held = HELD.get_or_init(|| started::in_the_repository(&self.dir));
        if let Some((file, _)) = held.iter().find(|(_, kind)| is_one(*kind)) {
            return Some(file.clone());
        }
        let path = process.variable("PATH")?;
        let there = |dir: &str| started::names().map(|name| process.of("cwd").join(dir).join(name)).collect::<Vec<_>>();
        let is_theirs = |file: &PathBuf| !super::run_dirs::is_a_shim(file) && started::kind_of(file).is_some_and(is_one);
        path.split(':').flat_map(there).find(is_theirs)
    }

    /// End the step, for the reason `why`.
    fn refuse(&mut self, why: String) {
        if self.ended.is_none() {
            status!("make: {why}");
        }
        self.refused.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert(Refused(why));
        for pid in &self.processes {
            // SAFETY: the process is traced by this thread, so the number is still its own.
            unsafe { libc::kill(*pid, libc::SIGKILL) };
        }
    }
}

/// Whether `name` is a program that traces the processes it starts, whatever its version
/// (`lldb-18`).
fn traces_others(name: &str) -> bool {
    let name = name.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.').trim_end_matches('-');
    ["strace", "ltrace", "gdb", "gdb-multiarch", "gdbserver", "lldb", "lldb-server", "rr"].contains(&name)
}

/// Whether `name` is a shell that reads a file by itself where the system starts no program
/// for it. Any other starts `sh` with it.
fn reads_what_the_system_starts_not(name: &str) -> bool {
    ["bash", "rbash", "ksh", "ksh93"].contains(&name)
}

/// Whether `file` is the one this process is running, or the one that runs owlmake's commands.
fn is_owlmake(file: &std::fs::Metadata) -> bool {
    static OWN: OnceLock<Vec<(u64, u64)>> = OnceLock::new();
    let own = OWN.get_or_init(|| {
        let own = [PathBuf::from("/proc/self/exe"), super::recipe::owlmake_exe()];
        own.iter().filter_map(|exe| std::fs::metadata(exe).ok()).map(|m| (m.dev(), m.ino())).collect()
    });
    own.contains(&(file.dev(), file.ino()))
}

/// Whether a process that starts `file`, which `path` names, has more rights than this one: it
/// runs as the user or the group the file belongs to, or the file says what it may do.
fn is_privileged(file: &std::fs::Metadata, path: &Path) -> bool {
    // SAFETY: these take nothing and always succeed.
    let (user, group) = unsafe { (libc::geteuid(), libc::getegid()) };
    if user == 0 {
        return false;
    }
    let as_its_user = file.mode() & libc::S_ISUID != 0 && file.uid() != user;
    let as_its_group = file.mode() & libc::S_ISGID != 0 && file.gid() != group;
    let path = std::ffi::CString::new(path.as_os_str().as_encoded_bytes()).expect("a path of `/proc`");
    // SAFETY: both names end in a nul, and no value is asked for.
    let says = || unsafe { libc::getxattr(path.as_ptr(), c"security.capability".as_ptr(), std::ptr::null_mut(), 0) > 0 };
    as_its_user || as_its_group || says()
}

/// The registers of a process, and what of them its first instruction finds: where it stands
/// itself, and where its arguments are.
type Registers = libc::user_regs_struct;

/// A traced process that has started a program and has run nothing of it.
struct Stopped(Pid);

/// The entry of `/proc/PID/auxv` that says where the path stands that the process named.
const NAMED: u64 = libc::AT_EXECFN as u64;

impl Stopped {
    /// The file `name` that the system keeps of the process.
    fn of(&self, name: &str) -> PathBuf {
        PathBuf::from(format!("/proc/{}/{name}", self.0))
    }

    /// The path the process named the program by.
    fn path(&self) -> io::Result<String> {
        self.text(self.named_at()?)
    }

    /// Where that path stands.
    fn named_at(&self) -> io::Result<u64> {
        let entries = std::fs::read(self.of("auxv"))?;
        let word = |bytes: &[u8]| u64::from_ne_bytes(bytes.try_into().expect("eight bytes"));
        let at = entries.chunks_exact(16).find(|entry| word(&entry[..8]) == NAMED).map(|entry| word(&entry[8..]));
        // A program of a smaller word has entries of eight bytes.
        let half = |bytes: &[u8]| u64::from(u32::from_ne_bytes(bytes.try_into().expect("four bytes")));
        let small = || entries.chunks_exact(8).find(|entry| half(&entry[..4]) == NAMED).map(|entry| half(&entry[4..]));
        at.or_else(small).ok_or_else(|| io::ErrorKind::InvalidData.into())
    }

    /// The text at `at` in the process, up to the nul that ends it.
    fn text(&self, at: u64) -> io::Result<String> {
        let memory = std::fs::File::open(self.of("mem"))?;
        let mut text = Vec::new();
        let mut part = [0u8; 256];
        loop {
            let read = memory.read_at(&mut part, at + text.len() as u64)?;
            let end = part[..read].iter().position(|&byte| byte == 0);
            text.extend_from_slice(&part[..end.unwrap_or(read)]);
            if end.is_some() || read == 0 {
                return Ok(String::from_utf8_lossy(&text).into_owned());
            }
        }
    }

    /// The arguments of the process, its own name first.
    fn args(&self) -> io::Result<Vec<String>> {
        Ok(texts(&std::fs::read(self.of("cmdline"))?))
    }

    /// The value the variable `name` has in the environment of the process.
    fn variable(&self, name: &str) -> Option<String> {
        let environment = texts(&std::fs::read(self.of("environ")).ok()?);
        environment.iter().find_map(|given| Some(given.strip_prefix(name)?.strip_prefix('=')?.to_string()))
    }

    /// Have the process start `program` in place of the one it has started, with the arguments
    /// it has behind the one at `at`, which `program` takes the place of. With no `program` it
    /// starts the same one again, given `word` in place of the argument it says.
    ///
    /// A process that has started a program finds, from its stack pointer up, how many
    /// arguments it has, where each stands, a nul, and where each variable of its environment
    /// stands. The call that starts a program takes two such lists, so it is given those, from
    /// the argument at `at` on. The path of the program is written below the stack, which
    /// nothing uses yet, and the call over the first instructions of the program.
    fn start(&self, program: Option<&Path>, at: usize, word: Option<(usize, &Path)>) -> io::Result<()> {
        let mut registers: Registers = unsafe { std::mem::zeroed() };
        let mut asked = libc::iovec { iov_base: (&raw mut registers).cast(), iov_len: size_of::<Registers>() };
        let asked = &raw mut asked;
        const GENERAL: usize = libc::NT_PRSTATUS as usize;
        trace(libc::PTRACE_GETREGSET, self.0, GENERAL, asked as usize)?;
        // SAFETY: the system has written how much it filled in.
        if unsafe { (*asked).iov_len } != size_of::<Registers>() {
            return Err(io::Error::new(io::ErrorKind::Unsupported, "a program of another machine"));
        }
        let stack = call::stack(&registers);
        let mut count = [0u8; 8];
        std::fs::File::open(self.of("mem"))?.read_exact_at(&mut count, stack)?;
        let arguments = stack + 8;
        let environment = arguments + 8 * (u64::from_ne_bytes(count) + 1);
        // Both stand where the stack has not come to yet: a path, and where the argument it is
        // stands.
        let mut below = stack - 256;
        let mut give = |path: &Path, at: usize| {
            let mut path = path.as_os_str().as_encoded_bytes().to_vec();
            path.push(0);
            below = (below - path.len() as u64) & !15;
            self.write(below, &path)?;
            self.write(arguments + 8 * at as u64, &below.to_ne_bytes()).map(|()| below)
        };
        if let Some((at, word)) = word {
            give(word, at)?;
        }
        let path = program.map_or_else(|| self.named_at(), |program| give(program, at))?;
        let arguments = arguments + 8 * at as u64;
        self.write(call::set(&mut registers, path, arguments, environment), &call::CODE)?;
        trace(libc::PTRACE_SETREGSET, self.0, GENERAL, asked as usize)
    }

    /// Write `bytes` at `at` in the process, whatever it may write to itself.
    fn write(&self, at: u64, bytes: &[u8]) -> io::Result<()> {
        let memory = std::fs::File::open(self.of("mem"))?;
        for (at, part) in (at..).step_by(8).zip(bytes.chunks(8)) {
            let mut word = [0u8; 8];
            if part.len() < 8 {
                memory.read_exact_at(&mut word, at)?;
            }
            word[..part.len()].copy_from_slice(part);
            trace(libc::PTRACE_POKEDATA, self.0, at as usize, usize::from_ne_bytes(word))?;
        }
        Ok(())
    }
}

/// The texts of `bytes`, each of which ends in a nul.
fn texts(bytes: &[u8]) -> Vec<String> {
    let texts = bytes.strip_suffix(&[0]).unwrap_or(bytes).split(|&byte| byte == 0);
    texts.map(|text| String::from_utf8_lossy(text).into_owned()).collect()
}

/// The call `execve`, as a program of this machine makes it.
///
/// A process that is told of a program it has started is still in the call that did, whose
/// answer is written over the first register. What the call written here needs there is
/// put there by its own instructions.
#[cfg(target_arch = "x86_64")]
mod call {
    use super::Registers;

    /// `mov eax, 59`, `syscall`, and `ud2`, which ends the process where the call fails.
    pub const CODE: [u8; 9] = [0xb8, 59, 0, 0, 0, 0x0f, 0x05, 0x0f, 0x0b];

    /// Where the stack of the process begins.
    pub fn stack(registers: &Registers) -> u64 {
        registers.rsp
    }

    /// Make the arguments of the call those given, and say where its code is to stand.
    pub fn set(registers: &mut Registers, path: u64, arguments: u64, environment: u64) -> u64 {
        (registers.rdi, registers.rsi, registers.rdx) = (path, arguments, environment);
        registers.rip
    }
}

#[cfg(target_arch = "aarch64")]
mod call {
    use super::Registers;

    /// `mov x0, x9`, `mov x8, #221`, `svc #0`, and `udf #0`, which ends the process where the
    /// call fails.
    pub const CODE: [u8; 16] =
        [0xe0, 0x03, 0x09, 0xaa, 0xa8, 0x1b, 0x80, 0xd2, 0x01, 0x00, 0x00, 0xd4, 0x00, 0x00, 0x00, 0x00];

    /// Where the stack of the process begins.
    pub fn stack(registers: &Registers) -> u64 {
        registers.sp
    }

    /// Make the arguments of the call those given, and say where its code is to stand.
    pub fn set(registers: &mut Registers, path: u64, arguments: u64, environment: u64) -> u64 {
        (registers.regs[9], registers.regs[1], registers.regs[2]) = (path, arguments, environment);
        registers.pc
    }
}

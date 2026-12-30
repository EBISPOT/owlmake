//! What the processes of a step start.
//!
//! A program called `robot` or `owltools` is owlmake's own however a step reaches it
//! ([`SERVED_BY_PATH`]), and the text of a step tells only some of the ways there are: a
//! script may put a path together, read it from a file, or look a name up on a `PATH` of
//! its own. Which program that comes to, the system alone can say. Linux does: a step's
//! shell runs there under a thread of this process that is told of every program a process
//! of the step starts, before the program runs its first instruction ([`super::watch`]).
//! One that is owlmake's to serve ([`gives_way`]) is owlmake's own from there on, with the
//! arguments and in the environment it was given. Every other runs as it is.
//!
//! What cannot be made owlmake's ends the step by name: a program of one of those names
//! that `sudo` is to start, and a file of such a name that `bash` would read by itself,
//! since the system starts no program there ([`Kind::Unstarted`]).
//!
//! Where nobody says what is started, on another system or on one that refuses to, a step
//! that hands over to a script is refused where the repository holds a program of one of
//! those names that would not come to owlmake's ([`refuse_unseen`]).

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};

use anyhow::{Context, Result};

use super::recipe::SERVED_BY_PATH;

/// Why a step is ended, or not begun, that starts a program called as one of owlmake's is, or
/// may start one without owlmake being told. Nothing that a recipe says of a command that fails
/// (`|| true`, a `-`) is said of that, and neither does `-i` go on past it.
#[derive(Debug)]
pub(crate) struct Refused(pub String);

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Refused {}

/// Whether `failed` is of a step that was refused.
pub(crate) fn is_refused(failed: &anyhow::Error) -> bool {
    failed.downcast_ref::<Refused>().is_some()
}

/// The shell of a step, ready to be started. It is started here and nowhere else, so that
/// no process of a step starts a program owlmake is not told of.
pub(crate) struct StepShell {
    /// What is started, with the directory of owlmake's commands first on its `PATH`.
    pub cmd: Command,
    /// That directory.
    pub shims: PathBuf,
    /// The command line as it runs.
    pub line: String,
    /// Whether something the line starts may start a program the line does not name.
    pub hands_over: bool,
    /// Whether `cmd` is the shell held back until owlmake is told what it starts
    /// ([`super::watch::held`]).
    pub held: bool,
}

/// How a step's shell ended, and what it printed where that was asked for.
pub(crate) struct Ended {
    pub status: ExitStatus,
    pub printed: Vec<u8>,
}

impl StepShell {
    /// Run it to its end. An interrupt that reaches this process alone is passed on to it.
    pub fn status(self) -> Result<ExitStatus> {
        Ok(self.run()?.status)
    }

    /// Run it to its end and take what it prints.
    pub fn output(mut self) -> Result<Ended> {
        self.cmd.stdout(Stdio::piped());
        self.run()
    }

    fn run(mut self) -> Result<Ended> {
        let dir = self.cmd.get_current_dir().unwrap_or(Path::new(".")).to_path_buf();
        if self.hands_over && !self.held {
            refuse_unseen(&dir)?;
        }
        let mut child = self.cmd.spawn().with_context(|| format!("spawning recipe command: {}", self.line))?;
        let _known = super::unfinished::Child::of(child.id());
        let watched = match self.held.then(|| super::watch::let_go(child.id(), &self.shims, &dir)).transpose() {
            Ok(watched) => watched,
            Err(why) => {
                // An interrupt may end it before it is let go on, and else it is held back still.
                if let Some(status) = super::watch::ended_first(&mut child)? {
                    return Ok(Ended { status, printed: Vec::new() });
                }
                return Err(why).context("owlmake cannot be told what the step starts");
            }
        };
        let printed = printed(&mut child)?;
        let status = match watched {
            Some(watched) => watched.wait(&mut child)?,
            None => child.wait()?,
        };
        super::unfinished::ended_with_the_run(status);
        Ok(Ended { status, printed })
    }
}

/// What `child` prints, to its end, where it is asked for.
fn printed(child: &mut std::process::Child) -> Result<Vec<u8>> {
    let mut printed = Vec::new();
    if let Some(mut stdout) = child.stdout.take() {
        stdout.read_to_end(&mut printed)?;
    }
    Ok(printed)
}

/// A program as the system is about to run it for a process.
#[derive(Debug)]
pub(super) struct Started<'a> {
    /// The path the process named.
    pub path: &'a str,
    /// The file name of the program that runs for it: of the file itself, or of the
    /// interpreter that a script names behind `#!`.
    pub runs: &'a str,
    /// Whether that is an interpreter, which is given the path among its arguments.
    pub is_script: bool,
    /// Its arguments, its own name first.
    pub args: &'a [String],
}

/// The names of the programs that are owlmake's under any path, the filter a script of
/// that name is among them.
pub(super) fn names() -> impl Iterator<Item = &'static str> {
    SERVED_BY_PATH.iter().map(|(name, _)| *name).chain(["obo-grep.pl"])
}

/// The name of owlmake's program that `path` is, by its last component.
pub(super) fn served(path: &str) -> Option<&'static str> {
    let name = path.rsplit('/').next()?;
    names().find(|served| *served == name)
}

/// The command of owlmake's that `started` gives way to, by its name among those a step's
/// shell finds, and which of the arguments that takes the place of: those behind it are
/// what it is given. `called` says which of owlmake's programs a path is called as, for the
/// process: the name of the file, or of the one it is a link to.
///
/// It is owlmake's where the program is called so, where an interpreter is given a script
/// that is (`sh tools/robot`, `python3 bin/robot`), and where `java` is given what a launcher
/// of such a program gives it.
pub(super) fn gives_way(started: &Started, called: impl Fn(&str) -> Option<&'static str>) -> Option<(&'static str, usize)> {
    if let Some(name) = called(started.path) {
        let given = || started.args.iter().skip(1).position(|arg| arg == started.path).map(|at| at + 1);
        return if started.is_script { given().map(|at| (name, at)) } else { Some((name, 0)) };
    }
    if started.runs == "java" {
        return is_a_launch(&started.args[1.min(started.args.len())..]).then_some(("java", 0));
    }
    let at = script_among(started.runs, started.args)?;
    Some((called(&started.args[at])?, at))
}

/// Which of `args`, the first of them the name of the interpreter `runs`, is the script it
/// is to run. None where `runs` is no interpreter, or takes its program elsewhere: from an
/// option or from its input.
fn script_among(runs: &str, args: &[String]) -> Option<usize> {
    let release = runs.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
    // The letters of the options that give the program itself, and of those that take the
    // word after them.
    let (program, takes) = match release {
        "sh" | "bash" | "rbash" | "dash" | "ash" | "ksh" | "mksh" | "zsh" => ("cs", "oO"),
        "python" | "pypy" => ("cm", "WX"),
        "perl" | "ruby" => ("eE", "I"),
        "node" | "nodejs" => ("ep", "r"),
        _ => return None,
    };
    let mut at = 1;
    while let Some(arg) = args.get(at) {
        let letters = arg.trim_start_matches(['-', '+']);
        if letters.len() == arg.len() {
            return Some(at);
        }
        let long = arg.starts_with("--");
        if letters.is_empty() && !long || !long && letters.contains(|c| program.contains(c)) {
            return None;
        }
        at += if !long && letters.ends_with(|c| takes.contains(c)) { 2 } else { 1 };
    }
    None
}

/// Whether `args`, what `java` is given, start the ontology command, `owltools` or the
/// release runner: the jar of one, or its main class. The `java` among the commands a step's
/// shell finds tells them apart the same way.
fn is_a_launch(args: &[String]) -> bool {
    let mut args = args.iter().map(String::as_str);
    while let Some(arg) = args.next() {
        match arg {
            "-jar" => return args.next().is_some_and(|jar| JARS.contains(&jar.rsplit('/').next().unwrap_or(jar))),
            "-cp" | "-classpath" | "--class-path" | "-p" | "--module-path" | "--upgrade-module-path" | "--add-modules" => {
                args.next();
            }
            option if option.starts_with('-') => {}
            class => return CLASSES.contains(&class),
        }
    }
    false
}

/// The jars and the main classes by which `java` starts a program that is owlmake's.
const JARS: [&str; 2] = ["robot.jar", "owltools-oort-all.jar"];
const CLASSES: [&str; 3] = [
    "org.obolibrary.robot.CommandLineInterface",
    "owltools.cli.CommandLineInterface",
    "owltools.ontologyrelease.OboOntologyReleaseRunner",
];

/// A file that can be run and is called as one of owlmake's programs is, by what the
/// system makes of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Kind {
    /// A program, or a script that names what runs it.
    Program,
    /// The launcher of the program that owlmake's stands for: it comes to owlmake's `java`.
    Launcher,
    /// Neither. The system starts none of these. Most programs that wanted one started give
    /// it to `sh`, and `bash` reads it by itself.
    Unstarted,
}

/// What `file` is; `None` where it is no file that can be run.
pub(super) fn kind_of(file: &Path) -> Option<Kind> {
    if !super::recipe::is_a_program(file) {
        return None;
    }
    let mut opens = Vec::new();
    let read = std::fs::File::open(file).and_then(|file| file.take(64 * 1024).read_to_end(&mut opens));
    if read.is_err() || opens.is_empty() {
        return Some(Kind::Program);
    }
    let text = String::from_utf8_lossy(&opens);
    let of_java = JARS.iter().any(|jar| text.contains(jar)) || CLASSES.iter().any(|class| text.contains(class));
    Some(match opens.starts_with(b"#!") {
        true if of_java => Kind::Launcher,
        false if !opens.contains(&0) => Kind::Unstarted,
        _ => Kind::Program,
    })
}

/// The programs that are called as one of owlmake's is, each with what it is, in the
/// repository that `dir` is in.
pub(super) fn in_the_repository(dir: &Path) -> Vec<(PathBuf, Kind)> {
    let dir = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
    let holds = |name: &str| dir.ancestors().find(|above| above.join(name).exists());
    let root = holds(".git").or_else(|| holds(crate::spec::PLAN_FILE)).unwrap_or(&dir);
    let mut dirs = vec![root.to_path_buf()];
    let mut found = Vec::new();
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let name = entry.file_name();
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                if name != ".git" {
                    dirs.push(entry.path());
                }
            } else if name.to_str().and_then(served).is_some() {
                found.extend(kind_of(&entry.path()).map(|kind| (entry.path(), kind)));
            }
        }
    }
    found.sort_by(|(a, _), (b, _)| a.cmp(b));
    found
}

/// Refuse a step that hands over to a script, in a directory `dir` of a repository that holds
/// a program called as one of owlmake's is: nothing would say whether the script starts it.
fn refuse_unseen(dir: &Path) -> Result<()> {
    let there = in_the_repository(dir).into_iter().find(|(_, kind)| *kind != Kind::Launcher);
    let Some((file, _)) = there else { return Ok(()) };
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    Err(Refused(format!(
        "the repository holds a program called `{name}` that is not owlmake's, `{}`, and this system does not say \
         whether what the line starts comes to run it. Remove it: a step that names `{name}` has owlmake's.",
        file.display()
    ))
    .into())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What gives way to owlmake's where a process names `path` and the program `runs` runs for
    /// it with `args`: a script where `runs` is not what `path` is called. Every path is of a
    /// file.
    fn way(path: &str, runs: &str, args: &str) -> Option<(&'static str, usize)> {
        let args: Vec<String> = args.split(' ').map(str::to_string).collect();
        let is_script = path.rsplit('/').next() != Some(runs) && args.iter().skip(1).any(|arg| arg == path);
        gives_way(&Started { path, runs, is_script, args: &args }, served)
    }

    /// An interrupt that ends a step's shell before it is let go on ends the step by its signal,
    /// as one that comes a moment later does: it is no step that owlmake could not be told of,
    /// and the run ends by the signal as well.
    #[test]
    #[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))]
    fn a_shell_that_an_interrupt_ends_as_it_starts_has_ended_by_the_signal() {
        use std::os::unix::process::ExitStatusExt;
        let mut cmd = Command::new("sh");
        cmd.args(["-c", "kill -s TERM $$"]);
        let shell = StepShell { cmd, shims: PathBuf::new(), line: "sleep 1".into(), hands_over: false, held: true };
        assert_eq!(shell.status().unwrap().signal(), Some(libc::SIGTERM));
    }

    #[test]
    fn a_program_is_owlmakes_by_its_name_and_by_what_an_interpreter_or_java_is_given() {
        for (path, runs, args, expected) in [
            ("tools/robot", "robot", "robot merge", Some(("robot", 0))),
            ("tools/robot", "dash", "/bin/sh tools/robot merge", Some(("robot", 1))),
            ("tools/owltools", "env", "/usr/bin/env bash tools/owltools a", Some(("owltools", 2))),
            ("/usr/bin/bash", "bash", "bash -eu -o pipefail x/robot merge", Some(("robot", 4))),
            ("/usr/bin/python3.12", "python3.12", "python3 -W ignore -u robot a", Some(("robot", 4))),
            ("/usr/bin/perl", "perl", "perl -w s/obo-grep.pl -r x", Some(("obo-grep.pl", 2))),
            ("/jvm/bin/java", "java", "java -Xmx1G -jar a/robot.jar merge", Some(("java", 0))),
            ("/jvm/bin/java", "java", "java -cp a.jar owltools.cli.CommandLineInterface x", Some(("java", 0))),
            // The name is an argument, or a program of its own is given by an option.
            ("/bin/cat", "cat", "cat tools/robot", None),
            ("/bin/sh", "dash", "sh -c robot tools/robot", None),
            ("/bin/sh", "dash", "sh x.sh tools/robot", None),
            ("/bin/sh", "dash", "sh -s tools/robot", None),
            ("/usr/bin/python3", "python3", "python3 -m robot", None),
            ("/usr/bin/perl", "perl", "perl -ne print tools/robot", None),
            ("/jvm/bin/java", "java", "java -jar a.jar robot.jar", None),
            ("/jvm/bin/java", "java", "java -cp robot.jar Main", None),
            ("tools/robot.py", "python3", "python3 tools/robot.py", None),
        ] {
            assert_eq!(way(path, runs, args), expected, "{args}");
        }
    }

    #[test]
    #[cfg(unix)]
    fn a_file_called_robot_is_told_by_what_the_system_makes_of_it() {
        use std::os::unix::fs::PermissionsExt;
        let dir = crate::scratch::dir().join("kinds");
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        for (place, body, mode, expected) in [
            ("a", "#!/bin/sh\necho hi\n", 0o755, Some(Kind::Program)),
            ("b", "#!/bin/sh\njava -jar $D/robot.jar \"$@\"\n", 0o755, Some(Kind::Launcher)),
            ("c", "java -jar robot.jar\n", 0o755, Some(Kind::Unstarted)),
            ("d", "\u{7f}ELF\0\0", 0o755, Some(Kind::Program)),
            ("e", "#!/bin/sh\n", 0o644, None),
        ] {
            let file = dir.join(place).join("robot");
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(&file, body).unwrap();
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(mode)).unwrap();
            assert_eq!(kind_of(&file), expected, "{place}");
        }
        let there: Vec<String> =
            in_the_repository(&dir.join("a")).iter().map(|(file, _)| file.parent().unwrap().file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(there, ["a", "b", "c", "d"]);
        // Nothing says what is started: the first that would not come to owlmake's is named.
        let refused = refuse_unseen(&dir.join("b")).unwrap_err();
        assert!(is_refused(&refused) && refused.to_string().contains("kinds/a/robot"), "{refused}");
        for foreign in ["a", "c", "d"] {
            std::fs::remove_file(dir.join(foreign).join("robot")).unwrap();
        }
        refuse_unseen(&dir).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

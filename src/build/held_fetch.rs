//! The fetches of a shell line, held until they have what they were asked for.
//!
//! A shell opens the file a command's output goes to before the command runs,
//! and a pipeline's status is its last command's. Left to that, a `curl` that
//! gets a 404 in `curl URL | sort > out.txt` leaves an empty `out.txt` and a line
//! that succeeded. A fetch that fails is to fail the command it is part of and
//! leave no file for a later step to take for the download, so the shell is
//! given a line in which what follows a fetch waits for it ([`hold`]):
//!
//! ```text
//! curl URL | sort > out.txt    om __held-fetch curl URL | ( GATE && sort > out.txt )
//! curl URL > out.txt           om __held-fetch curl URL | ( GATE && cat > out.txt )
//! ```
//!
//! A held fetch ([`main`]) writes nothing until it has the whole answer, then a
//! line that says so and the answer. The gate reads up to that line: without it
//! the commands after the gate never start, no file of theirs is opened, and the
//! pipeline fails. Only a fetch is waited for. The status of any other command
//! ahead of a `|` counts for nothing, as in any shell: a `grep` that matches
//! nothing fails no pipeline.

use super::fetch::{is_assignment, FetchLine, Tool};
use crate::io::spool::Spool;
use anyhow::Result;
use std::collections::BTreeSet;
use std::io::Write as _;
use std::ops::Range;
use std::path::{Path, PathBuf};

/// The line a held fetch writes ahead of what it fetched.
const FETCHED: &str = "owlmake-fetched";

/// The shell text that reads a held fetch's output up to the line that says it
/// worked, and fails where there is none. `read` takes no byte past the line, so
/// the answer is left for the command after the gate. A line before it is one
/// the fetch said on its standard error, which the recipe joined to its output
/// (`2>&1`), and is said there.
fn gate() -> String {
    format!(
        "{{ while read -r owlmake_said && [ \"$owlmake_said\" != {FETCHED} ]; do echo \"$owlmake_said\" >&2; done; \
         [ \"$owlmake_said\" = {FETCHED} ]; }} &&"
    )
}

/// `om __held-fetch curl …`: fetch, and write [`FETCHED`] and the answer once
/// all of it is here. A fetch that fails writes nothing.
pub fn main(args: &[String]) -> i32 {
    let Some((tool, args)) = args.split_first().and_then(|(word, rest)| Some((Tool::named(word)?, rest))) else {
        eprintln!("__held-fetch takes a curl or wget command line");
        return 2;
    };
    let written = || -> Result<()> {
        let mut answer = Spool::new(Path::new("."));
        answer.write_all(format!("{FETCHED}\n").as_bytes())?;
        FetchLine::read_to_run(tool, args)?.run(Path::new("."), &mut answer)?;
        let mut out = std::io::stdout().lock();
        answer.copy_to(&mut out)?;
        Ok(out.flush()?)
    };
    match written() {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{}: {e:#}", tool.name());
            1
        }
    }
}

/// The shell line `line` with its fetches held: each `curl` or `wget` whose
/// output goes through a pipe, or to a file the shell opens. `om` is the shell
/// word that starts this binary. Everything else of the line is as it was.
pub(super) fn hold(line: &str, om: &str) -> String {
    Scan::of(line, om).out
}

/// Whether the shell line `line` runs a `curl` or a `wget`.
pub(crate) fn fetches(line: &str) -> bool {
    Scan::of(line, "om").fetches
}

/// Which bytes of the shell line `line` are quoted text: what stands between quotes, or
/// behind a backslash, where it is a word given to a command and no command itself. The
/// commands of a `$(…)` or of backquotes are none of it, and neither is the command
/// line that a shell (`sh -c "…"`), `eval` or `trap` is given.
pub(super) fn quoted(line: &str) -> Vec<bool> {
    let scan = Scan::of(line, "om");
    scan.chars.iter().zip(&scan.quoted).flat_map(|(c, &quoted)| std::iter::repeat_n(quoted, c.len_utf8())).collect()
}

/// A program that a shell line names.
#[derive(Debug, PartialEq)]
pub(super) struct Program {
    /// The bytes of the line that name it, with the quotes around them.
    pub at: Range<usize>,
    /// What a shell takes them for, a variable in them standing as it is written.
    pub name: String,
    /// The quotes among them that belong to the text around it, which are to follow what is
    /// put in its place.
    pub rest: String,
    pub named: Named,
    /// Where a shell puts a value into the name, each by the bytes that open it: the `$` or
    /// the backquote, and ahead of it the backslashes that keep it for the shell that runs
    /// the program (`sh -c "\$X a"`). The last of the range is the `$`.
    pub expansions: Vec<Range<usize>>,
    /// The folder that the line has changed to where it stands, from the one it starts in.
    pub folder: PathBuf,
}

/// How a line names a program.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Named {
    /// As a command: one of the line, of a `$(…)` in it, or of the command line that a shell
    /// (`sh -c "…"`), `eval` or `trap` is given.
    Command,
    /// As a command that another program starts: `env`, `xargs`, `find` with its `-exec`.
    Started,
    /// In text that something the line starts may run.
    Text,
    /// By a word of its own, or the value of an option (`--robot=../bin/robot`), given to a
    /// script, which may run it or read it.
    File,
    /// As the script a shell is given: `sh ../bin/robot a`.
    Script,
}

impl Named {
    /// Whether what it names runs where it stands.
    pub fn runs(self) -> bool {
        matches!(self, Named::Command | Named::Started)
    }
}

/// The programs the shell line `line` names, in the order they stand in it. A command that is
/// a `$(…)`, and the commands of that, are each one of them. Beside the commands, those are:
///
/// - what the value of an assignment opens with (`ROBOT=bin/robot sh x.sh`), and where
///   something of the line runs text it is given ([`runs_text`]), every command of the value.
///   A value the line uses as anything but a program is none: `r=d/robot; mkdir -p $r` names a
///   folder;
/// - the commands of what `echo` or `printf` writes into a shell (`echo "a; b" | sh`);
/// - in a word given to a program that is not known to take it for text, a path that opens
///   the word or stands behind a `;`, a `|`, a `&`, a `(` or a quote (`python3 x.py "a; b/c d"`);
/// - a path that is the whole of a word given to a script, or the value of an option there.
///   Given to anything else it is a file's name.
pub(super) fn programs(line: &str) -> Vec<Program> {
    let scan = Scan::of(line, "om");
    let bytes: Vec<usize> = line.char_indices().map(|(at, _)| at).chain([line.len()]).collect();
    let range = |at: Range<usize>| bytes[at.start]..bytes[at.end];
    let in_bytes = |p: Program| Program {
        at: range(p.at.clone()),
        expansions: p.expansions.iter().cloned().map(range).collect(),
        ..p
    };
    scan.programs.into_iter().map(in_bytes).collect()
}

/// Whether something that the shell line `line` starts may run text it is given or finds
/// in its environment: `eval "$X"`, `sh -c "$X"`, a shell that reads its commands, a script.
pub(super) fn runs_text(line: &str) -> bool {
    Scan::of(line, "om").runs_text
}

/// The compound commands whose words the scan has to tell from commands.
#[derive(PartialEq)]
enum Construct {
    /// The list itself, `{ … }`, `if`, `for`, `while` or `until`.
    Commands,
    /// `case … esac`, where `pattern` is whether a pattern is being read, or the
    /// word it is matched against, rather than the commands of an arm.
    Case { pattern: bool },
}

/// One level of compound commands: which it is, and how many gates the pipeline
/// being read at that level has open.
struct Level {
    construct: Construct,
    gates: usize,
    /// Which of [`Scan::written`] is the first of that pipeline.
    written: usize,
}

/// The stage of a pipeline being read.
#[derive(Default)]
struct Stage {
    /// The tool its command word names, and where the word stands in the output.
    fetch: Option<(Tool, Range<usize>)>,
    /// Its redirections of standard output to a file, by where they stand in the
    /// output.
    to_files: Vec<Range<usize>>,
    /// What its command does with the words it is given.
    lines: Lines,
    /// Whether its command is `cd`.
    changes_folder: bool,
    /// Whether its command is `command`, which starts the program it is given unless it is asked
    /// where that is (`command -v robot`).
    may_ask: bool,
    /// Whether a script is among what it runs, to which a file it is given may be a program.
    runs_a_script: bool,
    /// The words read so far that are taken together: what `eval` runs, and what `echo`
    /// writes.
    words: Vec<Word>,
}

/// A word of a line, or several of them together.
#[derive(Default)]
struct Word {
    /// Where the characters stand that a command is given for it: those of the word but
    /// for its quotes, with what a shell puts in the place of a `$(…)` or a `${…}`
    /// standing as it is written.
    places: Vec<usize>,
    /// The places where a shell puts a value into it.
    expansions: Vec<usize>,
}

/// What a command does with the words it is given, as far as they may name a program.
#[derive(Clone, Copy, Default, PartialEq)]
enum Lines {
    /// They are text or files to it.
    #[default]
    None,
    /// Together they are a command line it runs: `eval`, `trap`.
    All,
    /// It is a shell. The word after a `-c` is a command line, the first of the others is a
    /// script, and with neither it reads its commands from its input. `takes`: whether the
    /// option before takes the next word (`-o pipefail`).
    Shell { takes: bool },
    /// It is a shell, and the next word is the command line.
    Next,
    /// It is a shell that reads its commands from its input, whatever words follow (`-s`).
    Input,
    /// It writes them: each on a line of its own (`printf`), or all on one (`echo`).
    Written { each: bool },
    /// It starts the program that one of them names (`env A=b PROGRAM`), or it gives
    /// variables their values (`export A=b`).
    Starts,
    /// It starts the program that the next of them names (`find . -exec PROGRAM {} \;`).
    Program,
    /// It is `awk`, whose program may run a command line.
    Awk,
    /// Nothing is known of it: a script, or a program of the machine's.
    Unknown,
}

/// The commands to which every word is text, a name or a file, and that run none of it.
const TAKES_TEXT: &[&str] = &[
    ":", "[", "[[", "basename", "cat", "cd", "chmod", "cmp", "comm", "cp", "curl", "cut", "date", "diff", "dirname",
    "dosdp-tools", "egrep", "exit", "expr", "false", "fgrep", "git", "grep", "head", "jq", "ln", "ls", "make",
    "mkdir", "mv", "obo-grep.pl", "owltools", "paste", "read", "rm", "robot", "runoak", "sed", "seq", "set", "sort",
    "sssom", "sssom-cli", "tail", "tee", "test", "touch", "tr", "true", "uniq", "unset", "wc", "wget",
];

/// A shell line read once from left to right, and written out again with its
/// fetches held.
struct Scan<'a> {
    chars: Vec<char>,
    /// Whether each of them is quoted text ([`quoted`]).
    quoted: Vec<bool>,
    at: usize,
    out: String,
    om: &'a str,
    /// Whether a command read so far is a fetch.
    fetches: bool,
    /// The programs read so far ([`programs`]), by where their characters stand.
    programs: Vec<Program>,
    /// Those that the values of assignments name, each with the variable and whether the value
    /// opens with it.
    values: Vec<(Program, String, bool)>,
    /// Where a shell puts in the value of a variable, but for the places where that names a
    /// program or is given to one that may run it.
    puts_in: BTreeSet<usize>,
    /// The variables that a line read as part of this one puts in at such a place.
    as_text: BTreeSet<String>,
    /// What `echo` and `printf` write, for the shell that may read it.
    written: Vec<(String, Vec<usize>)>,
    /// Whether something runs text it is given ([`runs_text`]).
    runs_text: bool,
    /// The folder the commands read so far have changed to.
    folder: PathBuf,
}

impl<'a> Scan<'a> {
    fn of(line: &str, om: &'a str) -> Scan<'a> {
        let chars: Vec<char> = line.chars().collect();
        let quoted = vec![false; chars.len()];
        let mut scan = Scan {
            chars,
            quoted,
            at: 0,
            out: String::with_capacity(line.len()),
            om,
            fetches: false,
            programs: Vec::new(),
            values: Vec::new(),
            puts_in: BTreeSet::new(),
            as_text: BTreeSet::new(),
            written: Vec::new(),
            runs_text: false,
            folder: PathBuf::new(),
        };
        scan.list();
        while scan.at < scan.chars.len() {
            // A `)` nothing opened: the shell's to refuse.
            scan.copy(1);
            scan.list();
        }
        let as_text: BTreeSet<String> = scan.puts_in.iter().map(|&at| scan.variable(at + 1)).collect();
        scan.as_text.extend(as_text);
        let values = std::mem::take(&mut scan.values).into_iter();
        let values = values.filter(|(_, name, opens)| (*opens || scan.runs_text) && !scan.as_text.contains(name));
        scan.programs.extend(values.map(|(program, ..)| program));
        scan.programs.sort_by_key(|program| program.at.start);
        scan
    }

    fn peek(&self, ahead: usize) -> Option<char> {
        self.chars.get(self.at + ahead).copied()
    }

    /// Write the next `n` characters out as they are.
    fn copy(&mut self, n: usize) {
        let end = (self.at + n).min(self.chars.len());
        self.out.extend(&self.chars[self.at..end]);
        self.at = end;
    }

    /// Write the next `n` characters, which are quoted text, out as they are.
    fn copy_text(&mut self, n: usize) {
        let from = self.at;
        self.copy(n);
        self.quoted[from..self.at].fill(true);
    }

    /// The characters at `places`.
    fn text(&self, places: &[usize]) -> String {
        places.iter().map(|&place| self.chars[place]).collect()
    }

    /// Read `line`, whose characters stand at `places`, as a command line of its own. The
    /// programs it names are named by where they stand here.
    fn read(&self, line: &str, places: &[usize]) -> Scan<'a> {
        let mut read = Scan::of(line, self.om);
        for program in &mut read.programs {
            let (mut first, last) = (places[program.at.start], places[program.at.end - 1]);
            // The backslash ahead of a quote that opens the word goes with it.
            if first > 0 && self.chars[first - 1] == '\\' && places.binary_search(&(first - 1)).is_err() {
                first -= 1;
            }
            program.rest.push_str(&self.quotes_around(first..last + 1, places));
            program.at = first..last + 1;
            for expansion in &mut program.expansions {
                let (mut opens, by) = (places[expansion.start], places[expansion.end - 1]);
                while opens > 0 && self.chars[opens - 1] == '\\' && places.binary_search(&(opens - 1)).is_err() {
                    opens -= 1;
                }
                *expansion = opens..by + 1;
            }
            program.folder = self.folder.join(&program.folder);
        }
        read
    }

    /// The quotes that stand in `range` and are none of the characters at `places`.
    fn quotes_around(&self, range: Range<usize>, places: &[usize]) -> String {
        let is_one = |at: &usize| matches!(self.chars[*at], '"' | '\'') && places.binary_search(at).is_err();
        range.filter(is_one).map(|at| self.chars[at]).collect()
    }

    /// Read `line`, whose characters stand at `places`, as a command line that runs: for its
    /// programs, and for which of the characters are quoted text.
    fn read_as_a_line(&mut self, line: &str, places: &[usize]) {
        let read = self.read(line, places);
        for (&place, quoted) in places.iter().zip(read.quoted) {
            self.quoted[place] = quoted;
        }
        self.programs.extend(read.programs);
        self.puts_in_as(read.as_text, places);
        self.runs_text |= read.runs_text;
    }

    /// What stands at `places` is a line of its own, which puts in `as_text` as anything but a
    /// program.
    fn puts_in_as(&mut self, as_text: BTreeSet<String>, places: &[usize]) {
        self.puts_in.retain(|at| places.binary_search(at).is_err());
        self.as_text.extend(as_text);
    }

    /// The name of the variable that a `$` puts in whose name stands at `at`, or behind a `{`
    /// there.
    fn variable(&self, at: usize) -> String {
        let name = self.chars[at.min(self.chars.len())..].iter().skip_while(|&&c| c == '{');
        name.take_while(|c| c.is_alphanumeric() || **c == '_').collect()
    }

    /// `word` names a program, or is given to one that may run it. Where it is the value of
    /// one variable and nothing else, that value is put in as a program.
    fn may_run(&mut self, word: &Word) {
        let text = self.text(&word.places);
        let name = text.strip_prefix("${").and_then(|name| name.strip_suffix('}')).or(text.strip_prefix('$'));
        if name.is_some_and(|name| name.chars().all(|c| c.is_alphanumeric() || c == '_')) {
            self.puts_in.retain(|at| !word.expansions.contains(at));
        }
    }

    /// Read `line`, whose characters stand at `places`, as a command line that something may
    /// run: its programs, and the variables it puts in as anything else.
    fn read_as_text(&self, line: &str, places: &[usize]) -> (Vec<Program>, BTreeSet<String>) {
        let read = self.read(line, places);
        let programs = read.programs.into_iter().filter(|p| !matches!(p.named, Named::File | Named::Script));
        (programs.map(|p| Program { named: Named::Text, ..p }).collect(), read.as_text)
    }

    /// Write out everything up to and including the next `close`, taking a
    /// backslash with the character after it where `escapes` is set.
    fn copy_through(&mut self, close: char, escapes: bool) {
        while let Some(c) = self.peek(0) {
            self.copy(if escapes && c == '\\' { 2 } else { 1 });
            if c == close {
                break;
            }
        }
    }

    /// Read a list of commands, up to the `)` that closes it or the end.
    fn list(&mut self) {
        let mut levels = vec![Level { construct: Construct::Commands, gates: 0, written: self.written.len() }];
        let mut stage = Stage::default();
        // Whether the next word is a command's first, where the shell reads a
        // reserved word as one.
        let mut at_command = true;
        while let Some(c) = self.peek(0) {
            let level = levels.last_mut().expect("the list's own level");
            match c {
                // A line may end after a `|`, with the next stage to come.
                '\n' if at_command => self.copy(1),
                '\n' | ';' => {
                    self.end_pipeline(&mut stage, level);
                    let arm_ends = c == ';' && self.peek(1) == Some(';');
                    self.copy(if arm_ends { 2 } else { 1 });
                    at_command = true;
                    if let (true, Construct::Case { pattern }) = (arm_ends, &mut level.construct) {
                        *pattern = true;
                    }
                }
                '&' => {
                    self.end_pipeline(&mut stage, level);
                    self.copy(if self.peek(1) == Some('&') { 2 } else { 1 });
                    at_command = true;
                }
                '|' if self.peek(1) == Some('|') => {
                    self.end_pipeline(&mut stage, level);
                    self.copy(2);
                    at_command = true;
                }
                '|' => {
                    let held = self.end_stage(&mut stage, level, true);
                    self.copy(1);
                    if held {
                        self.out.push_str(&format!(" ( {}", gate()));
                        level.gates += 1;
                    }
                    at_command = true;
                }
                '(' => {
                    self.copy(1);
                    let (from, folder) = (self.at, self.folder.clone());
                    self.list();
                    self.folder = folder;
                    // `name ()` leads into the command that is its body.
                    at_command = self.at == from;
                    self.copy(1);
                }
                ')' => {
                    if let Construct::Case { pattern: pattern @ true } = &mut level.construct {
                        *pattern = false;
                        stage = Stage::default();
                        at_command = true;
                        self.copy(1);
                        continue;
                    }
                    self.end_pipeline(&mut stage, level);
                    return;
                }
                '#' => {
                    if !at_command {
                        self.end_pipeline(&mut stage, level);
                    }
                    while self.peek(0).is_some_and(|c| c != '\n') {
                        self.copy(1);
                    }
                }
                '<' | '>' => {
                    let from = self.out.len();
                    self.redirection(from, None, &mut stage);
                }
                c if c.is_whitespace() => self.copy(1),
                _ => {
                    let (from, start) = (self.at, self.out.len());
                    let read = self.word(false, None);
                    let word: String = self.chars[from..self.at].iter().collect();
                    if word.len() == 1 && word.as_bytes()[0].is_ascii_digit() && matches!(self.peek(0), Some('<' | '>')) {
                        self.redirection(start, word.parse().ok(), &mut stage);
                        continue;
                    }
                    if level.construct == (Construct::Case { pattern: true }) {
                        if word == "esac" {
                            levels.pop();
                            at_command = false;
                        }
                        continue;
                    }
                    if !at_command {
                        self.given(&mut stage, read, from);
                        continue;
                    }
                    let opened = match word.as_str() {
                        "then" | "do" | "else" | "elif" | "!" | "time" => continue,
                        "if" | "while" | "until" | "for" | "{" => Some(Construct::Commands),
                        "case" => Some(Construct::Case { pattern: true }),
                        "fi" | "done" | "esac" | "}" => {
                            if levels.len() > 1 {
                                levels.pop();
                            }
                            at_command = false;
                            continue;
                        }
                        _ => None,
                    };
                    if let Some(construct) = opened {
                        // The name and the words a `for` goes through are no
                        // commands.
                        at_command = word != "for";
                        levels.push(Level { construct, gates: 0, written: self.written.len() });
                    } else if is_assignment(&word) {
                        self.value(&read);
                    } else {
                        stage.fetch = Tool::named(&word).map(|tool| (tool, start..self.out.len()));
                        self.fetches |= stage.fetch.is_some();
                        self.command(&mut stage, &read, from, Named::Command);
                        at_command = false;
                    }
                }
            }
        }
        let level = levels.last_mut().expect("the list's own level");
        self.end_pipeline(&mut stage, level);
    }

    /// The word read since `from` is the command of `stage`, which the line names as `named`
    /// says.
    fn command(&mut self, stage: &mut Stage, word: &Word, from: usize, named: Named) {
        let name = self.text(&word.places);
        self.may_run(word);
        stage.lines = Lines::given_to(&name);
        stage.changes_folder = name == "cd";
        stage.may_ask = name == "command";
        stage.runs_a_script = names_a_script(&name) || name.contains('/') && !name.starts_with('/');
        self.runs_text |= stage.lines == Lines::Unknown;
        self.programs.push(Program {
            at: from..self.at,
            name,
            rest: String::new(),
            named,
            expansions: word.expansions.iter().map(|&at| at..at + 1).collect(),
            folder: self.folder.clone(),
        });
    }

    /// The word read since `from` is one that the command of `stage` is given.
    fn given(&mut self, stage: &mut Stage, word: Word, from: usize) {
        let text = self.text(&word.places);
        let option = text.starts_with('-');
        stage.runs_a_script |= names_a_script(&text);
        match stage.lines {
            Lines::None if stage.changes_folder && !option => self.folder.push(&text),
            Lines::None | Lines::Input => {}
            Lines::Written { .. } if option && stage.words.is_empty() => {}
            Lines::All | Lines::Written { .. } => stage.words.push(word),
            Lines::Shell { .. } if option && !text.starts_with("--") && text.contains('c') => stage.lines = Lines::Next,
            Lines::Shell { .. } if option && !text.starts_with("--") && text.contains('s') => stage.lines = Lines::Input,
            Lines::Shell { .. } if option => stage.lines = Lines::Shell { takes: text.ends_with('o') },
            Lines::Shell { takes: true } => stage.lines = Lines::Shell { takes: false },
            Lines::Next if option => {}
            Lines::Next => {
                self.runs_text |= !word.expansions.is_empty();
                self.read_as_a_line(&text, &word.places);
                stage.lines = Lines::Unknown;
            }
            Lines::Starts if is_assignment(&text) => self.value(&word),
            Lines::Starts if stage.may_ask && matches!(text.as_str(), "-v" | "-V") => stage.lines = Lines::None,
            // An option, the value of one, or how long a `timeout` gives.
            Lines::Starts if !text.starts_with(|c: char| c.is_alphabetic() || "./$~_[:".contains(c)) => {}
            Lines::Starts | Lines::Program => self.command(stage, &word, from, Named::Started),
            Lines::Awk if !["system", "getline", "| \""].iter().any(|runs| text.contains(runs)) => {}
            // A program may be given another to run: `find . -exec sh -c "…"`.
            Lines::Unknown if ["-exec", "-execdir", "-ok", "-okdir"].contains(&text.as_str()) => stage.lines = Lines::Program,
            Lines::Unknown if Lines::given_to(&text) == (Lines::Shell { takes: false }) => {
                stage.lines = Lines::Shell { takes: false };
            }
            Lines::Awk | Lines::Unknown | Lines::Shell { .. } => {
                self.runs_text = true;
                self.may_run(&word);
                let whole = match stage.lines {
                    Lines::Shell { .. } => Some(Named::Script),
                    Lines::Unknown if stage.runs_a_script => Some(Named::File),
                    _ => None,
                };
                self.in_text(&word.places, whole);
                if stage.lines != Lines::Awk {
                    stage.lines = Lines::Unknown;
                }
            }
        }
    }

    /// Read the value of the assignment `word`.
    fn value(&mut self, word: &Word) {
        let Some(equals) = word.places.iter().position(|&place| self.chars[place] == '=') else { return };
        let name = self.text(&word.places[..equals]);
        let places = &word.places[equals + 1..];
        let first = places.iter().find(|&&place| !self.chars[place].is_whitespace());
        let (programs, _) = self.read_as_text(&self.text(places), places);
        self.values.extend(programs.into_iter().map(|p| {
            let opens = first.is_some_and(|first| p.at.contains(first));
            (p, name.clone(), opens)
        }));
    }

    /// Read the paths in the word at `places` that a program it is given to may run. One that
    /// is the whole of it, or the value of an option, is named as `whole` says, or not at all.
    fn in_text(&mut self, places: &[usize], whole: Option<Named>) {
        let text: Vec<char> = places.iter().map(|&place| self.chars[place]).collect();
        let of_a_path = |c: &char| c.is_alphanumeric() || "/._-+~$@%{}".contains(*c);
        let mut at = 0;
        while at < text.len() {
            let len = text[at..].iter().take_while(|c| of_a_path(c)).count();
            let end = at + len.max(1);
            let before = text[..at].iter().rposition(|c| !c.is_whitespace());
            let opens = before.is_none_or(|b| ";|&(`".contains(text[b]) || b + 1 == at && "\"'".contains(text[b]));
            let closes = text.get(end).is_none_or(|&c| c.is_whitespace() || ";|&)`\"'".contains(c));
            let is_whole = end == text.len() && (at == 0 || text[at - 1] == '=');
            let named = if is_whole { whole } else { (opens && closes).then_some(Named::Text) };
            if let Some(named) = named.filter(|_| len > 0) {
                let of_the_line = places[at]..places[end - 1] + 1;
                self.programs.push(Program {
                    name: text[at..end].iter().collect(),
                    rest: self.quotes_around(of_the_line.clone(), places),
                    at: of_the_line,
                    named,
                    expansions: Vec::new(),
                    folder: self.folder.clone(),
                });
            }
            at = end;
        }
    }

    /// The words of `words` on one line, or each on a line of its own, with where the
    /// characters stand.
    fn together(&self, words: &[Word], each: bool) -> (String, Vec<usize>) {
        let (mut line, mut places) = (String::new(), Vec::new());
        for word in words {
            if let Some(&last) = places.last() {
                line.push(if each { '\n' } else { ' ' });
                places.push(last);
            }
            line.push_str(&self.text(&word.places));
            places.extend(&word.places);
        }
        (line, places)
    }

    /// End the stage being read, and hold its fetch where its output goes
    /// through the pipe that follows (`piped`) or to a file. Whether the next
    /// stage has to wait at a gate.
    fn end_stage(&mut self, stage: &mut Stage, level: &Level, piped: bool) -> bool {
        let Stage { fetch, to_files, lines, words, .. } = std::mem::take(stage);
        match lines {
            Lines::All => {
                self.runs_text |= words.iter().any(|word| !word.expansions.is_empty());
                let (line, places) = self.together(&words, false);
                self.read_as_a_line(&line, &places);
            }
            Lines::Written { each } => {
                let (line, places) = self.together(&words, each);
                // `printf` and `echo` end a line at a `\n`.
                self.written.push((line.replace("\\n", " \n"), places));
            }
            Lines::Shell { .. } | Lines::Input => {
                self.runs_text = true;
                for (line, places) in self.written.split_off(level.written.min(self.written.len())) {
                    let (programs, as_text) = self.read_as_text(&line, &places);
                    self.programs.extend(programs);
                    self.puts_in_as(as_text, &places);
                }
            }
            _ => {}
        }
        let Some((tool, word)) = fetch else { return false };
        if !piped && to_files.is_empty() {
            return false;
        }
        let files: Vec<String> = to_files.iter().map(|r| self.out[r.clone()].to_string()).collect();
        let mut edits: Vec<(Range<usize>, String)> = to_files.into_iter().map(|r| (r, String::new())).collect();
        edits.push((word, format!("{} __held-fetch {}", self.om, tool.name())));
        edits.sort_by_key(|(range, _)| std::cmp::Reverse(range.start));
        for (range, text) in edits {
            self.out.replace_range(range, &text);
        }
        if files.is_empty() {
            return true;
        }
        // The file is opened, and by the shell, once the answer is here.
        self.out.push_str(&format!(" | ( {} cat {}\n)", gate(), files.join(" ")));
        false
    }

    /// End the pipeline being read, closing the gates its stages wait at.
    fn end_pipeline(&mut self, stage: &mut Stage, level: &mut Level) {
        self.end_stage(stage, level, false);
        level.written = self.written.len();
        for _ in 0..std::mem::take(&mut level.gates) {
            self.out.push_str("\n)");
        }
    }

    /// Read a redirection, at its operator: `fd` is the descriptor written
    /// before it, and `from` where the redirection starts in the output.
    fn redirection(&mut self, from: usize, fd: Option<u32>, stage: &mut Stage) {
        let reads = self.peek(0) == Some('<');
        let (len, writes_file) = match (reads, self.peek(1)) {
            (true, Some('<' | '&' | '>')) => (2, false),
            (true, _) => (1, false),
            (false, Some('&')) => (2, false),
            (false, Some('>' | '|')) => (2, true),
            (false, _) => (1, true),
        };
        self.copy(len);
        while self.peek(0).is_some_and(|c| c == ' ' || c == '\t') {
            self.copy(1);
        }
        self.word(false, None);
        if writes_file && fd.unwrap_or(1) == 1 {
            stage.to_files.push(from..self.out.len());
        }
    }

    /// Read a word: to the first blank or operator outside quotes, or in a `${…}` to the
    /// `}` that ends it (`end`). `inside`: whether it opens between double quotes. The
    /// commands of a `$(…)` in it are a list of their own.
    fn word(&mut self, inside: bool, end: Option<char>) -> Word {
        let (mut places, mut expansions) = (Vec::new(), Vec::new());
        let mut quoted = inside;
        while let Some(c) = self.peek(0) {
            let from = self.at;
            if end == Some(c) && quoted == inside {
                break;
            }
            match c {
                '"' => {
                    quoted = !quoted;
                    self.copy(1);
                    continue;
                }
                '\\' => {
                    self.copy_text(2);
                    let escapes = !quoted || matches!(self.chars.get(from + 1), Some('$' | '`' | '"' | '\\' | '\n'));
                    places.extend(from + escapes as usize..self.at);
                    continue;
                }
                '`' => {
                    self.copy(1);
                    self.copy_through('`', true);
                    let commands: Vec<usize> = (from + 1..self.at - 1).collect();
                    self.read_as_a_line(&self.text(&commands), &commands);
                }
                '$' if self.peek(1) == Some('(') && self.peek(2) == Some('(') => {
                    self.copy(1);
                    let mut depth = 0;
                    while let Some(c) = self.peek(0) {
                        depth += (c == '(') as i32 - (c == ')') as i32;
                        self.copy(1);
                        if depth == 0 {
                            break;
                        }
                    }
                }
                '$' if self.peek(1) == Some('(') => {
                    self.copy(2);
                    let folder = self.folder.clone();
                    self.list();
                    self.folder = folder;
                    self.copy(1);
                }
                '$' if self.peek(1) == Some('{') => {
                    self.copy_text(2);
                    self.word(quoted, Some('}'));
                    self.copy_text(1);
                }
                _ if quoted || end.is_some() && c != '\'' => self.copy_text(1),
                '\'' => {
                    self.copy(1);
                    while self.peek(0).is_some_and(|c| c != '\'') {
                        self.copy_text(1);
                    }
                    places.extend(from + 1..self.at);
                    self.copy(1);
                    continue;
                }
                c if c.is_whitespace() || ";&|()<>".contains(c) => break,
                _ => self.copy(1),
            }
            if c == '`' || c == '$' && self.names_a_value(from + 1) {
                expansions.push(from);
            }
            if c == '$' && self.names_a_value(from + 1) {
                self.puts_in.insert(from);
            }
            places.extend(from..self.at);
        }
        Word { places, expansions }
    }

    /// Whether what stands at `at`, behind a `$`, has a shell put a value there.
    fn names_a_value(&self, at: usize) -> bool {
        self.chars.get(at).is_some_and(|&c| c.is_alphanumeric() || "_({@*#?!$-".contains(c))
    }
}

/// Whether `word`, a command or a word that one is given, names a script or a program that
/// runs one, or runs what its words name.
fn names_a_script(word: &str) -> bool {
    let name = word.rsplit('/').next().unwrap_or_default();
    let is_one = |ending: &str| matches!(ending, "sh" | "bash" | "py" | "pl" | "rb" | "js" | "R" | "groovy" | "sc");
    let of_a_release = name.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
    name.rsplit_once('.').is_some_and(|(_, ending)| is_one(ending))
        || Lines::given_to(name) == (Lines::Shell { takes: false })
        || matches!(of_a_release, "python" | "perl" | "ruby" | "node" | "Rscript" | "groovy" | "amm")
        || matches!(name, "chronic" | "ionice" | "parallel" | "sudo" | "taskset" | "unbuffer")
}

impl Lines {
    /// What the command `name` does with its words.
    fn given_to(name: &str) -> Lines {
        match name.rsplit('/').next().unwrap_or_default() {
            "eval" | "trap" => Lines::All,
            "sh" | "bash" | "dash" | "ksh" | "zsh" => Lines::Shell { takes: false },
            "echo" => Lines::Written { each: false },
            "printf" => Lines::Written { each: true },
            "command" | "env" | "exec" | "nice" | "nohup" | "setsid" | "stdbuf" | "time" | "timeout" | "xargs"
            | "declare" | "export" | "local" | "readonly" | "typeset" => Lines::Starts,
            "awk" | "gawk" | "mawk" | "nawk" => Lines::Awk,
            known if TAKES_TEXT.contains(&known) => Lines::None,
            _ => Lines::Unknown,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held(line: &str) -> String {
        hold(line, "om").replace(&gate(), "GATE").replace("\n)", " )")
    }

    /// What follows a fetch waits for it, to the end of its own pipeline and no
    /// further.
    #[test]
    fn what_a_fetch_feeds_waits_for_it() {
        for (line, expected) in [
            ("curl -s U | sort | uniq > o", "om __held-fetch curl -s U | ( GATE sort | uniq > o )"),
            ("/usr/bin/wget -O - U | cat > o", "om __held-fetch wget -O - U | ( GATE cat > o )"),
            ("echo x | curl U | cat > o", "echo x | om __held-fetch curl U | ( GATE cat > o )"),
            ("cd d && curl U | cat > o || echo no", "cd d && om __held-fetch curl U | ( GATE cat > o  )|| echo no"),
            ("curl U | tee a & wait", "om __held-fetch curl U | ( GATE tee a  )& wait"),
            ("X=1 curl U|cat", "X=1 om __held-fetch curl U| ( GATEcat )"),
            (
                "curl U | while read l; do echo $l; done > o; echo ok",
                "om __held-fetch curl U | ( GATE while read l; do echo $l; done > o ); echo ok",
            ),
            (
                "for u in curl b; do curl $u | cat > $u; done",
                "for u in curl b; do om __held-fetch curl $u | ( GATE cat > $u ); done",
            ),
            ("{ curl U | cat; } > o", "{ om __held-fetch curl U | ( GATE cat ); } > o"),
            ("( curl U | cat ) > o", "( om __held-fetch curl U | ( GATE cat  )) > o"),
            ("f() { curl U | cat; }; f", "f() { om __held-fetch curl U | ( GATE cat ); }; f"),
            (
                "case $x in curl|a) curl U | cat;; curl|b) echo;; esac | wc",
                "case $x in curl|a) om __held-fetch curl U | ( GATE cat );; curl|b) echo;; esac | wc",
            ),
            (
                "x=\"$(curl U | jq -r '.a | .b')\" && echo \"$x\" > o",
                "x=\"$(om __held-fetch curl U | ( GATE jq -r '.a | .b' ))\" && echo \"$x\" > o",
            ),
            (
                "curl U | curl -d x V | cat",
                "om __held-fetch curl U | ( GATE om __held-fetch curl -d x V | ( GATE cat ) )",
            ),
            ("curl U |\n cat > o # a | b", "om __held-fetch curl U | ( GATE\n cat > o  )# a | b"),
        ] {
            assert_eq!(held(line), expected, "{line}");
        }
    }

    /// A file the shell would open for a fetch is opened once the fetch has its
    /// answer, under the redirections the line gives.
    #[test]
    fn a_file_a_fetch_is_redirected_to_is_opened_after_it() {
        for (line, expected) in [
            ("curl -d x U > o", "om __held-fetch curl -d x U  | ( GATE cat > o )"),
            ("curl U >> \"$f\" 2> log", "om __held-fetch curl U  2> log | ( GATE cat >> \"$f\" )"),
            ("> o curl $u 2>&1", " om __held-fetch curl $u 2>&1 | ( GATE cat > o )"),
            ("p=a; wget -qO- U/$p 1>|o && echo", "p=a; om __held-fetch wget -qO- U/$p   | ( GATE cat 1>|o )&& echo"),
        ] {
            assert_eq!(held(line), expected, "{line}");
        }
    }

    /// Any other line is the shell's as it is written: one that fetches nothing
    /// into a pipe or a file, and one that only names the tools.
    #[test]
    fn any_other_line_is_left_as_it_is() {
        for line in [
            "curl -sfL `cat v.txt` -o o",
            "curl U -o o 2> log || true",
            "x=$(curl U) || x=none; echo $((1 + 2)) ${x:-curl} > o",
            "echo curl | cat > o",
            "echo 'curl U | cat' \"wget | cat\" \\; curl | cat",
            "grep curl a | sort > o",
            "if curl U; then echo a | cat; else echo b > o; fi",
            "cat curl.txt | jq . # curl U | cat",
            "command -v curl > o",
        ] {
            assert_eq!(hold(line, "om"), line);
        }
        assert!(fetches("cd d && { x=$(wget -qO- U); }") && !fetches("echo curl | cat > wget"));
    }

    /// `command -v` says where a program is and starts none: the name stays, for the shell to
    /// find.
    #[test]
    fn a_program_that_is_asked_for_is_not_started() {
        let started = |line: &str| programs(line).iter().any(|p| p.named.runs() && p.name == "robot");
        assert!(started("command robot a") && started("command -p robot a") && started("time -v robot a"));
        assert!(!started("command -v robot > o") && !started("R=$(command -V robot)"));
    }

    /// What an assignment gives a variable is a program where the line starts it, gives it to a
    /// script, or leaves it to what it starts. Where the line puts it in anywhere else, it is
    /// text.
    #[test]
    fn a_value_is_a_program_unless_the_line_uses_it_as_text() {
        let named = |line: &str| programs(line).iter().any(|p| p.named == Named::Text && p.name == "d/robot");
        for line in [
            "R=d/robot ./x.sh",
            "r=d/robot; $r a",
            "r=d/robot; ./x.sh \"$r\" b",
            "r=d/robot; ./x.sh ${r}",
            "r=d/robot; eval \"$r a\"",
            "r=d/robot; sh -c \"$r a\"",
            "r=d/robot; echo \"$r a\" | sh",
            "export r=d/robot; ./x.sh",
        ] {
            assert!(named(line), "{line}");
        }
        for line in [
            "r=d/robot; mkdir -p $r; echo hi > $r/x.txt",
            "r=d/robot; cat < $r",
            "r=d/robot; echo \"$r\"",
            "r=d/robot; [ -x \"$r\" ] && $r a",
            "r=d/robot; ./x.sh $r/a",
            "r=d/robot; ls $(echo $r)",
            "r=d/robot; sh -c \"ls $r\"",
            "r=d/robot; for f in $r/*; do ./x.sh $f; done",
        ] {
            assert!(!named(line), "{line}");
        }
    }
}

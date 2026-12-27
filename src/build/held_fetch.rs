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
use anyhow::Result;
use std::io::Write as _;
use std::ops::Range;
use std::path::Path;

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
    let held = || -> Result<Vec<u8>> {
        let mut answer = format!("{FETCHED}\n").into_bytes();
        FetchLine::read_to_run(tool, args)?.run(Path::new("."), &mut answer)?;
        Ok(answer)
    };
    let written = held().and_then(|answer| {
        let mut out = std::io::stdout().lock();
        out.write_all(&answer)?;
        Ok(out.flush()?)
    });
    match written {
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
}

/// The stage of a pipeline being read.
#[derive(Default)]
struct Stage {
    /// The tool its command word names, and where the word stands in the output.
    fetch: Option<(Tool, Range<usize>)>,
    /// Its redirections of standard output to a file, by where they stand in the
    /// output.
    to_files: Vec<Range<usize>>,
    /// Which of its words are command lines.
    lines: Lines,
}

/// Which of the words a command is given are command lines, for a shell to run.
#[derive(Default, PartialEq)]
enum Lines {
    #[default]
    None,
    /// The one after a `-c`: a shell has been named (`sh -c "…"`, `xargs sh -c "…"`).
    AfterOption,
    /// The next one.
    Next,
    /// Every one: the command is `eval` or `trap`.
    All,
}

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
}

impl Scan<'_> {
    fn of<'a>(line: &str, om: &'a str) -> Scan<'a> {
        let chars: Vec<char> = line.chars().collect();
        let quoted = vec![false; chars.len()];
        let mut scan = Scan { chars, quoted, at: 0, out: String::with_capacity(line.len()), om, fetches: false };
        scan.list();
        while scan.at < scan.chars.len() {
            // A `)` nothing opened: the shell's to refuse.
            scan.copy(1);
            scan.list();
        }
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

    /// Read the characters at `places` as a command line of their own, for which of
    /// them are quoted text.
    fn read_as_a_line(&mut self, places: &[usize]) {
        let line: String = places.iter().map(|&place| self.chars[place]).collect();
        let read = Scan::of(&line, self.om);
        for (&place, quoted) in places.iter().zip(read.quoted) {
            self.quoted[place] = quoted;
        }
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
        let mut levels = vec![Level { construct: Construct::Commands, gates: 0 }];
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
                    let held = self.end_stage(&mut stage, true);
                    self.copy(1);
                    if held {
                        self.out.push_str(&format!(" ( {}", gate()));
                        level.gates += 1;
                    }
                    at_command = true;
                }
                '(' => {
                    self.copy(1);
                    let from = self.at;
                    self.list();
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
                    let places = self.word();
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
                        if stage.lines.is_one(&word) {
                            self.read_as_a_line(&places);
                        }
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
                        levels.push(Level { construct, gates: 0 });
                    } else if !is_assignment(&word) {
                        stage.fetch = Tool::named(&word).map(|tool| (tool, start..self.out.len()));
                        self.fetches |= stage.fetch.is_some();
                        stage.lines = Lines::given_to(&word);
                        at_command = false;
                    }
                }
            }
        }
        let level = levels.last_mut().expect("the list's own level");
        self.end_pipeline(&mut stage, level);
    }

    /// End the stage being read, and hold its fetch where its output goes
    /// through the pipe that follows (`piped`) or to a file. Whether the next
    /// stage has to wait at a gate.
    fn end_stage(&mut self, stage: &mut Stage, piped: bool) -> bool {
        let Stage { fetch, to_files, .. } = std::mem::take(stage);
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
        self.end_stage(stage, false);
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
        self.word();
        if writes_file && fd.unwrap_or(1) == 1 {
            stage.to_files.push(from..self.out.len());
        }
    }

    /// Read a word: to the first blank or operator outside quotes. The commands
    /// of a `$(…)` in it are a list of their own. Where the characters stand that the
    /// command is given for it: those of the word but for its quotes, with what a shell
    /// puts in the place of a `$(…)` or a `${…}` standing as it is written.
    fn word(&mut self) -> Vec<usize> {
        let mut places = Vec::new();
        let mut quoted = false;
        while let Some(c) = self.peek(0) {
            let from = self.at;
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
                    self.read_as_a_line(&commands);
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
                    self.list();
                    self.copy(1);
                }
                '$' if self.peek(1) == Some('{') => {
                    self.copy_through('}', true);
                    let read = &self.chars[from..self.at];
                    let has_commands = read.contains(&'`') || read.windows(2).any(|two| two == ['$', '(']);
                    self.quoted[from..self.at].fill(!has_commands);
                }
                _ if quoted => self.copy_text(1),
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
            places.extend(from..self.at);
        }
        places
    }
}

impl Lines {
    /// Those of the words that the command `word` is given.
    fn given_to(word: &str) -> Lines {
        match word.rsplit('/').next() {
            Some("eval" | "trap") => Lines::All,
            Some("sh" | "bash" | "dash" | "ksh" | "zsh") => Lines::AfterOption,
            _ => Lines::None,
        }
    }

    /// Whether `word`, the next word the command is given, is a command line. What it
    /// says of the words after it is read too.
    fn is_one(&mut self, word: &str) -> bool {
        let option = word.starts_with('-');
        let is_one = *self == Lines::All || *self == Lines::Next && !option;
        *self = match std::mem::take(self) {
            // A program may be given a shell to run: `xargs sh -c "…"`.
            Lines::None if Lines::given_to(word) == Lines::AfterOption => Lines::AfterOption,
            Lines::AfterOption if option && !word.starts_with("--") && word.contains('c') => Lines::Next,
            Lines::Next if !option => Lines::None,
            lines => lines,
        };
        is_one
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
}

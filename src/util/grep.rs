//! `grep`: the lines of files that match a pattern, by the options, output and exit
//! status of GNU grep in a UTF-8 locale.
//!
//! A pattern is read as a basic regular expression, or as `-E`, `-F` and `-P` say
//! ([`pattern`]), and is matched by the pure-Rust `regex` engine. One that refers to what
//! a group matched (`\1`), or is written for `-P`, is matched by `fancy-regex`, which
//! looks back and ahead.

mod pattern;

use std::collections::VecDeque;
use std::io::{self, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

use pattern::Syntax;

/// Run `grep` with `args`, what follows the command's name. Returns its exit status: 0
/// where a line was selected, 1 where none was, 2 on an error.
pub fn main(args: &[String]) -> i32 {
    let options = match Options::parse(args) {
        Ok(Some(options)) => options,
        // Help was asked for, and printed.
        Ok(None) => return 0,
        Err(e) => {
            eprintln!("grep: {e}");
            return 2;
        }
    };
    let wanted = match Wanted::of(&options) {
        Ok(wanted) => wanted,
        Err(e) => {
            eprintln!("grep: {e}");
            return 2;
        }
    };
    let stdout = io::stdout();
    let mut run = Run { options: &options, wanted, out: BufWriter::new(stdout.lock()), selected: false, failed: false, parted: false, width: 0 };
    let done = run.all();
    let written = run.out.flush();
    match (done, written) {
        // The reader of a pipe went away: nothing is wrong with the search.
        (Err(e), _) | (_, Err(e)) if e.kind() == io::ErrorKind::BrokenPipe => 2,
        (Err(e), _) | (_, Err(e)) => {
            eprintln!("grep: write error: {e}");
            2
        }
        _ if options.quiet && run.selected => 0,
        _ if run.failed => 2,
        _ => i32::from(!run.selected),
    }
}

/// What a directory named on the command line, or found in one, is.
#[derive(Clone, Copy, PartialEq, Default)]
enum Directories {
    /// Read as a file, which fails.
    #[default]
    Read,
    Skip,
    /// Searched: `-r`.
    Search,
    /// Searched, by way of the links in it too: `-R`.
    SearchLinks,
}

/// What is said of a file that is no text.
#[derive(Clone, Copy, PartialEq, Default)]
enum Binary {
    /// That it matches.
    #[default]
    Matches,
    /// Its lines, as of any other (`-a`).
    Text,
    /// Nothing, as of a file without a match (`-I`).
    Nothing,
}

#[derive(Default)]
struct Options {
    patterns: Vec<String>,
    syntax: Option<Syntax>,
    files: Vec<String>,
    ignore_case: bool,
    invert: bool,
    word: bool,
    whole_line: bool,
    count: bool,
    only_matching: bool,
    quiet: bool,
    /// `-l` says `Some(true)`, `-L` `Some(false)`; the last named holds.
    names: Option<bool>,
    line_number: bool,
    byte_offset: bool,
    /// `-H` or `-h`, the last named.
    with_filename: Option<bool>,
    label: Option<String>,
    initial_tab: bool,
    null_after_name: bool,
    null_data: bool,
    /// The most lines to select in a file; `None` for all of them.
    most: Option<u64>,
    before: Option<usize>,
    after: Option<usize>,
    context: Option<usize>,
    /// What stands between two groups of lines with context; `None` for nothing.
    separator: Option<String>,
    directories: Directories,
    skip_devices: bool,
    binary: Binary,
    no_messages: bool,
    /// The globs of `--include` (`true`) and `--exclude`, in the order given.
    globs: Vec<(bool, String)>,
    excluded_dirs: Vec<String>,
}

/// Every long option, with the letter that does the same and whether it takes a value.
/// Those without a letter have a name of their own in [`Options::take`].
const LONG: &[(&str, &str, Takes)] = &[
    ("after-context", "A", Takes::Value),
    ("basic-regexp", "G", Takes::Nothing),
    ("before-context", "B", Takes::Value),
    ("binary", "U", Takes::Nothing),
    ("binary-files", "binary-files", Takes::Value),
    ("byte-offset", "b", Takes::Nothing),
    ("color", "color", Takes::MaybeValue),
    ("colour", "color", Takes::MaybeValue),
    ("context", "C", Takes::Value),
    ("count", "c", Takes::Nothing),
    ("dereference-recursive", "R", Takes::Nothing),
    ("devices", "D", Takes::Value),
    ("directories", "d", Takes::Value),
    ("exclude", "exclude", Takes::Value),
    ("exclude-dir", "exclude-dir", Takes::Value),
    ("exclude-from", "exclude-from", Takes::Value),
    ("extended-regexp", "E", Takes::Nothing),
    ("file", "f", Takes::Value),
    ("files-with-matches", "l", Takes::Nothing),
    ("files-without-match", "L", Takes::Nothing),
    ("fixed-regexp", "F", Takes::Nothing),
    ("fixed-strings", "F", Takes::Nothing),
    ("group-separator", "group-separator", Takes::Value),
    ("help", "help", Takes::Nothing),
    ("ignore-case", "i", Takes::Nothing),
    ("include", "include", Takes::Value),
    ("initial-tab", "T", Takes::Nothing),
    ("invert-match", "v", Takes::Nothing),
    ("label", "label", Takes::Value),
    ("line-buffered", "line-buffered", Takes::Nothing),
    ("line-number", "n", Takes::Nothing),
    ("line-regexp", "x", Takes::Nothing),
    ("max-count", "m", Takes::Value),
    ("no-ignore-case", "no-ignore-case", Takes::Nothing),
    ("no-filename", "h", Takes::Nothing),
    ("no-group-separator", "no-group-separator", Takes::Nothing),
    ("no-messages", "s", Takes::Nothing),
    ("null", "Z", Takes::Nothing),
    ("null-data", "z", Takes::Nothing),
    ("only-matching", "o", Takes::Nothing),
    ("perl-regexp", "P", Takes::Nothing),
    ("quiet", "q", Takes::Nothing),
    ("recursive", "r", Takes::Nothing),
    ("regexp", "e", Takes::Value),
    ("silent", "q", Takes::Nothing),
    ("text", "a", Takes::Nothing),
    ("version", "V", Takes::Nothing),
    ("with-filename", "H", Takes::Nothing),
    ("word-regexp", "w", Takes::Nothing),
];

#[derive(Clone, Copy, PartialEq)]
enum Takes {
    Nothing,
    Value,
    MaybeValue,
}

/// The letters that take a value.
const WITH_VALUE: &str = "ABCDdefm";

impl Options {
    /// Read a command line: options and operands in any order, the pattern the first
    /// operand where no option gives one. `None` where all it asked for was help.
    fn parse(args: &[String]) -> Result<Option<Options>, String> {
        let mut o = Options { separator: Some("--".to_string()), ..Default::default() };
        let mut operands: Vec<String> = Vec::new();
        let mut patterns: Option<Vec<String>> = None;
        let mut digits: Option<String> = None;
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            if arg == "--" {
                operands.extend(args.by_ref().cloned());
            } else if let Some(long) = arg.strip_prefix("--") {
                let (name, value) = match long.split_once('=') {
                    Some((name, value)) => (name, Some(value.to_string())),
                    None => (long, None),
                };
                let (full, letter, takes) = long_option(name)?;
                let value = match (takes, value) {
                    (Takes::Nothing, Some(_)) => return Err(format!("option '--{full}' doesn't allow an argument")),
                    (Takes::Value, None) => {
                        Some(args.next().cloned().ok_or_else(|| format!("option '--{full}' requires an argument"))?)
                    }
                    (_, value) => value,
                };
                if letter == "help" {
                    print!("{}", USAGE);
                    return Ok(None);
                }
                o.take(letter, value, &mut patterns)?;
            } else if arg.len() > 1 && arg.starts_with('-') {
                let mut rest = arg[1..].chars();
                while let Some(letter) = rest.next() {
                    // `-5` is five lines of context.
                    if letter.is_ascii_digit() {
                        digits.get_or_insert_with(String::new).push(letter);
                        continue;
                    }
                    let mut value = None;
                    if WITH_VALUE.contains(letter) {
                        let attached: String = rest.by_ref().collect();
                        value = Some(match attached.is_empty() {
                            false => attached,
                            true => args
                                .next()
                                .cloned()
                                .ok_or_else(|| format!("option requires an argument -- '{letter}'"))?,
                        });
                    }
                    o.take(&letter.to_string(), value, &mut patterns)?;
                }
                if let Some(lines) = digits.take() {
                    o.context = Some(lines_of_context(&lines)?);
                }
            } else {
                operands.push(arg.clone());
            }
        }
        o.patterns = match patterns {
            Some(patterns) => patterns,
            None if operands.is_empty() => return Err(format!("no pattern is given\n{USAGE}")),
            None => lines(&operands.remove(0)),
        };
        o.files = operands;
        Ok(Some(o))
    }

    /// Take one option, by its letter or by the name of one without.
    fn take(&mut self, option: &str, value: Option<String>, patterns: &mut Option<Vec<String>>) -> Result<(), String> {
        let text = value.unwrap_or_default();
        match option {
            "A" => self.after = Some(lines_of_context(&text)?),
            "B" => self.before = Some(lines_of_context(&text)?),
            "C" => self.context = Some(lines_of_context(&text)?),
            "D" => match text.as_str() {
                "read" => self.skip_devices = false,
                "skip" => self.skip_devices = true,
                _ => return Err("unknown devices method".to_string()),
            },
            "d" => {
                self.directories = match text.as_str() {
                    "read" => Directories::Read,
                    "skip" => Directories::Skip,
                    "recurse" => Directories::Search,
                    other => return Err(format!("invalid argument '{other}' for '--directories'")),
                }
            }
            "e" => patterns.get_or_insert_with(Vec::new).extend(lines(&text)),
            "f" => {
                let mut held = Vec::new();
                match text.as_str() {
                    "-" => io::stdin().read_to_end(&mut held),
                    file => std::fs::File::open(file).and_then(|mut f| f.read_to_end(&mut held)),
                }
                .map_err(|e| format!("{text}: {}", said(&e)))?;
                let held = String::from_utf8_lossy(&held);
                let held = held.strip_suffix('\n').unwrap_or(&held);
                // A file that holds nothing holds no pattern.
                let read = if held.is_empty() { Vec::new() } else { lines(held) };
                patterns.get_or_insert_with(Vec::new).extend(read);
            }
            "m" => {
                let count: i64 = text.parse().map_err(|_| "invalid max count".to_string())?;
                self.most = u64::try_from(count).ok();
            }
            "E" => self.read_as(Syntax::Extended)?,
            "F" => self.read_as(Syntax::Fixed)?,
            "G" => self.read_as(Syntax::Basic)?,
            "P" => self.read_as(Syntax::Perl)?,
            "H" => self.with_filename = Some(true),
            "h" => self.with_filename = Some(false),
            "I" => self.binary = Binary::Nothing,
            "a" => self.binary = Binary::Text,
            "binary-files" => {
                self.binary = match text.as_str() {
                    "binary" => Binary::Matches,
                    "text" => Binary::Text,
                    "without-match" => Binary::Nothing,
                    _ => return Err("unknown binary-files type".to_string()),
                }
            }
            "L" => self.names = Some(false),
            "l" => self.names = Some(true),
            "R" => self.directories = Directories::SearchLinks,
            "r" => self.directories = Directories::Search,
            "T" => self.initial_tab = true,
            "Z" => self.null_after_name = true,
            "b" => self.byte_offset = true,
            "c" => self.count = true,
            "i" | "y" => self.ignore_case = true,
            "no-ignore-case" => self.ignore_case = false,
            "n" => self.line_number = true,
            "o" => self.only_matching = true,
            "q" => self.quiet = true,
            "s" => self.no_messages = true,
            "v" => self.invert = true,
            "w" => self.word = true,
            "x" => self.whole_line = true,
            "z" => self.null_data = true,
            "label" => self.label = Some(text),
            "group-separator" => self.separator = Some(text),
            "no-group-separator" => self.separator = None,
            "include" => self.globs.push((true, text)),
            "exclude" => self.globs.push((false, text)),
            "exclude-from" => {
                let held = std::fs::read_to_string(&text).map_err(|e| format!("{text}: {}", said(&e)))?;
                self.globs.extend(held.lines().map(|glob| (false, glob.to_string())));
            }
            "exclude-dir" => self.excluded_dirs.push(text.trim_end_matches('/').to_string()),
            // Output is never coloured, is written when it is done, and is the same on
            // every platform.
            "color" => match text.as_str() {
                "" | "always" | "yes" | "force" | "never" | "no" | "none" | "auto" | "tty" | "if-tty" => {}
                other => return Err(format!("invalid argument '{other}' for '--color'")),
            },
            "line-buffered" | "U" => {}
            "V" => return Err("owlmake's own; `om --version` says which".to_string()),
            other => return Err(format!("invalid option -- '{other}'")),
        }
        Ok(())
    }

    fn read_as(&mut self, syntax: Syntax) -> Result<(), String> {
        if self.syntax.is_some_and(|other| other != syntax) {
            return Err("conflicting matchers specified".to_string());
        }
        self.syntax = Some(syntax);
        Ok(())
    }

    /// The lines of context before and after a selected one, where any is asked for.
    fn lines_around(&self) -> (usize, usize) {
        let around = |own: Option<usize>| own.or(self.context).unwrap_or(0);
        (around(self.before), around(self.after))
    }

    /// Whether lines are printed in groups, as they are with context, `-C0` too.
    fn groups(&self) -> bool {
        self.before.or(self.after).or(self.context).is_some()
    }

    /// Whether the command line alone says that no line is selected, so that no file is
    /// opened.
    fn selects_nothing(&self) -> bool {
        let every_line = !self.patterns.is_empty() && self.patterns.iter().all(String::is_empty);
        let leaves_every_line = self.invert && every_line && !self.whole_line && !self.word;
        (self.most == Some(0) || leaves_every_line) && self.names != Some(false)
    }

    fn end(&self) -> u8 {
        if self.null_data { 0 } else { b'\n' }
    }

    /// Whether a file of this name is left out by `--include` and `--exclude`: the last
    /// glob it matches decides, and where it matches none, what the first one leaves.
    fn leaves_out(&self, name: &str) -> bool {
        let base = name.rsplit('/').next().unwrap_or(name);
        let matched = self.globs.iter().rev().find(|(_, glob)| names(glob, name) || names(glob, base));
        match (matched, self.globs.first()) {
            (Some((include, _)), _) => !include,
            (None, Some((include, _))) => *include,
            (None, None) => false,
        }
    }

    fn leaves_out_directory(&self, name: &str) -> bool {
        let name = name.trim_end_matches('/');
        let base = name.rsplit('/').next().unwrap_or(name);
        self.excluded_dirs.iter().any(|glob| names(glob, name) || names(glob, base))
    }
}

/// The long option `name` names, in full or by an opening that names no other.
fn long_option(name: &str) -> Result<(&'static str, &'static str, Takes), String> {
    if let Some(option) = LONG.iter().find(|(full, ..)| *full == name) {
        return Ok(*option);
    }
    let fit: Vec<_> = LONG.iter().filter(|(full, ..)| full.starts_with(name)).collect();
    match fit.as_slice() {
        [] => Err(format!("unrecognized option '--{name}'")),
        [first, rest @ ..] if rest.iter().all(|other| other.1 == first.1) => Ok(**first),
        _ => {
            let could_be: Vec<String> = fit.iter().map(|(full, ..)| format!("'--{full}'")).collect();
            Err(format!("option '--{name}' is ambiguous; possibilities: {}", could_be.join(" ")))
        }
    }
}

/// The patterns `text` holds, one a line.
fn lines(text: &str) -> Vec<String> {
    text.split('\n').map(str::to_string).collect()
}

fn lines_of_context(text: &str) -> Result<usize, String> {
    text.parse().map_err(|_| format!("{text}: invalid context length argument"))
}

/// Whether the shell pattern `glob` names `name`.
fn names(glob: &str, name: &str) -> bool {
    let mut read = String::from("(?s)^");
    let mut chars = glob.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '*' => read.push_str(".*"),
            '?' => read.push('.'),
            '\\' => read.push_str(&regex::escape(&chars.next().unwrap_or('\\').to_string())),
            '[' => {
                let rest: String = chars.clone().collect();
                let opens = usize::from(rest.starts_with(['!', '^']));
                match rest[opens..].char_indices().skip(1).find(|(_, c)| *c == ']') {
                    Some((end, _)) => {
                        let inside = &rest[opens..opens + end];
                        read.push_str(if opens == 1 { "[^" } else { "[" });
                        read.push_str(&inside.replace('\\', "\\\\").replace('[', "\\[").replace('&', "\\&"));
                        read.push(']');
                        for _ in 0..rest[..opens + end + 1].chars().count() {
                            chars.next();
                        }
                    }
                    None => read.push_str("\\["),
                }
            }
            c => read.push_str(&regex::escape(&c.to_string())),
        }
    }
    read.push('$');
    regex::Regex::new(&read).is_ok_and(|r| r.is_match(name))
}

/// How many digits the size of a file has; of what is no file, those of the largest.
fn width_of(file: Option<std::fs::Metadata>) -> usize {
    let size = file.filter(|m| m.is_file()).map_or(i64::MAX as u64, |m| m.len());
    size.to_string().len()
}

/// What the system says of `e`, without its number.
fn said(e: &io::Error) -> String {
    let text = e.to_string();
    match text.rfind(" (os error") {
        Some(at) => text[..at].to_string(),
        None => text,
    }
}

/// What a line is looked at for.
enum Wanted {
    /// Nothing: there is no pattern, and no line matches.
    Nothing,
    Any {
        /// Finds the lines, any number of which may stand in the text searched.
        lines: regex::bytes::Regex,
        /// Finds how far a match goes, which is as far as one can (`-o`).
        longest: Option<regex_automata::nfa::thompson::pikevm::PikeVM>,
    },
    /// The same of patterns that refer to what a group matched, or look around.
    AnyOf(Vec<fancy_regex::Regex>),
}

impl Wanted {
    fn of(o: &Options) -> Result<Wanted, String> {
        let syntax = o.syntax.unwrap_or(Syntax::Basic);
        let mut warnings = Vec::new();
        let read: Vec<(String, bool)> =
            o.patterns.iter().map(|p| pattern::read(p, syntax, !o.null_data, &mut warnings)).collect::<Result<_, _>>()?;
        warnings.iter().for_each(|w| eprintln!("grep: warning: {w}"));
        if read.is_empty() {
            return Ok(Wanted::Nothing);
        }
        let whole = |any: &str| match (o.whole_line, o.word) {
            (true, _) => format!("^(?:{any})$"),
            (_, true) => format!(r"(?<!\w)(?:{any})(?!\w)"),
            _ => any.to_string(),
        };
        let refused = |e: String| {
            let last = e.lines().last().unwrap_or_default().trim_start_matches("error: ").to_string();
            format!("owlmake's grep does not read this pattern: {last}")
        };
        if read.iter().any(|(_, refers)| *refers) {
            let of_one = |(p, _): &(String, bool)| {
                let either_case = if o.ignore_case { "(?i)" } else { "" };
                fancy_regex::Regex::new(&format!("{either_case}{}", whole(p))).map_err(|e| refused(e.to_string()))
            };
            return Ok(Wanted::AnyOf(read.iter().map(of_one).collect::<Result<_, _>>()?));
        }
        let any = read.iter().map(|(p, _)| format!("(?:{p})")).collect::<Vec<_>>().join("|");
        let whole = match (o.whole_line, o.word) {
            (false, true) => format!(r"\b{{start-half}}(?:{any})\b{{end-half}}"),
            _ => whole(&any),
        };
        let lines = regex::bytes::RegexBuilder::new(&whole)
            .multi_line(true)
            .case_insensitive(o.ignore_case)
            // A file of patterns (`-f`) may hold thousands, each a long line. The states
            // they come to are kept, and not worked out again for each line.
            .size_limit(1 << 30)
            .dfa_size_limit(1 << 30)
            .build()
            .map_err(|e| refused(e.to_string()))?;
        let longest = match o.only_matching {
            true => {
                use regex_automata::{nfa::thompson, util::syntax, MatchKind};
                let built = thompson::pikevm::PikeVM::builder()
                    .configure(thompson::pikevm::PikeVM::config().match_kind(MatchKind::All))
                    .syntax(syntax::Config::new().multi_line(true).case_insensitive(o.ignore_case).utf8(false))
                    .thompson(thompson::Config::new().utf8(false))
                    .build(&whole);
                Some(built.map_err(|e| refused(e.to_string()))?)
            }
            false => None,
        };
        Ok(Wanted::Any { lines, longest })
    }

    /// How far into `text`, which is whole lines ended by a newline, the first line that
    /// may match begins. `None` where only a look at each line can say.
    fn may_match_from(&self, text: &[u8]) -> Option<usize> {
        match self {
            Wanted::Nothing => Some(text.len()),
            // A match is within a line, and no line ahead of the first one holds any.
            Wanted::Any { lines, .. } => Some(lines.shortest_match(text).map_or(text.len(), |end| {
                memchr::memrchr(b'\n', &text[..end]).map_or(0, |newline| newline + 1)
            })),
            Wanted::AnyOf(_) => None,
        }
    }

    fn matches(&self, line: &[u8]) -> bool {
        match self {
            Wanted::Nothing => false,
            Wanted::Any { lines, .. } => lines.is_match(line),
            Wanted::AnyOf(each) => {
                let line = String::from_utf8_lossy(line);
                each.iter().any(|r| r.is_match(&line).unwrap_or(false))
            }
        }
    }

    /// Where the next match in `line` from `from` on begins and ends: the first there
    /// is, as far as it goes.
    fn next(&self, line: &[u8], from: usize) -> Option<(usize, usize)> {
        use regex_automata::{Anchored, Input};
        match self {
            Wanted::Nothing => None,
            Wanted::Any { lines, longest } => {
                let found = lines.find_at(line, from)?;
                let longest = longest.as_ref()?;
                let input = Input::new(line).range(found.start()..).anchored(Anchored::Yes);
                let end = longest.find(&mut longest.create_cache(), input).map_or(found.end(), |m| m.end());
                Some((found.start(), end))
            }
            Wanted::AnyOf(each) => {
                let line = std::str::from_utf8(line).ok()?;
                let found = each.iter().filter_map(|r| r.find_from_pos(line, from).ok().flatten());
                found.map(|m| (m.start(), m.end())).min_by_key(|(start, end)| (*start, std::cmp::Reverse(*end)))
            }
        }
    }
}

/// A line read and not printed: context, if a selected one comes near enough.
struct Held {
    line: Vec<u8>,
    number: u64,
    offset: u64,
}

struct Run<'o, W: Write> {
    options: &'o Options,
    wanted: Wanted,
    out: BufWriter<W>,
    /// Whether a line was selected in any file.
    selected: bool,
    /// Whether a file could not be read.
    failed: bool,
    /// Whether a group of lines was printed, which the next one is parted from.
    parted: bool,
    /// How wide a line number or an offset is printed (`-T`): as wide as the size of
    /// the file.
    width: usize,
}

/// A directory read as a file.
struct NotRead;

impl Read for NotRead {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::other("Is a directory"))
    }
}

impl<W: Write> Run<'_, W> {
    fn all(&mut self) -> io::Result<()> {
        let o = self.options;
        let searches = matches!(o.directories, Directories::Search | Directories::SearchLinks);
        if o.selects_nothing() {
            return Ok(());
        }
        if o.files.is_empty() {
            return match searches {
                true => self.directory(Path::new("."), ""),
                false => self.input("-", false),
            };
        }
        let several = o.files.len() > 1;
        for file in &o.files {
            if self.done() {
                break;
            }
            self.input(file, several)?;
        }
        Ok(())
    }

    /// Whether nothing that is still to be read can change the answer.
    fn done(&self) -> bool {
        self.options.quiet && self.selected
    }

    /// Search what the command line names as `file`.
    fn input(&mut self, file: &str, several: bool) -> io::Result<()> {
        let o = self.options;
        if file == "-" {
            let name = o.label.clone().unwrap_or_else(|| "(standard input)".to_string());
            self.width = width_of(std::fs::metadata("/dev/stdin").ok());
            return self.search(io::stdin().lock(), &name, several);
        }
        let path = Path::new(file);
        if path.is_dir() {
            return match o.directories {
                Directories::Read => self.search(NotRead, file, several),
                Directories::Skip => Ok(()),
                _ if o.leaves_out_directory(file) => Ok(()),
                _ => self.directory(path, file),
            };
        }
        if path.exists() && o.leaves_out(file) {
            return Ok(());
        }
        self.file(path, file, several)
    }

    /// Search every file in the directory at `path`, in the order of their names, each
    /// named from `name`.
    fn directory(&mut self, path: &Path, name: &str) -> io::Result<()> {
        let o = self.options;
        let mut entries: Vec<PathBuf> = match std::fs::read_dir(path) {
            Ok(entries) => entries.flatten().map(|e| e.path()).collect(),
            Err(e) => {
                self.said_of(name, &said(&e));
                return Ok(());
            }
        };
        entries.sort();
        for entry in entries {
            if self.done() {
                break;
            }
            let own = entry.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let named = match name {
                "" => own.clone(),
                name if name.ends_with('/') => format!("{name}{own}"),
                name => format!("{name}/{own}"),
            };
            if entry.is_symlink() && o.directories != Directories::SearchLinks {
                continue;
            }
            if entry.is_dir() {
                if !o.leaves_out_directory(&own) {
                    self.directory(&entry, &named)?;
                }
            } else if entry.is_file() && !o.leaves_out(&named) {
                self.file(&entry, &named, true)?;
            }
        }
        Ok(())
    }

    fn file(&mut self, path: &Path, name: &str, several: bool) -> io::Result<()> {
        match std::fs::File::open(path) {
            Ok(file) => {
                let is_device = file.metadata().is_ok_and(|m| !m.is_file() && !m.is_dir());
                self.width = width_of(file.metadata().ok());
                match is_device && self.options.skip_devices {
                    true => Ok(()),
                    false => self.search(file, name, several),
                }
            }
            Err(e) => {
                self.said_of(name, &said(&e));
                Ok(())
            }
        }
    }

    /// Say why `name` could not be read, unless told not to (`-s`), and remember it.
    fn said_of(&mut self, name: &str, why: &str) {
        self.failed = true;
        if !self.options.no_messages {
            let _ = self.out.flush();
            eprintln!("grep: {name}: {why}");
        }
    }

    /// Search `input`, which is called `name`; its lines are printed with that name
    /// where there are `several` files or `-H` asks for it.
    fn search(&mut self, mut input: impl Read, name: &str, several: bool) -> io::Result<()> {
        let o = self.options;
        let named = o.with_filename.unwrap_or(several);
        let prints = !o.quiet && !o.count && o.names.is_none();
        // One selected line answers these.
        let one_will_do = o.quiet || o.names.is_some();
        let (before, after) = if prints { o.lines_around() } else { (0, 0) };
        let end = o.end();
        let mut text = Text::new(end);
        let mut binary = false;
        let mut selected: u64 = 0;
        let mut held: VecDeque<Held> = VecDeque::new();
        let (mut number, mut offset) = (0u64, 0u64);
        // How many lines of context are still to be printed after the last selected one,
        // and the number of the last line printed.
        let mut following = 0usize;
        let mut printed: Option<u64> = None;
        'read: loop {
            let whole = match text.more(&mut input) {
                Ok(whole) => whole,
                Err(e) => {
                    self.said_of(name, &said(&e));
                    break 'read;
                }
            };
            // A zero byte says that the file is no text, and ends a line in it.
            if end == b'\n' && o.binary != Binary::Text && (binary || text.lines().contains(&0)) {
                if o.binary == Binary::Nothing {
                    selected = 0;
                    break 'read;
                }
                binary = true;
                text.end_lines_at_zeros();
            }
            let mut at = 0;
            while at < text.lines().len() {
                let rest = &text.lines()[at..];
                // The next line there is anything in, and the ones before it, which are
                // read one by one only where something is to be said of them.
                let looks_ahead = !o.invert && end == b'\n' && following == 0 && before == 0;
                let skipped = &rest[..looks_ahead.then(|| self.wanted.may_match_from(rest)).flatten().unwrap_or(0)];
                if !skipped.is_empty() {
                    if o.line_number {
                        number += memchr::memchr_iter(end, skipped).count() as u64;
                    } else {
                        // Whether two lines stand together is asked of their numbers.
                        number += 1;
                    }
                    offset += skipped.len() as u64;
                    at += skipped.len();
                    continue;
                }
                let length = memchr::memchr(end, rest).map_or(rest.len(), |newline| newline + 1);
                let line = rest[..length].strip_suffix(&[end]).unwrap_or(&rest[..length]);
                number += 1;
                let wants = o.most.is_none_or(|most| selected < most) && self.wanted.matches(line) != o.invert;
                if wants {
                    selected += 1;
                    self.selected = true;
                    if one_will_do {
                        break 'read;
                    }
                    if prints {
                        let no_text = o.binary == Binary::Matches && end == b'\n';
                        if no_text && (binary || std::str::from_utf8(line).is_err()) {
                            self.out.flush()?;
                            eprintln!("grep: {name}: binary file matches");
                            self.parted = true;
                            return Ok(());
                        }
                        let group = held.front().map_or(number, |h| h.number);
                        let apart = printed.map_or(self.parted, |last| last + 1 < group);
                        if apart && o.groups() {
                            if let Some(separator) = &o.separator {
                                self.out.write_all(separator.as_bytes())?;
                                self.out.write_all(b"\n")?;
                            }
                        }
                        for h in std::mem::take(&mut held) {
                            self.line(&h.line, name, named, h.number, h.offset, false)?;
                        }
                        self.line(line, name, named, number, offset, true)?;
                        (printed, self.parted, following) = (Some(number), true, after);
                    }
                } else if following > 0 {
                    self.line(line, name, named, number, offset, false)?;
                    printed = Some(number);
                    following -= 1;
                } else if before > 0 {
                    held.push_back(Held { line: line.to_vec(), number, offset });
                    if held.len() > before {
                        held.pop_front();
                    }
                }
                offset += length as u64;
                at += length;
                if o.most.is_some_and(|most| selected >= most) && following == 0 {
                    break 'read;
                }
            }
            if whole {
                break;
            }
        }
        if o.quiet {
            return Ok(());
        }
        let after_name = if o.null_after_name { "\0" } else { "" };
        if o.count && o.names.is_none() {
            if named {
                write!(self.out, "{name}{}", if o.null_after_name { "\0" } else { ":" })?;
            }
            writeln!(self.out, "{selected}")?;
        }
        if o.names == Some(selected > 0) {
            self.out.write_all(name.as_bytes())?;
            self.out.write_all(if o.null_after_name { after_name.as_bytes() } else { b"\n" })?;
        }
        Ok(())
    }

    /// Print a line, or what matches in it (`-o`), with what stands ahead of it: `:`
    /// ends each part of that where the line is a `selected` one, `-` where it is
    /// context.
    fn line(&mut self, line: &[u8], name: &str, named: bool, number: u64, offset: u64, selected: bool) -> io::Result<()> {
        let o = self.options;
        let end = [o.end()];
        if !o.only_matching {
            self.ahead(name, named, number, offset, selected)?;
            self.out.write_all(line)?;
            return self.out.write_all(&end);
        }
        // Only a line that matches holds any of it: a selected one, or with `-v` one that
        // is context.
        if selected == o.invert {
            return Ok(());
        }
        let mut from = 0;
        while let Some((start, stop)) = (from <= line.len()).then(|| self.wanted.next(line, from)).flatten() {
            if start == stop {
                // Nothing is there, and what comes after it may match something.
                from = start + 1;
                while from < line.len() && line[from] & 0xC0 == 0x80 {
                    from += 1;
                }
                continue;
            }
            self.ahead(name, named, number, offset + start as u64, selected)?;
            self.out.write_all(&line[start..stop])?;
            self.out.write_all(&end)?;
            from = stop;
        }
        Ok(())
    }

    fn ahead(&mut self, name: &str, named: bool, number: u64, offset: u64, selected: bool) -> io::Result<()> {
        let o = self.options;
        let mark = if selected { ":" } else { "-" };
        if named {
            write!(self.out, "{name}{}", if o.null_after_name { "\0" } else { mark })?;
        }
        let width = if o.initial_tab { self.width } else { 0 };
        if o.line_number {
            write!(self.out, "{number:>width$}{mark}")?;
        }
        if o.byte_offset {
            write!(self.out, "{offset:>width$}{mark}")?;
        }
        if o.initial_tab && (named || o.line_number || o.byte_offset) {
            self.out.write_all(b"\t")?;
        }
        Ok(())
    }
}

/// What has been read of an input and not been searched, in whole lines.
struct Text {
    held: Vec<u8>,
    /// How much of `held` is whole lines.
    whole: usize,
    end: u8,
}

impl Text {
    fn new(end: u8) -> Text {
        Text { held: Vec::new(), whole: 0, end }
    }

    fn lines(&self) -> &[u8] {
        &self.held[..self.whole]
    }

    fn end_lines_at_zeros(&mut self) {
        self.held[..self.whole].iter_mut().filter(|byte| **byte == 0).for_each(|byte| *byte = b'\n');
    }

    /// Read on, past the lines searched, until there is a whole line. Says whether that
    /// was the last of the input.
    fn more(&mut self, input: &mut impl Read) -> io::Result<bool> {
        const AT_ONCE: usize = 96 * 1024;
        self.held.drain(..self.whole);
        self.whole = 0;
        loop {
            let from = self.held.len();
            self.held.resize(from + AT_ONCE, 0);
            let read = loop {
                match input.read(&mut self.held[from..]) {
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    read => break read,
                }
            };
            self.held.truncate(from + *read.as_ref().unwrap_or(&0));
            if read? == 0 {
                self.whole = self.held.len();
                return Ok(true);
            }
            if let Some(last) = memchr::memrchr(self.end, &self.held[from..]) {
                self.whole = from + last + 1;
                return Ok(false);
            }
        }
    }
}

const USAGE: &str = "\
Usage: grep [OPTION]... PATTERNS [FILE]...
Print the lines of each FILE, or of standard input, that match any of PATTERNS.

PATTERNS are read as
  -G  basic regular expressions (the default)     -E  extended ones
  -F  the text itself                             -P  the regex engine's own syntax
  -e PATTERNS, -f FILE  give them by option       -i  in either case
  -w  match whole words                           -x  match whole lines
What is printed
  -v  the lines that do not match     -c  how many      -o  what matches
  -l  the files with one              -L  the files without
  -q  nothing                         -s  no message for a file that cannot be read
  -m N  no more than N lines a file   -A N, -B N, -C N, -N  with lines around them
  -H, -h  with or without file names  -n  line numbers  -b  byte offsets
  -T  after a tab                     -Z  a zero byte after a file name
  --label=NAME  of standard input     --group-separator=TEXT, --no-group-separator
What is read
  -r  every file in a directory       -R  by way of links too
  -d, -D  read or skip directories, devices
  --include=GLOB, --exclude=GLOB, --exclude-from=FILE, --exclude-dir=GLOB
  -a  a binary file as text           -I  as one that does not match
  -z  lines that end with a zero byte
";

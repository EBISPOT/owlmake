//! `sed`: the lines of files as a script edits them, by the commands, options, output and
//! exit status of GNU sed in a UTF-8 locale.
//!
//! [`script`] reads the script and [`matcher`] finds what its patterns match, which they
//! are read for as those of `grep` are ([`super::pattern`]).

mod matcher;
mod script;

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::io::{self, BufRead, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use matcher::{Groups, Pattern};
use script::{Address, Case, Does, End, Piece, Reading, Script, Substitution, Translation, When};

use super::options::{long_option, said, Long, Takes};

/// What `sed` answers with where its command line or its script is wrong, where a file
/// cannot be read, and where it cannot go on.
const WRONG: i32 = 1;
const UNREAD: i32 = 2;
const STOPPED: i32 = 4;

const LONG: &[Long] = &[
    ("binary", "b", Takes::Nothing),
    ("debug", "debug", Takes::Nothing),
    ("expression", "e", Takes::Value),
    ("file", "f", Takes::Value),
    ("follow-symlinks", "follow-symlinks", Takes::Nothing),
    ("help", "help", Takes::Nothing),
    ("in-place", "i", Takes::MaybeValue),
    ("line-length", "l", Takes::Value),
    ("null-data", "z", Takes::Nothing),
    ("posix", "posix", Takes::Nothing),
    ("quiet", "n", Takes::Nothing),
    ("regexp-extended", "E", Takes::Nothing),
    ("sandbox", "sandbox", Takes::Nothing),
    ("separate", "s", Takes::Nothing),
    ("silent", "n", Takes::Nothing),
    ("unbuffered", "u", Takes::Nothing),
    ("version", "version", Takes::Nothing),
    ("zero-terminated", "z", Takes::Nothing),
];

const USAGE: &str = "\
Usage: sed [OPTION]... {script-only-if-no-other-script} [input-file]...

  -n, --quiet, --silent       print a line only where the script says so
  -e, --expression=SCRIPT     add SCRIPT to the script
  -f, --file=FILE             add what FILE holds to the script
  -E, -r, --regexp-extended   patterns are extended regular expressions
  -i, --in-place[=SUFFIX]     edit the files themselves, and with SUFFIX keep each
      --follow-symlinks       edit the file a link leads to
  -s, --separate              the files are texts of their own, and not one
  -l, --line-length=N         where `l' breaks a line
  -z, --null-data             a line ends at a NUL
  -u, --unbuffered            write each line as it is done
      --sandbox               read and write no file and run no command
      --posix, -b, --binary   change nothing
";

/// Run `sed` with `args`, what follows the command's name, and return its exit status.
pub fn main(args: &[String]) -> i32 {
    let failed = |e: Failure| {
        if !e.said.is_empty() {
            eprintln!("sed: {}", e.said);
        }
        e.status
    };
    let options = match Options::parse(args) {
        Ok(Some(options)) => options,
        // Help or the version was asked for, and printed.
        Ok(None) => return 0,
        Err(e) => return failed(e),
    };
    match script::read(&options.script, options.reading) {
        Ok(script) => match run(options, script) {
            Ok(status) => status,
            Err(e) => failed(e),
        },
        Err(e) => failed(Failure { said: e.said, status: if e.whole { STOPPED } else { WRONG } }),
    }
}

/// Why it ends early, and with what status.
struct Failure {
    said: String,
    status: i32,
}

fn wrong(said: impl Into<String>) -> Failure {
    Failure { said: said.into(), status: WRONG }
}

fn stopped(said: impl Into<String>) -> Failure {
    Failure { said: said.into(), status: STOPPED }
}

/// A failure to write. The reader of a pipe that went away is nothing to speak of.
fn unwritten(e: io::Error) -> Failure {
    match e.kind() {
        io::ErrorKind::BrokenPipe => stopped(""),
        _ => stopped(format!("couldn't write to the output: {}", said(&e))),
    }
}

#[derive(Default)]
struct Options {
    script: Vec<script::Part>,
    files: Vec<String>,
    reading: Reading,
    quiet: bool,
    separate: bool,
    /// Edit the files themselves, and what the name of the one kept gets.
    in_place: Option<String>,
    follow_links: bool,
    unbuffered: bool,
    line_length: Option<usize>,
}

impl Options {
    /// Read a command line: options and operands in any order, the script the first operand
    /// where no option gives one. `None` where all it asked for was help or the version.
    fn parse(args: &[String]) -> Result<Option<Options>, Failure> {
        let mut o = Options::default();
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            if arg == "--" {
                o.files.extend(args.by_ref().cloned());
            } else if let Some(long) = arg.strip_prefix("--") {
                let (name, value) = match long.split_once('=') {
                    Some((name, value)) => (name, Some(value.to_string())),
                    None => (long, None),
                };
                let (full, letter, takes) = long_option(LONG, name).map_err(wrong)?;
                let value = match (takes, value) {
                    (Takes::Nothing, Some(_)) => {
                        return Err(wrong(format!("option '--{full}' doesn't allow an argument")));
                    }
                    (Takes::Value, None) => Some(
                        args.next().cloned().ok_or_else(|| wrong(format!("option '--{full}' requires an argument")))?,
                    ),
                    (_, value) => value,
                };
                match letter {
                    "help" => {
                        print!("{USAGE}");
                        return Ok(None);
                    }
                    // Scripts look for the name here to know what `-i` takes.
                    "version" => {
                        println!("sed of owlmake, which edits as sed (GNU sed) 4.9");
                        return Ok(None);
                    }
                    _ => o.take(letter, value.unwrap_or_default())?,
                }
            } else if arg.len() > 1 && arg.starts_with('-') {
                let mut rest = arg[1..].chars();
                while let Some(letter) = rest.next() {
                    let value = match letter {
                        // What is attached to `-i` is what it takes.
                        'i' => rest.by_ref().collect(),
                        'e' | 'f' | 'l' => match rest.by_ref().collect::<String>() {
                            attached if !attached.is_empty() => attached,
                            _ => args
                                .next()
                                .cloned()
                                .ok_or_else(|| wrong(format!("option requires an argument -- '{letter}'\n{USAGE}")))?,
                        },
                        _ => String::new(),
                    };
                    o.take(&letter.to_string(), value)?;
                }
            } else {
                o.files.push(arg.clone());
            }
        }
        if o.script.is_empty() {
            if o.files.is_empty() {
                return Err(wrong(format!("no script is given\n{USAGE}")));
            }
            o.script.push(script::Part { text: o.files.remove(0), file: None });
        }
        Ok(Some(o))
    }

    fn take(&mut self, option: &str, value: String) -> Result<(), Failure> {
        match option {
            "n" => self.quiet = true,
            "e" => self.script.push(script::Part { text: value, file: None }),
            "f" => {
                let mut text = Vec::new();
                let (read, name) = match value.as_str() {
                    "-" => (io::stdin().read_to_end(&mut text), "-".to_string()),
                    file => (File::open(file).and_then(|mut f| f.read_to_end(&mut text)), value),
                };
                read.map_err(|e| stopped(format!("couldn't open file {name}: {}", said(&e))))?;
                let text = String::from_utf8(text)
                    .map_err(|_| stopped(format!("owlmake's sed reads no script that is not UTF-8 text: {name}")))?;
                let text = text.strip_suffix('\n').map(str::to_string).unwrap_or(text);
                self.script.push(script::Part { text, file: Some(name) });
            }
            "E" | "r" => self.reading.extended = true,
            "sandbox" => self.reading.sandbox = true,
            "i" => (self.in_place, self.separate) = (Some(value), true),
            "s" => self.separate = true,
            "z" => self.reading.null_data = true,
            "u" => self.unbuffered = true,
            "l" => match value.parse() {
                Ok(length) => self.line_length = Some(length),
                Err(_) => return Err(wrong(format!("invalid line length: {value}"))),
            },
            "follow-symlinks" => self.follow_links = true,
            "posix" | "b" => {}
            "debug" => return Err(wrong("owlmake's sed has no option '--debug'")),
            other => return Err(wrong(format!("invalid option -- '{other}'\n{USAGE}"))),
        }
        Ok(())
    }
}

/// A line without the newline (or the NUL) that ends it.
#[derive(Clone, Default)]
struct Line {
    text: Vec<u8>,
    /// The last line of a file may have none.
    ended: bool,
}

/// Where lines are written. What was written last may want the newline that ends it, which
/// it is given when more follows.
struct Output {
    to: Box<dyn Write>,
    wants_end: bool,
}

type Shared = Rc<RefCell<Output>>;

impl Output {
    fn shared(to: impl Write + 'static) -> Shared {
        Rc::new(RefCell::new(Output { to: Box::new(BufWriter::new(to)), wants_end: false }))
    }

    fn end_the_last(&mut self, end: u8) -> io::Result<()> {
        if std::mem::take(&mut self.wants_end) {
            self.to.write_all(&[end])?;
        }
        Ok(())
    }

    fn line(&mut self, text: &[u8], ended: bool, end: u8) -> io::Result<()> {
        self.end_the_last(end)?;
        self.to.write_all(text)?;
        if ended {
            self.to.write_all(&[end])?;
        }
        self.wants_end = !ended;
        Ok(())
    }

    fn text(&mut self, text: &[u8], end: u8) -> io::Result<()> {
        self.end_the_last(end)?;
        self.to.write_all(text)
    }
}

/// A file being edited in place: what is written goes to `made`, which takes its name when
/// it is done.
struct Edited {
    file: PathBuf,
    made: PathBuf,
}

struct Input {
    files: VecDeque<String>,
    from: Option<Box<dyn BufRead>>,
    /// The file `from` reads.
    name: Rc<str>,
    /// The next line of it, once it was looked for.
    ahead: Option<Line>,
    end: u8,
}

impl Input {
    /// Whether the open file holds another line.
    fn holds_more(&mut self) -> Result<bool, Failure> {
        if self.ahead.is_none() {
            if let Some(from) = &mut self.from {
                let mut text = Vec::new();
                let unread = |e: io::Error| stopped(format!("read error on {}: {}", self.name, said(&e)));
                if from.read_until(self.end, &mut text).map_err(unread)? > 0 {
                    let ended = text.last() == Some(&self.end);
                    if ended {
                        text.pop();
                    }
                    self.ahead = Some(Line { text, ended });
                }
            }
        }
        Ok(self.ahead.is_some())
    }
}

/// Where the range of a command is.
#[derive(Clone, Copy, PartialEq)]
enum Range {
    Before,
    /// In it up to a line, or up to one that its last address names.
    Until(u64),
    UntilNamed,
    /// It ended. One that a line number opens does not open again.
    Behind,
}

/// How the commands run for a line end.
enum After {
    /// The line is printed, and the next one read.
    Cycle,
    /// The next one is read.
    Next,
    /// The commands are run again over what is left in the pattern space.
    Again,
    Quit { status: i32, silently: bool },
}

struct Run {
    options: Options,
    script: Rc<Script>,
    input: Input,
    /// The line of input the pattern space was read from last, and its file.
    number: u64,
    name: Rc<str>,
    ranges: Vec<Range>,
    space: Line,
    hold: Line,
    substituted: bool,
    /// The pattern used last, which an empty one stands for.
    last: Option<Rc<Pattern>>,
    out: Shared,
    stdout: Shared,
    written: Vec<Shared>,
    /// What is printed when the line is done.
    later: Vec<Later>,
    /// The files `R` reads.
    read: HashMap<String, Option<BufReader<File>>>,
    edited: Option<Edited>,
    status: i32,
    end: u8,
}

enum Later {
    Text(Rc<[u8]>),
    File(String),
    Line(Vec<u8>),
}

fn run(options: Options, script: Script) -> Result<i32, Failure> {
    let stdout = Output::shared(io::stdout());
    let mut written = Vec::new();
    for name in &script.written {
        written.push(match name.as_str() {
            "/dev/stdout" => stdout.clone(),
            "/dev/stderr" => Output::shared(io::stderr()),
            file => {
                let made = File::create(file).map_err(|e| stopped(format!("couldn't open file {file}: {}", said(&e))))?;
                Output::shared(made)
            }
        });
    }
    let end = if options.reading.null_data { 0 } else { b'\n' };
    let mut files: VecDeque<String> = options.files.iter().cloned().collect();
    if files.is_empty() {
        if options.in_place.is_some() {
            return Err(stopped("no input files"));
        }
        files.push_back("-".to_string());
    }
    let mut run = Run {
        input: Input { files, from: None, name: "-".into(), ahead: None, end },
        number: 0,
        name: "-".into(),
        ranges: Vec::new(),
        space: Line::default(),
        hold: Line { text: Vec::new(), ended: true },
        substituted: false,
        last: None,
        out: stdout.clone(),
        stdout,
        written,
        later: Vec::new(),
        read: HashMap::new(),
        edited: None,
        status: 0,
        end,
        script: Rc::new(script),
        options,
    };
    run.options.quiet |= run.script.quiet;
    run.begin_the_ranges();
    let done = run.lines().and_then(|status| run.finish_the_edited().map(|()| status));
    // A file whose edit did not finish stays as it was.
    if let Some(Edited { made, .. }) = &run.edited {
        let _ = std::fs::remove_file(made);
    }
    let flushed = run.flush();
    let status = done?;
    flushed?;
    Ok(if status == 0 { run.status } else { status })
}

impl Run {
    /// One that opens at line 0 is open before the first line.
    fn begin_the_ranges(&mut self) {
        let opens = |command: &script::Command| match command.from {
            Some(Address::Line(0)) => Range::UntilNamed,
            _ => Range::Before,
        };
        self.ranges = self.script.commands.iter().map(opens).collect();
    }

    fn lines(&mut self) -> Result<i32, Failure> {
        let mut again = false;
        loop {
            if !again {
                if !self.is_more()? {
                    return Ok(0);
                }
                self.space = self.read_line()?;
            }
            let after = self.commands()?;
            if matches!(after, After::Cycle | After::Quit { silently: false, .. }) && !self.options.quiet {
                self.print_the_space()?;
            }
            if let After::Quit { status, silently } = after {
                if !silently {
                    self.print_what_was_kept()?;
                    self.out.borrow_mut().end_the_last(self.end).map_err(unwritten)?;
                }
                return Ok(status);
            }
            self.print_what_was_kept()?;
            if self.options.unbuffered {
                self.flush()?;
            }
            again = matches!(after, After::Again);
        }
    }

    fn flush(&mut self) -> Result<(), Failure> {
        for to in self.written.iter().chain([&self.stdout, &self.out]) {
            to.borrow_mut().to.flush().map_err(unwritten)?;
        }
        Ok(())
    }

    /// Whether there is another line, in the open file or in one after it.
    fn is_more(&mut self) -> Result<bool, Failure> {
        while !self.input.holds_more()? {
            if !self.open_the_next()? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Whether the line read last is the last (`$`): of its file, where each is a text of its
    /// own.
    fn is_last(&mut self) -> Result<bool, Failure> {
        match self.options.separate {
            true => Ok(!self.input.holds_more()?),
            false => Ok(!self.is_more()?),
        }
    }

    /// Open the next file that can be read. `false` where there is none.
    fn open_the_next(&mut self) -> Result<bool, Failure> {
        self.finish_the_edited()?;
        while let Some(name) = self.input.files.pop_front() {
            if self.options.in_place.is_none() && name == "-" {
                self.input.from = Some(match self.options.unbuffered {
                    // It takes no more than the lines it needs from what others read too.
                    true => Box::new(BufReader::with_capacity(1, io::stdin())),
                    false => Box::new(io::stdin().lock()),
                });
            } else {
                let file = match self.options.follow_links {
                    true => std::fs::canonicalize(&name).unwrap_or_else(|_| PathBuf::from(&name)),
                    false => PathBuf::from(&name),
                };
                let opened = match File::open(&file) {
                    Ok(opened) => opened,
                    Err(e) => {
                        eprintln!("sed: can't read {name}: {}", said(&e));
                        self.status = UNREAD;
                        continue;
                    }
                };
                if self.options.in_place.is_some() {
                    self.edit(&name, &file)?;
                }
                self.input.from = Some(Box::new(BufReader::new(opened)));
            }
            self.input.name = name.as_str().into();
            if self.options.separate {
                self.number = 0;
                self.begin_the_ranges();
            }
            return Ok(true);
        }
        self.input.from = None;
        Ok(false)
    }

    /// Have what is printed go to a file that is to take the place of `file`.
    fn edit(&mut self, name: &str, file: &Path) -> Result<(), Failure> {
        let couldnt = |e: io::Error| stopped(format!("couldn't edit {name}: {}", said(&e)));
        if !std::fs::metadata(file).map_err(couldnt)?.is_file() {
            return Err(stopped(format!("couldn't edit {name}: not a regular file")));
        }
        let beside = file.parent().filter(|parent| !parent.as_os_str().is_empty()).unwrap_or(Path::new("."));
        let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let made = beside.join(format!(".{name}.sed-{}", std::process::id()));
        self.out = Output::shared(File::create_new(&made).map_err(couldnt)?);
        self.edited = Some(Edited { file: file.to_path_buf(), made });
        Ok(())
    }

    /// Put what was made of the file being edited in its place.
    fn finish_the_edited(&mut self) -> Result<(), Failure> {
        let Some(Edited { file, made }) = &self.edited else { return Ok(()) };
        let couldnt = |e: io::Error| stopped(format!("cannot rename {}: {}", made.display(), said(&e)));
        self.out.borrow_mut().to.flush().map_err(unwritten)?;
        self.out = self.stdout.clone();
        let permissions = std::fs::metadata(file).map_err(couldnt)?.permissions();
        std::fs::set_permissions(made, permissions).map_err(couldnt)?;
        let kept = self.options.in_place.clone().unwrap_or_default();
        if !kept.is_empty() {
            // A `*` stands for the name of the file, and without one what is given goes
            // behind it. A name with a `/` is one in another folder.
            let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let kept = if kept.contains('*') { kept.replace('*', &name) } else { format!("{name}{kept}") };
            let kept = if kept.contains('/') { PathBuf::from(kept) } else { file.with_file_name(kept) };
            std::fs::rename(file, kept).map_err(couldnt)?;
        }
        std::fs::rename(made, file).map_err(couldnt)?;
        self.edited = None;
        Ok(())
    }

    /// The next line, which there is.
    fn read_line(&mut self) -> Result<Line, Failure> {
        self.number += 1;
        self.substituted = false;
        self.name = self.input.name.clone();
        Ok(self.input.ahead.take().unwrap_or_default())
    }

    fn print(&self, to: &Shared, text: &[u8], ended: bool) -> Result<(), Failure> {
        to.borrow_mut().line(text, ended, self.end).map_err(unwritten)
    }

    fn print_the_space(&self) -> Result<(), Failure> {
        self.print(&self.out, &self.space.text, self.space.ended)
    }

    fn print_text(&self, text: &[u8]) -> Result<(), Failure> {
        self.out.borrow_mut().text(text, self.end).map_err(unwritten)
    }

    /// Print the text of `i` or `c`, whose last line ends as those of the input do.
    fn print_lines(&self, text: &[u8]) -> Result<(), Failure> {
        match text.strip_suffix(b"\n") {
            Some(text) => self.print(&self.out, text, true),
            None => Ok(()),
        }
    }

    fn print_what_was_kept(&mut self) -> Result<(), Failure> {
        for later in std::mem::take(&mut self.later) {
            self.out.borrow_mut().end_the_last(self.end).map_err(unwritten)?;
            match later {
                Later::Text(text) => self.print_text(&text)?,
                Later::Line(text) => self.print(&self.out, &text, true)?,
                Later::File(name) => {
                    // One that cannot be read holds nothing.
                    let mut text = Vec::new();
                    let _ = match name.as_str() {
                        "/dev/stdin" => io::stdin().read_to_end(&mut text),
                        file => File::open(file).and_then(|mut f| f.read_to_end(&mut text)),
                    };
                    self.print_text(&text)?;
                }
            }
        }
        Ok(())
    }

    /// Whether the command at `at` runs for this line.
    fn is_addressed(&mut self, at: usize) -> Result<bool, Failure> {
        let script = self.script.clone();
        let command = &script.commands[at];
        let Some(from) = &command.from else { return Ok(!command.others) };
        let Some(to) = &command.to else { return Ok(self.is_named(from)? != command.others) };
        let range = self.ranges[at];
        let inside = match range {
            Range::Until(line) => {
                if self.number >= line {
                    self.ranges[at] = Range::Behind;
                }
                // Where the commands read past the line it ends at, a number of lines ends
                // here, and a line number did before.
                self.number <= line || !matches!(to, End::At(_))
            }
            Range::UntilNamed => {
                if let End::At(to) = to {
                    if self.is_named(to)? {
                        self.ranges[at] = Range::Behind;
                    }
                }
                true
            }
            Range::Before | Range::Behind if !self.opens(from, range, to)? => false,
            Range::Before | Range::Behind => {
                let until = match to {
                    End::At(Address::Line(line)) => Range::Until(*line),
                    End::At(Address::Last) if self.is_last()? => Range::Until(self.number),
                    End::At(_) => Range::UntilNamed,
                    End::After(lines) => Range::Until(self.number.saturating_add(*lines)),
                    End::Multiple(0) => Range::Until(self.number),
                    End::Multiple(of) => Range::Until((self.number / of + 1).saturating_mul(*of)),
                };
                // One that ends no later than here is this line alone.
                self.ranges[at] = match until {
                    Range::Until(line) if line <= self.number => Range::Behind,
                    until => until,
                };
                true
            }
        };
        Ok(inside != command.others)
    }

    /// Whether a range that is not open opens here. The commands may have read past the line
    /// number that opens it, and then it opens as long as the one that ends it is ahead.
    fn opens(&mut self, from: &Address, range: Range, to: &End) -> Result<bool, Failure> {
        let Address::Line(line) = from else { return self.is_named(from) };
        let is_ahead = !matches!(to, End::At(Address::Line(end)) if *end < self.number);
        Ok(self.number == *line || (range == Range::Before && self.number > *line && is_ahead))
    }

    fn is_named(&mut self, address: &Address) -> Result<bool, Failure> {
        Ok(match address {
            Address::Line(line) => self.number == *line,
            Address::Every(line, step) => self.number >= *line && (self.number - line) % step == 0,
            Address::Last => self.is_last()?,
            Address::Matching(pattern) => {
                let pattern = self.pattern(pattern)?;
                pattern.is_match(&self.space.text).map_err(stopped)?
            }
        })
    }

    /// `pattern`, or the last one that was used where it is empty.
    fn pattern(&mut self, pattern: &Option<Rc<Pattern>>) -> Result<Rc<Pattern>, Failure> {
        if let Some(pattern) = pattern {
            self.last = Some(pattern.clone());
        }
        self.last.clone().ok_or_else(|| wrong("no previous regular expression"))
    }

    fn commands(&mut self) -> Result<After, Failure> {
        let script = self.script.clone();
        let mut at = 0;
        while let Some(command) = script.commands.get(at) {
            let runs = self.is_addressed(at)?;
            at += 1;
            if !runs {
                if let Does::Block(end) = command.does {
                    at = end;
                }
                continue;
            }
            match &command.does {
                Does::Block(_) => {}
                Does::Branch(to, when) => {
                    let goes = match when {
                        When::Always => true,
                        When::Substituted => std::mem::take(&mut self.substituted),
                        When::NotSubstituted => !std::mem::take(&mut self.substituted),
                    };
                    if goes {
                        at = *to;
                    }
                }
                Does::Number => self.print(&self.out, self.number.to_string().as_bytes(), true)?,
                Does::FileName => self.print(&self.out, self.name.as_bytes(), true)?,
                Does::Append(text) => self.later.push(Later::Text(text.clone())),
                Does::Insert(text) => self.print_lines(text)?,
                Does::Change(text) => {
                    // A range is changed as one, at the end of it.
                    let goes_on = matches!(self.ranges[at - 1], Range::Until(_) | Range::UntilNamed);
                    if command.to.is_none() || command.others || !goes_on {
                        self.print_lines(text)?;
                    }
                    return Ok(After::Next);
                }
                Does::Delete => return Ok(After::Next),
                Does::DeleteFirstLine => {
                    let Some(end) = self.end_of_the_first_line() else { return Ok(After::Next) };
                    self.space.text.drain(..=end);
                    return Ok(After::Again);
                }
                Does::Execute(command) if command.is_empty() => {
                    self.space.text = self.execute(&self.space.text.clone(), true)?;
                }
                Does::Execute(command) => {
                    let printed = self.execute(command.as_bytes(), false)?;
                    self.print_text(&printed)?;
                }
                Does::Get => self.space = self.hold.clone(),
                Does::GetAppend => append(&mut self.space, &self.hold, self.end),
                Does::Hold => self.hold = self.space.clone(),
                Does::HoldAppend => append(&mut self.hold, &self.space, self.end),
                Does::Exchange => std::mem::swap(&mut self.space, &mut self.hold),
                Does::List(length) => self.list(length.or(self.options.line_length).unwrap_or(70))?,
                Does::Next => {
                    if !self.is_next()? {
                        return Ok(After::Cycle);
                    }
                    if !self.options.quiet {
                        self.print_the_space()?;
                    }
                    self.print_what_was_kept()?;
                    self.space = self.read_line()?;
                }
                Does::NextAppend => {
                    if !self.is_next()? {
                        return Ok(After::Cycle);
                    }
                    self.print_what_was_kept()?;
                    let next = self.read_line()?;
                    append(&mut self.space, &next, self.end);
                }
                Does::Print => self.print_the_space()?,
                Does::PrintFirstLine => {
                    let end = self.end_of_the_first_line();
                    let first = &self.space.text[..end.unwrap_or(self.space.text.len())];
                    self.print(&self.out, first, end.is_some() || self.space.ended)?;
                }
                Does::Quit(status) => return Ok(After::Quit { status: *status, silently: false }),
                Does::QuitSilently(status) => return Ok(After::Quit { status: *status, silently: true }),
                Does::Read(name) => self.later.push(Later::File(name.clone())),
                Does::ReadLine(name) => {
                    let open = || File::open(name).ok().map(BufReader::new);
                    if let Some(from) = self.read.entry(name.clone()).or_insert_with(open) {
                        let mut line = Vec::new();
                        if from.read_until(self.end, &mut line).is_ok_and(|read| read > 0) {
                            if line.last() == Some(&self.end) {
                                line.pop();
                            }
                            self.later.push(Later::Line(line));
                        }
                    }
                }
                Does::Substitute(s) => self.substitute(s)?,
                Does::Write(to) => self.print(&self.written[*to], &self.space.text, self.space.ended)?,
                Does::WriteFirstLine(to) => {
                    let end = self.end_of_the_first_line();
                    let first = &self.space.text[..end.unwrap_or(self.space.text.len())];
                    self.print(&self.written[*to], first, end.is_some() || self.space.ended)?;
                }
                Does::Translate(Translation::Bytes(bytes)) => {
                    self.space.text.iter_mut().for_each(|byte| *byte = bytes[usize::from(*byte)]);
                }
                Does::Translate(Translation::Characters(each)) => {
                    let mut made = Vec::with_capacity(self.space.text.len());
                    for chunk in self.space.text.utf8_chunks() {
                        let text: String = chunk.valid().chars().map(|c| *each.get(&c).unwrap_or(&c)).collect();
                        made.extend_from_slice(text.as_bytes());
                        made.extend_from_slice(chunk.invalid());
                    }
                    self.space.text = made;
                }
                Does::Empty => self.space.text.clear(),
            }
        }
        Ok(After::Cycle)
    }

    /// Whether `n` and `N` have a line to read, which in a text of its own is one of the
    /// same file or of the next.
    fn is_next(&mut self) -> Result<bool, Failure> {
        match self.options.separate && !self.input.holds_more()? {
            true => Ok(false),
            false => self.is_more(),
        }
    }

    fn end_of_the_first_line(&self) -> Option<usize> {
        memchr::memchr(self.end, &self.space.text)
    }

    /// What `command` prints. Where it takes the place of the pattern space, the newline it
    /// ends with is left out.
    fn execute(&self, command: &[u8], in_place: bool) -> Result<Vec<u8>, Failure> {
        self.stdout.borrow_mut().to.flush().map_err(unwritten)?;
        let line = String::from_utf8_lossy(command).into_owned();
        let mut shell = crate::build::recipe::tools_shell(&line).map_err(|e| stopped(format!("{e:#}")))?;
        let ran = shell.stderr(std::process::Stdio::inherit()).output();
        let mut printed = ran.map_err(|e| stopped(format!("couldn't run a shell: {}", said(&e))))?.stdout;
        if in_place && printed.last() == Some(&self.end) {
            printed.pop();
        }
        Ok(printed)
    }

    /// `l`: the pattern space with no character that is not printed as it is, and a `$` at
    /// its end. A line of the output has `length` characters at most; 0 is no limit.
    fn list(&self, length: usize) -> Result<(), Failure> {
        let mut out: Vec<u8> = Vec::new();
        let mut width = 0;
        for byte in &self.space.text {
            let shown = match byte {
                b'\\' => "\\\\".to_string(),
                7 => "\\a".to_string(),
                8 => "\\b".to_string(),
                12 => "\\f".to_string(),
                b'\n' => "\\n".to_string(),
                b'\r' => "\\r".to_string(),
                b'\t' => "\\t".to_string(),
                11 => "\\v".to_string(),
                b' '..=b'~' => char::from(*byte).to_string(),
                other => format!("\\{other:03o}"),
            };
            if length > 0 && width + shown.len() > length - 1 {
                out.extend([b'\\', self.end]);
                width = 0;
            }
            width += shown.len();
            out.extend_from_slice(shown.as_bytes());
        }
        out.push(b'$');
        self.print(&self.out, &out, true)
    }

    fn substitute(&mut self, s: &Substitution) -> Result<(), Failure> {
        let pattern = self.pattern(&s.pattern)?;
        let names_groups = s.by.iter().any(|piece| matches!(piece, Piece::Group(n) if *n > 0));
        let missing = s.by.iter().find_map(|piece| match piece {
            Piece::Group(n) if *n > pattern.groups => Some(*n),
            _ => None,
        });
        if let Some(missing) = missing {
            return Err(wrong(format!("invalid reference \\{missing} on `s' command's RHS")));
        }
        let text = &self.space.text;
        let mut made: Vec<u8> = Vec::new();
        // How far `text` has been copied, where to look from, how many matches there were and
        // where the last one that was not empty ended.
        let (mut copied, mut from, mut count, mut ended, mut replaced) = (0, 0, 0, None, false);
        while from <= text.len() {
            let Some(groups) = pattern.find(text, from, names_groups).map_err(stopped)? else { break };
            let Some((start, end)) = groups[0] else { break };
            // An empty match where the last one ended is none.
            if start == end && ended == Some(start) {
                from = start + length_of_the_character(text, start);
                continue;
            }
            count += 1;
            if count >= s.from {
                made.extend_from_slice(&text[copied..start]);
                replace(&mut made, &s.by, text, &groups);
                (copied, replaced) = (end, true);
                if !s.all {
                    break;
                }
            }
            if end > start {
                (from, ended) = (end, Some(end));
            } else {
                from = end + length_of_the_character(text, end);
            }
        }
        if !replaced {
            return Ok(());
        }
        made.extend_from_slice(&text[copied..]);
        self.space.text = made;
        self.substituted = true;
        if s.execute {
            self.space.text = self.execute(&self.space.text.clone(), true)?;
        }
        if s.print {
            self.print_the_space()?;
        }
        if let Some(to) = s.write {
            self.print(&self.written[to], &self.space.text, self.space.ended)?;
        }
        Ok(())
    }
}

/// Add `more` to `line`, on a line of its own.
fn append(line: &mut Line, more: &Line, end: u8) {
    line.text.push(end);
    line.text.extend_from_slice(&more.text);
    line.ended = more.ended;
}

/// How many bytes the character at `at` has; 1 where there is none.
fn length_of_the_character(text: &[u8], at: usize) -> usize {
    let longest = &text[at.min(text.len())..text.len().min(at + 4)];
    longest.utf8_chunks().next().and_then(|chunk| chunk.valid().chars().next()).map_or(1, char::len_utf8)
}

/// Add to `made` what a match is replaced `by`, of whose text each group is a part.
fn replace(made: &mut Vec<u8>, by: &[Piece], text: &[u8], groups: &Groups) {
    let (mut all, mut next) = (Case::AsItIs, Case::AsItIs);
    for piece in by {
        let added = match piece {
            Piece::Case(case) => {
                (all, next) = (*case, Case::AsItIs);
                continue;
            }
            Piece::NextCase(case) => {
                next = *case;
                continue;
            }
            Piece::Text(text) => text.as_slice(),
            Piece::Group(n) => groups.get(*n).copied().flatten().map_or(&[][..], |(start, end)| &text[start..end]),
        };
        if all == Case::AsItIs && next == Case::AsItIs {
            made.extend_from_slice(added);
            continue;
        }
        for chunk in added.utf8_chunks() {
            for c in chunk.valid().chars() {
                let case = match std::mem::replace(&mut next, Case::AsItIs) {
                    Case::AsItIs => all,
                    next => next,
                };
                made.extend_from_slice(cased(c, case).encode_utf8(&mut [0; 4]).as_bytes());
            }
            made.extend_from_slice(chunk.invalid());
        }
    }
}

/// `c` in `case`, where that is one character.
fn cased(c: char, case: Case) -> char {
    let one = |mut made: Box<dyn Iterator<Item = char>>| made.next().filter(|_| made.next().is_none()).unwrap_or(c);
    match case {
        Case::Upper => one(Box::new(c.to_uppercase())),
        Case::Lower => one(Box::new(c.to_lowercase())),
        Case::AsItIs => c,
    }
}

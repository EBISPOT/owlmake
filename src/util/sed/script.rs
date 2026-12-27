//! A script of `sed`, read into the commands a run goes through.

use std::collections::HashMap;
use std::rc::Rc;

use super::matcher::{As, Pattern};
use crate::util::pattern::CLASS_IN_NO_BRACKETS;

/// The version of GNU sed whose script this reads, which `v` asks for.
const VERSION: [u32; 3] = [4, 9, 0];

/// A script, or a part of one, and where it was given.
pub struct Part {
    pub text: String,
    /// The file it was read from. A script on the command line has a number instead.
    pub file: Option<String>,
}

/// How a script is read.
#[derive(Clone, Copy, Default)]
pub struct Reading {
    /// Patterns are extended regular expressions (`-E`).
    pub extended: bool,
    /// A line ends at a NUL (`-z`).
    pub null_data: bool,
    /// No command may read or write a file or run one (`--sandbox`).
    pub sandbox: bool,
}

/// What is wrong with a script.
pub struct Wrong {
    pub said: String,
    /// It is wrong as a whole, and not where a part of it stands.
    pub whole: bool,
}

#[derive(Default)]
pub struct Script {
    pub commands: Vec<Command>,
    /// It opens with a line that says what `-n` does (`#n`).
    pub quiet: bool,
    /// Every file its commands write, each once.
    pub written: Vec<String>,
}

pub struct Command {
    pub from: Option<Address>,
    pub to: Option<End>,
    /// It runs for the lines its addresses do not name (`!`).
    pub others: bool,
    pub does: Does,
}

pub enum Address {
    Line(u64),
    /// The line, and each that is a multiple of the step behind it (`1~2`).
    Every(u64, u64),
    Last,
    /// The lines that match; with no pattern, the last one that was used.
    Matching(Option<Rc<Pattern>>),
}

/// Where a range ends.
pub enum End {
    At(Address),
    /// So many lines further on (`+N`).
    After(u64),
    /// At the next line that is a multiple (`~N`).
    Multiple(u64),
}

pub enum Does {
    /// `{`: where the block it opens is not run, the command to go on with.
    Block(usize),
    /// `b`, `t` and `T`: the command to go on with, always, or where a substitution was or
    /// was not made.
    Branch(usize, When),
    Number,
    Append(Rc<[u8]>),
    Insert(Rc<[u8]>),
    Change(Rc<[u8]>),
    Delete,
    DeleteFirstLine,
    /// `e`: the command to run, or the pattern space where it is empty.
    Execute(String),
    FileName,
    Get,
    GetAppend,
    Hold,
    HoldAppend,
    /// `l`, with a line length of its own.
    List(Option<usize>),
    Next,
    NextAppend,
    Print,
    PrintFirstLine,
    Quit(i32),
    QuitSilently(i32),
    Read(String),
    ReadLine(String),
    Substitute(Box<Substitution>),
    /// `w` and `W`: the file by its place in [`Script::written`].
    Write(usize),
    WriteFirstLine(usize),
    Exchange,
    Translate(Translation),
    Empty,
}

/// What `y` writes for each character.
pub enum Translation {
    /// All are ASCII: a byte for each.
    Bytes(Box<[u8; 256]>),
    Characters(HashMap<char, char>),
}

#[derive(Clone, Copy, PartialEq)]
pub enum When {
    Always,
    Substituted,
    NotSubstituted,
}

pub struct Substitution {
    pub pattern: Option<Rc<Pattern>>,
    pub by: Vec<Piece>,
    /// The first match that is replaced.
    pub from: usize,
    /// Every one behind it is too (`g`).
    pub all: bool,
    pub print: bool,
    pub execute: bool,
    pub write: Option<usize>,
}

/// A piece of what a match is replaced by.
pub enum Piece {
    Text(Vec<u8>),
    /// What a group matched; the whole match is 0.
    Group(usize),
    /// `\U`, `\L` and `\E`: the case of all that follows.
    Case(Case),
    /// `\u` and `\l`: the case of the next character.
    NextCase(Case),
}

#[derive(Clone, Copy, PartialEq)]
pub enum Case {
    Upper,
    Lower,
    AsItIs,
}

/// Read the parts of a script, each of which ends its last line.
pub fn read(parts: &[Part], reading: Reading) -> Result<Script, Wrong> {
    let mut text: Vec<char> = Vec::new();
    let mut opens: Vec<usize> = Vec::new();
    for part in parts {
        if !opens.is_empty() {
            text.push('\n');
        }
        opens.push(text.len());
        text.extend(part.text.chars());
    }
    let mut reader = Reader {
        parts,
        opens,
        text,
        at: 0,
        reading,
        script: Script::default(),
        blocks: Vec::new(),
        labels: HashMap::new(),
        jumps: Vec::new(),
    };
    reader.commands()?;
    Ok(reader.script)
}

struct Reader<'a> {
    parts: &'a [Part],
    /// Where each part begins in `text`.
    opens: Vec<usize>,
    text: Vec<char>,
    at: usize,
    reading: Reading,
    script: Script,
    /// The commands that open the blocks we are in, and the part each stands in.
    blocks: Vec<(usize, usize)>,
    labels: HashMap<String, usize>,
    /// The commands that go to a label.
    jumps: Vec<(usize, String)>,
}

/// The two sides of `s` and `y`.
const REGEX: bool = true;
const PLAIN: bool = false;

impl Reader<'_> {
    fn next(&mut self) -> Option<char> {
        let c = *self.text.get(self.at)?;
        self.at += 1;
        Some(c)
    }

    fn peek(&self) -> Option<char> {
        self.text.get(self.at).copied()
    }

    /// The next character that is no blank.
    fn next_word(&mut self) -> Option<char> {
        self.skip_blanks();
        self.next()
    }

    fn skip_blanks(&mut self) {
        while self.peek().is_some_and(|c| c != '\n' && c.is_whitespace()) {
            self.at += 1;
        }
    }

    /// The part of the script the character before `at` stands in.
    fn part(&self) -> usize {
        self.opens.partition_point(|opens| *opens < self.at.max(1)).max(1) - 1
    }

    /// `what` is wrong with what was read last.
    fn wrong<T>(&self, what: impl std::fmt::Display) -> Result<T, Wrong> {
        let part = self.part();
        let read = &self.text[self.opens[part]..self.at];
        let said = match &self.parts[part].file {
            Some(file) => format!("file {file} line {}: {what}", read.iter().filter(|c| **c == '\n').count() + 1),
            None => {
                let bytes: usize = read.iter().map(|c| c.len_utf8()).sum();
                format!("-e expression #{}, char {bytes}: {what}", self.number(part))
            }
        };
        Err(Wrong { said, whole: false })
    }

    /// Which script of the command line a part is.
    fn number(&self, part: usize) -> usize {
        self.parts[..=part].iter().filter(|part| part.file.is_none()).count()
    }

    fn commands(&mut self) -> Result<(), Wrong> {
        if self.text.starts_with(&['#', 'n']) && matches!(self.text.get(2), None | Some('\n')) {
            self.script.quiet = true;
        }
        loop {
            let Some(c) = self.next_word() else { break };
            if c == '\n' || c == ';' {
                continue;
            }
            self.at -= 1;
            self.command()?;
        }
        if let Some((_, part)) = self.blocks.last() {
            let place = match &self.parts[*part].file {
                Some(file) => format!("file {file} line 0"),
                None => format!("-e expression #{}, char 0", self.number(*part)),
            };
            return Err(Wrong { said: format!("{place}: unmatched `{{'"), whole: false });
        }
        for (command, label) in std::mem::take(&mut self.jumps) {
            let Some(to) = self.labels.get(&label) else {
                return Err(Wrong { said: format!("can't find label for jump to `{label}'"), whole: true });
            };
            if let Does::Branch(at, _) = &mut self.script.commands[command].does {
                *at = *to;
            }
        }
        // One that names no label goes to the end.
        let end = self.script.commands.len();
        for command in &mut self.script.commands {
            if let Does::Branch(at, _) = &mut command.does {
                *at = (*at).min(end);
            }
        }
        Ok(())
    }

    fn command(&mut self) -> Result<(), Wrong> {
        let from = self.address(false)?;
        let mut to = None;
        if from.is_some() {
            self.skip_blanks();
            if self.peek() == Some(',') {
                self.at += 1;
                self.skip_blanks();
                to = self.address(true)?;
                if to.is_none() {
                    self.next();
                    return self.wrong("unexpected `,'");
                }
            }
        }
        let from = match from {
            Some(End::At(address)) => Some(address),
            Some(_) => return self.wrong("invalid usage of +N or ~N as first address"),
            None => None,
        };
        let mut c = self.next_word();
        if matches!(from, Some(Address::Line(0))) && !matches!(to, Some(End::At(Address::Matching(_)))) {
            return self.wrong("invalid usage of line address 0");
        }
        let others = c == Some('!');
        if others {
            c = self.next_word();
            if c == Some('!') {
                return self.wrong("multiple `!'s");
            }
        }
        let Some(c) = c.filter(|c| *c != '\n') else { return self.wrong("missing command") };
        let addresses = usize::from(from.is_some()) + usize::from(to.is_some());
        let here = self.script.commands.len();
        let does = match c {
            '#' if addresses > 0 => return self.wrong("comments don't accept any addresses"),
            '#' => {
                while self.next().is_some_and(|c| c != '\n') {}
                return Ok(());
            }
            ':' if addresses > 0 => return self.wrong(": doesn't want any addresses"),
            ':' => {
                let label = self.label();
                if label.is_empty() {
                    return self.wrong("\":\" lacks a label");
                }
                self.labels.insert(label, here);
                return Ok(());
            }
            '}' => {
                let Some((opens, _)) = self.blocks.pop() else { return self.wrong("unexpected `}'") };
                if addresses > 0 {
                    return self.wrong("} doesn't want any addresses");
                }
                self.script.commands[opens].does = Does::Block(here);
                return self.end_of_command();
            }
            '{' => {
                self.blocks.push((here, self.part()));
                Does::Block(here)
            }
            '=' => self.ended(Does::Number)?,
            'd' => self.ended(Does::Delete)?,
            'D' => self.ended(Does::DeleteFirstLine)?,
            'F' => self.ended(Does::FileName)?,
            'g' => self.ended(Does::Get)?,
            'G' => self.ended(Does::GetAppend)?,
            'h' => self.ended(Does::Hold)?,
            'H' => self.ended(Does::HoldAppend)?,
            'n' => self.ended(Does::Next)?,
            'N' => self.ended(Does::NextAppend)?,
            'p' => self.ended(Does::Print)?,
            'P' => self.ended(Does::PrintFirstLine)?,
            'x' => self.ended(Does::Exchange)?,
            'z' => self.ended(Does::Empty)?,
            'a' => Does::Append(self.lines_of_text()?),
            'i' => Does::Insert(self.lines_of_text()?),
            'c' => Does::Change(self.lines_of_text()?),
            'b' | 't' | 'T' => {
                let label = self.label();
                if !label.is_empty() {
                    self.jumps.push((here, label));
                }
                let when = match c {
                    'b' => When::Always,
                    't' => When::Substituted,
                    _ => When::NotSubstituted,
                };
                Does::Branch(usize::MAX, when)
            }
            'q' | 'Q' if addresses > 1 => return self.wrong("command only uses one address"),
            'q' | 'Q' | 'l' => {
                self.skip_blanks();
                let number = self.peek().is_some_and(|c| c.is_ascii_digit()).then(|| self.number_here());
                let status = number.unwrap_or(0) as i32;
                self.ended(match c {
                    'q' => Does::Quit(status),
                    'Q' => Does::QuitSilently(status),
                    _ => Does::List(number.map(|n| n as usize)),
                })?
            }
            'e' | 'r' | 'R' | 'w' | 'W' if self.reading.sandbox => {
                return self.wrong("e/r/w commands disabled in sandbox mode");
            }
            'e' => Does::Execute(self.rest_of_line()),
            'r' => Does::Read(self.file_name()?),
            'R' => Does::ReadLine(self.file_name()?),
            'w' => Does::Write(self.written()?),
            'W' => Does::WriteFirstLine(self.written()?),
            's' => Does::Substitute(Box::new(self.substitution()?)),
            'y' => self.translation()?,
            'v' => {
                let wanted = self.label();
                let wanted = wanted.split('.').map(|n| n.parse::<u32>().ok()).collect::<Option<Vec<u32>>>();
                match wanted {
                    Some(wanted) if wanted.as_slice() > VERSION.as_slice() => {
                        return self.wrong("expected newer version of sed");
                    }
                    _ => return self.end_of_command(),
                }
            }
            other => return self.wrong(format!("unknown command: `{other}'")),
        };
        self.script.commands.push(Command { from, to, others, does });
        Ok(())
    }

    /// `does`, a command that nothing may follow on its line but a `;`, a `}` or a comment.
    fn ended(&mut self, does: Does) -> Result<Does, Wrong> {
        self.end_of_command()?;
        Ok(does)
    }

    fn end_of_command(&mut self) -> Result<(), Wrong> {
        match self.next_word() {
            None | Some('\n' | ';') => Ok(()),
            Some('}' | '#') => {
                self.at -= 1;
                Ok(())
            }
            Some(_) => self.wrong("extra characters after command"),
        }
    }

    /// The address that stands here. One that ends a range (`last`) may be a number of
    /// lines; a first one that is has no meaning.
    fn address(&mut self, last: bool) -> Result<Option<End>, Wrong> {
        let address = match self.peek() {
            Some('$') => {
                self.at += 1;
                Address::Last
            }
            Some(sign @ ('+' | '~')) => {
                self.at += 1;
                self.skip_blanks();
                if !self.peek().is_some_and(|c| c.is_ascii_digit()) {
                    return self.wrong("expected number after +/~");
                }
                let lines = self.number_here();
                return Ok(Some(if sign == '+' { End::After(lines) } else { End::Multiple(lines) }));
            }
            Some('0'..='9') => {
                let line = self.number_here();
                self.skip_blanks();
                if self.peek() == Some('~') && !last {
                    self.at += 1;
                    self.skip_blanks();
                    match self.number_here() {
                        0 => Address::Line(line),
                        step => Address::Every(line, step),
                    }
                } else {
                    Address::Line(line)
                }
            }
            Some(delimiter @ ('/' | '\\')) => {
                self.at += 1;
                let delimiter = if delimiter == '\\' { self.next().unwrap_or('\n') } else { delimiter };
                let Some(pattern) = self.up_to(delimiter, REGEX) else {
                    return self.wrong("unterminated address regex");
                };
                let mut flags = As::default();
                loop {
                    self.skip_blanks();
                    match self.peek() {
                        Some('I') => flags.either_case = true,
                        Some('M') => flags.lines = true,
                        _ => break,
                    }
                    self.at += 1;
                }
                Address::Matching(self.pattern(&pattern, flags)?)
            }
            _ => return Ok(None),
        };
        Ok(Some(End::At(address)))
    }

    /// The number that stands here; 0 where none does.
    fn number_here(&mut self) -> u64 {
        let mut number = 0u64;
        while let Some(digit) = self.peek().and_then(|c| c.to_digit(10)) {
            number = number.saturating_mul(10).saturating_add(digit.into());
            self.at += 1;
        }
        number
    }

    /// A label: what stands here up to a blank, a `;` or a `}`.
    fn label(&mut self) -> String {
        self.skip_blanks();
        let mut label = String::new();
        while let Some(c) = self.peek().filter(|c| !c.is_whitespace() && *c != ';' && *c != '}') {
            label.push(c);
            self.at += 1;
        }
        label
    }

    fn rest_of_line(&mut self) -> String {
        self.skip_blanks();
        let mut rest = String::new();
        while let Some(c) = self.next().filter(|c| *c != '\n') {
            rest.push(c);
        }
        rest
    }

    /// The name of a file, which is all the rest of the line.
    fn file_name(&mut self) -> Result<String, Wrong> {
        self.skip_blanks();
        if matches!(self.peek(), None | Some('\n')) {
            return self.wrong("missing filename in r/R/w/W commands");
        }
        Ok(self.rest_of_line())
    }

    /// A file the script writes, by its place among them.
    fn written(&mut self) -> Result<usize, Wrong> {
        let name = self.file_name()?;
        let written = &mut self.script.written;
        Ok(written.iter().position(|other| *other == name).unwrap_or_else(|| {
            written.push(name);
            written.len() - 1
        }))
    }

    /// The text of `a`, `i` and `c`: the rest of the line, or the lines after a `\` that
    /// ends it. A `\` at the end of a line has the text go on, and any other is left out.
    fn lines_of_text(&mut self) -> Result<Rc<[u8]>, Wrong> {
        self.skip_blanks();
        match self.peek() {
            None | Some('\n') => return self.wrong("expected \\ after `a', `c' or `i'"),
            Some('\\') => {
                self.at += 1;
                let opens = self.at;
                self.skip_blanks();
                match self.peek() {
                    Some('\n') => self.at += 1,
                    // The blanks belong to the text, and the first character stands for
                    // itself.
                    _ => {
                        self.at = opens;
                        if let Some(first) = self.peek().filter(|c| *c != '\\') {
                            self.at += 1;
                            return Ok(self.text_after(first.to_string().into_bytes()));
                        }
                        if self.peek().is_none() {
                            return Ok(Rc::from([]));
                        }
                    }
                }
            }
            Some(_) => {}
        }
        Ok(self.text_after(Vec::new()))
    }

    /// The text from here to the end of its last line, behind `text`.
    fn text_after(&mut self, mut text: Vec<u8>) -> Rc<[u8]> {
        while let Some(c) = self.next().filter(|c| *c != '\n') {
            if c != '\\' {
                push(&mut text, c);
                continue;
            }
            match self.next() {
                None => break,
                Some('\n') => text.push(b'\n'),
                Some(c) => {
                    self.at -= 1;
                    match self.escaped() {
                        Some(byte) => text.push(byte),
                        None => {
                            self.at += 1;
                            push(&mut text, c);
                        }
                    }
                }
            }
        }
        text.push(b'\n');
        text.into()
    }

    /// The character the escape that stands here behind a `\` is, or `None` for one that
    /// is no escape.
    fn escaped(&mut self) -> Option<u8> {
        let rest = &self.text[self.at..];
        let (byte, read) = escape(rest)?;
        self.at += read;
        Some(byte)
    }

    /// What stands here up to `delimiter`, which goes with it. A `\` keeps a delimiter from
    /// ending it and is left out ahead of one, and so do the brackets of a pattern, in which
    /// a `\` stays. `None` where the line ends first.
    fn up_to(&mut self, delimiter: char, regex: bool) -> Option<String> {
        let mut out = String::new();
        if delimiter == '\n' || delimiter == '\\' {
            return None;
        }
        while let Some(c) = self.next() {
            if c == delimiter {
                return Some(out);
            }
            if c == '\n' {
                self.at -= 1;
                return None;
            }
            if c == '[' && regex {
                self.brackets(&mut out)?;
                continue;
            }
            if c != '\\' {
                out.push(c);
                continue;
            }
            match self.next()? {
                'n' if regex => out.push('\n'),
                '\n' => out.push('\n'),
                c if c == delimiter && (regex || c != '&') => out.push(c),
                c => out.extend(['\\', c]),
            }
        }
        None
    }

    /// The bracket expression whose `[` was read last, added to `out` with it. `None` where
    /// the line ends first.
    fn brackets(&mut self, out: &mut String) -> Option<()> {
        out.push('[');
        let mut opens = true;
        loop {
            let c = self.next()?;
            if c == '\n' {
                self.at -= 1;
                return None;
            }
            out.push(c);
            match c {
                '^' if opens && out.ends_with("[^") => continue,
                ']' if !opens => return Some(()),
                // `[:alpha:]` ends with its own bracket.
                '[' => {
                    if let Some(kind) = self.peek().filter(|c| matches!(c, ':' | '.' | '=')) {
                        self.at += 1;
                        out.push(kind);
                        loop {
                            let c = self.next().filter(|c| *c != '\n')?;
                            out.push(c);
                            if c == kind && self.peek() == Some(']') {
                                self.at += 1;
                                out.push(']');
                                break;
                            }
                        }
                    }
                }
                _ => {}
            }
            opens = false;
        }
    }

    /// The delimiter of `s` and `y`, which is the character that stands here.
    fn delimiter(&mut self) -> Result<Option<char>, Wrong> {
        match self.next() {
            Some(c) if !c.is_ascii() => self.wrong("delimiter character is not a single-byte character"),
            Some('\n' | '\\') => {
                self.at -= 1;
                Ok(None)
            }
            other => Ok(other),
        }
    }

    /// The pattern `text` is, `None` for an empty one, with the `flags` that stand after it.
    fn pattern(&mut self, text: &str, flags: As) -> Result<Option<Rc<Pattern>>, Wrong> {
        if text.is_empty() {
            return match flags.either_case || flags.lines {
                true => self.wrong("cannot specify modifiers on empty regexp"),
                false => Ok(None),
            };
        }
        let Some(text) = unescaped(text) else {
            return self.wrong("owlmake's sed reads no pattern with a byte that is part of no character");
        };
        let Reading { extended, null_data, .. } = self.reading;
        match Pattern::new(&text, As { extended, null_data, ..flags }) {
            Ok(pattern) => Ok(Some(Rc::new(pattern))),
            Err(said) if said == CLASS_IN_NO_BRACKETS => Err(Wrong { said, whole: true }),
            Err(e) => self.wrong(e),
        }
    }

    fn substitution(&mut self) -> Result<Substitution, Wrong> {
        const UNTERMINATED: &str = "unterminated `s' command";
        let Some(delimiter) = self.delimiter()? else { return self.wrong(UNTERMINATED) };
        let Some(pattern) = self.up_to(delimiter, REGEX) else { return self.wrong(UNTERMINATED) };
        let Some(by) = self.up_to(delimiter, PLAIN) else { return self.wrong(UNTERMINATED) };
        let by = replacement(&by).or_else(|e| self.wrong(e))?;
        let mut s = Substitution { pattern: None, by, from: 1, all: false, print: false, execute: false, write: None };
        let (mut flags, mut numbered) = (As::default(), false);
        loop {
            match self.next_word() {
                Some('i' | 'I') => flags.either_case = true,
                Some('m' | 'M') => flags.lines = true,
                Some('e') if self.reading.sandbox => return self.wrong("e/r/w commands disabled in sandbox mode"),
                Some('e') => s.execute = true,
                Some('p') if s.print => return self.wrong("multiple `p' options to `s' command"),
                Some('p') => s.print = true,
                Some('g') if s.all => return self.wrong("multiple `g' options to `s' command"),
                Some('g') => s.all = true,
                Some('w') if self.reading.sandbox => return self.wrong("e/r/w commands disabled in sandbox mode"),
                Some('w') => {
                    s.write = Some(self.written()?);
                    break;
                }
                Some('0'..='9') => {
                    self.at -= 1;
                    s.from = self.number_here() as usize;
                    if numbered {
                        return self.wrong("multiple number options to `s' command");
                    }
                    if s.from == 0 {
                        return self.wrong("number option to `s' command may not be zero");
                    }
                    numbered = true;
                }
                Some('}' | '#') => {
                    self.at -= 1;
                    break;
                }
                None | Some('\n' | ';') => break,
                Some(_) => return self.wrong("unknown option to `s'"),
            }
        }
        s.pattern = self.pattern(&pattern, flags)?;
        let named = s.by.iter().filter_map(|piece| if let Piece::Group(n) = piece { Some(*n) } else { None }).max();
        if let (Some(named), Some(pattern)) = (named, &s.pattern) {
            if named > pattern.groups {
                return self.wrong(format!("invalid reference \\{named} on `s' command's RHS"));
            }
        }
        Ok(s)
    }

    fn translation(&mut self) -> Result<Does, Wrong> {
        const UNTERMINATED: &str = "unterminated `y' command";
        let Some(delimiter) = self.delimiter()? else { return self.wrong(UNTERMINATED) };
        let Some(from) = self.up_to(delimiter, PLAIN) else { return self.wrong(UNTERMINATED) };
        let Some(to) = self.up_to(delimiter, PLAIN) else { return self.wrong(UNTERMINATED) };
        let (from, to) = (characters(&from), characters(&to));
        if from.len() != to.len() {
            return self.wrong("strings for `y' command are different lengths");
        }
        let mut each = HashMap::new();
        for (from, to) in from.into_iter().zip(to) {
            each.entry(from).or_insert(to);
        }
        let translation = match each.iter().all(|(from, to)| from.is_ascii() && to.is_ascii()) {
            true => {
                let mut bytes: Box<[u8; 256]> = Box::new(std::array::from_fn(|byte| byte as u8));
                each.iter().for_each(|(from, to)| bytes[*from as usize] = *to as u8);
                Translation::Bytes(bytes)
            }
            false => Translation::Characters(each),
        };
        self.ended(Does::Translate(translation))
    }
}

fn push(text: &mut Vec<u8>, c: char) {
    text.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
}

/// The character that the escape at the start of `text` is, behind its `\`, and how many
/// characters the escape is. A number is one of a byte.
fn escape(text: &[char]) -> Option<(u8, usize)> {
    let number = |radix: u32, most: usize| -> Option<(u8, usize)> {
        let digits: Vec<u32> = text[1..].iter().take(most).map_while(|c| c.to_digit(radix)).collect();
        // With no digit the letter is itself.
        Some(match digits.is_empty() {
            true => (text[0] as u8, 1),
            false => (digits.iter().fold(0, |number, digit| number * radix + digit) as u8, 1 + digits.len()),
        })
    };
    match text.first()? {
        'a' => Some((7, 1)),
        'f' => Some((12, 1)),
        'n' => Some((b'\n', 1)),
        'r' => Some((b'\r', 1)),
        't' => Some((b'\t', 1)),
        'v' => Some((11, 1)),
        'c' => match text.get(1) {
            Some(c) if c.is_ascii() => Some((c.to_ascii_uppercase() as u8 ^ 0x40, 2)),
            _ => Some((b'\\', 1)),
        },
        'd' => number(10, 3),
        'o' => number(8, 3),
        'x' => number(16, 2),
        _ => None,
    }
}

/// `pattern` with each escape that is a character as that character, or `None` where the
/// bytes they name are no text.
fn unescaped(pattern: &str) -> Option<String> {
    let text: Vec<char> = pattern.chars().collect();
    let mut out: Vec<u8> = Vec::new();
    let mut at = 0;
    while at < text.len() {
        if text[at] == '\\' && at + 1 < text.len() {
            match escape(&text[at + 1..]) {
                Some((byte, read)) => {
                    out.push(byte);
                    at += 1 + read;
                }
                None => {
                    out.push(b'\\');
                    push(&mut out, text[at + 1]);
                    at += 2;
                }
            }
            continue;
        }
        push(&mut out, text[at]);
        at += 1;
    }
    String::from_utf8(out).ok()
}

/// What `s` replaces a match by.
fn replacement(text: &str) -> Result<Vec<Piece>, String> {
    let text: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut plain: Vec<u8> = Vec::new();
    let mut at = 0;
    while at < text.len() {
        let c = text[at];
        at += 1;
        let piece = match (c, text.get(at)) {
            ('&', _) => Piece::Group(0),
            ('\\', Some(&next)) => {
                let read = at;
                at += 1;
                match next {
                    '0'..='9' => Piece::Group(next as usize - '0' as usize),
                    'U' => Piece::Case(Case::Upper),
                    'L' => Piece::Case(Case::Lower),
                    'E' => Piece::Case(Case::AsItIs),
                    'u' => Piece::NextCase(Case::Upper),
                    'l' => Piece::NextCase(Case::Lower),
                    'c' if text.get(at) == Some(&'\\') && text.get(at + 1) != Some(&'\\') => {
                        return Err("recursive escaping after \\c not allowed".to_string());
                    }
                    next => {
                        match escape(&text[read..]) {
                            Some((byte, length)) => {
                                plain.push(byte);
                                at = read + length;
                            }
                            None => push(&mut plain, next),
                        }
                        continue;
                    }
                }
            }
            _ => {
                push(&mut plain, c);
                continue;
            }
        };
        if !plain.is_empty() {
            out.push(Piece::Text(std::mem::take(&mut plain)));
        }
        out.push(piece);
    }
    if !plain.is_empty() {
        out.push(Piece::Text(plain));
    }
    Ok(out)
}

/// The characters one side of `y` lists.
fn characters(text: &str) -> Vec<char> {
    let text: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut at = 0;
    while at < text.len() {
        if text[at] != '\\' || at + 1 == text.len() {
            out.push(text[at]);
            at += 1;
            continue;
        }
        let (c, read) = escape(&text[at + 1..]).map_or((text[at + 1], 1), |(byte, read)| (byte as char, read));
        out.push(c);
        at += 1 + read;
    }
    out
}

//! `om gzip`, and `om gunzip` and `om zcat`, which are `gzip -d` and
//! `gzip -d -c`.
//!
//! Three parts: the command line ([`parse`]), the reader of gzip members
//! ([`Run::expand`]), and the per-operand bookkeeping around both — which file
//! is read, which is written, what happens to each afterwards
//! ([`Run::file`], [`Run::stdin`]). Deflating is [`deflate`](super::deflate)'s,
//! and inflating and the checksums are flate2's.

use std::io::{IsTerminal, Read, Write};

const OK: i32 = 0;
const ERROR: i32 = 1;
const WARNING: i32 = 2;

/// The compression level when none is given.
const DEFAULT_LEVEL: u32 = 6;

/// The window a member is expanded through: output leaves in pieces of this
/// size, and at the end of each member.
const WINDOW: usize = 0x8000;

/// The flag of a header that holds the name of the file.
const ORIG_NAME: u8 = 0x08;

/// The longest suffix `-S` takes.
const MAX_SUFFIX: usize = 30;

/// Run `gzip`. `args` are the arguments after `gzip`.
///
/// Each operand is a file to compress to `<file>.gz`, or under `-d` a
/// `<file>.gz` to expand to `<file>`; the output takes the input's permissions
/// and modification time, and the input is then removed. `-` is standard
/// input, written to standard output, and so is the absence of any operand.
/// An operand that fails does not stop the ones after it, except where the
/// data itself is damaged: a truncated or corrupt member ends the run.
///
/// The exit status is 0, or 2 when the worst that happened was a warning (an
/// operand passed over, bytes after the last member ignored), or 1 for an
/// error.
///
/// Options, which may be combined (`-dc`, `-dcf`), follow or precede the
/// operands, and end at `--`. A long option may be cut short to any prefix
/// that names only it.
///
/// * `-c`, `--stdout`, `--to-stdout` — write to standard output and leave the
///   inputs alone.
/// * `-d`, `--decompress`, `--uncompress` — expand. A named file must end in
///   `.gz`, `.z`, `-gz`, `-z`, `_z`, `.tgz` or `.taz` (the last two become
///   `.tar`) or in the `-S` suffix, in any letter case, unless `-c` is given.
///   A file that does not exist is looked for with a suffix added. Members
///   that follow one another are expanded in turn; zero bytes after the last
///   are ignored, and anything else after it is ignored with a warning.
/// * `-f`, `--force` — replace an output file that exists, compress a file
///   that already has a compressed suffix, read through a symbolic link, and
///   take a file that has other hard links. With `-d` and `-c`, bytes that
///   are not gzip are copied to the output as they are.
/// * `-k`, `--keep` — do not remove the inputs.
/// * `-n`, `--no-name` — compressing: write no file name and no time in the
///   header, so the same bytes compress to the same file.
/// * `-N`, `--name` — expanding: name the output after the name stored in the
///   member, and give it the stored time.
/// * `-q`, `--quiet`, `--silent` — say nothing about warnings.
/// * `-v`, `--verbose` — report each file and its compression ratio on
///   standard error.
/// * `-t`, `--test` — expand, check and write nothing.
/// * `-S SUF`, `--suffix=SUF` — the suffix in place of `.gz`.
/// * `-1` to `-9`, `--fast`, `--best` — the compression level; 6 when none is
///   given.
/// * `-a`, `--ascii` — accepted with a note: input is always read as bytes.
/// * `--synchronous` — flush each output file to disk before its input is
///   removed.
///
/// `-h`, `--help` prints the options. `-l`, `-r`, `-b`, `-Z`, `-V`, `-L` and
/// `--rsyncable` are refused by name. No setting is read from the environment.
///
/// A member is written as `1f 8b 08 FLG MTIME XFL OS=3`. For a named input
/// file FLG carries the FNAME bit and the file's base name follows the header
/// NUL-terminated, with MTIME the file's modification time; for standard input
/// no name is written and MTIME is its modification time when it is a regular
/// file, else 0.
pub fn gzip_main(args: &[String]) -> i32 {
    let (options, files) = match parse(args) {
        Ok(parsed) => parsed,
        Err(status) => return status,
    };
    let mut run = Run { o: &options, status: OK };
    let outcome = if files.is_empty() {
        run.stdin()
    } else {
        files.iter().try_for_each(|f| if f == "-" { run.stdin() } else { run.file(f) })
    };
    let flushed = std::io::stdout().flush();
    match outcome {
        Err(Abort) => ERROR,
        Ok(()) if flushed.is_err() => ERROR,
        Ok(()) => run.status,
    }
}

struct Options {
    decompress: bool,
    to_stdout: bool,
    keep: bool,
    force: bool,
    test: bool,
    /// `-N` (true) or `-n` (false), whichever came last.
    name: Option<bool>,
    verbose: bool,
    quiet: bool,
    synchronous: bool,
    level: u32,
    suffix: String,
}

/// The options with a one-letter spelling; `S` and `b` take a value.
const SHORT: &str = "acdfhklLnNqrStvVZb123456789";

/// Options with no one-letter spelling, as the letters [`apply`] knows them by.
const SYNCHRONOUS: char = '\u{1}';
const RSYNCABLE: char = '\u{2}';

/// The long options, each with the letter it is another spelling of.
const LONG: [(&str, char); 25] = [
    ("ascii", 'a'),
    ("to-stdout", 'c'),
    ("stdout", 'c'),
    ("decompress", 'd'),
    ("uncompress", 'd'),
    ("force", 'f'),
    ("help", 'h'),
    ("keep", 'k'),
    ("list", 'l'),
    ("license", 'L'),
    ("no-name", 'n'),
    ("name", 'N'),
    ("quiet", 'q'),
    ("silent", 'q'),
    ("synchronous", SYNCHRONOUS),
    ("recursive", 'r'),
    ("suffix", 'S'),
    ("test", 't'),
    ("verbose", 'v'),
    ("version", 'V'),
    ("fast", '1'),
    ("best", '9'),
    ("lzw", 'Z'),
    ("bits", 'b'),
    ("rsyncable", RSYNCABLE),
];

fn takes_value(option: char) -> bool {
    matches!(option, 'S' | 'b')
}

fn usage(message: String) -> i32 {
    eprintln!("gzip: {message}\nTry `gzip --help' for more information.");
    ERROR
}

const HELP: &str = "\
Usage: gzip [OPTION]... [FILE]...
Compress or uncompress FILEs (by default, compress FILES in-place).

  -c, --stdout      write on standard output, keep original files unchanged
  -d, --decompress  decompress
  -f, --force       force overwrite of output file and compress links
  -h, --help        give this help
  -k, --keep        keep (don't delete) input files
  -n, --no-name     do not save or restore the original name and timestamp
  -N, --name        save or restore the original name and timestamp
  -q, --quiet       suppress all warnings
  -S, --suffix=SUF  use suffix SUF on compressed files
      --synchronous flush each output file to disk
  -t, --test        test compressed file integrity
  -v, --verbose     verbose mode
  -1, --fast        compress faster
  -9, --best        compress better

With no FILE, or when FILE is -, read standard input.
";

/// Read a command line into its options and its operands, or report what is
/// wrong with it and give the exit status.
fn parse(args: &[String]) -> Result<(Options, Vec<String>), i32> {
    let mut o = Options {
        decompress: false,
        to_stdout: false,
        keep: false,
        force: false,
        test: false,
        name: None,
        verbose: false,
        quiet: false,
        synchronous: false,
        level: DEFAULT_LEVEL,
        suffix: ".gz".to_string(),
    };
    let mut files = Vec::new();
    let mut rest = args.iter();
    let mut operands_only = false;
    while let Some(a) = rest.next() {
        if operands_only || a == "-" || !a.starts_with('-') {
            files.push(a.clone());
        } else if a == "--" {
            operands_only = true;
        } else if let Some(long) = a.strip_prefix("--") {
            let (name, value) = match long.split_once('=') {
                Some((n, v)) => (n, Some(v)),
                None => (long, None),
            };
            let (full, option) = long_option(name)?;
            if takes_value(option) {
                let value = match value {
                    Some(v) => v,
                    None => rest.next().ok_or_else(|| usage(format!("option '--{full}' requires an argument")))?,
                };
                apply(&mut o, option, value)?;
            } else if value.is_some() {
                return Err(usage(format!("option '--{full}' doesn't allow an argument")));
            } else {
                apply(&mut o, option, "")?;
            }
        } else {
            let cluster = &a[1..];
            for (at, option) in cluster.char_indices() {
                if !SHORT.contains(option) {
                    return Err(usage(format!("invalid option -- '{option}'")));
                }
                if takes_value(option) {
                    let attached = &cluster[at + option.len_utf8()..];
                    let value = if attached.is_empty() {
                        rest.next().ok_or_else(|| usage(format!("option requires an argument -- '{option}'")))?
                    } else {
                        attached
                    };
                    apply(&mut o, option, value)?;
                    break;
                }
                apply(&mut o, option, "")?;
            }
        }
    }
    Ok((o, files))
}

/// The long option `name` spells, whole or cut short: its full name and its
/// letter.
fn long_option(name: &str) -> Result<(&'static str, char), i32> {
    if let Some(exact) = LONG.iter().find(|(n, _)| *n == name) {
        return Ok(*exact);
    }
    let candidates: Vec<(&'static str, char)> = LONG.iter().filter(|(n, _)| n.starts_with(name)).copied().collect();
    match candidates.first() {
        None => Err(usage(format!("unrecognized option '--{name}'"))),
        Some(first) if candidates.iter().all(|(_, option)| *option == first.1) => Ok(*first),
        Some(_) => {
            let all: Vec<String> = candidates.iter().map(|(n, _)| format!("'--{n}'")).collect();
            Err(usage(format!("option '--{name}' is ambiguous; possibilities: {}", all.join(" "))))
        }
    }
}

fn apply(o: &mut Options, option: char, value: &str) -> Result<(), i32> {
    match option {
        'a' => eprintln!("gzip: option --ascii ignored on this system"),
        'c' => o.to_stdout = true,
        'd' => o.decompress = true,
        'f' => o.force = true,
        'k' => o.keep = true,
        'n' => o.name = Some(false),
        'N' => o.name = Some(true),
        'q' => {
            o.quiet = true;
            o.verbose = false;
        }
        'v' => {
            o.verbose = true;
            o.quiet = false;
        }
        't' => {
            o.test = true;
            o.decompress = true;
            o.to_stdout = true;
        }
        'S' => {
            if value.is_empty() || value.len() > MAX_SUFFIX {
                eprintln!("gzip: invalid suffix '{value}'");
                return Err(ERROR);
            }
            o.suffix = value.to_string();
        }
        '1'..='9' => o.level = option as u32 - '0' as u32,
        SYNCHRONOUS => o.synchronous = true,
        'h' => {
            print!("{HELP}");
            return Err(OK);
        }
        _ => {
            let spelling = match option {
                'l' => "-l, --list",
                'r' => "-r, --recursive",
                'b' => "-b, --bits",
                'Z' => "-Z, --lzw",
                'V' => "-V, --version",
                'L' => "-L, --license",
                _ => "--rsyncable",
            };
            eprintln!("gzip: option {spelling} is not implemented");
            return Err(ERROR);
        }
    }
    Ok(())
}

/// The run is over: the message is out and the exit status is 1.
struct Abort;

/// One input being expanded.
struct Input<'a> {
    data: &'a [u8],
    /// The name messages give it.
    name: &'a str,
    /// Whether bytes that are not gzip are copied through.
    copy: bool,
}

/// What stands at a position of an input.
enum Method {
    Member(Header),
    /// Bytes to copy through as they are, to the end of the input.
    Copy,
}

struct Header {
    /// Where the compressed data starts, from the start of the input.
    body: usize,
    name: Option<Vec<u8>>,
    mtime: u32,
}

enum HeaderError {
    Eof,
    Method(u8),
    Encrypted,
    Flags(u8),
    Checksum { stored: u16, computed: u16 },
}

enum Next {
    Method(Method),
    /// An error is reported and this input is given up.
    Failed,
    /// What is left of the input is not for reading.
    End,
}

/// Bytes in and out of one input, for the ratio `-v` reports.
#[derive(Default)]
struct Counts {
    /// Compressed data read, headers and trailers apart.
    packed: u64,
    expanded: u64,
}

enum Sink {
    Stdout,
    File(std::fs::File),
    Discard,
}

struct Run<'a> {
    o: &'a Options,
    status: i32,
}

impl Run<'_> {
    fn error(&mut self, message: String) {
        eprintln!("gzip: {message}");
        self.status = ERROR;
    }

    /// Report something that leaves the exit status at 2 if nothing worse
    /// happens. `mid_line` is for a message that may arrive while `-v` has a
    /// line open, and so starts a new one.
    fn warn(&mut self, message: String, mid_line: bool) {
        if !self.o.quiet {
            eprintln!("{}gzip: {message}", if mid_line { "\n" } else { "" });
        }
        if self.status == OK {
            self.status = WARNING;
        }
    }

    /// Report damaged data in `name` and end the run.
    fn damaged(&mut self, name: &str, what: &str) -> Abort {
        eprintln!("\ngzip: {name}: {what}");
        Abort
    }

    fn put(&mut self, sink: &mut Sink, to: &str, bytes: &[u8]) -> Result<(), Abort> {
        let written = match sink {
            Sink::Stdout => std::io::stdout().write_all(bytes),
            Sink::File(f) => f.write_all(bytes),
            Sink::Discard => Ok(()),
        };
        written.map_err(|e| {
            if e.kind() != std::io::ErrorKind::BrokenPipe {
                eprintln!("gzip: {to}: {}", os_text(&e));
            }
            Abort
        })
    }

    /// Compress or expand standard input to standard output.
    fn stdin(&mut self) -> Result<(), Abort> {
        let o = self.o;
        if !o.force {
            let (terminal, action) = if o.decompress {
                (std::io::stdin().is_terminal(), "read from")
            } else {
                (std::io::stdout().is_terminal(), "written to")
            };
            if terminal {
                eprintln!(
                    "gzip: compressed data not {action} a terminal. Use -f to force {}compression.",
                    if o.decompress { "de" } else { "" }
                );
                return Err(Abort);
            }
        }
        let mut data = Vec::new();
        if let Err(e) = std::io::stdin().read_to_end(&mut data) {
            eprintln!("gzip: stdin: {}", os_text(&e));
            return Err(Abort);
        }
        let mut sink = if o.test { Sink::Discard } else { Sink::Stdout };
        if o.decompress {
            let input = Input { data: &data, name: "stdin", copy: o.force };
            let first = match self.method(&input, 0, true)? {
                Next::Method(m) => m,
                Next::Failed | Next::End => return Ok(()),
            };
            let whole = self.expand(&input, first, &mut sink, "stdout", &mut Counts::default())?;
            if whole && o.verbose && o.test {
                eprintln!(" OK");
            }
        } else {
            let mtime = match stdin_metadata() {
                Some(m) if o.name != Some(false) => header_time(&m),
                _ => 0,
            };
            let member = member(&data, mtime, None, o.level);
            self.put(&mut sink, "stdout", &member)?;
            if o.verbose {
                eprintln!("{}", ratio(data.len() as i64 - (member.len() as i64 - 18), data.len() as u64));
            }
        }
        Ok(())
    }

    /// Compress or expand the file `name`.
    fn file(&mut self, name: &str) -> Result<(), Abort> {
        let o = self.o;
        // A symbolic link is read through only when its own name is not what
        // the output is named after, or under `-f`.
        let follow = o.to_stdout || o.force;
        let stat = |p: &str| if follow { std::fs::metadata(p) } else { std::fs::symlink_metadata(p) };
        let (path, meta) = match stat(name) {
            Ok(m) => (name.to_string(), m),
            Err(e) if o.decompress && e.kind() == std::io::ErrorKind::NotFound && known_suffix(name, &o.suffix).is_none() => {
                let mut found = None;
                for suffix in [o.suffix.as_str(), ".gz", ".z", "-z", ".Z"] {
                    let candidate = format!("{name}{suffix}");
                    match stat(&candidate) {
                        Ok(m) => {
                            found = Some((candidate, m));
                            break;
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                        Err(e) => {
                            self.error(format!("{candidate}: {}", os_text(&e)));
                            return Ok(());
                        }
                    }
                }
                match found {
                    Some(found) => found,
                    None => {
                        self.error(format!("{name}{}: {}", o.suffix, os_text(&e)));
                        return Ok(());
                    }
                }
            }
            Err(e) => {
                self.error(format!("{name}: {}", os_text(&e)));
                return Ok(());
            }
        };
        if meta.file_type().is_symlink() {
            self.error(format!("{path}: Too many levels of symbolic links"));
            return Ok(());
        }
        if meta.is_dir() {
            self.warn(format!("{path} is a directory -- ignored"), false);
            return Ok(());
        }
        let mut output = None;
        if !o.to_stdout {
            if !meta.is_file() {
                self.warn(format!("{path} is not a directory or a regular file - ignored"), false);
                return Ok(());
            }
            let others = other_links(&meta);
            if !o.force && others > 0 {
                self.warn(format!(
                    "{path} has {others} other link{} -- file ignored",
                    if others == 1 { "" } else { "s" }
                ), false);
                return Ok(());
            }
            let suffix = known_suffix(&path, &o.suffix);
            output = Some(if o.decompress {
                let Some(len) = suffix else {
                    if o.verbose || !o.quiet {
                        self.warn(format!("{path}: unknown suffix -- ignored"), false);
                    }
                    return Ok(());
                };
                let (stem, tail) = path.split_at(path.len() - len);
                if tail.eq_ignore_ascii_case(".tgz") || tail.eq_ignore_ascii_case(".taz") {
                    format!("{stem}.tar")
                } else {
                    stem.to_string()
                }
            } else {
                if let (Some(len), false) = (suffix, o.force) {
                    if o.verbose || !o.quiet {
                        eprintln!("gzip: {path} already has {} suffix -- unchanged", &path[path.len() - len..]);
                    }
                    return Ok(());
                }
                format!("{path}{}", o.suffix)
            });
        }
        let data = match std::fs::read(&path) {
            Ok(d) => d,
            Err(e) => {
                self.error(format!("{path}: {}", os_text(&e)));
                return Ok(());
            }
        };

        // What the input starts with decides whether there is anything to
        // write, and under `-N` what the output is called.
        let input = Input { data: &data, name: &path, copy: o.force && o.to_stdout };
        let mut first = None;
        let mut mtime = meta.modified().ok();
        if o.decompress {
            let method = match self.method(&input, 0, true)? {
                Next::Method(m) => m,
                Next::Failed | Next::End => return Ok(()),
            };
            if let (Method::Member(header), Some(true)) = (&method, o.name) {
                if let (Some(stored), Some(out)) = (&header.name, output.as_mut()) {
                    let stored = String::from_utf8_lossy(stored);
                    let base = stored.rsplit('/').next().unwrap_or("");
                    if !base.is_empty() {
                        let dir = out.rfind('/').map_or(0, |slash| slash + 1);
                        out.truncate(dir);
                        out.push_str(base);
                    }
                }
                if header.mtime != 0 {
                    mtime = Some(std::time::UNIX_EPOCH + std::time::Duration::from_secs(header.mtime as u64));
                }
            }
            first = Some(method);
        }

        let mut sink = match &output {
            _ if o.test => Sink::Discard,
            None => Sink::Stdout,
            Some(out) => {
                if std::fs::symlink_metadata(out).is_ok() {
                    if !o.force {
                        eprintln!("gzip: {out} already exists;\tnot overwritten");
                        if self.status == OK {
                            self.status = WARNING;
                        }
                        return Ok(());
                    }
                    if let Err(e) = std::fs::remove_file(out) {
                        self.error(format!("{out}: {}", os_text(&e)));
                        return Ok(());
                    }
                }
                match std::fs::OpenOptions::new().write(true).create_new(true).open(out) {
                    Ok(f) => Sink::File(f),
                    Err(e) => {
                        self.error(format!("{out}: {}", os_text(&e)));
                        return Ok(());
                    }
                }
            }
        };
        let to = output.as_deref().unwrap_or("stdout");
        if o.verbose {
            eprint!("{path}:\t");
        }

        let report;
        let done = match first {
            Some(first) => {
                let mut counts = Counts::default();
                let whole = self.expand(&input, first, &mut sink, to, &mut counts);
                report = ratio(counts.expanded as i64 - counts.packed as i64, counts.expanded);
                whole
            }
            None => {
                let base = std::path::Path::new(&path).file_name().map(|n| n.to_string_lossy().into_owned());
                let named = o.name != Some(false);
                let stored = base.as_deref().filter(|_| named).map(str::as_bytes);
                let time = if named { header_time(&meta) } else { 0 };
                let member = member(&data, time, stored, o.level);
                let header = 10 + stored.map_or(0, |n| n.len() + 1);
                report = ratio(data.len() as i64 - (member.len() - header - 8) as i64, data.len() as u64);
                self.put(&mut sink, to, &member).map(|()| true)
            }
        };
        let finished = match (&done, sink) {
            (Ok(true), Sink::File(f)) => {
                let stamped = f.set_permissions(meta.permissions()).and_then(|()| match mtime {
                    Some(t) => f.set_modified(t),
                    None => Ok(()),
                });
                if let Err(e) = stamped {
                    self.warn(format!("{to}: {}", os_text(&e)), false);
                }
                let synced = if o.synchronous { f.sync_all() } else { Ok(()) };
                drop(f);
                match synced {
                    Ok(()) => true,
                    Err(e) => {
                        self.error(format!("{to}: {}", os_text(&e)));
                        false
                    }
                }
            }
            (Ok(whole), _) => *whole,
            (Err(Abort), _) => false,
        };
        if let (false, Some(out)) = (finished, &output) {
            let _ = std::fs::remove_file(out);
        }
        done?;
        if !finished {
            return Ok(());
        }
        if output.is_some() && !o.keep {
            if let Err(e) = std::fs::remove_file(&path) {
                self.error(format!("{path}: {}", os_text(&e)));
            }
        }
        if o.verbose {
            if o.test {
                eprintln!(" OK");
            } else {
                eprintln!("{report} -- {} {to}", if o.keep { "created" } else { "replaced with" });
            }
        }
        Ok(())
    }

    /// Expand `input` from its start, where `first` stands, into `sink`.
    /// True when the input was read to its end; false when an error was
    /// reported and the input given up.
    fn expand(
        &mut self,
        input: &Input,
        first: Method,
        sink: &mut Sink,
        to: &str,
        counts: &mut Counts,
    ) -> Result<bool, Abort> {
        let mut method = first;
        let mut at = 0;
        loop {
            match method {
                Method::Copy => {
                    let rest = &input.data[at..];
                    self.put(sink, to, rest)?;
                    counts.packed += rest.len() as u64;
                    counts.expanded += rest.len() as u64;
                    return Ok(true);
                }
                Method::Member(header) => match self.inflate(input, header.body, sink, to, counts)? {
                    Some(end) => at = end,
                    None => return Ok(false),
                },
            }
            if at == input.data.len() {
                return Ok(true);
            }
            method = match self.method(input, at, false)? {
                Next::Method(m) => m,
                Next::Failed => return Ok(false),
                Next::End => return Ok(true),
            };
        }
    }

    /// What stands at `at` in `input`: a member, bytes to copy, or nothing to
    /// read. `first` is whether this is the start of the input, where bytes
    /// that are not a member are an error and not a tail to ignore.
    fn method(&mut self, input: &Input, at: usize, first: bool) -> Result<Next, Abort> {
        let d = &input.data[at..];
        let name = input.name;
        if !input.copy && (d.is_empty() || (d[0] != 0 && d.len() == 1)) {
            return Err(self.damaged(name, "unexpected end of file"));
        }
        if d.len() >= 2 && d[0] == 0x1f && matches!(d[1], 0x8b | 0x9e) {
            return match header(d) {
                Ok(mut h) => {
                    h.body += at;
                    Ok(Next::Method(Method::Member(h)))
                }
                Err(HeaderError::Eof) => Err(self.damaged(name, "unexpected end of file")),
                Err(e) => {
                    self.error(match e {
                        HeaderError::Method(m) => format!("{name}: unknown method {m} -- not supported"),
                        HeaderError::Encrypted => format!("{name} is encrypted -- not supported"),
                        HeaderError::Flags(f) => format!("{name} has flags 0x{f:x} -- not supported"),
                        HeaderError::Checksum { stored, computed } => {
                            format!("{name}: header checksum 0x{stored:04x} != computed checksum 0x{computed:04x}")
                        }
                        HeaderError::Eof => unreachable!(),
                    });
                    Ok(Next::Failed)
                }
            };
        }
        let other = match d {
            [0x1f, 0x1e, ..] => Some("packed"),
            [0x1f, 0x9d, ..] => Some("LZW"),
            [0x1f, 0xa0, ..] => Some("LZH"),
            [b'P', b'K', 3, 4, ..] if first => Some("zip"),
            _ => None,
        };
        if let Some(format) = other {
            self.error(format!("{name}: {format} input is not implemented"));
            return Err(Abort);
        }
        if input.copy {
            return Ok(Next::Method(Method::Copy));
        }
        if first {
            eprintln!("\ngzip: {name}: not in gzip format");
            self.status = ERROR;
            return Ok(Next::Failed);
        }
        if !d.iter().all(|b| *b == 0) {
            self.warn(format!("{name}: decompression OK, trailing garbage ignored"), true);
        } else if self.o.verbose {
            self.warn(format!("{name}: decompression OK, trailing zero bytes ignored"), true);
        }
        Ok(Next::End)
    }

    /// Expand the member whose compressed data starts at `body`, and check it
    /// against its trailer. Gives where the member ends, or nothing when the
    /// check failed under `-t`, which goes on to the next operand.
    fn inflate(
        &mut self,
        input: &Input,
        body: usize,
        sink: &mut Sink,
        to: &str,
        counts: &mut Counts,
    ) -> Result<Option<usize>, Abort> {
        let data = &input.data[body..];
        let mut z = flate2::Decompress::new(false);
        let mut window = vec![0u8; WINDOW];
        let mut fill = 0;
        let mut crc = flate2::Crc::new();
        loop {
            let (read, written) = (z.total_in(), z.total_out());
            let step = z.decompress(&data[read as usize..], &mut window[fill..], flate2::FlushDecompress::None);
            fill += (z.total_out() - written) as usize;
            let ended = match step {
                // Whatever of this window was expanded is not written.
                Err(_) => return Err(self.damaged(input.name, "invalid compressed data--format violated")),
                Ok(status) => status == flate2::Status::StreamEnd,
            };
            let stalled = !ended && fill < WINDOW && z.total_in() == read && z.total_out() == written;
            if ended || stalled || fill == WINDOW {
                crc.update(&window[..fill]);
                self.put(sink, to, &window[..fill])?;
                fill = 0;
            }
            if stalled {
                return Err(self.damaged(input.name, "unexpected end of file"));
            }
            if ended {
                break;
            }
        }
        counts.packed += z.total_in();
        counts.expanded += z.total_out();
        let end = body + z.total_in() as usize;
        let Some(trailer) = input.data.get(end..end + 8) else {
            return Err(self.damaged(input.name, "unexpected end of file"));
        };
        let word = |at: usize| u32::from_le_bytes([trailer[at], trailer[at + 1], trailer[at + 2], trailer[at + 3]]);
        let mut sound = true;
        if word(0) != crc.sum() {
            eprintln!("\ngzip: {}: invalid compressed data--crc error", input.name);
            sound = false;
        }
        if word(4) != z.total_out() as u32 {
            eprintln!("\ngzip: {}: invalid compressed data--length error", input.name);
            sound = false;
        }
        if sound {
            return Ok(Some(end + 8));
        }
        self.status = ERROR;
        if self.o.test {
            Ok(None)
        } else {
            Err(Abort)
        }
    }
}

/// Read the member header `d` starts with. `body` in the result counts from
/// the start of `d`.
fn header(d: &[u8]) -> Result<Header, HeaderError> {
    const HEADER_CRC: u8 = 0x02;
    const EXTRA_FIELD: u8 = 0x04;
    const COMMENT: u8 = 0x10;
    const ENCRYPTED: u8 = 0x20;
    const RESERVED: u8 = 0xc0;

    let mut at = 2;
    let mut byte = |at: &mut usize| -> Result<u8, HeaderError> {
        let b = d.get(*at).copied().ok_or(HeaderError::Eof)?;
        *at += 1;
        Ok(b)
    };
    let method = byte(&mut at)?;
    if method != 8 {
        return Err(HeaderError::Method(method));
    }
    let flags = byte(&mut at)?;
    if flags & ENCRYPTED != 0 {
        return Err(HeaderError::Encrypted);
    }
    if flags & RESERVED != 0 {
        return Err(HeaderError::Flags(flags));
    }
    let mut mtime = 0u32;
    for shift in [0, 8, 16, 24] {
        mtime |= (byte(&mut at)? as u32) << shift;
    }
    // XFL and OS.
    byte(&mut at)?;
    byte(&mut at)?;
    if flags & EXTRA_FIELD != 0 {
        let len = byte(&mut at)? as usize | (byte(&mut at)? as usize) << 8;
        for _ in 0..len {
            byte(&mut at)?;
        }
    }
    let mut name = None;
    if flags & ORIG_NAME != 0 {
        let mut n = Vec::new();
        loop {
            match byte(&mut at)? {
                0 => break,
                b => n.push(b),
            }
        }
        name = Some(n);
    }
    if flags & COMMENT != 0 {
        while byte(&mut at)? != 0 {}
    }
    if flags & HEADER_CRC != 0 {
        let computed = crc32(&d[..at]) as u16;
        let stored = byte(&mut at)? as u16 | (byte(&mut at)? as u16) << 8;
        if stored != computed {
            return Err(HeaderError::Checksum { stored, computed });
        }
    }
    Ok(Header { body: at, name, mtime })
}

/// One member holding `data`: a header with MTIME `mtime`, the file name
/// `name` when there is one, XFL for `level` and OS 3, then `data` deflated at
/// `level`, then the trailer.
pub(super) fn member(data: &[u8], mtime: u32, name: Option<&[u8]>, level: u32) -> Vec<u8> {
    let extra = match level {
        1 => 4,
        9 => 2,
        _ => 0,
    };
    let mut member = vec![0x1f, 0x8b, 8, if name.is_some() { ORIG_NAME } else { 0 }];
    member.extend(mtime.to_le_bytes());
    member.extend([extra, 3]);
    if let Some(name) = name {
        member.extend(name);
        member.push(0);
    }
    super::deflate::deflate(data, level, &mut member);
    member.extend(crc32(data).to_le_bytes());
    member.extend((data.len() as u32).to_le_bytes());
    member
}

/// The CRC-32 of `data`, as a member's trailer and its header checksum use it.
fn crc32(data: &[u8]) -> u32 {
    let mut crc = flate2::Crc::new();
    crc.update(data);
    crc.sum()
}

/// The length of the compressed-file suffix `path` ends in, if it ends in
/// one: `suffix` (the `-S` suffix) or a standard one, in any letter case. A
/// name that is nothing but a suffix has none.
fn known_suffix(path: &str, suffix: &str) -> Option<usize> {
    let lower = path.to_ascii_lowercase();
    let suffix = suffix.to_ascii_lowercase();
    let len = [suffix.as_str(), ".gz", ".z", ".taz", ".tgz", "-gz", "-z", "_z"]
        .into_iter()
        .find(|s| lower.len() > s.len() && lower.ends_with(s) && !lower[..lower.len() - s.len()].ends_with('/'))
        .map(str::len);
    len
}

/// `num` of `den` as the percentage `-v` prints.
fn ratio(num: i64, den: u64) -> String {
    format!("{:5.1}%", if den == 0 { 0.0 } else { 100.0 * num as f64 / den as f64 })
}

/// An I/O error as its system message alone.
fn os_text(e: &std::io::Error) -> String {
    let text = e.to_string();
    match text.find(" (os error ") {
        Some(at) => text[..at].to_string(),
        None => text,
    }
}

/// A file's modification time as a header's MTIME: seconds since the epoch
/// for a regular file when that fits the field, else 0 (which the format
/// reserves for "no time stamp").
fn header_time(m: &std::fs::Metadata) -> u32 {
    if !m.is_file() {
        return 0;
    }
    match m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()) {
        Some(d) if d.as_secs() > 0 && d.as_secs() <= u32::MAX as u64 => d.as_secs() as u32,
        _ => 0,
    }
}

/// How many names a file has besides the one it was opened by.
#[cfg(unix)]
fn other_links(m: &std::fs::Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt;
    m.nlink().saturating_sub(1)
}

#[cfg(not(unix))]
fn other_links(_: &std::fs::Metadata) -> u64 {
    0
}

/// Metadata of standard input, for the header's MTIME when stdin is a file.
#[cfg(unix)]
fn stdin_metadata() -> Option<std::fs::Metadata> {
    use std::os::fd::AsFd;
    let fd = std::io::stdin().as_fd().try_clone_to_owned().ok()?;
    std::fs::File::from(fd).metadata().ok()
}

#[cfg(not(unix))]
fn stdin_metadata() -> Option<std::fs::Metadata> {
    None
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    /// Under `-n` the same bytes compress to the same file: no clock in the
    /// header, and no original name.
    #[test]
    fn the_same_input_gives_the_same_file() {
        let dir = crate::scratch::dir().join("gzip");
        std::fs::create_dir_all(&dir).unwrap();
        let a = dir.join("a.txt");
        let b = dir.join("b.txt");
        std::fs::write(&a, b"the same bytes\n").unwrap();
        std::fs::write(&b, b"the same bytes\n").unwrap();
        let run = |p: &std::path::Path| {
            assert_eq!(super::gzip_main(&["-n".to_string(), p.display().to_string()]), 0);
        };
        run(&a);
        run(&b);
        let ga = std::fs::read(dir.join("a.txt.gz")).unwrap();
        let gb = std::fs::read(dir.join("b.txt.gz")).unwrap();
        assert_eq!(ga, gb, "two compressions of one input differ");
        assert_eq!(&ga[4..8], &[0, 0, 0, 0], "the header carries a modification time");
        assert_eq!(ga[3], 0, "the header carries a name");
        // …and the file is real gzip, readable back.
        let mut out = String::new();
        flate2::read::GzDecoder::new(&ga[..]).read_to_string(&mut out).unwrap();
        assert_eq!(out, "the same bytes\n");
        // The original is gone, as `gzip <file>` leaves it.
        assert!(!a.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Without `-n` the header names the input file and carries its
    /// modification time; `-k` leaves the input in place.
    #[test]
    fn the_header_names_the_file_and_its_time() {
        let dir = crate::scratch::dir().join("gzip-named");
        std::fs::create_dir_all(&dir).unwrap();
        let a = dir.join("named.txt");
        std::fs::write(&a, b"named bytes\n").unwrap();
        let secs = std::fs::metadata(&a)
            .unwrap()
            .modified()
            .unwrap()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as u32;
        assert_eq!(super::gzip_main(&["-k".to_string(), a.display().to_string()]), 0);
        let ga = std::fs::read(dir.join("named.txt.gz")).unwrap();
        assert_eq!(&ga[..4], &[0x1f, 0x8b, 8, 0x08]);
        assert_eq!(u32::from_le_bytes([ga[4], ga[5], ga[6], ga[7]]), secs);
        assert_eq!(&ga[8..10], &[0, 3]);
        assert_eq!(&ga[10..20], b"named.txt\0");
        assert!(a.exists(), "-k keeps the input");
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn args(line: &str) -> Vec<String> {
        line.split_whitespace().map(str::to_string).collect()
    }

    /// One word may carry several options, a value may be attached to its
    /// option, and options may follow the operands.
    #[test]
    fn short_options_combine() {
        let (o, files) = super::parse(&args("-dcf a.gz")).ok().unwrap();
        assert!(o.decompress && o.to_stdout && o.force && !o.keep);
        assert_eq!(files, ["a.gz"]);
        let (o, files) = super::parse(&args("-dS.zz a.zz -k9 -- -c")).ok().unwrap();
        assert!(o.decompress && o.keep && !o.to_stdout);
        assert_eq!((o.suffix.as_str(), o.level), (".zz", 9));
        assert_eq!(files, ["a.zz", "-c"]);
        let (o, _) = super::parse(&args("-S .zz -nN -vq")).ok().unwrap();
        assert_eq!((o.suffix.as_str(), o.name, o.verbose, o.quiet), (".zz", Some(true), false, true));
    }

    /// A long option may be cut short while it names one option only; an
    /// option that is not implemented, or does not exist, is refused.
    #[test]
    fn long_options_abbreviate_and_unknown_ones_are_refused() {
        let (o, _) = super::parse(&args("--dec --to --fo --suffix=.x --best")).ok().unwrap();
        assert!(o.decompress && o.to_stdout && o.force);
        assert_eq!((o.suffix.as_str(), o.level), (".x", 9));
        for refused in ["--s", "--f", "--bogus", "--keep=1", "-x", "-dcx", "-0", "-S", "--suffix", "-l", "-r", "--rsyncable", "-dV"]
        {
            assert_eq!(super::parse(&args(refused)).err(), Some(1), "{refused}");
        }
    }

    #[test]
    fn a_compressed_name_is_known_by_its_suffix() {
        fn known(path: &str) -> Option<&str> {
            super::known_suffix(path, ".gz").map(|len| &path[path.len() - len..])
        }
        assert_eq!(known("a.owl.gz"), Some(".gz"));
        assert_eq!(known("a.GZ"), Some(".GZ"));
        assert_eq!(known("a.tgz"), Some(".tgz"));
        assert_eq!(known("a-gz"), Some("-gz"));
        assert_eq!(known("a_z"), Some("_z"));
        assert_eq!(known("a.owl"), None);
        assert_eq!(known(".gz"), None);
        assert_eq!(known("dir/.gz"), None);
        assert_eq!(super::known_suffix("a.zz", ".zz"), Some(3));
    }

    /// A header's optional fields are stepped over, its name and time are
    /// kept, and its checksum is checked.
    #[test]
    fn a_header_is_read_with_its_optional_fields() {
        let mut h = vec![0x1f, 0x8b, 8, 0x1e, 5, 0, 0, 0, 0, 3];
        h.extend_from_slice(&[2, 0, b'x', b'y']);
        h.extend_from_slice(b"n.txt\0a comment\0");
        let crc = super::crc32(&h) as u16;
        h.extend_from_slice(&crc.to_le_bytes());
        let body = h.len();
        h.push(3);
        let read = super::header(&h).ok().unwrap();
        assert_eq!((read.body, read.name.as_deref(), read.mtime), (body, Some(&b"n.txt"[..]), 5));
        h[body - 1] ^= 1;
        assert!(matches!(super::header(&h), Err(super::HeaderError::Checksum { .. })));
        assert!(matches!(super::header(&h[..body - 1]), Err(super::HeaderError::Eof)));
        assert!(matches!(super::header(&[0x1f, 0x8b, 9, 0]), Err(super::HeaderError::Method(9))));
        assert!(matches!(super::header(&[0x1f, 0x8b, 8, 0x20]), Err(super::HeaderError::Encrypted)));
        assert!(matches!(super::header(&[0x1f, 0x8b, 8, 0x80]), Err(super::HeaderError::Flags(0x80))));
    }
}

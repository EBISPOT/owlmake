//! `curl` and `wget` command lines, read and run by owlmake's own HTTP and FTP
//! clients.
//!
//! A recipe's fetch is served here in every shape it takes. A line that is one
//! URL to one file is a [`FileOp::Fetch`] step of the plan; any other — a stage
//! of a pipeline, an answer written to standard output, a file named after its
//! URL, a list of URLs, a request with a method and a body of its own — runs as
//! the command word it is, which owlmake answers itself ([`main`]). Both read
//! the line with [`FetchLine::read`], so a line is either one owlmake fetches
//! or one a plan refuses by the options it does not read, and both fetch with
//! [`fetch`].

use super::recipe::{form_body, header_parts, http_date_secs, set_file_mtime, FileOp, FormField};
use crate::io::ftp::{is_ftp, FtpUrl};
use crate::io::spool::{Spool, Store};
use crate::io::{Coding, Limits, Netrc, Transfer};
use crate::odk::robot::SimpleCommand;
use anyhow::{bail, Context, Result};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The two fetch tools a recipe names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tool {
    Curl,
    Wget,
}

impl Tool {
    /// The tool a command word names, bare or by path.
    pub(crate) fn named(word: &str) -> Option<Tool> {
        match word.rsplit('/').next().unwrap_or(word) {
            "curl" => Some(Tool::Curl),
            "wget" => Some(Tool::Wget),
            _ => None,
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Tool::Curl => "curl",
            Tool::Wget => "wget",
        }
    }
}

/// One piece of a request body; the pieces are joined by `&`.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Data {
    /// `--data-urlencode`: a form field, sent form-encoded.
    Form(FormField),
    /// `-d`, `--data-binary` or `--data-raw` text, sent as written.
    Text(String),
    /// `-d @FILE` or `--data-binary @FILE`: what the file holds, read when the
    /// request is made. `-d` sends it without its carriage returns and line
    /// feeds; `--data-binary` sends every byte.
    File { path: String, strip_line_breaks: bool },
}

/// One part of a form curl sends as `multipart/form-data` (`-F`, `--form-string`).
#[derive(Debug, Clone, PartialEq, Eq)]
struct FormPart {
    name: String,
    content: PartContent,
    /// `;type=`: the part's `Content-Type`. Without one a file's is told by its name.
    media_type: Option<String>,
    /// `;filename=`: the name the file is sent under. Without one a file sent by `@` has
    /// its own, and any other part has none.
    filename: Option<String>,
}

/// What a [`FormPart`] sends.
#[derive(Debug, Clone, PartialEq, Eq)]
enum PartContent {
    Text(String),
    /// `NAME=@FILE`: the file, with its name.
    File(String),
    /// `NAME=<FILE`: the text the file holds, as if it were written in the line.
    TextOf(String),
}

impl FormPart {
    /// The part a `-F` argument sends. `None` for one that owlmake does not send as curl
    /// does: no `=`, standard input, several files, a quoted value, a nested form, and
    /// any `;` that is neither `;type=` nor `;filename=`.
    fn from_curl(arg: &str) -> Option<FormPart> {
        let (name, rest) = arg.split_once('=')?;
        let mut pieces = rest.split(';');
        let written = pieces.next().unwrap_or_default();
        // Blanks around a value are none of it, but one ahead of an `@` or a `<` makes
        // that part of a text.
        let blanks = [' ', '\t'];
        let file = |file: &str| (!matches!(file, "" | "-") && !file.contains(['"', ','])).then(|| file.to_string());
        let content = match (written.strip_prefix('@'), written.strip_prefix('<'), written.trim_matches(blanks)) {
            (Some(named), ..) => PartContent::File(file(named.trim_matches(blanks))?),
            (_, Some(named), _) => PartContent::TextOf(file(named.trim_matches(blanks))?),
            (_, _, text) if text.starts_with(['"', '(']) => return None,
            (_, _, text) => PartContent::Text(text.to_string()),
        };
        let mut part = FormPart { name: name.to_string(), content, media_type: None, filename: None };
        for piece in pieces {
            let (key, value) = piece.split_once('=').map(|(k, v)| (k.trim_matches(blanks), v.trim_matches(blanks)))?;
            if value.contains('"') {
                return None;
            }
            match key {
                "type" => part.media_type = Some(value.to_string()),
                "filename" => part.filename = Some(value.to_string()),
                _ => return None,
            }
        }
        Some(part)
    }

    /// The part as it is sent, its content read from `dir` where it is a file's.
    fn encode(&self, dir: &Path) -> Result<Vec<u8>> {
        let read = |file: &str| {
            let path = dir.join(file);
            std::fs::read(&path).with_context(|| format!("reading {} for the form field `{}`", path.display(), self.name))
        };
        let (bytes, own_name) = match &self.content {
            PartContent::Text(text) => (text.clone().into_bytes(), None),
            PartContent::TextOf(file) => (read(file)?, None),
            PartContent::File(file) => (read(file)?, Some(file.rsplit('/').next().unwrap_or(file))),
        };
        let quoted = |text: &str| text.replace('"', "%22").replace('\r', "%0D").replace('\n', "%0A");
        let mut head = "Content-Disposition: form-data".to_string();
        if !self.name.is_empty() {
            head += &format!("; name=\"{}\"", quoted(&self.name));
        }
        let filename = self.filename.as_deref().or(own_name);
        if let Some(filename) = filename {
            head += &format!("; filename=\"{}\"", quoted(filename));
        }
        let told_by_name = || {
            let names = [filename, own_name];
            let known = names.into_iter().flatten().find_map(media_type_of);
            own_name.map(|_| known.unwrap_or("application/octet-stream"))
        };
        if let Some(media_type) = self.media_type.as_deref().or_else(told_by_name) {
            head += &format!("\r\nContent-Type: {media_type}");
        }
        Ok([head.as_bytes(), b"\r\n\r\n", &bytes].concat())
    }
}

/// The `Content-Type` curl gives a file by the end of its name, where it knows one.
fn media_type_of(name: &str) -> Option<&'static str> {
    let name = name.to_ascii_lowercase();
    let known = [
        (".gif", "image/gif"),
        (".jpg", "image/jpeg"),
        (".jpeg", "image/jpeg"),
        (".png", "image/png"),
        (".svg", "image/svg+xml"),
        (".txt", "text/plain"),
        (".htm", "text/html"),
        (".html", "text/html"),
        (".pdf", "application/pdf"),
        (".xml", "application/xml"),
    ];
    known.into_iter().find(|(end, _)| name.ends_with(end)).map(|(_, media_type)| media_type)
}

/// `parts` as one `multipart/form-data` body, and the boundary between them: the first of
/// `…owlmake0`, `…owlmake1`, … that no part holds, so that one form is one request.
fn multipart(parts: &[FormPart], dir: &Path) -> Result<(String, Vec<u8>)> {
    let parts: Vec<Vec<u8>> = parts.iter().map(|part| part.encode(dir)).collect::<Result<_>>()?;
    let holds = |part: &Vec<u8>, boundary: &str| part.windows(boundary.len()).any(|at| at == boundary.as_bytes());
    let boundary = (0u64..)
        .map(|n| format!("------------------------owlmake{n}"))
        .find(|boundary| !parts.iter().any(|part| holds(part, boundary)))
        .expect("a form holds no more than so many boundaries");
    let mut body = Vec::new();
    for part in &parts {
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        body.extend_from_slice(part);
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    Ok((boundary, body))
}

/// The media type of the form `-F` sends.
const MULTIPART: &str = "multipart/form-data";

/// Whether a fetch asks the server for a compressed answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Compression {
    No,
    /// `wget --compression=auto`, which gives way to `-c`.
    Auto,
    /// `curl --compressed`, and `wget --compression=gzip`, to which `-c` gives way.
    Gzip,
}

/// A `curl` or `wget` command line as owlmake reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FetchLine {
    tool: Tool,
    urls: Vec<String>,
    /// Where the answers are written; `-` is standard output. curl pairs its
    /// `-o` files with its URLs in order and writes an answer with no file of
    /// its own to standard output. wget writes every answer, one after another,
    /// to its one `-O` file, and with none names a file after each URL.
    outputs: Vec<String>,
    /// curl's `-X`. Without one a request with a body is a POST and any other a
    /// GET.
    method: Option<String>,
    headers: Vec<String>,
    data: Vec<Data>,
    /// curl's `-F` and `--form-string`: the parts of a form, which is the request's body.
    form: Vec<FormPart>,
    /// curl's `-u USER:PASSWORD`, sent as basic authorization. The password of a `USER` alone
    /// is asked for when the line runs ([`password_of`]).
    user: Option<String>,
    /// What the request says it comes from: curl's `-A` and wget's `-U`. A header of the line
    /// that says so too stands in its place, and an empty one names nothing.
    agent: Option<String>,
    /// curl's `-n`, `--netrc` or `--netrc-optional`. See [`FetchLine::netrc`].
    netrc: bool,
    compression: Compression,
    /// A file is dated by the server: wget's way unless
    /// `--no-use-server-timestamps`, and curl's only with `-R`. Otherwise it is
    /// dated when it is written, as what goes to standard output always is.
    /// See [`FetchLine::dated_by_server`].
    server_time: bool,
    /// curl's `--create-dirs`: the folder an `-o` file goes in is made where it
    /// is missing. Without it, and for wget's `-O`, a missing folder fails the
    /// fetch.
    create_dirs: bool,
    /// wget's `-i FILE`: more URLs, one a line, read when the line runs.
    url_list: Option<String>,
    /// wget's `-P DIR`: where the files it names after their URLs go. It is
    /// made where it is missing.
    prefix: Option<String>,
    /// wget's `--backups=N`: a file already there is kept as `NAME.1` (and that
    /// one as `NAME.2`, up to N) and the answer written under the name itself.
    /// Without it the answer is written to the first of `NAME.1`, `NAME.2`, …
    /// that does not exist.
    backups: u32,
    /// wget's `-c`: a file already there holds the first part of the document,
    /// and what follows it is added to it. One that holds all of it is left as
    /// it is, its date with it, and so is any where the fetch fails.
    resumes: bool,
    /// How often the fetch of each URL is tried, how long it waits and how fast it
    /// reads.
    limits: Limits,
    /// The value of an option that says how the answer is fetched or kept
    /// (`--compression`, `--backups`, `--max-time`) is known only when the
    /// line runs, so the line is read again then.
    late_option: bool,
}

/// Whether the shell, not the recipe, gives a word its value.
fn is_dynamic(word: &str) -> bool {
    word.contains(['$', '`'])
}

/// Whether a word's value is known only when the line runs: the shell gives
/// it, a file of the repository does (`{file:PATH}`), or the run does — a
/// parameter's value, or what a command prints — in whose place a line read
/// while a plan is written holds a mark ([`crate::plan::step::HELD_OPEN`],
/// [`crate::plan::step::MARKED`]).
fn is_late(word: &str) -> bool {
    is_dynamic(word) || word.contains("{file:") || word.contains([crate::plan::step::HELD_OPEN, crate::plan::step::MARKED])
}

impl FetchLine {
    /// Read the arguments of a `tool` command line. `Err` names each option
    /// owlmake does not read, and each value it cannot use, as the line writes
    /// it.
    ///
    /// A word whose value is known only when the line runs is taken for what its
    /// place makes it — an option's value, or a URL — and is checked then.
    pub(crate) fn read(tool: Tool, args: &[String]) -> std::result::Result<FetchLine, Vec<String>> {
        let mut line = FetchLine {
            tool,
            urls: Vec::new(),
            outputs: Vec::new(),
            method: None,
            headers: Vec::new(),
            data: Vec::new(),
            form: Vec::new(),
            user: None,
            agent: None,
            netrc: false,
            compression: Compression::No,
            server_time: tool == Tool::Wget,
            create_dirs: false,
            url_list: None,
            prefix: None,
            backups: 0,
            resumes: false,
            limits: Limits::default(),
            late_option: false,
        };
        let mut unread: Vec<String> = Vec::new();
        let mut dynamic = false;
        let mut it = args.iter();
        while let Some(arg) = it.next() {
            if arg == "-" || !arg.starts_with('-') {
                dynamic |= is_dynamic(arg);
                line.urls.push(arg.clone());
                continue;
            }
            // A long option, with its value after `=` or as the next word; or
            // a run of short ones, the last of which may take the rest of the
            // word, or the next word, as its value.
            let options: Vec<(String, Option<String>)> = if let Some(long) = arg.strip_prefix("--") {
                match long.split_once('=') {
                    Some((name, value)) if tool == Tool::Wget => vec![(format!("--{name}"), Some(value.to_string()))],
                    _ => vec![(arg.clone(), None)],
                }
            } else if line.arity(arg).is_some() {
                vec![(arg.clone(), None)]
            } else {
                let mut out = Vec::new();
                let letters: Vec<char> = arg[1..].chars().collect();
                for (i, c) in letters.iter().enumerate() {
                    let name = format!("-{c}");
                    if line.arity(&name) == Some(true) && i + 1 < letters.len() {
                        out.push((name, Some(letters[i + 1..].iter().collect())));
                        break;
                    }
                    out.push((name, None));
                }
                // A run with a letter owlmake does not read is named whole.
                if out.iter().any(|(name, _)| line.arity(name).is_none()) {
                    unread.push(arg.clone());
                    continue;
                }
                out
            };
            for (name, inline) in options {
                let Some(valued) = line.arity(&name) else {
                    unread.push(match inline {
                        Some(v) => format!("{name}={v}"),
                        None => name,
                    });
                    continue;
                };
                let value = match (valued, inline) {
                    (false, None) => None,
                    (false, Some(v)) => {
                        unread.push(format!("{name}={v}"));
                        continue;
                    }
                    (true, Some(v)) => Some(v),
                    (true, None) => match it.next() {
                        Some(v) => Some(v.clone()),
                        None => {
                            unread.push(name);
                            continue;
                        }
                    },
                };
                if let Err(what) = line.set(&name, value.as_deref()) {
                    unread.push(what);
                }
            }
        }
        if !dynamic && line.url_list.is_none() && line.urls.is_empty() {
            unread.push("(no URL)".to_string());
        }
        // A document is gone on with by the bytes of it the server sends, which
        // a coding is not.
        match line.compression {
            Compression::Gzip => line.resumes = false,
            Compression::Auto if line.resumes => line.compression = Compression::No,
            _ => {}
        }
        // A number of tries is what a refused connection counts against, and wget waits
        // no longer than ten seconds between them unless it is told to.
        let (tries, more_than_usual) = (line.limits.tries, line.limits.tries.is_some_and(|n| n == 0 || n > 5));
        line.limits.refused &= tries.is_some();
        if tool == Tool::Wget && more_than_usual && line.limits.longest_delay.is_none() {
            line.limits.longest_delay = Some(Duration::from_secs(10));
        }
        // `--backups` moves aside the file `-c` goes on with.
        if line.resumes && line.backups != 0 {
            unread.push("--continue and --backups together".to_string());
        }
        // curl sends a form or data, not both, and a form as the media type a header of
        // the line gives it.
        if !line.form.is_empty() && !line.data.is_empty() {
            unread.push("-F and -d together".to_string());
        }
        if !line.form.is_empty() {
            for header in &line.headers {
                let other = |(name, value): (&str, &str)| name.eq_ignore_ascii_case("content-type") && value != MULTIPART;
                if header_parts(header).is_some_and(other) {
                    unread.push(format!("-F with -H {header}"));
                }
            }
        }
        for url in &line.urls {
            if !is_late(url) && !is_fetched(url) {
                unread.push(url.clone());
            }
        }
        if unread.is_empty() {
            Ok(line)
        } else {
            Err(unread)
        }
    }

    /// [`read`](Self::read), for a line about to run: the options owlmake does
    /// not read are why it fails.
    pub(super) fn read_to_run(tool: Tool, args: &[String]) -> Result<FetchLine> {
        FetchLine::read(tool, args).map_err(|unread| {
            let named: Vec<String> =
                unread.iter().map(|o| format!("unsupported option `{} {o}`", tool.name())).collect();
            anyhow::anyhow!("{}", named.join("; "))
        })
    }

    /// Whether `option` takes a value; `None` for an option owlmake does not
    /// read.
    fn arity(&self, option: &str) -> Option<bool> {
        let valued = match (self.tool, option) {
            (_, "-o" | "--output") if self.tool == Tool::Curl => true,
            (Tool::Wget, "-O" | "--output-document") => true,
            (Tool::Curl, "-X" | "--request" | "-H" | "--header" | "-u" | "--user" | "-A" | "--user-agent") => true,
            (Tool::Curl, "-F" | "--form" | "--form-string") => true,
            (Tool::Curl, "-d" | "--data" | "--data-ascii" | "--data-binary" | "--data-raw" | "--data-urlencode") => true,
            (Tool::Wget, "-i" | "--input-file" | "-P" | "--directory-prefix" | "--backups" | "--compression") => true,
            (Tool::Wget, "--read-timeout" | "--header" | "-U" | "--user-agent") => true,
            (Tool::Wget, "-c" | "--continue") => false,
            // The limits of a transfer: never what is fetched or where it lands.
            (Tool::Curl, "--retry" | "--retry-delay" | "--retry-max-time" | "--max-time" | "-m" | "--connect-timeout" | "--limit-rate") => true,
            (Tool::Wget, "-t" | "--tries" | "-T" | "--timeout" | "--limit-rate" | "--waitretry") => true,
            (Tool::Curl, "--compressed" | "-R" | "--remote-time" | "--create-dirs") => false,
            (Tool::Curl, "-n" | "--netrc" | "--netrc-optional") => false,
            (Tool::Wget, "--no-use-server-timestamps") => false,
            (Tool::Wget, "--retry-connrefused") => false,
            // What is shown while fetching, redirects (always followed) and
            // certificates.
            (Tool::Curl, "-s" | "--silent" | "-S" | "--show-error" | "-L" | "--location" | "-f" | "--fail") => false,
            (Tool::Curl, "-q" | "-k" | "--insecure") => false,
            (Tool::Wget, "--progress") => true,
            (Tool::Wget, "-q" | "--quiet" | "-nv" | "--no-verbose" | "--no-check-certificate") => false,
            _ => return None,
        };
        Some(valued)
    }

    /// Set one of the [`limits`](Self::limits) to what the option's `value` was `read` as;
    /// false where it is no value of the option's.
    fn limit<T>(&mut self, value: &str, read: Option<T>, set: impl FnOnce(&mut Limits, T)) -> bool {
        match read {
            _ if is_late(value) => self.late_option = true,
            Some(read) => set(&mut self.limits, read),
            None => return false,
        }
        true
    }

    /// Set the limit that `option` gives; `None` for an option that gives none, and false
    /// for a value that is none of the option's.
    fn set_limit(&mut self, option: &str, value: &str) -> Option<bool> {
        // curl takes a limit of nothing for none.
        let some = |time: Duration| Some(time).filter(|time| !time.is_zero());
        let whole = |text: &str| text.trim_ascii_start().parse().ok().map(Duration::from_secs);
        Some(match (self.tool, option) {
            (Tool::Curl, "--retry") => {
                let again: Option<u32> = value.trim_ascii_start().parse().ok();
                self.limit(value, again, |l, n| l.tries = Some(n.saturating_add(1)))
            }
            (Tool::Curl, "--retry-delay") => self.limit(value, whole(value), |l, t| l.delay = some(t)),
            (Tool::Curl, "--retry-max-time") => self.limit(value, whole(value), |l, t| l.retry_time = some(t)),
            (Tool::Curl, "-m" | "--max-time") => self.limit(value, decimal(value), |l, t| l.time = some(t)),
            (Tool::Curl, "--connect-timeout") => self.limit(value, decimal(value), |l, t| l.connect = some(t)),
            (Tool::Wget, "-t" | "--tries") => {
                self.limit(value, tries(value), |l, n| l.tries = Some(n))
            }
            // The one limit in place of all of them: of two options the last counts.
            (Tool::Wget, "-T" | "--timeout") => {
                self.limit(value, seconds(value), |l, t| (l.connect, l.silence) = (Some(t), Some(t)))
            }
            (Tool::Wget, "--read-timeout") => self.limit(value, seconds(value), |l, t| l.silence = Some(t)),
            (Tool::Wget, "--waitretry") => self.limit(value, seconds(value), |l, t| l.longest_delay = Some(t)),
            (Tool::Wget, "--retry-connrefused") => {
                self.limits.refused = true;
                true
            }
            (tool, "--limit-rate") => {
                self.limit(value, bytes(tool, value), |l, n| l.rate = Some(n).filter(|&n| n != 0))
            }
            _ => return None,
        })
    }

    /// Take one option [`arity`](Self::arity) knows; `Err` is the option with a
    /// value owlmake cannot use.
    fn set(&mut self, option: &str, value: Option<&str>) -> std::result::Result<(), String> {
        let value = value.unwrap_or_default();
        let refused = || Err(format!("{option} {value}"));
        match self.set_limit(option, value) {
            Some(true) => return Ok(()),
            Some(false) => return refused(),
            None => {}
        }
        match option {
            "-o" | "--output" | "-O" | "--output-document" => self.outputs.push(value.to_string()),
            "-X" | "--request" => self.method = Some(value.to_string()),
            "--header" if self.tool == Tool::Wget => {
                // None at all takes back the ones ahead of it, and one of a name another has
                // takes its place.
                if value.is_empty() {
                    self.headers.clear();
                    return Ok(());
                }
                let named = |header: &str| header.split_once(':').map(|(name, _)| name.to_ascii_lowercase());
                match named(value) {
                    Some(name) if !name.is_empty() && !name.contains(char::is_whitespace) && !value.contains('\n') => {}
                    _ if is_late(value) => {}
                    _ => return refused(),
                }
                match self.headers.iter_mut().find(|header| named(header) == named(value)) {
                    Some(header) => *header = value.to_string(),
                    None => self.headers.push(value.to_string()),
                }
            }
            "-H" | "--header" => {
                // curl takes a header of its own back for one without a value.
                if !is_late(value) && header_parts(value).is_none_or(|(_, value)| value.is_empty()) {
                    return refused();
                }
                self.headers.push(value.to_string());
            }
            "-u" | "--user" => self.user = Some(value.to_string()).filter(|user| !user.is_empty()),
            "-A" | "-U" | "--user-agent" => self.agent = Some(value.to_string()),
            "--data-urlencode" => match FormField::from_curl(value) {
                Some(field) => self.data.push(Data::Form(field)),
                None => return refused(),
            },
            // A part the shell writes is read when the line runs.
            "-F" | "--form" if is_late(value) && !value.contains('=') => self.late_option = true,
            "-F" | "--form" => match FormPart::from_curl(value) {
                Some(part) => self.form.push(part),
                None => return refused(),
            },
            "--form-string" => match value.split_once('=') {
                Some((name, text)) => self.form.push(FormPart {
                    name: name.to_string(),
                    content: PartContent::Text(text.to_string()),
                    media_type: None,
                    filename: None,
                }),
                None => return refused(),
            },
            "--data-raw" => self.data.push(Data::Text(value.to_string())),
            "-d" | "--data" | "--data-ascii" | "--data-binary" => match value.strip_prefix('@') {
                // A body read from standard input is not one the line names.
                Some("" | "-") => return refused(),
                Some(path) => self.data.push(Data::File {
                    path: path.to_string(),
                    strip_line_breaks: option != "--data-binary",
                }),
                None => self.data.push(Data::Text(value.to_string())),
            },
            "-n" | "--netrc" | "--netrc-optional" => self.netrc = true,
            "--compressed" => self.compression = Compression::Gzip,
            "--compression" => {
                self.compression = match value.to_ascii_lowercase().as_str() {
                    "auto" => Compression::Auto,
                    "gzip" => Compression::Gzip,
                    "none" => Compression::No,
                    _ if is_late(value) => {
                        self.late_option = true;
                        Compression::No
                    }
                    _ => return refused(),
                }
            }
            "-R" | "--remote-time" => self.server_time = true,
            "--no-use-server-timestamps" => self.server_time = false,
            "--create-dirs" => self.create_dirs = true,
            "-i" | "--input-file" => {
                if value == "-" {
                    return refused();
                }
                self.url_list = Some(value.to_string());
            }
            "-P" | "--directory-prefix" => self.prefix = Some(value.to_string()),
            "--backups" => match value.parse() {
                Ok(n) => self.backups = n,
                Err(_) if is_late(value) => self.late_option = true,
                Err(_) => return refused(),
            },
            "-c" | "--continue" => self.resumes = true,
            "--progress" => {
                let style = value.split(':').next().unwrap_or_default();
                if !is_late(value) && !matches!(style, "" | "bar" | "dot") {
                    return refused();
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// The headers of its requests, what they come from among them.
    fn all_headers(&self) -> Vec<String> {
        let says_so = |header: &String| header_parts(header).is_some_and(|(name, _)| name.eq_ignore_ascii_case("user-agent"));
        let agent = self.agent.iter().filter(|_| !self.headers.iter().any(says_so));
        agent.map(|agent| format!("User-Agent: {agent}").trim_end().to_string()).chain(self.headers.iter().cloned()).collect()
    }

    fn coding(&self) -> Coding {
        match (self.tool, self.compression) {
            (Tool::Curl, Compression::No) => Coding::AsSent,
            (Tool::Curl, _) => Coding::Decoded,
            (Tool::Wget, Compression::No) => Coding::Identity,
            (Tool::Wget, _) => Coding::DecodedUnlessGzipFile,
        }
    }

    /// Whether the file fetched from `url` is dated by the server rather than
    /// when it is written: by its answer's `Last-Modified` over HTTP, wget's
    /// way unless told otherwise and curl's with `-R`; by the file's
    /// modification time over FTP, curl's way with `-R` and never wget's.
    fn dated_by_server(&self, url: &str) -> bool {
        self.server_time && !(self.tool == Tool::Wget && is_ftp(url))
    }

    /// When a server that neither the line nor the URL gives a login is given the
    /// one `~/.netrc` has for it: wget's way is to wait to be asked, and curl's to
    /// send it where the line says to.
    fn netrc(&self) -> Netrc {
        match self.tool {
            _ if self.user.is_some() => Netrc::Never,
            Tool::Wget => Netrc::WhenAsked,
            Tool::Curl if self.netrc => Netrc::Sent,
            Tool::Curl => Netrc::Never,
        }
    }

    /// The line as a step that fetches one URL to one file, where it is that:
    /// a GET, or a POST of url-encoded form fields, of a URL written in the
    /// line, to the file the line names or `redirect`s its output to. Any
    /// other line runs as the command it is.
    pub(crate) fn as_file_op(&self, redirect: Option<&str>) -> Option<FileOp> {
        let [url] = self.urls.as_slice() else { return None };
        let written = [&self.outputs, &self.headers].into_iter().flatten().chain([url]).chain(&self.agent);
        if written.into_iter().any(|w| is_dynamic(w))
            || self.method.is_some()
            || self.user.is_some()
            || !self.form.is_empty()
            || self.url_list.is_some()
            || self.prefix.is_some()
            || self.backups != 0
            || self.resumes
            || self.late_option
        {
            return None;
        }
        let form = self
            .data
            .iter()
            .map(|d| match d {
                Data::Form(field) => Some(field.clone()),
                _ => None,
            })
            .collect::<Option<Vec<_>>>()?;
        // The tool dates the file it writes itself and makes its folder, never
        // those of one the shell opens for its output.
        let (dst, server_time, create_dirs) = match (self.outputs.as_slice(), redirect) {
            ([], Some(to)) => (to, false, false),
            ([out], Some(to)) if out == "-" => (to, false, false),
            ([file], None) if file != "-" => (file.as_str(), self.dated_by_server(url), self.create_dirs),
            _ => return None,
        };
        // A coding, request headers and a form are HTTP's: a retrieval over
        // FTP has none of them, whatever the line gives.
        let ftp = is_ftp(url);
        Some(FileOp::Fetch {
            url: url.clone(),
            dst: dst.to_string(),
            coding: if ftp { Coding::AsSent } else { self.coding() },
            headers: if ftp { Vec::new() } else { self.all_headers() },
            form: if ftp { Vec::new() } else { form },
            server_time,
            create_dirs,
            netrc: self.netrc(),
            limits: self.limits,
        })
    }

    /// Fetch what the line asks for, with `dir` as its working directory and
    /// `stdout` as its standard output.
    pub(crate) fn run(&self, dir: &Path, stdout: &mut dyn std::io::Write) -> Result<()> {
        let mut urls = self.urls.clone();
        if let Some(list) = &self.url_list {
            let path = dir.join(list);
            let text = std::fs::read_to_string(&path).with_context(|| format!("reading the URLs in {}", path.display()))?;
            urls.extend(text.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_string));
        } else if urls.is_empty() {
            bail!("no URL to fetch");
        }
        for url in urls.iter().filter(|u| !is_http(u) && !names_no_scheme(u)) {
            match FtpUrl::parse(url) {
                Ok(_) => {}
                Err(why) if is_ftp(url) => bail!("`{url}` {why}: over FTP, owlmake retrieves the one file a URL names"),
                Err(_) => bail!("`{url}` is not an http, https or ftp URL, which are what owlmake fetches"),
            }
        }
        let mut headers: Vec<(String, String)> = Vec::new();
        let user = self.user.as_ref().map(|user| match user.contains(':') {
            true => user.clone(),
            false => format!("{user}:{}", password_of(user)),
        });
        if let Some(user) = &user {
            headers.push(("Authorization".to_string(), crate::io::net::basic_authorization(user.as_bytes())));
        }
        for h in &self.all_headers() {
            let (name, value) =
                header_parts(h).with_context(|| format!("`{h}` is not a request header (`Name: value`)"))?;
            headers.push((name.to_string(), value.to_string()));
        }
        let body = if !self.form.is_empty() {
            let (boundary, body) = multipart(&self.form, dir)?;
            headers.retain(|(name, _)| !name.eq_ignore_ascii_case("content-type"));
            headers.push(("Content-Type".to_string(), format!("{MULTIPART}; boundary={boundary}")));
            Some(body)
        } else if self.data.is_empty() {
            None
        } else {
            Some(self.body(dir)?)
        };
        let headers: Vec<(&str, &str)> = headers.iter().map(|(n, v)| (n.as_str(), v.as_str())).collect();
        let method = match (&self.method, &body) {
            (Some(m), _) => m.as_str(),
            (None, Some(_)) => "POST",
            (None, None) => "GET",
        };

        // wget's one `-O` file holds every answer, so it is written whole.
        let mut joined = Spool::new(dir);
        let mut joined_date: Option<i64> = None;
        if !self.create_dirs {
            for file in self.outputs.iter().filter(|o| o.as_str() != "-") {
                folder_is_there(dir, file)?;
            }
        }
        for (i, url) in urls.iter().enumerate() {
            let login = user.as_deref().map_or(Login::Netrc(self.netrc()), Login::Given);
            let dated = self.dated_by_server(url);
            // The file a fetch goes on with, by what of the document is in it
            // and in hand.
            let part = match (self.resumes, self.outputs.last()) {
                (false, _) => None,
                (true, Some(o)) if o == "-" => None,
                (true, Some(file)) => Some((dir.join(file), joined.held())),
                (true, None) => Some((self.named_after(url, dir)?, 0)),
            };
            let held = part.as_ref().map(|(file, more)| length_of(file) + more);
            let transfer = Transfer { limits: self.limits, held };
            let into_one = self.tool == Tool::Wget && self.outputs.last().is_some_and(|o| o != "-");
            let mut own = Spool::new(dir);
            let into = if into_one { &mut joined } else { &mut own };
            let before = into.held();
            let modified = fetch(method, url, self.coding(), &headers, body.as_deref(), login, dated, transfer, into)
                .with_context(|| format!("fetching {url}"))?;
            if let (Some((file, _)), true) = (&part, into.held() == before && held.is_some_and(|held| held > 0)) {
                status!("{} holds all of {url}", file.display());
                continue;
            }
            let output = match self.tool {
                Tool::Curl => self.outputs.get(i).map(String::as_str).unwrap_or("-"),
                Tool::Wget => match self.outputs.last() {
                    Some(o) => o.as_str(),
                    None => "",
                },
            };
            match (self.tool, output) {
                (_, "-") => own.copy_to(stdout).context("writing to standard output")?,
                (Tool::Wget, "") => {
                    let target = self.named_after(url, dir)?;
                    write_dated(&target, &mut own, modified, true, self.resumes)?;
                    status!("fetched {url} → {} ({} bytes)", target.display(), own.held());
                }
                (Tool::Wget, _) => joined_date = modified,
                (Tool::Curl, file) => {
                    write_dated(&dir.join(file), &mut own, modified, self.create_dirs, false)?;
                    status!("fetched {url} → {file} ({} bytes)", own.held());
                }
            }
        }
        if let (Tool::Wget, Some(file)) = (self.tool, self.outputs.last().filter(|o| o.as_str() != "-")) {
            // A file that holds all there is keeps its date.
            if self.resumes && joined.held() == 0 && length_of(&dir.join(file)) > 0 {
                return Ok(());
            }
            write_dated(&dir.join(file), &mut joined, joined_date, self.create_dirs, self.resumes)?;
            status!("fetched {} → {file} ({} bytes)", urls.join(" "), joined.held());
        }
        stdout.flush().context("writing to standard output")
    }

    /// The request body: each piece as it is sent, joined by `&`.
    fn body(&self, dir: &Path) -> Result<Vec<u8>> {
        let mut out: Vec<u8> = Vec::new();
        for (i, piece) in self.data.iter().enumerate() {
            if i > 0 {
                out.push(b'&');
            }
            match piece {
                Data::Form(field) => out.extend(form_body(std::slice::from_ref(field), dir)?),
                Data::Text(text) => out.extend_from_slice(text.as_bytes()),
                Data::File { path, strip_line_breaks } => {
                    let from = dir.join(path);
                    let mut bytes = std::fs::read(&from)
                        .with_context(|| format!("reading the request body from {}", from.display()))?;
                    if *strip_line_breaks {
                        bytes.retain(|b| !matches!(b, b'\r' | b'\n'));
                    }
                    out.extend(bytes);
                }
            }
        }
        Ok(out)
    }

    /// The file wget names after `url`, in its `-P` directory, with whatever
    /// is already there gone on with (`-c`), or moved aside or left alone as
    /// `--backups` says.
    fn named_after(&self, url: &str, dir: &Path) -> Result<PathBuf> {
        let folder = match &self.prefix {
            Some(p) => dir.join(p),
            None => dir.to_path_buf(),
        };
        let name = file_name_of(url);
        let numbered = |n: u32| folder.join(format!("{name}.{n}"));
        let target = folder.join(&name);
        if self.resumes || !target.exists() {
            return Ok(target);
        }
        if self.backups == 0 {
            return Ok((1..).map(numbered).find(|p| !p.exists()).expect("some number is free"));
        }
        for n in (1..self.backups).rev() {
            if numbered(n).exists() {
                std::fs::rename(numbered(n), numbered(n + 1))
                    .with_context(|| format!("keeping {}", numbered(n).display()))?;
            }
        }
        std::fs::rename(&target, numbered(1)).with_context(|| format!("keeping {}", target.display()))?;
        Ok(target)
    }
}

/// The password of `user`, which a line names with none: what is typed where the build has a
/// terminal, and else the first line of its standard input, which is mostly nothing.
fn password_of(user: &str) -> String {
    use std::io::{BufRead, Write as _};
    let terminal = std::fs::File::open("/dev/tty").ok();
    let hidden = terminal.as_ref().and_then(crate::util::terminal::Unechoed::of);
    eprint!("Enter host password for user '{user}':");
    let _ = std::io::stderr().flush();
    let mut line = Vec::new();
    let _ = match terminal {
        Some(terminal) => std::io::BufReader::new(terminal).read_until(b'\n', &mut line),
        None => std::io::stdin().lock().read_until(b'\n', &mut line),
    };
    if hidden.is_some() {
        eprintln!();
    }
    String::from_utf8_lossy(line.strip_suffix(b"\n").unwrap_or(&line)).into_owned()
}

/// The length of `file`, which is nothing where there is none.
fn length_of(file: &Path) -> u64 {
    std::fs::metadata(file).map_or(0, |m| if m.is_file() { m.len() } else { 0 })
}

/// A length of time as wget reads it: a number of seconds, or of the unit its
/// last letter names (`s`, `m`, `h`, `d` or `w`), with or without decimals.
fn seconds(text: &str) -> Option<Duration> {
    let text = text.trim_ascii();
    let units = [('s', 1.0), ('m', 60.0), ('h', 3600.0), ('d', 86400.0), ('w', 604800.0)];
    let named = units.iter().find_map(|(unit, long)| {
        text.strip_suffix([*unit, unit.to_ascii_uppercase()]).map(|number| (number.trim_ascii_end(), *long))
    });
    let (number, long) = named.unwrap_or((text, 1.0));
    if !number.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return None;
    }
    let number: f64 = number.parse().ok()?;
    Some(Duration::try_from_secs_f64(number * long).unwrap_or(Duration::MAX))
}

/// A number of tries as wget reads one: the digits it starts with, where none are 0 and
/// so without end, as `inf` is.
fn tries(text: &str) -> Option<u32> {
    let text = text.trim_ascii_start();
    let digits = &text[..text.bytes().take_while(u8::is_ascii_digit).count()];
    match digits {
        "" => (!text.starts_with('-')).then_some(0),
        digits => digits.parse().ok(),
    }
}

/// A length of time as curl reads it: a number of seconds, with or without decimals.
fn decimal(text: &str) -> Option<Duration> {
    let text = text.trim_ascii_start();
    let number: f64 = text.bytes().all(|b| b.is_ascii_digit() || b == b'.').then(|| text.parse().ok())??;
    Some(Duration::try_from_secs_f64(number).unwrap_or(Duration::MAX))
}

/// A number of bytes as `tool` reads one in `--limit-rate`: with a last letter that
/// multiplies it, and decimals only for wget.
fn bytes(tool: Tool, text: &str) -> Option<u64> {
    let last = text.bytes().last()?.to_ascii_lowercase();
    let units: &[u8] = if tool == Tool::Curl { b"bkmgtp" } else { b"\0kmgt" };
    let unit = units.iter().position(|unit| *unit == last);
    let number = if unit.is_some() { &text[..text.len() - 1] } else { text };
    if !number.bytes().all(|b| b.is_ascii_digit() || b == b'.' && tool == Tool::Wget) {
        return None;
    }
    let number: f64 = number.parse().ok()?;
    Some((number * 1024f64.powi(unit.unwrap_or(0) as i32)) as u64)
}

fn is_http(url: &str) -> bool {
    let lower = url.get(..8).unwrap_or(url).to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

/// Whether owlmake fetches `url`: an http or https URL, an ftp URL that names one file, or
/// an address that names no scheme.
fn is_fetched(url: &str) -> bool {
    is_http(url) || FtpUrl::parse(url).is_ok() || names_no_scheme(url)
}

/// Whether `url` says where a file is and not how it is asked for (`x.org/a.tsv`), which
/// wget and curl ask for over HTTP. A recipe may hold any word there that a run is to replace
/// (`URL = NO_URL_GIVEN`). curl takes a host called `ftp.` something for one of FTP, and
/// neither that nor a word that opens with no name of a host is one.
fn names_no_scheme(url: &str) -> bool {
    !url.contains("://") && url.starts_with(|c: char| c.is_ascii_alphanumeric()) && !url.starts_with("ftp.")
}

/// `url` as it is asked for: over HTTP where it names no scheme.
fn with_its_scheme(url: &str) -> std::borrow::Cow<'_, str> {
    match names_no_scheme(url) {
        true => format!("http://{url}").into(),
        false => url.into(),
    }
}

/// Whether a fetch step that states `server_time` dates its file by the server of the
/// `url` it is given when it runs.
///
/// A step whose address a run gives states what its line does over HTTP. Over FTP wget,
/// the tool that waits to be asked who it is, takes no date of the server.
pub(super) fn takes_the_servers_date(url: &str, netrc: Netrc, server_time: bool) -> bool {
    server_time && !(netrc == Netrc::WhenAsked && is_ftp(url))
}

/// The login a fetch gives a server its URL gives none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Login<'a> {
    /// `USER:PASSWORD`, which an HTTP request's `headers` hold already. It is
    /// given in place of the URL's.
    Given(&'a str),
    /// The one `~/.netrc` has for the server, where it has one, when [`Netrc`] says.
    Netrc(Netrc),
}

/// Fetch `url` into `into`. Over HTTP or HTTPS it is a `method` request with `headers`
/// and `body`, whose answer's coding is kept or undone as `coding` says; over FTP
/// the file is retrieved.
/// What is given — where `dated` asks for it and the server says — is the time
/// the server dates it by, in seconds since 1970-01-01 UTC. `transfer` says
/// how often the fetch is tried, how long the server is waited for and which of the
/// bytes are wanted: over FTP the whole file is retrieved, and those in hand left out.
pub(super) fn fetch(
    method: &str,
    url: &str,
    coding: Coding,
    headers: &[(&str, &str)],
    body: Option<&[u8]>,
    login: Login,
    dated: bool,
    transfer: Transfer,
    into: &mut dyn Store,
) -> Result<Option<i64>> {
    let (given, netrc) = match login {
        Login::Given(given) => (Some(given), Netrc::Never),
        Login::Netrc(netrc) => (None, netrc),
    };
    let url = &*with_its_scheme(url);
    if is_ftp(url) {
        let file = FtpUrl::parse(url).map_err(|why| anyhow::anyhow!("`{url}` {why}"))?;
        return crate::io::ftp::retrieve(&file, given, netrc, dated, &transfer.limits, transfer.held.unwrap_or(0), into);
    }
    let answer = crate::io::http_transfer(method, url, coding, headers, body, netrc, transfer, into)?;
    Ok(answer.last_modified.as_deref().filter(|_| dated).and_then(http_date_secs))
}

/// The name wget gives the file of a URL it is told no name for: the last
/// part of the path with the query, `index.html` where the path ends in `/`,
/// and percent escapes undone except those of `/` and of control characters.
fn file_name_of(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let rest = rest.split('#').next().unwrap_or(rest);
    let (path, query) = match rest.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (rest, None),
    };
    let last = match path.split_once('/') {
        Some((_, p)) => p.rsplit('/').next().unwrap_or(""),
        None => "",
    };
    let mut name = if last.is_empty() { "index.html".to_string() } else { percent_decoded(last) };
    if let Some(q) = query {
        name.push('?');
        name.push_str(&percent_decoded(q));
    }
    name
}

fn percent_decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16).map(|d| d as u8);
        match (bytes[i], bytes.get(i + 1).copied().and_then(hex), bytes.get(i + 2).copied().and_then(hex)) {
            (b'%', Some(hi), Some(lo)) if !matches!(hi << 4 | lo, b'/' | 0..=31 | 127) => {
                out.push(hi << 4 | lo);
                i += 3;
            }
            (b, _, _) => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Fail where the folder that `file` goes in, from `dir`, is missing, for a
/// fetch that does not make it. Asked before anything is fetched: a download
/// that has nowhere to go is not made.
pub(super) fn folder_is_there(dir: &Path, file: &str) -> Result<()> {
    match dir.join(file).parent() {
        Some(folder) if !folder.as_os_str().is_empty() && !folder.is_dir() => {
            bail!("{file}: No such file or directory")
        }
        _ => Ok(()),
    }
}

/// Write what was fetched to a file, or with `append` the rest of one, making the folder it
/// goes in where `create_dirs` says to, and date it with the server's time
/// (seconds since 1970-01-01 UTC) where one is given to date it by.
pub(super) fn write_dated(
    target: &Path,
    fetched: &mut Spool,
    modified: Option<i64>,
    create_dirs: bool,
    append: bool,
) -> Result<()> {
    if let Some(folder) = target.parent().filter(|_| create_dirs) {
        std::fs::create_dir_all(folder).with_context(|| format!("making {}", folder.display()))?;
    }
    let to = std::fs::OpenOptions::new().create(true).write(true).append(append).truncate(!append).open(target);
    to.and_then(|mut to| fetched.copy_to(&mut to))
        .with_context(|| format!("writing {}", target.display()))?;
    if let Some(t) = modified {
        let _ = set_file_mtime(target, t);
    }
    Ok(())
}

/// The options and values of the `curl` and `wget` commands in a shell line
/// that owlmake does not read, by the command that has them. Such a command
/// is one owlmake answers when the line runs, so what it cannot read then is
/// known when the plan is made.
pub(crate) fn unread_in_shell_line(commands: &[String]) -> Option<(Tool, Vec<String>)> {
    commands.iter().find_map(|command| {
        let words = SimpleCommand::read_loosely(command).words;
        let (word, args) = command_of(&words)?;
        let tool = Tool::named(word)?;
        FetchLine::read(tool, args).err().map(|unread| (tool, unread))
    })
}

/// The command word and the arguments among the words of one command of a shell
/// line ([`SimpleCommand::words`]): the word follows the reserved words that lead
/// into it and the assignments made for it.
pub(crate) fn command_of(words: &[String]) -> Option<(&str, &[String])> {
    let lead = words
        .iter()
        .take_while(|w| {
            matches!(w.as_str(), "if" | "then" | "else" | "elif" | "do" | "while" | "until" | "!" | "{" | "(" | "time")
                || is_assignment(w)
        })
        .count();
    let (word, args) = words[lead..].split_first()?;
    Some((word.trim_start_matches(['@', '+', '-', '(']), args))
}

pub(super) fn is_assignment(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    })
}

/// `om curl …` / `om wget …`: the command a recipe line names, answered here.
/// The process's working directory and standard output are the command's.
pub fn main(tool: Tool, args: &[String]) -> i32 {
    let outcome = FetchLine::read_to_run(tool, args)
        .and_then(|line| line.run(Path::new("."), &mut std::io::stdout().lock()));
    match outcome {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{}: {e:#}", tool.name());
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(s: &str) -> Vec<String> {
        crate::odk::robot::tokenize(s)
    }

    fn read(line: &str) -> std::result::Result<FetchLine, Vec<String>> {
        let w = words(line);
        FetchLine::read(Tool::named(&w[0]).unwrap(), &w[1..])
    }

    /// A file is dated by the server only where the tool dates it so: wget's
    /// file over HTTP unless told otherwise, curl's with `-R`, and never what
    /// the shell writes from the tool's standard output.
    #[test]
    fn a_fetched_file_is_dated_as_its_tool_dates_it() {
        let dated = |line: &str, redirect: Option<&str>| match read(line).unwrap().as_file_op(redirect) {
            Some(FileOp::Fetch { server_time, .. }) => server_time,
            other => panic!("{line}: {other:?}"),
        };
        assert!(!dated("curl -sSL http://x/m.owl -o m.owl", None));
        assert!(dated("curl -sSLR http://x/m.owl -o m.owl", None));
        assert!(dated("curl --remote-time http://x/m.owl --output m.owl", None));
        assert!(!dated("curl -R -L -s http://x/m.owl", Some("m.owl")));
        assert!(dated("wget -q http://x/m.owl -O m.owl", None));
        assert!(dated("wget -qOm.owl http://x/m.owl", None));
        assert!(!dated("wget --no-use-server-timestamps http://x/m.owl -O m.owl", None));
        assert!(!dated("wget -q -O - http://x/m.owl", Some("m.owl")));
        // Over FTP, wget dates the file when it writes it.
        assert!(!dated("wget --no-check-certificate ftp://x/pub/RDO.obo -O mirror/rdo.obo", None));
        assert!(dated("curl -sSR ftp://x/pub/RDO.obo -o rdo.obo", None));
        assert!(!dated("curl -sS ftp://x/pub/RDO.obo -o rdo.obo", None));
    }

    /// A retrieval over FTP has no coding, headers or form, whatever the line
    /// gives: wget and curl send those over HTTP alone.
    #[test]
    fn a_retrieval_over_ftp_is_the_file_as_sent() {
        for line in [
            "wget --compression=gzip ftp://x/pub/RDO.obo -O rdo.obo",
            "curl --compressed -H 'Accept: text/plain' ftp://x/pub/RDO.obo -o rdo.obo",
            "curl --data-urlencode query@q.rq ftp://x/pub/RDO.obo -o rdo.obo",
        ] {
            match read(line).unwrap().as_file_op(None) {
                Some(FileOp::Fetch { coding, headers, form, .. }) => {
                    assert_eq!((coding, headers.len(), form.len()), (Coding::AsSent, 0, 0), "{line}")
                }
                other => panic!("{line}: {other:?}"),
            }
        }
    }

    /// The headers a wget line has a request hold, as wget 1.21.4 has them: the last of a name,
    /// none of those ahead of an empty one, and one without a value.
    #[test]
    fn a_wget_line_gives_a_request_headers_of_its_own() {
        let headers = |options: &str| read(&format!("wget {options} http://x/a -O a")).map(|line| line.headers);
        for (options, held) in [
            ("--header 'X-One: 1' --header='X-Two:2'", vec!["X-One: 1", "X-Two:2"]),
            ("--header='X-One: 1' --header='Accept: a' --header='x-one: 2'", vec!["x-one: 2", "Accept: a"]),
            ("--header='X-One: 1' --header='' --header='X-Two: 2'", vec!["X-Two: 2"]),
            ("--header=X-One:", vec!["X-One:"]),
            ("--header=\"Authorization: Bearer $TOKEN\"", vec!["Authorization: Bearer $TOKEN"]),
        ] {
            assert_eq!(headers(options).unwrap(), held, "{options}");
        }
        for refused in ["nothing", ": x", "a b: x"] {
            assert_eq!(headers(&format!("--header='{refused}'")).unwrap_err(), [format!("--header {refused}")]);
        }
        let step = read("wget --header='accept: text/turtle' http://x/a -O a").unwrap().as_file_op(None);
        assert!(matches!(step, Some(FileOp::Fetch { headers, .. }) if headers == ["accept: text/turtle"]));
    }

    /// Every other shape is read, to run as the command it is, and is no
    /// one-file step.
    #[test]
    fn a_line_that_is_not_one_url_to_one_file_is_read_and_is_no_step() {
        for line in [
            "wget -O - http://x/a.sssom.tsv",
            "wget http://x/a.sssom.tsv -O -",
            "wget http://x/mim2gene_medgen",
            "wget http://x/a http://x/b -O ab",
            "wget -i patterns/external.txt --backups=1 -P tmp/dosdp",
            "curl -L http://x/a.nt.gz",
            "curl http://x/a -o a http://x/b -o b",
            "curl -X POST --data-binary @blazegraph/dataloader.txt --header 'Content-Type:text/plain' http://localhost:8889/bigdata/dataloader",
            "curl -s -X POST http://x/releases -H 'Accept: */*' -u me:secret -d '{ \"tag_name\": \"v1\" }'",
            "curl -sfL `cat version.txt` -o mirror/mondo.owl",
            "curl -s https://api.github.com/repos/${GITHUB_REPO}/releases/tags/${TAGNAME}",
            "wget ftp://ftp.ncbi.nih.gov/gene/DATA/mim2gene_medgen",
            "curl -sS -u someone:secret ftp://x/pub/RDO.obo -o rdo.obo",
        ] {
            let read = read(line).unwrap_or_else(|unread| panic!("{line}: {unread:?}"));
            assert!(read.as_file_op(None).is_none(), "{line}");
        }
    }

    /// What owlmake does not read is named: the option as written, or the
    /// value it cannot use.
    #[test]
    fn what_a_fetch_line_does_not_read_is_named() {
        let unread = |line: &str| read(line).err().unwrap_or_else(|| panic!("{line} is read"));
        assert_eq!(unread("wget -r -np http://x/dir/"), ["-r", "-np"]);
        assert_eq!(unread("curl -sSLZ http://x/a -o a"), ["-sSLZ"]);
        assert_eq!(unread("wget --post-data=a=b http://x/q -O q"), ["--post-data=a=b"]);
        assert_eq!(unread("curl -T x.owl http://x/upload"), ["-T"]);
        assert_eq!(unread("curl ftp.x.org/pub/x.obo -o x.obo"), ["ftp.x.org/pub/x.obo"]);
        assert_eq!(unread("wget sftp://x/pub/x.obo -O x.obo"), ["sftp://x/pub/x.obo"]);
        // An ftp URL that names no one file: a directory, or files by a pattern.
        assert_eq!(unread("wget ftp://x/pub/ -O index.html"), ["ftp://x/pub/"]);
        assert_eq!(unread("curl -s ftp://x/pub/"), ["ftp://x/pub/"]);
        assert_eq!(unread("wget 'ftp://x/pub/*.obo'"), ["ftp://x/pub/*.obo"]);
        assert_eq!(unread("wget ftp://someone@x/pub/x.obo"), ["ftp://someone@x/pub/x.obo"]);
        assert_eq!(unread("curl --data-binary @- http://x/q"), ["--data-binary @-"]);
        assert_eq!(unread("curl -H 'Accept:' http://x/q -o q"), ["-H Accept:"]);
        // A form curl reads in a way of its own, and two bodies for one request.
        assert_eq!(unread("curl -F a http://x/q"), ["-F a"]);
        assert_eq!(unread("curl -F f=@- http://x/q"), ["-F f=@-"]);
        assert_eq!(unread("curl -F 'f=@a.txt,b.txt' http://x/q"), ["-F f=@a.txt,b.txt"]);
        assert_eq!(unread("curl -F 'f=\"a;b\"' http://x/q"), ["-F f=\"a;b\""]);
        assert_eq!(unread("curl -F 'f=a;headers=\"X: y\"' http://x/q"), ["-F f=a;headers=\"X: y\""]);
        assert_eq!(unread("curl -F a=b -d c=d http://x/q"), ["-F and -d together"]);
        assert_eq!(
            unread("curl -F a=b -H 'Content-Type: text/turtle' http://x/q"),
            ["-F with -H Content-Type: text/turtle"]
        );
        assert_eq!(unread("wget -q"), ["(no URL)"]);
        // In a shell line, by the command that has it.
        let in_line = |commands: &[&str]| {
            unread_in_shell_line(&commands.iter().map(|c| c.to_string()).collect::<Vec<_>>())
        };
        assert_eq!(
            in_line(&["if [ -s list.txt ]", "then wget -N -i list.txt -P tmp", "fi"]),
            Some((Tool::Wget, vec!["-N".to_string()]))
        );
        assert_eq!(in_line(&["curl -L http://x/a.nt.gz 2>/dev/null", "gzip -d > a.nt"]), None);
        assert_eq!(in_line(&["2>&1 >log.txt wget http://x/a -O a < /dev/null"]), None);
        // An operator in quotes is part of an argument.
        assert_eq!(in_line(&["curl -T '>x' http://x/upload"]), Some((Tool::Curl, vec!["-T".into(), ">x".into()])));
    }

    /// The body a form is sent as, `B` standing for the boundary between its parts, is the
    /// one curl 8.5.0 sent for each of these lines.
    #[test]
    fn a_multipart_form_is_sent_as_curl_sends_it() {
        let dir = crate::scratch::dir().join("fetch_form");
        std::fs::create_dir_all(&dir).unwrap();
        for (name, held) in [("in.txt", "one\n"), ("x.xml", "<a/>\n"), ("in.owl", "owl")] {
            std::fs::write(dir.join(name), held).unwrap();
        }
        let sent = |line: &str| {
            let line = read(&format!("{line} http://x/upload")).unwrap_or_else(|unread| panic!("{line}: {unread:?}"));
            let (boundary, body) = multipart(&line.form, &dir).unwrap();
            String::from_utf8(body).unwrap().replace(&boundary, "B")
        };
        for (line, parts) in [
            ("curl -F a=b", &["; name=\"a\"\r\n\r\nb"][..]),
            ("curl --form file=@in.txt", &["; name=\"file\"; filename=\"in.txt\"\r\nContent-Type: text/plain\r\n\r\none\n"]),
            (
                "curl -F f=@./in.owl",
                &["; name=\"f\"; filename=\"in.owl\"\r\nContent-Type: application/octet-stream\r\n\r\nowl"],
            ),
            (
                "curl -F 'f=@x.xml;type=text/x;filename=n.t'",
                &["; name=\"f\"; filename=\"n.t\"\r\nContent-Type: text/x\r\n\r\n<a/>\n"],
            ),
            ("curl -F 'f=<in.txt'", &["; name=\"f\"\r\n\r\none\n"]),
            ("curl -F 'f= x ;type=text/y'", &["; name=\"f\"\r\nContent-Type: text/y\r\n\r\nx"]),
            ("curl --form-string 'a=@b;c'", &["; name=\"a\"\r\n\r\n@b;c"]),
            ("curl -F =b", &["\r\n\r\nb"]),
            (
                "curl -F 'f=@in.txt;filename=n.zz'",
                &["; name=\"f\"; filename=\"n.zz\"\r\nContent-Type: text/plain\r\n\r\none\n"],
            ),
            (
                "curl -F 'na\"me=1' -F g=@x.xml",
                &[
                    "; name=\"na%22me\"\r\n\r\n1",
                    "; name=\"g\"; filename=\"x.xml\"\r\nContent-Type: application/xml\r\n\r\n<a/>\n",
                ],
            ),
        ] {
            let expected: String =
                parts.iter().map(|part| format!("--B\r\nContent-Disposition: form-data{part}\r\n")).collect();
            assert_eq!(sent(line), expected + "--B--\r\n", "{line}");
        }
        // A part that holds the boundary has another between it and the next.
        let line = read("curl --form-string a=------------------------owlmake0 http://x/upload").unwrap();
        assert_eq!(multipart(&line.form, &dir).unwrap().0, "------------------------owlmake1");
        // A form is no download of one URL to one file, which a step of its own is.
        assert!(read("curl -F a=b http://x/upload -o a.txt").unwrap().as_file_op(None).is_none());
        let missing = read("curl -F f=@gone.txt http://x/upload").unwrap();
        let err = format!("{:#}", missing.run(&dir, &mut Vec::new()).unwrap_err());
        assert!(err.contains("gone.txt for the form field `f`"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An ftp URL that is not read where the plan is made, because the shell
    /// gives it, is refused by name when the line runs.
    #[test]
    fn an_ftp_url_given_by_the_shell_is_checked_when_the_line_runs() {
        let dir = crate::scratch::dir().join("fetch_ftp_list");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("urls.txt"), "ftp://x/pub/\n").unwrap();
        let line = read("wget -q -i urls.txt").unwrap();
        let err = line.run(&dir, &mut Vec::new()).unwrap_err().to_string();
        assert!(err.contains("`ftp://x/pub/` names a directory, not a file"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// wget's options for going on with a file, for how long it waits, for a refused
    /// connection and for what it shows, each with the values wget 1.25.0 takes and
    /// refuses. A line that goes on with a file is no [`FileOp::Fetch`], which does not
    /// state that.
    #[test]
    fn a_wget_line_says_how_a_transfer_goes_on() {
        let taken = |options: &str| read(&format!("wget {options} http://x/a -O a"));
        for (options, is_a_step) in [
            ("--retry-connrefused", true),
            ("--progress=bar:force", true),
            ("--progress dot:giga", true),
            ("--progress=", true),
            ("-c", false),
            ("-qc", false),
            ("--continue", false),
            ("--read-timeout=20", true),
            ("--read-timeout 20", true),
            ("--retry-connrefused --read-timeout=20 --continue --progress=bar:force", false),
        ] {
            let line = taken(options).unwrap_or_else(|unread| panic!("{options}: {unread:?}"));
            assert_eq!(line.as_file_op(None).is_some(), is_a_step, "{options}");
        }
        for options in ["--progress=none", "--progress=BAR", "--read-timeout=soon", "--read-timeout=-1", "--continue=on"] {
            assert!(taken(options).is_err(), "{options}");
        }
        assert!(taken("-c --backups=2").is_err());

        let silence = |options: &str| taken(options).unwrap().limits.silence;
        let limit = |seconds: f64| Some(Duration::from_secs_f64(seconds));
        for (options, wait) in [
            ("--read-timeout=20", limit(20.0)),
            ("--read-timeout=.5", limit(0.5)),
            ("--read-timeout=5S", limit(5.0)),
            ("--read-timeout=1.5m", limit(90.0)),
            ("--read-timeout='2 h'", limit(7200.0)),
            ("--read-timeout=0", limit(0.0)),
            // Of two limits the last counts.
            ("--read-timeout=1 -T 9", limit(9.0)),
            ("-T 1 --read-timeout=9", limit(9.0)),
        ] {
            assert_eq!(silence(options), wait, "{options}");
        }
        for text in ["", ".", "s", "1x", "1e3", "1.2.3", "inf", "+1"] {
            assert_eq!(seconds(text), None, "{text}");
        }

        // `-c` puts off a compression the server chooses, and one asked for by
        // name puts off `-c`.
        let line = taken("-c --compression=auto").unwrap();
        assert!(line.resumes && line.coding() == Coding::Identity);
        let line = taken("-c --compression=gzip").unwrap();
        assert!(!line.resumes && line.coding() == Coding::DecodedUnlessGzipFile);
    }

    /// The limits a line gives are those of its step, each with the values curl 8.5.0 and
    /// wget 1.21.4 take and refuse. One whose value is known only when the line runs is
    /// read then.
    #[test]
    fn a_fetch_states_the_limits_its_line_gives() {
        let limits = |options: &str| {
            let to = if options.starts_with("curl") { "-o" } else { "-O" };
            let line = read(&format!("{options} http://x/a {to} a")).unwrap_or_else(|unread| panic!("{options}: {unread:?}"));
            match line.as_file_op(None) {
                Some(FileOp::Fetch { limits, .. }) => Some(limits),
                _ => None,
            }
        };
        let none = Limits::default;
        let secs = |n: f64| Some(Duration::from_secs_f64(n));
        for (options, expected) in [
            ("curl -sSL", none()),
            ("curl --retry 4 --max-time 200", Limits { tries: Some(5), time: secs(200.0), ..none() }),
            ("curl --retry 0 -m 1.5", Limits { tries: Some(1), time: secs(1.5), ..none() }),
            ("curl -m .5 -m 0", none()),
            (
                "curl --retry 9 --retry-delay 2 --retry-max-time 60",
                Limits { tries: Some(10), delay: secs(2.0), retry_time: secs(60.0), ..none() },
            ),
            ("curl --retry-delay 0 --retry-max-time 0 --connect-timeout 0", none()),
            ("curl --connect-timeout 2.5 --limit-rate 3M", Limits { connect: secs(2.5), rate: Some(3 << 20), ..none() }),
            ("curl --limit-rate 0", none()),
            ("wget -t1", Limits { tries: Some(1), ..none() }),
            ("wget --tries=3 -T 20", Limits { tries: Some(3), connect: secs(20.0), silence: secs(20.0), ..none() }),
            ("wget -T2m --read-timeout=1", Limits { connect: secs(120.0), silence: secs(1.0), ..none() }),
            ("wget -t 20", Limits { tries: Some(20), longest_delay: secs(10.0), ..none() }),
            ("wget -t 2.5", Limits { tries: Some(2), ..none() }),
            ("wget -t some --waitretry=1", Limits { tries: Some(0), longest_delay: secs(1.0), ..none() }),
            ("wget -t inf --waitretry=0", Limits { tries: Some(0), longest_delay: secs(0.0), ..none() }),
            ("wget -t2 --retry-connrefused", Limits { tries: Some(2), refused: true, ..none() }),
            // With no number of tries there is none for a refused connection to count against.
            ("wget --retry-connrefused", none()),
            ("wget --limit-rate=1.5k", Limits { rate: Some(1536), ..none() }),
            ("wget --limit-rate=300", Limits { rate: Some(300), ..none() }),
        ] {
            assert_eq!(limits(options), Some(expected), "{options}");
        }
        for late in ["curl --max-time $T", "curl --retry $N", "wget -t $N", "wget --limit-rate=$R"] {
            assert_eq!(limits(late), None, "{late}");
        }
        for refused in [
            "curl --retry some", "curl --retry 1.5", "curl --retry -1", "curl --retry-delay 1.5", "curl --max-time 1s",
            "curl --max-time -1", "curl --max-time ''", "curl --connect-timeout x", "curl --limit-rate 1.5k",
            "curl --limit-rate 1x", "curl --limit-rate 1kb", "wget -t -1", "wget -T soon",
            "wget --waitretry=x", "wget --limit-rate=1x", "wget --limit-rate=1kb", "wget --limit-rate=k",
        ] {
            assert!(read(&format!("{refused} http://x/a")).is_err(), "{refused}");
        }
    }

    #[test]
    fn a_file_is_named_after_its_url_as_wget_names_it() {
        for (url, name) in [
            ("http://x/plain/bare.txt", "bare.txt"),
            ("http://x/plain/q.txt?a=1&b=2", "q.txt?a=1&b=2"),
            ("http://x/dir/", "index.html"),
            ("http://x", "index.html"),
            ("http://x/a%20b%2Fc.txt#frag", "a b%2Fc.txt"),
            ("ftp://ftp.ncbi.nih.gov/gene/DATA/mim2gene_medgen", "mim2gene_medgen"),
            ("ftp://someone:pw@x/bin/with%20space.txt", "with space.txt"),
        ] {
            assert_eq!(file_name_of(url), name, "{url}");
        }
    }
}

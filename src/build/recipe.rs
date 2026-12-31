//! Decompose a recipe line the plan recorded into declarative commands and
//! execute it in-process.
//!
//! Each recipe line is parsed and decomposed rather than replayed through a
//! shell: a `robot`/`jq`/`sssom` invocation becomes an explicit call to the
//! matching owlmake subcommand, and `cp`/`mv`/`rm`/`mkdir`/`touch` become
//! native, declarative [`FileOp`]s. Only genuine text processors and control
//! constructs (perl/grep/sed/awk, `if`/`for`/…) — and pipelines that mix them —
//! still reach a shell, and even there owlmake's own implementations are
//! substituted by explicit binary path, so a recipe cannot pick up a same-named
//! binary from the environment.
//!
//! The decomposed form is recorded in the plan ([`crate::plan::step::Step`]), so a
//! release is described declaratively: every tool invocation and file operation is
//! served by the `om` binary itself, so nothing else has to be installed for them,
//! and the only outside dependencies left are the shell and whatever interpreters
//! a repo's own scripts need.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

use anyhow::{bail, Context, Result};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::held_fetch::{programs, quoted, runs_text, Named, Program};
use super::started::{is_refused, StepShell};
use crate::io::spool::{Spool, Store as _};
use crate::odk::robot::{self, ShellSep};

/// A native file-system operation lifted out of a recipe (so it runs without a
/// shell). The final argument of `cp`/`mv` is the destination; the rest sources.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum FileOp {
    /// `cp [-r] SRC... DST`, or `rsync [-r] [-R] SRC... DST` (`rsync`).
    ///
    /// `relative`: each source's own relative path is recreated under the
    /// destination, `a/b.owl` landing at `DST/a/b.owl` rather than `DST/b.owl`.
    ///
    /// A source whose destination is the source itself is refused by `cp`, and
    /// the copy fails once it has done every other source. `rsync` finds such a
    /// destination up to date and leaves it.
    Copy {
        src: Vec<String>,
        dst: String,
        #[serde(default)]
        recursive: bool,
        #[serde(default)]
        relative: bool,
        #[serde(default)]
        rsync: bool,
    },
    /// `mv SRC... DST`. A source whose destination is the source itself is
    /// refused, and the move fails once it has done every other source.
    Move { src: Vec<String>, dst: String },
    /// `rm [-r] [-f] PATH...`
    Remove {
        paths: Vec<String>,
        #[serde(default)]
        recursive: bool,
        #[serde(default)]
        force: bool,
    },
    /// `mkdir [-p] PATH...`
    Mkdir {
        paths: Vec<String>,
        #[serde(default)]
        parents: bool,
    },
    /// `touch PATH...`
    Touch { paths: Vec<String> },
    /// `cat SRC... >> DST` (append) or `cat SRC... > DST` (overwrite) — concatenate
    /// files into a destination natively.
    ///
    /// DST is opened before any file is read, as a shell opens it, so it is there,
    /// and without `append` empty, whatever then goes wrong. A file that is not
    /// there is passed over and the step fails once it has done the others. So is
    /// one that is DST itself, where there is anything in it to read.
    Concat {
        src: Vec<String>,
        dst: String,
        #[serde(default)]
        append: bool,
    },
    /// `sort [-u] [IN...] > OUT` (or `-o OUT`) — a deterministic,
    /// locale-independent (byte-wise) sort of the lines of every IN together, so
    /// output doesn't drift between platforms the way the system `sort` can.
    ///
    /// OUT is opened, and emptied, before anything is read, as a shell opens it.
    /// With `reads_first` (`-o`) it is written once everything has been read, so it
    /// may be one of the files, and one that is not there leaves it as it was.
    Sort {
        input: Vec<String>,
        output: String,
        #[serde(default)]
        unique: bool,
        #[serde(default)]
        reads_first: bool,
    },
    /// `wget URL -O DST` / `curl [-sSL] URL -o DST` (or either with a `> DST`
    /// redirect) — fetch a URL to a file, natively over owlmake's own HTTP and
    /// FTP clients so a release does not depend on the system `wget`/`curl`
    /// being installed. MONDO's `reports/source-versions.tsv` is exactly this,
    /// and so is its `mirror/rdo.obo`, retrieved over FTP. A fetch line of any
    /// other shape runs as the command it is ([`super::fetch`]).
    ///
    /// `coding` is what the fetch asks the server for and what it writes of a
    /// coded answer. curl asks for no coding and writes the bytes as sent, so a
    /// `.gz` served with `Content-Encoding: x-gzip` is written as the gzip file
    /// it is; `curl --compressed` asks for gzip and writes the document the
    /// coding wraps. wget asks for the identity coding and writes the bytes as
    /// sent; `wget --compression=auto|gzip` asks for gzip and undoes it unless
    /// the answer is a gzip file in its own right.
    ///
    /// With `form` fields the request POSTs them (`curl --data-urlencode`), and
    /// `headers` (`curl -H`) go with the request either way. OBA's SwissLipids
    /// mirror is assembled from five SPARQL CONSTRUCTs, each POSTed to the
    /// endpoint as the `query` field read from a query file its own rule writes,
    /// with `accept:text/turtle` asking for the result as Turtle.
    ///
    /// A retrieval over FTP has no coding, headers or form: it writes the
    /// file's bytes as the server sends them.
    Fetch {
        url: String,
        dst: String,
        #[serde(default)]
        coding: crate::io::Coding,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        headers: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        form: Vec<FormField>,
        /// The file is dated by the server, where the server gives a date, and
        /// not with the time it is written: by the answer's `Last-Modified`
        /// over HTTP, and by the file's modification time over FTP. A target
        /// is remade when what it is made from is newer, so the date a fetched
        /// file carries decides what is built after it: over HTTP wget dates
        /// the file it writes by the server and curl only with `-R`; over FTP
        /// only curl does, with `-R`.
        #[serde(default, skip_serializing_if = "is_false")]
        server_time: bool,
        /// The folder `dst` goes in is made where it is missing (`curl
        /// --create-dirs`). Otherwise a missing folder fails the fetch, before
        /// anything is asked of the server.
        #[serde(default, skip_serializing_if = "is_false")]
        create_dirs: bool,
        /// When a server is given the login `~/.netrc` has for it. The login is
        /// whoever runs the build's, so the file is read when the step runs and
        /// no plan holds what it says.
        #[serde(default, skip_serializing_if = "crate::io::Netrc::is_never")]
        netrc: crate::io::Netrc,
        /// How often the fetch is tried, how long it waits and how fast it reads.
        #[serde(default, skip_serializing_if = "crate::io::Limits::are_none")]
        limits: crate::io::Limits,
    },
    /// `babelon merge A.tsv B.tsv … -o OUT` — concatenate babelon translation
    /// tables. A file-to-file op rather than a model op: the result is a TSV that
    /// a later `babelon convert` turns into OWL.
    BabelonMerge {
        inputs: Vec<String>,
        output: String,
        #[serde(default)]
        sort_tables: bool,
        #[serde(default)]
        drop_unknown_columns: bool,
        #[serde(default)]
        update_translations: bool,
    },
    /// `babelon prepare-translation IN.tsv --oak-adapter pronto:ONT.obo …` —
    /// reconcile a translation table against the current ontology, writing the
    /// updated profile plus the source-changed and not-translated reports.
    BabelonPrepare {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        input: Option<String>,
        /// The adapter handle verbatim (`pronto:hp.obo`).
        oak_adapter: String,
        language_code: String,
        fields: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        term_list: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        output: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        output_source_changed: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        output_not_translated: Option<String>,
        #[serde(default)]
        include_not_translated: bool,
        #[serde(default)]
        update_translation_status: bool,
        #[serde(default)]
        sort_tables: bool,
        #[serde(default)]
        drop_unknown_columns: bool,
    },
    /// `echo [-n] MSG [>|>> DST]` — print a message, optionally to a file. A
    /// backslash in it is read by the `echo` of the build's shell: `\t` is a tab
    /// where that shell is dash, and stays as it is where it is bash.
    Print {
        message: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        dst: Option<String>,
        #[serde(default)]
        append: bool,
        #[serde(default)]
        newline: bool,
    },
}

/// One field of the form a [`FileOp::Fetch`] POSTs, as `curl --data-urlencode`
/// gives it: `NAME=VALUE`, `NAME@FILE` for what a file holds, or either without
/// a name.
///
/// The value — written, or read from `file` when the step runs — is sent
/// form-encoded: ASCII letters and digits and `-._~` as they are, a space as
/// `+`, and every other byte as `%XX`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FormField {
    /// Sent as written, followed by `=`. A field with no name sends its value
    /// alone.
    pub name: String,
    /// The value as the recipe writes it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// The file whose bytes are the value, read when the step runs: a rule
    /// earlier in the same build may write it, as OBA's query files are written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
}

fn is_false(b: &bool) -> bool {
    !*b
}

impl FormField {
    /// A `curl --data-urlencode` argument as the field it sends: `NAME=VALUE`
    /// (split at the first `=`), else `NAME@FILE` (at the first `@`), else a
    /// bare value. `None` for what is not sent from the argument alone, a file read
    /// from standard input.
    pub(super) fn from_curl(arg: &str) -> Option<FormField> {
        let (name, file, rest) = match arg.split_once('=') {
            Some((name, rest)) => (name, false, rest),
            None => match arg.split_once('@') {
                Some((name, rest)) => (name, true, rest),
                None => ("", false, arg),
            },
        };
        let name = name.to_string();
        if file {
            if rest.is_empty() || rest == "-" {
                return None;
            }
            return Some(FormField { name, value: None, file: Some(rest.to_string()) });
        }
        Some(FormField { name, value: Some(rest.to_string()), file: None })
    }

    /// The field as it is sent, its value read from `dir` where it is a file's.
    fn encode(&self, dir: &Path) -> Result<String> {
        let value: Vec<u8> = match (&self.value, &self.file) {
            (Some(v), None) => v.as_bytes().to_vec(),
            (None, Some(f)) => {
                let path = dir.join(f);
                std::fs::read(&path).with_context(|| {
                    format!("reading {} for the form field `{}`", path.display(), self.name)
                })?
            }
            _ => bail!("the form field `{}` has to have either a value or a file, and only one", self.name),
        };
        let value = form_encode(&value);
        Ok(if self.name.is_empty() { value } else { format!("{}={value}", self.name) })
    }

    fn label(&self) -> String {
        match &self.file {
            Some(f) => format!("{} ← {f}", self.name),
            None => self.name.clone(),
        }
    }
}

/// `bytes` form-encoded: ASCII letters and digits and `-._~` as they are, a
/// space as `+`, every other byte as `%XX`.
fn form_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 3);
    for &b in bytes {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => out.push(b as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// The body a fetch POSTs: its fields, each encoded, joined by `&`.
pub(crate) fn form_body(form: &[FormField], dir: &Path) -> Result<Vec<u8>> {
    let fields = form.iter().map(|f| f.encode(dir)).collect::<Result<Vec<_>>>()?;
    Ok(fields.join("&").into_bytes())
}

/// A request header as a recipe writes it, `Name: value`, split in two; `None`
/// for anything else. The value may be nothing.
pub(crate) fn header_parts(header: &str) -> Option<(&str, &str)> {
    let (name, value) = header.split_once(':')?;
    let (name, value) = (name.trim(), value.trim());
    let token = |c: char| c.is_ascii_alphanumeric() || "!#$%&'*+-.^_`|~".contains(c);
    (!name.is_empty() && name.chars().all(token)).then_some((name, value))
}

impl FileOp {
    /// Try to read the words of a command with no redirection as a file
    /// operation. Returns `None` if the leading word is not a recognised file
    /// command — or if its flags go beyond the small, portable subset we model
    /// natively (so the caller can fall back to running it through a shell).
    pub fn parse(argv: &[String]) -> Option<FileOp> {
        FileOp::writing(argv, None)
    }

    /// The file operation a simple command is, its redirections included:
    /// `None` when its words are no file operation, or when one of its
    /// redirections does something the operation does not.
    ///
    /// The one redirection an operation takes is its standard output written
    /// to a file, by the operations whose output is what they print: `echo`,
    /// `cat`, `sort` and a fetch. Anything else a redirection does — read a
    /// file, open one for another descriptor, copy one descriptor onto
    /// another — is the shell's to do, so the command is the shell's to run.
    pub(crate) fn of_command(words: &[String], redirections: &[robot::Redirection]) -> Option<FileOp> {
        use robot::RedirectOp;
        match redirections {
            [] => FileOp::writing(words, None),
            [r] if r.fd == 1 && matches!(r.op, RedirectOp::Write | RedirectOp::Append) => {
                FileOp::writing(words, Some((r.target.as_str(), r.op == RedirectOp::Append)))
            }
            _ => None,
        }
    }

    /// The file operation `argv` is, with its standard output written to the
    /// file `stdout` names, appended to where its flag says so.
    fn writing(argv: &[String], stdout: Option<(&str, bool)>) -> Option<FileOp> {
        let (head, rest) = argv.split_first()?;
        let base = head.rsplit('/').next().unwrap_or(head);
        // These print nothing a redirection could take, and the file it would
        // open is no part of what they do.
        if stdout.is_some() && matches!(base, "cp" | "mv" | "rsync" | "rm" | "mkdir" | "touch") {
            return None;
        }
        match base {
            "cp" | "mv" => {
                let mut recursive = false;
                let mut operands = Vec::new();
                for a in rest {
                    match a.as_str() {
                        "-r" | "-R" | "--recursive" => recursive = true,
                        // `cp -a`/`-p`/`-f` etc.: still a plain copy for our needs.
                        "-a" | "-f" | "-p" | "-v" => {}
                        s if s.starts_with('-') => return None, // unmodelled flag
                        _ => operands.push(a.clone()),
                    }
                }
                if operands.len() < 2 {
                    return None;
                }
                let dst = operands.pop().unwrap();
                if base == "cp" {
                    Some(FileOp::Copy { src: operands, dst, recursive, relative: false, rsync: false })
                } else {
                    Some(FileOp::Move { src: operands, dst })
                }
            }
            "rsync" => {
                let mut recursive = false;
                let mut relative = false;
                let mut operands = Vec::new();
                for a in rest {
                    match a.as_str() {
                        "-R" | "--relative" => relative = true,
                        "-r" | "--recursive" | "-a" | "--archive" => recursive = true,
                        // Combined short flags: model only the letters above plus
                        // the inert verbosity/permission ones.
                        s if s.starts_with('-') && !s.starts_with("--") && s.len() > 1 => {
                            for c in s[1..].chars() {
                                match c {
                                    'R' => relative = true,
                                    'r' | 'a' => recursive = true,
                                    'v' | 'p' | 't' | 'q' => {}
                                    _ => return None,
                                }
                            }
                        }
                        s if s.starts_with('-') => return None,
                        _ => operands.push(a.clone()),
                    }
                }
                if operands.len() < 2 {
                    return None;
                }
                let dst = operands.pop().unwrap();
                Some(FileOp::Copy { src: operands, dst, recursive, relative, rsync: true })
            }
            "rm" => {
                let mut recursive = false;
                let mut force = false;
                let mut paths = Vec::new();
                for a in rest {
                    match a.as_str() {
                        "-r" | "-R" | "--recursive" => recursive = true,
                        "-f" | "--force" => force = true,
                        "-rf" | "-fr" | "-Rf" | "-fR" => {
                            recursive = true;
                            force = true;
                        }
                        s if s.starts_with('-') => return None,
                        _ => paths.push(a.clone()),
                    }
                }
                if paths.is_empty() {
                    return None;
                }
                Some(FileOp::Remove { paths, recursive, force })
            }
            "mkdir" => {
                let mut parents = false;
                let mut paths = Vec::new();
                for a in rest {
                    match a.as_str() {
                        "-p" | "--parents" => parents = true,
                        s if s.starts_with('-') => return None,
                        _ => paths.push(a.clone()),
                    }
                }
                (!paths.is_empty()).then_some(FileOp::Mkdir { paths, parents })
            }
            // An option gives the files another date than now (`-d DATE`,
            // `-r FILE`), or makes none (`-c`): the shell's `touch` to do.
            "touch" => {
                if rest.is_empty() || rest.iter().any(|a| a.starts_with('-')) {
                    return None;
                }
                Some(FileOp::Touch { paths: rest.to_vec() })
            }
            // `wget URL -O DST` / `curl URL -o DST`, or either with `> DST`: one
            // URL to one file, with curl's request headers and url-encoded form
            // fields. A fetch line of any other shape is not a file operation.
            "wget" | "curl" => {
                let (to, append) = stdout.unzip();
                if append == Some(true) {
                    return None;
                }
                let line = super::fetch::FetchLine::read(super::fetch::Tool::named(base)?, rest).ok()?;
                line.as_file_op(to)
            }
            // `cat SRC... >|>> DST` — concatenate into a file. Without a redirect
            // `cat` just streams to stdout, which isn't a file operation. With an
            // option (`-n` numbers the lines) or `-` for standard input it writes
            // something other than its files' bytes, which is the shell's to do.
            "cat" => {
                let (dst, append) = stdout?;
                if rest.is_empty() || rest.iter().any(|a| a.starts_with('-')) {
                    return None;
                }
                Some(FileOp::Concat { src: rest.to_vec(), dst: dst.to_string(), append })
            }
            // `sort [-u] [-o OUT] [IN...]` (or `sort … > OUT`). Modelled only when an
            // output target is given (a `-o`/redirect); a sort to stdout is not a
            // build file op. Bails on any sort flag we don't reproduce exactly
            // (numeric/field/reverse sorts), so those fall back to the shell. The
            // sort writes its output whole, so it takes no `>>`, and no output
            // file besides the one `-o` names.
            "sort" => {
                let mut unique = false;
                let mut output: Option<String> = None;
                let mut operands = Vec::new();
                let mut it = rest.iter();
                while let Some(a) = it.next() {
                    match a.as_str() {
                        "-u" | "--unique" => unique = true,
                        "-o" | "--output" => output = it.next().cloned(),
                        s if s.starts_with("-o") => output = Some(s[2..].to_string()),
                        s if s.starts_with('-') => return None, // unmodelled sort flag
                        _ => operands.push(a.clone()),
                    }
                }
                let (output, reads_first) = match (output, stdout) {
                    (output, None) => (output?, true),
                    (None, Some((to, false))) => (to.to_string(), false),
                    _ => return None,
                };
                Some(FileOp::Sort { input: operands, output, unique, reads_first })
            }
            // `echo [-n] MSG... [>|>> DST]`. What a shell's `echo` makes of any other
            // option (`-e`) is its own: one reads it and another says it.
            "echo" => {
                let (newline, words) = match rest {
                    [first, words @ ..] if first == "-n" => (false, words),
                    words => (true, words),
                };
                if words.first().is_some_and(|word| is_echo_option(word)) {
                    return None;
                }
                let (dst, append) = match stdout {
                    Some((d, a)) => (Some(d.to_string()), a),
                    None => (None, false),
                };
                Some(FileOp::Print { message: words.join(" "), dst, append, newline })
            }
            _ => None,
        }
    }

    /// A short human-readable label for the plan view.
    pub fn label(&self) -> String {
        match self {
            FileOp::Copy { src, dst, recursive, relative, rsync } => {
                let flag = match (recursive, relative) {
                    (true, true) => " -rR",
                    (true, false) => " -r",
                    (false, true) => " -R",
                    (false, false) => "",
                };
                let command = if *rsync { "rsync" } else { "cp" };
                format!("{command}{flag} {} → {dst}", src.join(" "))
            }
            FileOp::Move { src, dst } => format!("mv {} → {dst}", src.join(" ")),
            FileOp::Remove { paths, .. } => format!("rm {}", paths.join(" ")),
            FileOp::Mkdir { paths, parents } => {
                format!("mkdir{} {}", if *parents { " -p" } else { "" }, paths.join(" "))
            }
            FileOp::Touch { paths } => format!("touch {}", paths.join(" ")),
            FileOp::Fetch { url, dst, coding, form, netrc, .. } => {
                let coding = match coding {
                    crate::io::Coding::AsSent => "",
                    crate::io::Coding::Identity => "[identity]",
                    crate::io::Coding::Decoded => "[decoded]",
                    crate::io::Coding::DecodedUnlessGzipFile => "[decoded unless gzip file]",
                };
                let login = match netrc {
                    crate::io::Netrc::Never => "",
                    crate::io::Netrc::Sent => "[netrc]",
                    crate::io::Netrc::WhenAsked => "[netrc when asked]",
                };
                let coding = format!("{coding}{login}");
                if form.is_empty() {
                    format!("fetch{coding} {url} → {dst}")
                } else {
                    let fields: Vec<String> = form.iter().map(FormField::label).collect();
                    format!("fetch{coding} {url} (POST {}) → {dst}", fields.join(", "))
                }
            }
            FileOp::BabelonMerge { inputs, output, .. } => {
                format!("babelon merge {} file(s) → {output}", inputs.len())
            }
            FileOp::BabelonPrepare { language_code, output, .. } => format!(
                "babelon prepare-translation [{language_code}] → {}",
                output.as_deref().unwrap_or("-")
            ),
            FileOp::Concat { src, dst, append } => {
                format!("cat {} {} {dst}", src.join(" "), if *append { ">>" } else { ">" })
            }
            FileOp::Sort { input, output, unique, .. } => format!(
                "sort{} {} → {output}",
                if *unique { " -u" } else { "" },
                if input.is_empty() { "-".to_string() } else { input.join(" ") }
            ),
            FileOp::Print { message, dst, .. } => match dst {
                Some(d) => format!("echo … → {d}"),
                None => format!("echo {message}"),
            },
        }
    }

    /// Whether this is a message with a backslash in it. What one says to `echo` differs
    /// from one shell to another, so the build's own says such a message
    /// ([`echo_in_shell`]), and not [`run`](Self::run). Any other is the same from each.
    pub(super) fn is_for_a_shell(&self) -> bool {
        matches!(self, FileOp::Print { message, .. } if message.contains('\\'))
    }

    /// Execute the operation, resolving relative paths against `dir`.
    pub fn run(&self, dir: &Path) -> Result<()> {
        let p = |s: &str| dir.join(s);
        match self {
            FileOp::BabelonMerge {
                inputs,
                output,
                sort_tables,
                drop_unknown_columns,
                update_translations,
            } => {
                let paths: Vec<std::path::PathBuf> = inputs.iter().map(|i| p(i)).collect();
                let table = crate::cmd::babelon_tsv::merge(
                    &paths,
                    *sort_tables,
                    *drop_unknown_columns,
                    *update_translations,
                )?;
                table.write(&p(output))?;
            }
            FileOp::BabelonPrepare {
                input,
                oak_adapter,
                language_code,
                fields,
                term_list,
                output,
                output_source_changed,
                output_not_translated,
                include_not_translated,
                update_translation_status,
                sort_tables,
                drop_unknown_columns,
            } => {
                let (scheme, ont) = oak_adapter.split_once(':').with_context(|| {
                    format!("babelon prepare-translation: malformed OAK handle `{oak_adapter}`")
                })?;
                // `pronto:` and `simpleobo:` are two handles for the same thing —
                // an OBO document — and owlmake reads the file either way. MONDO
                // uses `simpleobo:mondo-simple.obo`. Kept in step with the same
                // check in `crate::cmd::babelon`.
                if scheme != "pronto" && scheme != "simpleobo" {
                    anyhow::bail!(
                        "babelon prepare-translation: unsupported OAK adapter `{scheme}`                          (owlmake reads `pronto:<file.obo>` and `simpleobo:<file.obo>`)"
                    );
                }
                let ontology = crate::cmd::babelon_tsv::TermMeta::from_obo(&p(ont))?;
                let terms = match term_list {
                    Some(t) => Some(
                        std::fs::read_to_string(p(t))?
                            .lines()
                            .map(|l| l.trim().to_string())
                            .filter(|l| !l.is_empty())
                            .collect::<Vec<_>>(),
                    ),
                    None => None,
                };
                let prepared = crate::cmd::babelon_tsv::prepare_translation(
                    input.as_ref().map(|i| p(i)).as_deref(),
                    &ontology,
                    language_code,
                    fields,
                    terms.as_deref(),
                    *include_not_translated,
                    *update_translation_status,
                )?;
                for (table, dst) in [
                    (prepared.profile, output),
                    (prepared.source_changed, output_source_changed),
                    (prepared.not_translated, output_not_translated),
                ] {
                    let Some(dst) = dst else { continue };
                    let mut t = table;
                    if *sort_tables {
                        t.sort();
                    }
                    if *drop_unknown_columns {
                        t.drop_unknown_columns();
                    }
                    t.write(&p(dst))?;
                }
            }
            FileOp::Copy { src, dst, recursive, relative, rsync } => {
                self.finds_its_directory(dir)?;
                let dest = p(dst);
                let copied = src.iter().map(|s| -> Result<()> {
                    let from = super::image::served(s, dir).unwrap_or_else(|| p(s));
                    if *recursive && from.is_dir() {
                        let name = from.file_name().unwrap_or_default();
                        let shown = Path::new(dst).join(name);
                        return copy_dir_recursive(&from, &dest.join(name), (Path::new(s), &shown), *rsync);
                    }
                    // Relative mode recreates each source's own relative path
                    // under the destination.
                    let (target, shown) = if *relative {
                        let t = dest.join(s);
                        if let Some(par) = t.parent() {
                            std::fs::create_dir_all(par)?;
                        }
                        (t, Path::new(dst).join(s))
                    } else if dest.is_dir() {
                        let name = from.file_name().context("cp source has no file name")?;
                        (dest.join(name), Path::new(dst).join(name))
                    } else {
                        (dest.clone(), PathBuf::from(dst))
                    };
                    copy_file(&from, &target, (Path::new(s), &shown), *rsync)
                });
                every_operand(copied)?;
            }
            FileOp::Move { src, dst } => {
                self.finds_its_directory(dir)?;
                let dest = p(dst);
                let moved = src.iter().map(|s| -> Result<()> {
                    let from = p(s);
                    let (target, shown) = if dest.is_dir() {
                        let name = from.file_name().context("mv source has no file name")?;
                        (dest.join(name), Path::new(dst).join(name))
                    } else {
                        (dest.clone(), PathBuf::from(dst))
                    };
                    if same_file(&from, &target) {
                        return Err(same_file_refusal("mv", Path::new(s), &shown));
                    }
                    // A `.ofn` RENAMED to something else stops being owlmake's own
                    // cache file and becomes a released artefact, so the `#…`
                    // marker lines the Functional writer uses to carry source
                    // state (xmlns block, shared blank nodes, cleared prefixes)
                    // have to go. OBA merges into `definitions.ofn` and renames it
                    // to `patterns/definitions.owl`, which must not ship a
                    // `#prefixes-cleared` first line; MONDO's `tmp/mondo.owl.ofn`
                    // keeps its name, and its markers, because `mondo.obo` is
                    // built by re-reading it.
                    let strip = from.extension().and_then(|e| e.to_str()) == Some("ofn")
                        && target.extension().and_then(|e| e.to_str()) != Some("ofn");
                    if strip {
                        if let Ok(text) = std::fs::read_to_string(&from) {
                            let body: String = text
                                .split_inclusive('\n')
                                .skip_while(|l| l.starts_with('#'))
                                .collect();
                            std::fs::write(&target, body).with_context(|| {
                                format!("mv {} {}", from.display(), target.display())
                            })?;
                            std::fs::remove_file(&from).ok();
                            return Ok(());
                        }
                    }
                    // `rename` fails across filesystems; fall back to copy+remove.
                    if std::fs::rename(&from, &target).is_err() {
                        std::fs::copy(&from, &target)
                            .with_context(|| format!("mv {} {}", from.display(), target.display()))?;
                        std::fs::remove_file(&from).ok();
                    }
                    Ok(())
                });
                every_operand(moved)?;
            }
            FileOp::Remove { paths, recursive, force } => {
                for path in paths {
                    let path = p(path);
                    let r = if path.is_dir() {
                        if *recursive {
                            std::fs::remove_dir_all(&path)
                        } else {
                            std::fs::remove_dir(&path)
                        }
                    } else {
                        std::fs::remove_file(&path)
                    };
                    if let Err(e) = r {
                        if !(*force && e.kind() == std::io::ErrorKind::NotFound) {
                            return Err(e).with_context(|| format!("rm {}", path.display()));
                        }
                    }
                }
            }
            FileOp::Mkdir { paths, parents } => {
                for path in paths {
                    let path = p(path);
                    let r = if *parents {
                        std::fs::create_dir_all(&path)
                    } else {
                        std::fs::create_dir(&path)
                    };
                    if let Err(e) = r {
                        if !(*parents && e.kind() == std::io::ErrorKind::AlreadyExists) {
                            return Err(e).with_context(|| format!("mkdir {}", path.display()));
                        }
                    }
                }
            }
            FileOp::Fetch { url, dst, coding, headers, form, server_time, create_dirs, netrc, limits } => {
                if !create_dirs {
                    super::fetch::folder_is_there(dir, dst)?;
                }
                let headers = headers
                    .iter()
                    .map(|h| header_parts(h).with_context(|| format!("`{h}` is not a request header (`Name: value`)")))
                    .collect::<Result<Vec<_>>>()?;
                // The form's files are read now, when the step runs: the rule
                // that writes one has run before this step by then.
                let body = if form.is_empty() { None } else { Some(form_body(form, dir)?) };
                let method = if body.is_some() { "POST" } else { "GET" };
                let login = super::fetch::Login::Netrc(*netrc);
                let dated = super::fetch::takes_the_servers_date(url, *netrc, *server_time);
                let transfer = crate::io::Transfer { limits: *limits, held: None };
                let (body, mut held) = (body.as_deref(), Spool::new(dir));
                let modified =
                    super::fetch::fetch(method, url, *coding, &headers, body, login, dated, transfer, &mut held)
                        .with_context(|| format!("fetching {url}"))?;
                // Up-to-date checks compare dates, so the file carries the one
                // its recipe's tool gives it: the server's `Last-Modified` keeps
                // MONDO's `tmp/mondo-lastbase.owl`, a wget, older than the
                // committed `reports/mondo_base_last_release-report.tsv` made
                // from it, and a file dated when it is written has what is made
                // from it remade.
                super::fetch::write_dated(&p(dst), &mut held, modified, *create_dirs, false)?;
                status!("fetched {url} → {dst} ({} bytes)", held.held());
            }
            FileOp::Touch { paths } => {
                let touched = paths.iter().map(|path| {
                    let path = p(path);
                    touch(&path).with_context(|| format!("touch {}", path.display()))
                });
                every_operand(touched)?;
            }
            FileOp::Concat { src, dst, append } => {
                use std::io::Write;
                let to = p(dst);
                let mut out = opened_by_a_redirection(&to, *append)?;
                every_operand(src.iter().map(|s| {
                    let from = p(s);
                    if same_file(&from, &to) && std::fs::metadata(&from).is_ok_and(|m| m.len() > 0) {
                        bail!("cat: {s}: input file is output file");
                    }
                    let held = std::fs::read(&from).with_context(|| format!("cat {}", from.display()))?;
                    out.write_all(&held).with_context(|| format!("write {}", to.display()))
                }))?;
            }
            FileOp::Sort { input, output, unique, reads_first } => {
                use std::io::Write;
                let to = p(output);
                let opened = if *reads_first { None } else { Some(opened_by_a_redirection(&to, false)?) };
                let texts = input
                    .iter()
                    .map(|i| std::fs::read(p(i)).with_context(|| format!("sort: reading {i}")))
                    .collect::<Result<Vec<_>>>()?;
                // Deterministic byte-wise (LC_ALL=C-equivalent) sort, so output is
                // identical on every platform. A line is what stands before a line
                // feed, or after the last one, a carriage return among it.
                let mut lines: Vec<&[u8]> = texts
                    .iter()
                    .filter(|text| !text.is_empty())
                    .flat_map(|text| text.strip_suffix(b"\n").unwrap_or(text).split(|b| *b == b'\n'))
                    .collect();
                lines.sort_unstable();
                if *unique {
                    lines.dedup();
                }
                let mut sorted = Vec::with_capacity(texts.iter().map(Vec::len).sum::<usize>() + 1);
                for line in lines {
                    sorted.extend_from_slice(line);
                    sorted.push(b'\n');
                }
                let mut out = match opened {
                    Some(out) => out,
                    None => opened_by_a_redirection(&to, false)?,
                };
                out.write_all(&sorted).with_context(|| format!("sort → {output}"))?;
            }
            FileOp::Print { message, dst, append, newline } => {
                let mut text = message.clone();
                if *newline {
                    text.push('\n');
                }
                match dst {
                    Some(d) => {
                        let d = p(d);
                        if *append {
                            use std::io::Write;
                            let mut f = std::fs::OpenOptions::new()
                                .create(true)
                                .append(true)
                                .open(&d)
                                .with_context(|| format!("append to {}", d.display()))?;
                            f.write_all(text.as_bytes())?;
                        } else {
                            std::fs::write(&d, text)
                                .with_context(|| format!("write {}", d.display()))?;
                        }
                    }
                    None => print!("{text}"),
                }
            }
        }
        Ok(())
    }
}

/// Seconds since the Unix epoch for an RFC 7231 HTTP date
/// (`Wed, 07 Jul 2026 14:00:00 GMT`), or `None` if it does not parse.
pub(crate) fn http_date_secs(s: &str) -> Option<i64> {
    const MONTHS: [&str; 12] =
        ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    // `Day, DD Mon YYYY HH:MM:SS GMT`
    let rest = s.split_once(", ")?.1;
    let mut it = rest.split_whitespace();
    let day: i64 = it.next()?.parse().ok()?;
    let mon_name = it.next()?;
    let mon = MONTHS.iter().position(|m| *m == mon_name)? as i64 + 1;
    let year: i64 = it.next()?.parse().ok()?;
    let mut hms = it.next()?.split(':');
    let (h, mi, sec): (i64, i64, i64) = (
        hms.next()?.parse().ok()?,
        hms.next()?.parse().ok()?,
        hms.next()?.parse().ok()?,
    );
    // Days from the civil epoch (Howard Hinnant's algorithm).
    let y = if mon <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (if mon > 2 { mon - 3 } else { mon + 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + h * 3_600 + mi * 60 + sec)
}

/// Set a file's modification time to `secs` since the Unix epoch.
pub(super) fn set_file_mtime(path: &Path, secs: i64) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        // A time that is given is set through `File::set_times`.
        let f = std::fs::OpenOptions::new().write(true).open(path)?;
        let t = std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs.max(0) as u64);
        let _ = path.as_os_str().as_bytes();
        f.set_times(std::fs::FileTimes::new().set_modified(t).set_accessed(t))
    }
    #[cfg(not(unix))]
    {
        let f = std::fs::OpenOptions::new().write(true).open(path)?;
        let t = std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs.max(0) as u64);
        f.set_times(std::fs::FileTimes::new().set_modified(t).set_accessed(t))
    }
}

/// `touch PATH`: the path is dated now, and a file that is not there is made,
/// empty. A target is remade when a file it is made from is newer than it, so
/// a target made from a file a recipe touches is remade.
fn touch(path: &Path) -> std::io::Result<()> {
    match date_now(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            std::fs::OpenOptions::new().create(true).append(true).open(path).map(drop)
        }
        dated => dated,
    }
}

/// Set both times of `path`, the file's or the directory's, to now.
///
/// "Now" is the time the system dates the files it writes with, so a file
/// written after this one is never dated before it. The time a program reads
/// from the clock is finer than that, and ahead of it: a file given that time
/// is dated after a file written an instant later, so a target made from it
/// at once would be older than it, and made again by the next build.
#[cfg(unix)]
pub(super) fn date_now(path: &Path) -> std::io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(path.as_os_str().as_bytes())?;
    // SAFETY: `path` is a NUL-terminated string that outlives the call, and
    // `times` is null, which dates the file now.
    if unsafe { libc::utimensat(libc::AT_FDCWD, path.as_ptr(), std::ptr::null(), 0) } == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

/// Set both times of `path`, the file's or the directory's, to now.
#[cfg(not(unix))]
pub(super) fn date_now(path: &Path) -> std::io::Result<()> {
    let mut open = std::fs::OpenOptions::new();
    open.write(true);
    // A directory is opened to be dated only with backup semantics.
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        open.custom_flags(FILE_FLAG_BACKUP_SEMANTICS);
    }
    let now = std::time::SystemTime::now();
    open.open(path)?.set_times(std::fs::FileTimes::new().set_accessed(now).set_modified(now))
}

/// Copy the file `from` to `to`, which the recipe spells as `shown`.
///
/// A file is never copied onto itself: opening the destination for writing
/// empties it before a byte of the source is read. `cp` refuses such a pair;
/// `rsync` finds the destination up to date and leaves it.
fn copy_file(from: &Path, to: &Path, shown: (&Path, &Path), rsync: bool) -> Result<()> {
    if same_file(from, to) {
        return if rsync { Ok(()) } else { Err(same_file_refusal("cp", shown.0, shown.1)) };
    }
    std::fs::copy(from, to).with_context(|| format!("cp {} {}", from.display(), to.display()))?;
    Ok(())
}

/// Copy the directory `from` and everything under it to `to`, as
/// [`copy_file`] copies each file.
fn copy_dir_recursive(from: &Path, to: &Path, shown: (&Path, &Path), rsync: bool) -> Result<()> {
    if same_file(from, to) {
        return if rsync { Ok(()) } else { Err(same_file_refusal("cp", shown.0, shown.1)) };
    }
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let name = entry.file_name();
        let (src, dst) = (entry.path(), to.join(&name));
        let (shown_src, shown_dst) = (shown.0.join(&name), shown.1.join(&name));
        if src.is_dir() {
            copy_dir_recursive(&src, &dst, (&shown_src, &shown_dst), rsync)?;
        } else {
            copy_file(&src, &dst, (&shown_src, &shown_dst), rsync)?;
        }
    }
    Ok(())
}

/// Whether `a` and `b` are one file, however each is spelled: one path written
/// two ways, a symbolic link and the file it names, or two hard links. A path
/// that does not exist is no file, and the same as none.
pub(crate) fn same_file(a: &Path, b: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        match (std::fs::metadata(a), std::fs::metadata(b)) {
            (Ok(a), Ok(b)) => a.dev() == b.dev() && a.ino() == b.ino(),
            _ => false,
        }
    }
    #[cfg(not(unix))]
    {
        match (a.canonicalize(), b.canonicalize()) {
            (Ok(a), Ok(b)) => a == b,
            _ => false,
        }
    }
}

/// How `cp` and `mv` refuse a source whose destination is the source itself.
fn same_file_refusal(command: &str, from: &Path, to: &Path) -> anyhow::Error {
    anyhow::anyhow!("{command}: '{}' and '{}' are the same file", from.display(), to.display())
}

/// The file a command's output goes to (`> FILE`, or `>> FILE` with `append`), as a
/// shell opens it before it runs the command: made where it is not there, and
/// emptied unless it is added to.
fn opened_by_a_redirection(path: &Path, append: bool) -> Result<std::fs::File> {
    let mut open = std::fs::OpenOptions::new();
    open.create(true).write(true);
    if append {
        open.append(true);
    } else {
        open.truncate(true);
    }
    open.open(path).with_context(|| format!("{} {}", if append { "append to" } else { "write" }, path.display()))
}

impl FileOp {
    /// What a copy or a move asks of the place it puts things in, before it touches
    /// any of them: several files go into a directory, and `cp` and `mv` fail where
    /// there is none. `rsync` makes it, as it does the one a name that ends in `/` is.
    pub(crate) fn finds_its_directory(&self, dir: &Path) -> Result<()> {
        let (command, src, dst) = match self {
            FileOp::Copy { relative: true, .. } => return Ok(()),
            FileOp::Copy { src, dst, rsync, .. } => (if *rsync { "rsync" } else { "cp" }, src, dst),
            FileOp::Move { src, dst } => ("mv", src, dst),
            _ => return Ok(()),
        };
        let place = dir.join(dst);
        if place.is_dir() {
            return Ok(());
        }
        if command == "rsync" && !place.exists() && (src.len() > 1 || dst.ends_with('/')) {
            return std::fs::create_dir(&place).with_context(|| format!("rsync: making '{dst}'"));
        }
        anyhow::ensure!(src.len() < 2, "{command}: target '{dst}' is not a directory");
        Ok(())
    }
}

/// A command over several operands does every one it can: it goes on past an
/// operand that fails, and then fails with what went wrong for each.
fn every_operand(results: impl Iterator<Item = Result<()>>) -> Result<()> {
    let mut failed: Vec<anyhow::Error> = results.filter_map(Result::err).collect();
    match failed.len() {
        0 => Ok(()),
        1 => Err(failed.remove(0)),
        _ => Err(anyhow::anyhow!(
            "{}",
            failed.iter().map(|e| format!("{e:#}")).collect::<Vec<_>>().join("\n")
        )),
    }
}

// ---------------------------------------------------------------------------
// Execution
// ---------------------------------------------------------------------------

/// The redirections of a command that owlmake applies itself to a program it
/// starts: standard input read from a file, standard output written or
/// appended to one, and standard error written or appended to one, or sent
/// where standard output goes.
#[derive(Default)]
struct Redirects {
    stdin: Option<String>,
    stdout: Option<(String, bool)>, // (file, append)
    stderr: Option<ErrorOutput>,
}

/// Where a program's standard error goes.
#[derive(Debug, PartialEq, Eq)]
enum ErrorOutput {
    /// Written to the file, appended to where the flag says so.
    File(String, bool),
    /// Where standard output goes (`2>&1` after `> FILE`).
    Stdout,
}

impl Redirects {
    /// `redirections` as owlmake applies them: `None` for any it does not —
    /// another descriptor, a copy of one other than `2>&1` after standard
    /// output was sent to a file, a descriptor redirected twice — which leaves
    /// the command to the shell.
    fn of(redirections: &[robot::Redirection]) -> Option<Redirects> {
        use robot::RedirectOp;
        let mut out = Redirects::default();
        for r in redirections {
            let file = (r.target.clone(), r.op == RedirectOp::Append);
            match (r.fd, r.op) {
                (0, RedirectOp::Read) if out.stdin.is_none() => out.stdin = Some(r.target.clone()),
                (1, RedirectOp::Write | RedirectOp::Append) if out.stdout.is_none() => out.stdout = Some(file),
                (2, RedirectOp::Write | RedirectOp::Append) if out.stderr.is_none() => {
                    out.stderr = Some(ErrorOutput::File(file.0, file.1))
                }
                (2, RedirectOp::Duplicate) if r.target == "1" && out.stdout.is_some() && out.stderr.is_none() => {
                    out.stderr = Some(ErrorOutput::Stdout)
                }
                _ => return None,
            }
        }
        Some(out)
    }
}

/// Whether `echo` may take `word`, ahead of its text, for an option: `-n`, `-e`, `-E`
/// or several of them in one.
pub(crate) fn is_echo_option(word: &str) -> bool {
    word.strip_prefix('-').is_some_and(|letters| !letters.is_empty() && letters.chars().all(|c| "neE".contains(c)))
}

/// Run one already-expanded recipe line in `dir`, dispatching a `robot`/`jq`/
/// `sssom` command to the matching owlmake subcommand via the `exe` binary and
/// performing file ops natively.
///
/// `robot_prefix` is the expanded launcher text a recipe puts at command
/// position (e.g. `robot`, or `java -jar robot.jar`), used to recognise — and
/// strip — such an invocation before its arguments reach that subcommand.
/// `env` is the run's command-line `VAR=value` assignments, which every command
/// the line spawns has in its environment.
pub fn run_line(
    line: &str,
    dir: &Path,
    exe: &Path,
    robot_prefix: &str,
    env: &Environment,
) -> Result<()> {
    let line = &super::image::serve_in(robot::before_comment(line), dir);
    // The per-line recipe prefixes `@` (silent) and `+` (always run) come off. A
    // line that may fail, which a recipe marks with a `-`, is a step that says so.
    let l = line.trim().trim_start_matches([' ', '\t', '@', '+']);
    // A build that names a shell of its own has it read each line whole: which
    // commands of the line run past one that fails is for its options to say.
    if !env.shell.is_empty() {
        return run_shell(l, dir, exe, robot_prefix, env);
    }
    // A line containing a shell control construct (`if … then … fi`,
    // `for … do … done`, `case … esac`) must run as a whole through the shell;
    // splitting it on `;`/`&&`/`||` would tear the construct apart.
    if l.split_whitespace().any(is_control_keyword) {
        return run_shell(l, dir, exe, robot_prefix, env);
    }

    // A line whose parts share the shell they run in — an `exit`, a `cd`, an
    // assignment, a `$?` — runs as one shell, as make runs it (see
    // `robot::shares_shell_state`). One that shell refuses is given to it whole,
    // so that no part of it runs.
    if robot::shares_shell_state(l) || robot::is_refused_by_the_shell(l) {
        return run_shell(l, dir, exe, robot_prefix, env);
    }
    // Otherwise each part runs on its own, natively where owlmake has the
    // command, with `&&`/`||`/`;` short-circuiting as a shell applies it.
    let seq = robot::split_shell_seq(l);
    let mut last_ok = true;
    let mut pending_err: Option<anyhow::Error> = None;
    for (idx, (cmd, _after)) in seq.iter().enumerate() {
        let should_run = match idx.checked_sub(1).and_then(|p| seq[p].1) {
            None | Some(ShellSep::Semi) => true,
            Some(ShellSep::And) => last_ok,
            Some(ShellSep::Or) => !last_ok,
        };
        if !should_run {
            continue; // last_ok / pending_err carry forward
        }
        let cmd = cmd.trim();
        if cmd.is_empty() {
            continue;
        }
        match run_sub(cmd, dir, exe, robot_prefix, env) {
            Ok(()) => {
                last_ok = true;
                pending_err = None;
            }
            Err(e) if is_refused(&e) => return Err(e),
            Err(e) => {
                last_ok = false;
                pending_err = Some(e);
            }
        }
    }
    pending_err.map_or(Ok(()), Err)
}

/// Execute one `;`/`&&`/`||`-delimited command.
fn run_sub(sub: &str, dir: &Path, exe: &Path, robot_prefix: &str, env: &Environment) -> Result<()> {
    // Pipelines, shell control constructs and whatever else is no simple
    // command keep shell semantics; run them through `sh` with owlmake's own
    // implementations substituted by explicit path. Single text-processing
    // commands likewise stay shell-native.
    let command = match split_pipe(sub).len() {
        1 => robot::SimpleCommand::read(sub.trim()),
        _ => None,
    };
    let Some(command) = command else {
        return run_shell(sub, dir, exe, robot_prefix, env);
    };
    let argv = &command.words;
    let Some(head) = argv.first() else {
        // A command of nothing but redirections opens the files they name.
        return match command.redirections.is_empty() {
            true => Ok(()),
            false => run_shell(sub, dir, exe, robot_prefix, env),
        };
    };
    if is_control_keyword(head) {
        return run_shell(sub, dir, exe, robot_prefix, env);
    }

    // A shell expansion has to be evaluated by the shell — decomposing such a
    // command into a `FileOp` would use its text verbatim (see
    // [`has_shell_expansion`]).
    if has_shell_expansion(sub) {
        return run_shell(sub, dir, exe, robot_prefix, env);
    }

    if let Some(op) = FileOp::of_command(argv, &command.redirections) {
        return match op.is_for_a_shell() {
            true => echo_in_shell(&op, dir, robot_prefix, env),
            false => op.run(dir),
        };
    }
    // A program owlmake starts itself has the redirections it applies; any
    // other redirection is the shell's, and so is the command.
    let Some(redir) = Redirects::of(&command.redirections) else {
        return run_shell(sub, dir, exe, robot_prefix, env);
    };
    if robot::is_robot(argv, robot_prefix) {
        let mut args = vec!["robot".to_string()];
        args.extend(robot::robot_subcommand_args(argv, robot_prefix));
        return run_tool(exe, &args, sub, dir, &redir, env);
    }
    if is_jq(head) {
        let mut args = vec!["jq".to_string()];
        args.extend_from_slice(&argv[1..]);
        return run_tool(exe, &args, sub, dir, &redir, env);
    }
    if let Some(sssom_args) = as_sssom(argv) {
        return run_tool(exe, &sssom_args, sub, dir, &redir, env);
    }
    // A lone text processor (perl/grep/sed/echo/…): run it through the shell so
    // its own quoting/globbing/redirection semantics are preserved exactly.
    run_shell(sub, dir, exe, robot_prefix, env)
}

/// Environment names an owlmake child is allowed to inherit.
///
/// Every entry either has to be there for the process to work at all, says how
/// this machine reaches the network ([`crate::io::net`]), or is diagnostic.
/// Nothing here can change what a step writes.
const CHILD_ENV_ALLOWED: &[&str] = &[
    "PATH", "HOME", "TMPDIR", "TMP", "TEMP", "LANG", "LC_ALL", "LC_CTYPE",
    "TERM", "NO_COLOR", "OWLMAKE_COLOR", "COLUMNS",
    "OWLMAKE_PROGRESS", "OWLMAKE_TIMING", "OWLMAKE_TIMESTAMPS",
    "http_proxy", "https_proxy", "HTTPS_PROXY", "ftp_proxy", "FTP_PROXY", "all_proxy", "ALL_PROXY", "no_proxy", "NO_PROXY",
    "SYSTEMROOT", "USERPROFILE", "APPDATA", // Windows needs these to spawn
];

/// Spawn the bundled `exe` with `args`, honouring stdin/stdout redirections.
/// `shown` is the command as its recipe or step wrote it, which is what a failure
/// is reported as.
///
/// The child is an owlmake process — a decomposed `robot`/`jq`/`sssom` step — so
/// it gets a SEALED environment rather than the parent's. `om jq` exposes the
/// whole process environment to a filter as `$ENV`, as the filter language
/// requires, so an inherited variable could otherwise reach a plan step's data
/// transform. A recipe's own `sh` line still inherits — a shell step is a
/// declared escape hatch — and both receive this run's `VAR=value` assignments,
/// `env`, explicitly.
///
/// A make that a recipe starts is the exception. It runs recipes of its own, and the
/// commands of those find the environment the first make was started in, as the values
/// of the variables a configuration leaves to its caller are found there.
///
/// It runs under this run's emulation, which its arguments name ahead of the
/// command (`emulation::arguments`), as every owlmake process a build starts
/// does.
fn run_tool(exe: &Path, args: &[String], shown: &str, dir: &Path, redir: &Redirects, env: &Environment) -> Result<()> {
    // As in `run_shell`: the child writes to the inherited stderr.
    let _quiet = crate::progress::Suspend::new();
    let mut cmd = Command::new(exe);
    cmd.args(crate::emulation::arguments()).args(args).current_dir(dir);
    if args.first().is_none_or(|command| command != "make") {
        cmd.env_clear();
        for (k, v) in std::env::vars_os() {
            if k.to_str().is_some_and(|k| CHILD_ENV_ALLOWED.contains(&k)) {
                cmd.env(k, v);
            }
        }
    }
    // A file the recipe keeps standard error in holds what the command has to
    // say, and the same for the same build: no progress, and no clock.
    if redir.stderr.is_some() {
        cmd.env("OWLMAKE_PROGRESS", "0").env("OWLMAKE_TIMESTAMPS", "0");
    }
    // This run's `VAR=value` assignments are an explicit run input, so they DO
    // reach the child: a variable given on the command line is exported into
    // every recipe environment it parameterises.
    give(&mut cmd, env.variables.iter().cloned());
    // A replayed command needs no signal about how to write RDF/XML: every file
    // owlmake writes gets the same serialisation, in this process or a child.
    if let Some(infile) = &redir.stdin {
        let f = std::fs::File::open(dir.join(infile))
            .with_context(|| format!("opening < {infile}"))?;
        cmd.stdin(Stdio::from(f));
    }
    let open = |file: &str, append: bool| {
        std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .append(append)
            .truncate(!append)
            .open(dir.join(file))
            .with_context(|| format!("opening {file}"))
    };
    if let Some((outfile, append)) = &redir.stdout {
        let f = open(outfile, *append)?;
        // `2>&1` writes into the very file standard output is open on, at the
        // same place in it.
        if redir.stderr == Some(ErrorOutput::Stdout) {
            cmd.stderr(Stdio::from(f.try_clone().with_context(|| format!("opening {outfile} for 2>&1"))?));
        }
        cmd.stdout(Stdio::from(f));
    }
    // `2>/dev/null` discards, `2> log` keeps.
    if let Some(ErrorOutput::File(errfile, append)) = &redir.stderr {
        cmd.stderr(Stdio::from(open(errfile, *append)?));
    }
    let status = super::unfinished::status(&mut cmd)
        .with_context(|| format!("spawning {} {}", exe.display(), args.join(" ")))?;
    if !status.success() {
        bail!("command failed ({}): {shown}", exit_report(status));
    }
    Ok(())
}

/// The shell in which a tool a step starts runs a command line of its own (`e` of `sed`),
/// where it is, with owlmake's commands under the names the line calls them by.
pub(crate) fn tools_shell(line: &str) -> Result<StepShell> {
    step_shell(line, Path::new("."), &owlmake_exe(), "robot", &Environment::default())
}

/// The shell of a step: the one make has unless it is told of another, named by its
/// path and not looked up on the `PATH` the step is given.
///
/// A program that is looked up on a `PATH` of its own is started by copying this
/// process, and a build on many threads is one a system can refuse to copy. Each
/// thread reserves gigabytes for its stack, and stacks that lie beside each other
/// with no guard mapping between them are one mapping, larger than the machine's
/// memory. A program named by its path is started without a copy.
#[cfg(not(windows))]
const SHELL: &str = "/bin/sh";
#[cfg(windows)]
const SHELL: &str = "sh";

/// The shell every command line of a step is given to: `sh -c` in `dir`, with
/// the text it runs. The tools the line names are this binary
/// ([`rewrite_tools`]), and so is a program called `robot` or `owltools` that text
/// something in the line may run names by a path ([`served_in_text`]). The shim
/// directory is first on its `PATH`, so a script the line starts that calls a
/// served tool by name reaches this binary too, as does a served program that
/// `java` or `perl` is handed, and one that a command turns out to name by a path once the
/// shell has put its variables in ([`told_as_it_runs`]). The run's assignments are in its
/// environment ([`exported`]). What a fetch of the line feeds waits for the
/// fetch, so one that fails fails its pipeline and leaves no file
/// ([`hold`](super::held_fetch::hold)).
///
/// A script of the repository's that is the shell of the build
/// ([`RecipeShell::script`](crate::plan::shell::RecipeShell::script)) may write down the
/// line it is given. It has the line as the recipe does, with no path of this machine's in
/// it, and the tools the line names are this binary by the `PATH` alone ([`named_bare`]).
///
/// A recipe line, a captured command and a condition a shell decides all start
/// here, so no command of a step reaches a program of the machine's under a
/// name owlmake serves.
fn step_shell(sub: &str, dir: &Path, exe: &Path, robot_prefix: &str, env: &Environment) -> Result<StepShell> {
    let shims = shim_dir(exe)?;
    let served = served_in_text(sub, dir, &shims)?;
    let rewritten = match env.shell.script() {
        Some(_) => super::held_fetch::hold(&named_bare(&served), "om"),
        None => {
            let om = format!("'{}'", shims.join("om").display().to_string().replace('\'', r"'\''"));
            super::held_fetch::hold(&rewrite_tools(&served, exe, robot_prefix), &om)
        }
    };
    // The shim directory leads whichever `PATH` the shell is to have: the
    // run's own assignment of it, or this process's.
    let given = env.variables.iter().rev().find(|(name, _)| name == "PATH");
    let given = given.map(|(_, value)| std::ffi::OsString::from(value.as_deref().unwrap_or_default()));
    let existing = given.or_else(|| std::env::var_os("PATH")).filter(|p| !p.is_empty());
    let (shell, options) = match env.shell.words() {
        [] => (PathBuf::from(SHELL), vec!["-c"]),
        [program, options @ ..] => {
            (program_on(program, existing.as_deref())?, options.iter().map(String::as_str).collect())
        }
    };
    let held = super::watch::tells();
    let mut cmd = if held { super::watch::held(exe, &shell) } else { Command::new(shell) };
    cmd.args(options).arg(&rewritten).current_dir(dir);
    let mut path = std::ffi::OsString::from(&shims);
    if let Some(existing) = existing {
        path.push(":");
        path.push(&existing);
    }
    let hands_over = runs_text(sub);
    give(&mut cmd, exported(env, hands_over, dir, &shims));
    cmd.env("PATH", path);
    Ok(StepShell { cmd, shims, line: rewritten, hands_over, held })
}

/// The program `name`, where it is no path itself, by the path it has in one of the
/// directories of `path`: the first that holds a file of the name that can be run.
fn program_on(name: &str, path: Option<&std::ffi::OsStr>) -> Result<PathBuf> {
    if name.contains('/') {
        return Ok(PathBuf::from(name));
    }
    let there = path.and_then(|path| std::env::split_paths(path).map(|dir| dir.join(name)).find(|file| is_a_program(file)));
    there.with_context(|| format!("the recipes run in `{name}` (`SHELL`), and no directory of `PATH` has a program of that name"))
}

/// Run a command line of a step through the step's shell ([`step_shell`]).
fn run_shell(sub: &str, dir: &Path, exe: &Path, robot_prefix: &str, env: &Environment) -> Result<()> {
    // The child inherits stderr; stop the stage spinner redrawing while it writes.
    let _quiet = crate::progress::Suspend::new();
    let _dirs = super::RunDirs::within();
    let status = step_shell(sub, dir, exe, robot_prefix, env)?.status()?;
    if !status.success() {
        bail!("recipe command failed ({}):\n  {sub}", exit_report(status));
    }
    Ok(())
}

/// Say the message of `op`, a [`FileOp::Print`], with the `echo` of the step's shell
/// ([`step_shell`]). The message is handed to the shell beside the command line and is
/// no part of it, so that nothing in it is read as a command.
pub(super) fn echo_in_shell(op: &FileOp, dir: &Path, robot_prefix: &str, env: &Environment) -> Result<()> {
    let FileOp::Print { message, dst, append, newline } = op else { bail!("internal: {} is no message", op.label()) };
    let _quiet = crate::progress::Suspend::new();
    let echo = if *newline { "echo \"$1\"" } else { "echo -n \"$1\"" };
    let mut shell = step_shell(echo, dir, &owlmake_exe(), robot_prefix, env)?;
    shell.cmd.args(["echo", message]);
    if let Some(dst) = dst {
        shell.cmd.stdout(opened_by_a_redirection(&dir.join(dst), *append)?);
    }
    let status = shell.status().with_context(|| format!("saying `{message}`"))?;
    if !status.success() {
        bail!("echo {message}: {}", exit_report(status));
    }
    Ok(())
}

/// Whether the command line `test` succeeds, run through the step's shell
/// ([`step_shell`]): the condition of a branch that a shell decides.
pub fn shell_test(test: &str, dir: &Path, robot_prefix: &str, env: &Environment) -> Result<bool> {
    let _quiet = crate::progress::Suspend::new();
    let _dirs = super::RunDirs::within();
    let status = step_shell(test, dir, &owlmake_exe(), robot_prefix, env)?.status().context("the test of a branch")?;
    Ok(status.success())
}

/// What `sub` prints, run through the step's shell ([`step_shell`]), as the
/// one line a command substitution gives the text around it: the newlines it
/// ends with dropped, every other newline a space. Of the output that is the value
/// of a variable (`is_a_value`, [`crate::plan::step::Capture::expanded`]) the last
/// newline alone is dropped. A command that exits with a failure has still printed
/// what it printed; that it failed is said, and the build goes on with the text.
pub fn capture_command(sub: &str, is_a_value: bool, dir: &Path, robot_prefix: &str, env: &Environment) -> Result<String> {
    let _quiet = crate::progress::Suspend::new();
    let _dirs = super::RunDirs::within();
    let started = match env.shell.words() {
        [] if is_a_program_make_starts(sub) => format!("env {}", sub.trim_start()),
        _ => sub.to_string(),
    };
    let mut shell = step_shell(&started, dir, &owlmake_exe(), robot_prefix, env)?;
    shell.cmd.stdin(Stdio::null());
    let output = shell.output().context("a command that a step captures")?;
    if !output.status.success() {
        status!(
            "make: the captured command `{sub}` ended with {}; the build goes on with what it printed",
            exit_report(output.status)
        );
    }
    let printed = String::from_utf8_lossy(&output.printed);
    Ok(match is_a_value {
        true => on_one_line(printed.strip_suffix("\r\n").or(printed.strip_suffix('\n')).unwrap_or(&printed)),
        false => substitution_text(&printed),
    })
}

/// Whether make starts the program `line` names itself, where the shell it would hand the
/// line to has a command of that name of its own that prints something else: its `echo`
/// reads the backslashes of `echo 'a\tb'`, which the program leaves, and its `pwd` names a
/// folder by the link that led there. make starts a command itself where nothing in the
/// line needs a shell: no character that is special to one outside of single quotes, and no
/// assignment ahead of the command.
pub(crate) fn is_a_program_make_starts(line: &str) -> bool {
    let line = line.trim();
    let program = line.split([' ', '\t']).next().unwrap_or_default();
    if !matches!(program, "echo" | "printf" | "pwd") {
        return false;
    }
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '\'' if !chars.any(|c| c == '\'') => return false,
            '\\' => {
                chars.next();
            }
            c if "#;\"*?[]&|<>(){}$`^~!\n".contains(c) => return false,
            _ => {}
        }
    }
    true
}

/// `text` as a command substitution hands it on: without the newlines it ends
/// with, and with each other newline (a carriage return before it included)
/// made a space.
pub fn substitution_text(text: &str) -> String {
    on_one_line(text.trim_end_matches(['\n', '\r']))
}

/// `text` with each newline (a carriage return before it included) made a space.
fn on_one_line(text: &str) -> String {
    text.replace("\r\n", " ").replace('\n', " ")
}

/// How a command that failed ended, for a message: `exit 3` when it exited with
/// a status, and the signal by its name — `Killed`, `Segmentation fault (core
/// dumped)` — when a signal ended it, which leaves it no exit status to report.
fn exit_report(status: std::process::ExitStatus) -> String {
    if let Some(code) = status.code() {
        return format!("exit {code}");
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            let core = if status.core_dumped() { " (core dumped)" } else { "" };
            return match signal_name(signal) {
                Some(name) => format!("{name}{core}"),
                None => format!("signal {signal}{core}"),
            };
        }
    }
    status.to_string()
}

/// The name of signal `number`, for the numbers that mean the same signal on
/// every Unix and, on Linux, for its own numbering of `SIGBUS`, `SIGUSR1` and
/// `SIGUSR2`. Any other signal is reported by number.
#[cfg(unix)]
fn signal_name(number: i32) -> Option<&'static str> {
    Some(match number {
        1 => "Hangup",
        2 => "Interrupt",
        3 => "Quit",
        4 => "Illegal instruction",
        5 => "Trace/breakpoint trap",
        6 => "Aborted",
        #[cfg(target_os = "linux")]
        7 => "Bus error",
        8 => "Floating point exception",
        9 => "Killed",
        #[cfg(target_os = "linux")]
        10 => "User defined signal 1",
        11 => "Segmentation fault",
        #[cfg(target_os = "linux")]
        12 => "User defined signal 2",
        13 => "Broken pipe",
        14 => "Alarm clock",
        15 => "Terminated",
        _ => return None,
    })
}

// ---------------------------------------------------------------------------
// Bundled-tool shims (for tools reached *inside* an external script).
// ---------------------------------------------------------------------------

/// The directory of shims for `exe` under this run's emulation, made once in a
/// run for each binary and emulation and removed when the run ends: a script for
/// each tool owlmake serves, under the tool's name, that starts `exe`. A step's
/// shell has it first on its `PATH` ([`step_shell`]). That it cannot be made is
/// an error: without it a script a step starts would reach whatever the machine
/// has under those names.
fn shim_dir(exe: &Path) -> Result<PathBuf> {
    use std::hash::{Hash, Hasher};
    let emulation = crate::emulation::arguments();
    let mut kind = std::collections::hash_map::DefaultHasher::new();
    (exe, &emulation).hash(&mut kind);
    super::run_dirs::shims_dir(kind.finish(), |dir| install_shims(dir, exe, &emulation))
        .context("writing the directory owlmake serves its commands from, under the temporary directory")
}

/// Write tiny `robot`/`jq`/`sssom`/`sed`/`grep`/`comm` shell scripts that re-exec
/// `exe`'s matching subcommand into `dir`. Each starts `exe` with `emulation`
/// ahead of the subcommand, so a script a recipe runs writes as the build does.
fn install_shims(dir: &Path, exe: &Path, emulation: &[String]) -> std::io::Result<()> {
    let exe = format!("{exe:?}{}", emulation.iter().map(|a| format!(" {a}")).collect::<String>());
    // The machine's program `name`, given what the shim was given: the first on the
    // `PATH` in no directory of shims. A build that a recipe of another build starts has
    // the directories of both there.
    let shims = super::run_dirs::SHIMS;
    let machines = |name: &str| {
        format!(
            "set -f\n\
             IFS=:\n\
             for d in $PATH; do\n\
             \x20 case \"$d\" in {dir:?}|*/{shims}*) continue;; esac\n\
             \x20 [ -f \"$d/{name}\" ] && [ -x \"$d/{name}\" ] && exec \"$d/{name}\" \"$@\"\n\
             done\n\
             echo \"{name}: command not found\" >&2\n\
             exit 127\n"
        )
    };
    // The launchers of the programs owlmake serves under any path, as they
    // start `java`: the ontology command's (`java … -jar …/robot.jar ARGS`, or
    // its main class on a class path) is this binary given ARGS, the `owltools`
    // launcher's (its main class on a class path) is this binary's `owltools`,
    // and the release runner's (`java … -jar …/owltools-oort-all.jar ARGS`, or
    // its main class on a class path) is this binary's
    // `ontology-release-runner`. A program of those names that a script reaches
    // by a path no command line of a step names is such a launcher, and comes
    // here. Any other use of `java` is the machine's.
    let java = format!(
        "#!/bin/sh\n\
         n=0\n\
         value=\n\
         for a in \"$@\"; do\n\
         \x20 n=$((n + 1))\n\
         \x20 if [ \"$value\" = jar ]; then\n\
         \x20   case \"$a\" in\n\
         \x20     robot.jar|*/robot.jar) shift \"$n\"; exec {exe} robot \"$@\";;\n\
         \x20     owltools-oort-all.jar|*/owltools-oort-all.jar) shift \"$n\"; exec {exe} ontology-release-runner \"$@\";;\n\
         \x20   esac\n\
         \x20   break\n\
         \x20 fi\n\
         \x20 if [ -n \"$value\" ]; then value=; continue; fi\n\
         \x20 case \"$a\" in\n\
         \x20   -jar) value=jar;;\n\
         \x20   -cp|-classpath|--class-path|-p|--module-path|--upgrade-module-path|--add-modules) value=path;;\n\
         \x20   -*) ;;\n\
         \x20   org.obolibrary.robot.CommandLineInterface) shift \"$n\"; exec {exe} robot \"$@\";;\n\
         \x20   owltools.cli.CommandLineInterface) shift \"$n\"; exec {exe} owltools \"$@\";;\n\
         \x20   owltools.ontologyrelease.OboOntologyReleaseRunner) shift \"$n\"; exec {exe} ontology-release-runner \"$@\";;\n\
         \x20   *) break;;\n\
         \x20 esac\n\
         done\n\
         {}",
        machines("java")
    );
    // The OBO stanza filter as `perl` is handed it: the program `perl` is to
    // run, the first argument after its own switches, is a file called
    // `obo-grep.pl`, and what follows are the filter's arguments. A switch
    // with an `e` in it may hold the program itself (`-e CODE`, `-npe CODE`),
    // so nothing after one is taken for a program file. Any other use of
    // `perl` is the machine's.
    let perl = format!(
        "#!/bin/sh\n\
         n=0\n\
         for a in \"$@\"; do\n\
         \x20 n=$((n + 1))\n\
         \x20 case \"$a\" in\n\
         \x20   -*[eE]*) break;;\n\
         \x20   -?*) ;;\n\
         \x20   obo-grep.pl|*/obo-grep.pl) shift \"$n\"; exec {exe} obo-grep \"$@\";;\n\
         \x20   *) break;;\n\
         \x20 esac\n\
         done\n\
         {}",
        machines("perl")
    );
    // The check of a repository's ID ranges as `amm` is handed it: the first argument
    // after its own switches is a file called `validate_id_ranges.sc`, and what follows
    // is the policy file. Any other use of `amm` is the machine's.
    let amm = format!(
        "#!/bin/sh\n\
         n=0\n\
         for a in \"$@\"; do\n\
         \x20 n=$((n + 1))\n\
         \x20 case \"$a\" in\n\
         \x20   -c|--code) break;;\n\
         \x20   -?*) ;;\n\
         \x20   {script}|*/{script}) shift \"$n\"; exec {exe} {script} \"$@\";;\n\
         \x20   *) break;;\n\
         \x20 esac\n\
         done\n\
         {}",
        machines("amm"),
        script = crate::cmd::validate_id_ranges::SCRIPT,
    );
    // The programs a word may turn out to name only as a line runs ([`told_as_it_runs`]).
    // Each of these is given the words of a command, and looks at the first: a path to
    // a file one of them is called names that one. The two that print are given what `$?`
    // is ahead of the words, and hand it on.
    let of_a_path: Vec<String> =
        SERVED_BY_PATH.iter().map(|(name, _)| *name).chain(["obo-grep.pl"]).map(|name| format!("*/{name}")).collect();
    let served = |then: &str| format!("case \"$1\" in\n\x20 {}) [ -d \"$1\" ] || {then};;\nesac\n", of_a_path.join("|"));
    let status = "s=$1; shift\n[ $# -gt 0 ] || exit 0\n";
    let by_path = named_in(dir, BY_PATH);
    let own = named_in(dir, "");
    let of_owlmake = PROGRAMS.iter().map(|(name, given)| {
        let given = if given.is_empty() { String::new() } else { format!(" {given}") };
        (*name, format!("#!/bin/sh\nexec {exe}{given} \"$@\"\n"))
    });
    let of_a_line = [
        // The words themselves, run.
        (
            BY_PATH,
            format!("#!/bin/sh\n{}exec \"$@\"\n", served("{ n=${1##*/}; shift; exec \"${0%/*}/$n\" \"$@\"; }")),
        ),
        // What to put ahead of the words for that, or nothing.
        (SERVED, format!("#!/bin/sh\n{status}{}exit \"$s\"\n", served(&format!("echo '{by_path}'")))),
        // The words, with the program named by its shim.
        (
            SERVED_WORD,
            format!(
                "#!/bin/sh\n{status}{}echo \"$*\"\nexit \"$s\"\n",
                served(&format!("{{ n='{own}'${{1##*/}}; shift; set -- \"$n\" \"$@\"; }}"))
            ),
        ),
    ];
    let shims = [("java", java), ("perl", perl), ("amm", amm)].into_iter().chain(of_a_line).chain(of_owlmake);
    for (name, body) in shims {
        let path = dir.join(name);
        std::fs::write(&path, body)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))?;
        }
    }
    // The ones a script is given by a path are files of their own, which nothing writes to:
    // a script may take the path for a file to work on.
    std::fs::create_dir(dir.join(GIVEN))?;
    for (name, _) in SERVED_BY_PATH {
        let path = dir.join(GIVEN).join(name);
        std::fs::copy(dir.join(name), &path)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o555))?;
        }
    }
    Ok(())
}

/// The programs owlmake serves to a step by their names, each with what this binary is
/// given ahead of the program's arguments to be it.
///
/// A step finds each one ahead of any the machine has ([`install_shims`]), so a plan asks
/// the machine for none of them, and `om odk-mapping` prints them for a person to type.
pub(crate) const PROGRAMS: &[(&str, &str)] = &[
    // owlmake itself: a recipe that spells `om …` runs THIS binary, wherever it is
    // installed and whatever it is called there.
    ("om", ""),
    // A recipe that recurses (`$(MAKE) …`, or `make …` inside an `if … fi`) builds the
    // target from this repository's plan: there is no Makefile for any other `make` to read.
    ("make", "make"),
    ("gmake", "make"),
    ("robot", "robot"),
    ("owltools", "owltools"),
    (crate::cmd::release_runner::NAME, "ontology-release-runner"),
    ("dosdp-tools", "dosdp"),
    ("dosdp", "dosdp"),
    ("sssom", "sssom"),
    ("sssom-cli", "sssom transform"),
    // The `<ont>_nodes.tsv`/`_edges.tsv` release artefacts.
    ("kgx", "kgx"),
    // The tables of a translated ontology.
    ("babelon", "babelon"),
    // The ontology SQL database (`semsql make <name>.db`), a release asset for repos
    // that publish one.
    ("semsql", "semsql"),
    // A command-line SPARQL runner, which MONDO's `mirror-ncbigene` calls.
    ("arq", "arq"),
    // Helper commands a repo's recipes call by name. Nothing else on the machine
    // provides them, so without these a `test` ends with exit 127 on its first
    // prerequisite.
    ("dicer-cli", "dicer-cli"),
    ("fastobo-validator", "fastobo-validator"),
    ("runoak", "runoak"),
    ("relation-graph", "relation-graph"),
    ("j2", "j2"),
    ("check-rdfxml", "check-rdfxml"),
    ("simple_pattern_tester.py", "simple_pattern_tester.py"),
    ("simple-pattern-tester", "simple_pattern_tester.py"),
    ("odk-info", "odk-info"),
    ("odk-helper", "odk-helper"),
    ("tsvalid", "tsvalid"),
    ("context2csv", "context2csv"),
    ("make-release-assets.py", "make-release-assets.py"),
    ("update_repo", "update-repo"),
    // The OBO stanza filter, under the name of the script repositories call.
    ("obo-grep.pl", "obo-grep"),
    ("obo-grep", "obo-grep"),
    ("jq", "jq"),
    ("sed", "sed"),
    ("grep", "grep"),
    ("egrep", "grep -E"),
    ("fgrep", "grep -F"),
    ("comm", "comm"),
    // A release asset is published compressed, and the header a system gzip writes
    // carries the clock — so two builds of one database would differ in their first bytes.
    ("gzip", "gzip"),
    ("gunzip", "gunzip"),
    ("zcat", "zcat"),
    ("sha256sum", "sha256sum"),
    // A recipe's fetches, which owlmake makes itself.
    ("curl", "curl"),
    ("wget", "wget"),
];

/// Whether owlmake serves the program `name` to a step ([`PROGRAMS`]).
pub(crate) fn serves(name: &str) -> bool {
    PROGRAMS.iter().any(|(served, _)| *served == name)
}

/// The shims that [`told_as_it_runs`] puts into a line.
const BY_PATH: &str = "om-by-path";
const SERVED: &str = "om-served";
const SERVED_WORD: &str = "om-served-word";

/// The folder, among the shims, of the ones a script is given by a path.
const GIVEN: &str = "given";

/// The shim `name` in `shims` as a line names it: by its path, or bare where a shell would
/// read that otherwise ([`shell_word`]), since `shims` is on the `PATH` of the line.
fn named_in(shims: &Path, name: &str) -> String {
    match shell_word(shims) {
        Ok(dir) => format!("{dir}/{name}"),
        Err(_) => name.to_string(),
    }
}

/// The programs that are owlmake's own under any path, by file name, each
/// with what this binary is given ahead of the program's arguments to be it.
///
/// A program of one of these names is owlmake's wherever a step names one:
/// bare or by a path, as a command word, in an assignment ahead of a command,
/// and in an assignment of the run that the processes of a step have in
/// their environment.
pub(crate) const SERVED_BY_PATH: [(&str, &str); 3] = [
    ("robot", " robot"),
    ("owltools", " owltools"),
    (crate::cmd::release_runner::NAME, " ontology-release-runner"),
];

/// The program of [`SERVED_BY_PATH`] that `word` names by a path, where the
/// path is no directory of `dir`: such a word names a program, and the
/// program is owlmake's.
fn served_by_path(word: &str, dir: &Path) -> Option<&'static str> {
    let name = word.rsplit('/').next()?;
    let served = SERVED_BY_PATH.iter().map(|(served, _)| *served).find(|served| *served == name)?;
    (word.contains('/') && !dir.join(word).is_dir()).then_some(served)
}

/// `text`, a command line, with each program owlmake serves under any path
/// ([`SERVED_BY_PATH`]) that stands by a path in text something may run
/// ([`programs`]) named by the shim of that name in `shims`: the value of an
/// assignment ahead of a command (`ROBOT=bin/robot sh x.sh`), what `echo` writes into
/// a shell, a command line given to a script. What starts it there then starts this
/// binary. A path that a script is given as a word of its own is the shim's where a file
/// is there that can be run: one the script may start. A command whose name a shell has yet
/// to put together is told as it runs ([`told_as_it_runs`]).
///
/// A file that is there keeps its name where the system says what is started
/// ([`super::watch`]): it is owlmake's when something starts it, and any other use of the
/// path has the path.
fn served_in_text(text: &str, dir: &Path, shims: &Path) -> Result<String> {
    let text = replace_programs(text, |program| {
        let dir = dir.join(&program.folder);
        let file = dir.join(&program.name);
        let is_given = match program.named {
            Named::Command | Named::Started => return Ok(None),
            Named::Text => false,
            Named::File if is_a_program(&file) => true,
            Named::Script if file.is_file() => true,
            Named::File | Named::Script => return Ok(None),
        };
        if file.is_file() && super::watch::tells() {
            return Ok(None);
        }
        let shims = if is_given { shims.join(GIVEN) } else { shims.to_path_buf() };
        served_by_path(&program.name, &dir).map(|served| shell_word(&shims.join(served))).transpose()
    })?;
    Ok(told_as_it_runs(&text, shims))
}

/// Whether `file` is one that can be run.
pub(super) fn is_a_program(file: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    file.is_file()
}

/// The command line `text` with each command told apart as it runs whose name a shell puts
/// together there (`$B/$t --version`), so that one that comes to name a program owlmake
/// serves by a path is this binary:
///
/// ```text
/// $B/$t --version           $(SHIMS/om-served $? $B/$t) $B/$t --version
/// "$(dirname "$0")/$t" a    "$(SHIMS/om-served-word $? "$(dirname "$0")/$t")" a
/// find . -exec {} \;        find . -exec SHIMS/om-by-path {} \;
/// ```
///
/// The first prints what to put ahead of the command, which is nothing for any other
/// program: the words then run as they stand, a function or a command of the shell's own
/// among them. A name that holds a command is read once, so that the command runs once. One
/// whose last part is written in the line is told from the line.
fn told_as_it_runs(text: &str, shims: &Path) -> String {
    // What follows a `<<` on lines of its own is text.
    if text.contains("<<") && text.contains('\n') {
        return text.to_string();
    }
    let mut added: Vec<(usize, String)> = Vec::new();
    for program in programs(text) {
        let name = program.name.rsplit('/').next().unwrap_or_default();
        if !program.named.runs() || !program.rest.is_empty() {
            continue;
        }
        if program.named == Named::Started && name == "{}" {
            added.push((program.at.start, format!("{} ", named_in(shims, BY_PATH))));
        }
        // The value put in last is the one whose `$` has the most backslashes ahead of it.
        let last = program.expansions.iter().max_by_key(|at| at.len());
        let Some(last) = last.filter(|_| is_named_as_it_runs(&program)) else { continue };
        let word = &text[program.at.clone()];
        let kept = &text[last.start..last.end - 1];
        let runs_a_command = word.contains('`') || word.match_indices("$(").any(|(at, _)| !word[at + 2..].starts_with('('));
        if !runs_a_command {
            added.push((program.at.start, format!("{kept}$({} {kept}$? {word}) ", named_in(shims, SERVED))));
            continue;
        }
        let quote = match word.trim_start_matches('\\') {
            after if after.starts_with('"') => &word[..word.len() - after.len() + 1],
            _ => "",
        };
        added.push((program.at.start, format!("{quote}{kept}$({} {kept}$? ", named_in(shims, SERVED_WORD))));
        added.push((program.at.end, format!("){quote}")));
    }
    added.sort_by_key(|(at, _)| *at);
    let (mut out, mut done) = (String::with_capacity(text.len()), 0);
    for (at, new) in added {
        out.push_str(&text[done..at]);
        out.push_str(&new);
        done = at;
    }
    out.push_str(&text[done..]);
    out
}

/// Whether `program` is a command the last part of whose name a shell puts together as the
/// line runs, so that the line does not say which program it is.
fn is_named_as_it_runs(program: &Program) -> bool {
    let name = program.name.rsplit('/').next().unwrap_or_default();
    program.named.runs() && !program.expansions.is_empty() && name.contains(['$', '`', ')', '}'])
}

/// Whether the command line `line` has a command that only its run tells the name of
/// (`$R merge -i a.owl`), and so may start any program.
pub(crate) fn names_a_command_as_it_runs(line: &str) -> bool {
    programs(line).iter().any(is_named_as_it_runs)
}

/// The command line `text` with what `named` gives for a program it names ([`programs`]) in
/// that program's place.
fn replace_programs(text: &str, named: impl Fn(&Program) -> Result<Option<String>>) -> Result<String> {
    let mut out = String::with_capacity(text.len());
    let mut done = 0;
    for program in programs(text) {
        if program.at.start < done {
            continue;
        }
        if let Some(name) = named(&program)? {
            out.push_str(&text[done..program.at.start]);
            out.push_str(&name);
            out.push_str(&program.rest);
            done = program.at.end;
        }
    }
    out.push_str(&text[done..]);
    Ok(out)
}

/// `path` as a word of a command line, where a shell reads it as it is
/// written, quoted or not. A path a shell would read otherwise is refused.
fn shell_word(path: &Path) -> Result<String> {
    let text = path.display().to_string();
    let plain = |c: char| c.is_alphanumeric() || matches!(c, '/' | '.' | '_' | '-' | '+' | ':' | ',' | '@' | '%');
    if !text.chars().all(plain) {
        bail!(
            "the directory owlmake serves its commands from, `{text}`, cannot be written in a command line: \
             its path holds a character a shell reads. Set `TMPDIR` to a directory whose path has none."
        );
    }
    Ok(text)
}

/// What a process a step starts runs under.
#[derive(Clone, Debug, Default)]
pub struct Environment {
    /// The variables it is given beside owlmake's own: each with its value, the last
    /// of a name standing, and with none those it does not have, whatever owlmake's
    /// own holds.
    pub variables: Vec<(String, Option<String>)>,
    /// The shell a command line runs in.
    pub shell: crate::plan::RecipeShell,
}

/// The assignments of a run as an environment.
pub fn given(assignments: &[(String, String)]) -> Vec<(String, Option<String>)> {
    assignments.iter().map(|(name, value)| (name.clone(), Some(value.clone()))).collect()
}

/// Give `cmd` the variables of `env`, and take from it those that have no value.
fn give(cmd: &mut Command, env: impl IntoIterator<Item = (String, Option<String>)>) {
    for (name, value) in env {
        match value {
            Some(value) => cmd.env(name, value),
            None => cmd.env_remove(name),
        };
    }
}

/// The run's assignments as a process a step starts has them in its
/// environment: each as given, but that a program owlmake serves under any path
/// ([`SERVED_BY_PATH`]) that the value opens with by a path is named by the shim of
/// that name in `shims`. A script that runs what the variable names then runs this
/// binary. `run`: whether the step may run a value as a command line, and then every
/// command of it is so named.
fn exported(env: &Environment, run: bool, dir: &Path, shims: &Path) -> Vec<(String, Option<String>)> {
    let named = |value: &String| {
        let opens = value.len() - value.trim_start().len();
        let served = |program: &Program| {
            if matches!(program.named, Named::File | Named::Script) {
                return Ok(None);
            }
            if dir.join(&program.name).is_file() && super::watch::tells() {
                return Ok(None);
            }
            let served = (run || program.at.start == opens).then(|| served_by_path(&program.name, dir)).flatten();
            Ok(served.map(|served| shims.join(served).display().to_string()))
        };
        replace_programs(value, served).expect("a name to put in place of each")
    };
    env.variables.iter().map(|(name, value)| (name.clone(), value.as_ref().map(named))).collect()
}

/// The command line `sub` with each program that is owlmake's under any path
/// ([`SERVED_BY_PATH`]) and that it runs by one named bare: `../../bin/robot convert` is
/// `robot convert`, which the shim directory has.
fn named_bare(sub: &str) -> String {
    let names = SERVED_BY_PATH.iter().map(|(name, _)| *name).chain(["obo-grep.pl"]);
    names.fold(sub.to_string(), |line, name| replace_command_basename(&line, name, name))
}

/// Substitute the bundled tools into a shell command by explicit binary path:
/// the launcher text at command position becomes `<exe> robot`, and bare `jq`/`sssom`
/// words become `<exe> jq` / `<exe> sssom`. Quoted text ([`quoted`]) is no command and
/// stays as it is, so a message, or a program handed to `awk`, is what the recipe says.
/// An explicit path rather than a `PATH` shim, so a recipe cannot pick up a same-named
/// binary from the environment. `<exe>` carries this run's emulation
/// (`emulation::arguments`), so what the line starts writes as the build does.
pub fn rewrite_tools(sub: &str, exe: &Path, robot_prefix: &str) -> String {
    let mut exe = exe.display().to_string();
    for arg in crate::emulation::arguments() {
        exe.push(' ');
        exe.push_str(&arg);
    }
    let mut out = sub.to_string();
    let robot_prefix = robot_prefix.trim();
    if !robot_prefix.is_empty() {
        if robot_prefix.split_whitespace().count() > 1 {
            // A multi-token launcher is specific enough to substitute as a
            // substring — but only its LAUNCHER part. The launcher routinely
            // carries options: MONDO's is `robot --catalog catalog-v001.xml`, and
            // replacing the whole prefix with `<exe> robot` would drop the catalog, so a
            // shelled recipe would resolve `owl:imports` by downloading the
            // published file instead of reading the committed one. (`java -jar
            // robot.jar` has no such tail, so it is unaffected.)
            //
            // Keep every token after the launcher. The launcher is the last token
            // before the first option, so `java -jar robot.jar --catalog x` maps to
            // `<exe> robot --catalog x` and `robot --catalog x` to the same.
            if out.contains(robot_prefix) {
                let toks: Vec<&str> = robot_prefix.split_whitespace().collect();
                // The tail is the longest suffix beginning with a `--long` option.
                // The global options a launcher carries are all long-form, while
                // `java -jar x.jar` uses a single dash — so this keeps
                // `--catalog x` and leaves a JVM launcher alone.
                let start = toks.iter().position(|t| t.starts_with("--"));
                let repl = match start {
                    Some(i) if i > 0 => format!("{exe} robot {}", toks[i..].join(" ")),
                    _ => format!("{exe} robot"),
                };
                out = replace_launcher(&out, robot_prefix, &repl);
            }
        } else {
            // A bare launcher word (`robot`) — only at command position, so a
            // filename like `robot.owl` is left untouched.
            out = replace_command_word(&out, robot_prefix, &format!("{exe} robot"));
        }
    }
    // A program owlmake serves under any path, bare or by one.
    for (served, given) in SERVED_BY_PATH {
        out = replace_command_basename(&out, served, &format!("{exe}{given}"));
    }
    out = replace_command_word(&out, "jq", &format!("{exe} jq"));
    out = replace_command_word(&out, "kgx", &format!("{exe} kgx"));
    out = replace_command_word(&out, "dosdp-tools", &format!("{exe} dosdp"));
    // `sssom-cli` before `sssom` so the longer command word wins; a recipe's
    // `sssom-cli` call is served by owlmake's `sssom transform` engine.
    out = replace_command_word(&out, "sssom-cli", &format!("{exe} sssom transform"));
    out = replace_command_word(&out, "sssom", &format!("{exe} sssom"));
    // `owltools` — also where a recipe runs it after an assignment of its own
    // (`OWLTOOLS_MEMORY=… owltools …`): the leading env assignment keeps
    // `owltools` at command position, so it is substituted here for the native
    // engine.
    out = replace_command_word(&out, "owltools", &format!("{exe} owltools"));
    // Helper commands recipes call by name, so a replayed recipe reaches
    // owlmake's implementations without relying on the shim directory being on
    // PATH.
    out = replace_command_word(&out, "dicer-cli", &format!("{exe} dicer-cli"));
    out = replace_command_word(&out, "check-rdfxml", &format!("{exe} check-rdfxml"));
    out = replace_command_word(&out, "runoak", &format!("{exe} runoak"));
    out = replace_command_word(&out, "odk-info", &format!("{exe} odk-info"));
    out = replace_command_word(&out, "sha256sum", &format!("{exe} sha256sum"));
    out = replace_command_word(&out, "semsql", &format!("{exe} semsql"));
    // A recursive `make` builds from this repository's plan.
    out = replace_command_word(&out, "make", &format!("{exe} make"));
    for tool in ["relation-graph", "j2", "tsvalid", "context2csv", "odk-helper", "make-release-assets.py"] {
        out = replace_command_word(&out, tool, &format!("{exe} {tool}"));
    }
    // A repository's `obo-grep.pl`, called bare or by path (`../scripts/obo-grep.pl`),
    // is owlmake's own `obo-grep`. One handed to `perl` is too, by the `perl`
    // of the shim directory.
    out = replace_command_basename(&out, "obo-grep.pl", &format!("{exe} obo-grep"));
    // Recipe `sed`/`grep`/`comm` calls (in pipelines too) route to the in-binary
    // implementations, which accept the script dialect recipes are written in, so
    // builds don't rely on the machine's own text utilities (absent on Windows,
    // BSD-flavoured on macOS).
    for (tool, runs) in
        [("sed", "sed"), ("grep", "grep"), ("egrep", "grep -E"), ("fgrep", "grep -F"), ("comm", "comm")]
    {
        out = replace_command_word(&out, tool, &format!("{exe} {runs}"));
    }
    out
}

/// Replace `launcher`, a command of several words, with `repl` wherever it stands but in
/// quoted text. A quoted word that is the launcher and nothing else, and names its
/// program by a path, is replaced too: it hands the launcher to a script
/// (`python3 x.py "../../bin/robot --catalog c.xml"`), which would reach the
/// machine's program at that path.
fn replace_launcher(s: &str, launcher: &str, repl: &str) -> String {
    let quoted = quoted(s);
    let by_path = launcher.split_whitespace().next().is_some_and(|program| program.contains('/'));
    let quote = |at: Option<usize>| at.and_then(|at| s.as_bytes().get(at)).is_some_and(|b| matches!(b, b'"' | b'\''));
    let mut out = String::with_capacity(s.len());
    let mut done = 0;
    for (at, _) in s.match_indices(launcher) {
        let end = at + launcher.len();
        if !quoted[at] || by_path && quote(at.checked_sub(1)) && quote(Some(end)) {
            out.push_str(&s[done..at]);
            out.push_str(repl);
            done = end;
        }
    }
    out.push_str(&s[done..]);
    out
}

/// Replace every command whose final path component is `basename` with `repl`:
/// `obo-grep.pl` and `../scripts/obo-grep.pl` alike, wherever the line has a
/// command ([`programs`]).
fn replace_command_basename(s: &str, basename: &str, repl: &str) -> String {
    let replaced = replace_programs(s, |program| {
        let name = program.name.trim_start_matches(['@', '+']);
        let marks = &program.name[..program.name.len() - name.len()];
        Ok((program.named.runs() && name.rsplit('/').next() == Some(basename)).then(|| format!("{marks}{repl}")))
    });
    replaced.expect("a name to put in place of each")
}

/// Whether the byte offset `i` of `s` starts a command: the string's start, or
/// what follows `|`, `;`, `&` or `(` and any whitespace, or a run of leading
/// `NAME=value` environment assignments after one of those. What is `quoted` of
/// `s` ([`quoted`]) starts none, and separates none.
fn at_command_position(s: &str, quoted: &[bool], i: usize) -> bool {
    let blank = |at: usize| !quoted[at] && s.as_bytes()[at].is_ascii_whitespace();
    let separator = |at: usize| !quoted[at] && matches!(s.as_bytes()[at], b'|' | b';' | b'&' | b'(');
    if quoted.get(i) == Some(&true) {
        return false;
    }
    let mut j = i;
    loop {
        while j > 0 && blank(j - 1) {
            j -= 1;
        }
        if j == 0 || separator(j - 1) {
            return true;
        }
        let end = j;
        while j > 0 && !blank(j - 1) && !separator(j - 1) {
            j -= 1;
        }
        if !is_env_assignment_word(&s[j..end]) {
            return false;
        }
    }
}

/// Whether `tok` is a shell environment assignment `NAME=value` (`NAME` an
/// identifier). Such tokens only appear at command position, so a following word
/// is itself at command position.
fn is_env_assignment_word(tok: &str) -> bool {
    match tok.split_once('=') {
        Some((name, _)) => {
            !name.is_empty()
                && name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        }
        None => false,
    }
}

/// Replace `word` with `repl` only where it appears as a command name
/// ([`at_command_position`]) and is followed by whitespace or ends the line. A
/// `jq` or `sssom` inside an argument or a path is left as it is.
fn replace_command_word(s: &str, word: &str, repl: &str) -> String {
    let quoted = quoted(s);
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < bytes.len() {
        // A command name opens a word: what stands against an assignment's `=`
        // is the value assigned.
        let opens_word = i == 0 || bytes[i - 1].is_ascii_whitespace() || matches!(bytes[i - 1], b'|' | b';' | b'&' | b'(');
        if opens_word && s[i..].starts_with(word) && at_command_position(s, &quoted, i) {
            let after = i + word.len();
            let boundary = after >= bytes.len() || bytes[after].is_ascii_whitespace();
            if boundary {
                out.push_str(repl);
                i = after;
                continue;
            }
        }
        let c = s[i..].chars().next().expect("i is on a character boundary");
        out.push(c);
        i += c.len_utf8();
    }
    out
}

/// Whether a command line is `test …` or `[ … ]`: a question about files whose
/// whole answer is its exit status. It reads no file's content and writes none.
pub(crate) fn is_status_test(command: &str) -> bool {
    matches!(command.trim().trim_start_matches(['@', '+']).split_whitespace().next(), Some("test" | "["))
}

/// Whether a command line is one command that prints what is in the files it
/// names and writes to none of them, so each is as it was once it has run.
pub(crate) fn only_shows(command: &str) -> bool {
    let line = command.trim().trim_start_matches(['@', '+']);
    let Some(robot::SimpleCommand { words, redirections }) = robot::SimpleCommand::read(line) else { return false };
    let Some((word, args)) = words.split_first() else { return false };
    redirections.is_empty()
        && !has_shell_expansion(line)
        && match word.as_str() {
            "cat" | "head" | "tail" | "cut" => true,
            "sort" => !args.iter().any(|a| a.starts_with("-o") || a.starts_with("--o")),
            // A second operand is the file `uniq` writes.
            "uniq" => args.iter().filter(|a| !a.starts_with('-')).count() < 2,
            _ => false,
        }
}

/// Whether a command line contains a top-level single `|` (a pipeline).
pub(crate) fn has_pipe(s: &str) -> bool {
    split_pipe(s).len() > 1
}

/// Split a command line on top-level `|` (single pipe), respecting quotes and
/// not splitting `||`, nor the `>|` that writes a file.
pub(crate) fn split_pipe(s: &str) -> Vec<String> {
    let bytes = s.as_bytes();
    let mut parts = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'|' if bytes.get(i + 1) == Some(&b'|') => i += 2, // `||` is not a pipe
            b'|' if i > 0 && bytes[i - 1] == b'>' => i += 1, // `>|` writes a file
            b'|' => {
                parts.push(s[start..i].to_string());
                i += 1;
                start = i;
            }
            _ => i = robot::past_quoted(bytes, i),
        }
    }
    parts.push(s[start..].to_string());
    parts
}

fn is_control_keyword(t: &str) -> bool {
    matches!(
        t,
        "if" | "then" | "else" | "elif" | "fi" | "for" | "while" | "until" | "do" | "done"
            | "case" | "esac" | "{" | "}" | "("
    )
}

fn is_jq(tok: &str) -> bool {
    tok == "jq" || tok.ends_with("/jq")
}

/// If `argv` is an `sssom …` or `sssom:<cmd> …` invocation, return the argv to
/// pass to the bundled `owlmake sssom` (the colon form keeps its `sssom:` head,
/// which the binary routes to the matching subcommand).
fn as_sssom(argv: &[String]) -> Option<Vec<String>> {
    let head = &argv[0];
    let base = head.rsplit('/').next().unwrap_or(head);
    if base == "sssom" {
        let mut out = vec!["sssom".to_string()];
        out.extend_from_slice(&argv[1..]);
        Some(out)
    } else if base.starts_with("sssom:") {
        let mut out = vec![base.to_string()];
        out.extend_from_slice(&argv[1..]);
        Some(out)
    } else {
        None
    }
}

/// Whether a command's text holds a shell expansion whose value only exists at
/// run time: a command substitution, `$(…)` or a backtick; a parameter,
/// `$NAME`, `${…}`, `$?`, `$1` and the like, outside single quotes; or a
/// pattern of file names, `composite-*`, `part-?.txt`, `[ab].txt`, outside any
/// quotes. Such a command cannot be decomposed into a declarative [`FileOp`] or
/// an op, which would keep the text as written, or dismissed as benign: the
/// shell has to run it. (A `$$NAME` written in a recipe reaches this point
/// already unescaped as `$NAME`.)
///
/// A word that holds `://` is an address and no pattern: the `?` of
/// `http://x.org/a?b=c` opens a query, and no file has such a name.
pub fn has_shell_expansion(s: &str) -> bool {
    let b = s.as_bytes();
    let (mut single, mut double) = (false, false);
    // Where the word being read starts.
    let mut word = 0;
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'\\' if !single => {
                i += 2;
                continue;
            }
            b'\'' if !double => single = !single,
            b'"' if !single => double = !double,
            b'`' if !single => return true,
            b'$' if !single
                && b.get(i + 1).is_some_and(|&c| {
                    c.is_ascii_alphanumeric() || b"_{(?!#@*-$".contains(&c)
                }) =>
            {
                return true;
            }
            _ if single || double => {}
            c if c.is_ascii_whitespace() => word = i + 1,
            b'*' | b'?' | b'[' => {
                let rest = s[i..].split_ascii_whitespace().next().unwrap_or_default();
                let set = b[i] != b'[' || rest.contains(']');
                if set && !s[word..i + rest.len()].contains("://") {
                    return true;
                }
            }
            _ => {}
        }
        i += 1;
    }
    false
}

/// The owlmake binary a program embedding owlmake has named with
/// [`run_bundled_tools_as`].
static BUNDLED_TOOLS_EXE: OnceLock<PathBuf> = OnceLock::new();

/// Run the bundled tools — the `grep`, `sed`, `jq` or `robot` of a recipe or a
/// `$(shell …)` substitution — as the owlmake binary `exe`. A program that
/// embeds owlmake without being that binary names it here: a test harness
/// planning a repository in its own process is one. The first call wins.
pub fn run_bundled_tools_as(exe: impl Into<PathBuf>) {
    let _ = BUNDLED_TOOLS_EXE.set(exe.into());
}

/// The owlmake binary that runs the bundled tools: the one named with
/// [`run_bundled_tools_as`], else this process, by the file it is and not by a
/// link it was started through, whose name can be a command's
/// ([`crate::cli::program_argv`]). Falls back to the literal name if the current
/// exe can't be resolved.
pub fn owlmake_exe() -> PathBuf {
    if let Some(exe) = BUNDLED_TOOLS_EXE.get() {
        return exe.clone();
    }
    match std::env::current_exe() {
        Ok(exe) => exe.canonicalize().unwrap_or(exe),
        Err(_) => PathBuf::from("owlmake"),
    }
}

/// Whether [`owlmake_exe`] is an owlmake binary, and not a program that has owlmake as a
/// library and has named none.
pub(super) fn is_owlmake_itself() -> bool {
    super::unfinished::is_its_own() || BUNDLED_TOOLS_EXE.get().is_some()
}

/// Run one recorded command line in `dir`, with the same decomposition
/// [`run_line`] applies. Exposed so the executor can run a shell-shaped *step*
/// where it sits in the pipeline, instead of abandoning the step list and
/// replaying a whole recipe: the step list is the complete description of the
/// build, so no recipe text has to travel alongside it. `env` is the run's
/// command-line `VAR=value` assignments, which every command the line spawns
/// has in its environment.
pub fn run_step_command(cmd: &str, dir: &Path, robot_prefix: &str, env: &Environment) -> Result<()> {
    run_line(cmd, dir, &owlmake_exe(), robot_prefix, env)
}

/// Invoke the owlmake binary directly with `args` in argv order (no shell, no
/// redirection), for steps that recorded their tokens rather than a line:
/// `Jq`, `Sssom`, `OwlmakeCli`.
pub fn run_owlmake_args(args: &[String], dir: &Path, env: &Environment) -> Result<()> {
    run_owlmake_args_printing_to(args, dir, env, None)
}

/// [`run_owlmake_args`] with what the command prints added to the end of `file`,
/// where there is one.
pub(crate) fn run_owlmake_args_printing_to(
    args: &[String],
    dir: &Path,
    env: &Environment,
    file: Option<PathBuf>,
) -> Result<()> {
    let printed = file.map(|f| (f.display().to_string(), true));
    run_tool(&owlmake_exe(), args, &args.join(" "), dir, &Redirects { stdout: printed, ..Redirects::default() }, env)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tok(s: &str) -> Vec<String> {
        robot::tokenize(s)
    }

    /// A shell expansion is whatever the shell computes, so a command holding
    /// one is the shell's to run; single quotes keep a `$` literal, and any
    /// quotes a `*`.
    #[test]
    fn shell_expansions_are_seen() {
        for cmd in [
            "echo $HOME > home.txt",
            "echo \"${X}\" > x.txt",
            "cp $SRC dst",
            "echo status=$? > s.txt",
            "echo $(date) > d.txt",
            "echo `date` > d.txt",
            "echo \"it's $USER\" > u.txt",
            "rm -rf ./composite-*",
            "cp parts/?.txt dst",
            "cat [ab].txt > c.txt",
            "rm -f \"a b\"-*",
        ] {
            assert!(has_shell_expansion(cmd), "{cmd}");
        }
        for cmd in [
            "echo '$HOME' > literal.txt",
            "echo cost: 5$ > price.txt",
            "robot query --query q.sparql out.tsv",
            "echo \\$HOME > escaped.txt",
            "rm 'composite-*' \"part-?\" set-\\*",
            "echo [draft > open.txt",
            "curl -L http://x.org/a?b=c -o a.owl",
            "robot remove --select \"<http://x.org/A_*>\" -o a.owl",
        ] {
            assert!(!has_shell_expansion(cmd), "{cmd}");
        }
    }

    /// A fetch asks for and writes what its tool does: curl asks for no coding
    /// and wget for the identity coding, and each writes the bytes as sent
    /// unless the command asks for compression in its own spelling.
    #[test]
    fn a_fetch_takes_its_coding_from_its_tool_and_options() {
        use crate::io::Coding;
        let coding = |line: &str| match FileOp::parse(&tok(line)) {
            Some(FileOp::Fetch { coding, .. }) => Some(coding),
            _ => None,
        };
        let cases = [
            ("curl -L http://x/a.owl.gz --create-dirs -o mirror/a.owl.gz --retry 4 --max-time 200", Some(Coding::AsSent)),
            ("curl -sSL --compressed http://x/a.owl -o a.owl", Some(Coding::Decoded)),
            ("wget http://x/a.owl -O a.owl", Some(Coding::Identity)),
            ("wget --compression=none http://x/a.owl -O a.owl", Some(Coding::Identity)),
            ("wget --compression=auto http://x/a.owl -O a.owl", Some(Coding::DecodedUnlessGzipFile)),
            ("wget -q --compression=gzip http://x/a.owl -O a.owl", Some(Coding::DecodedUnlessGzipFile)),
            ("wget --compression gzip http://x/a.owl -O a.owl", Some(Coding::DecodedUnlessGzipFile)),
            ("wget --compression=zstd http://x/a.owl -O a.owl", None),
            ("wget --compressed http://x/a.owl -O a.owl", None),
            ("curl --compression=auto http://x/a.owl -o a.owl", None),
        ];
        for (line, expected) in cases {
            assert_eq!(coding(line), expected, "{line}");
        }
    }

    /// A fetch logs in with `~/.netrc` where its tool does: wget where the server asks,
    /// and curl where the line says so, unless the line gives a login of its own.
    #[test]
    fn a_fetch_says_when_it_logs_in_from_the_netrc() {
        use crate::io::Netrc;
        for (line, expected) in [
            ("wget ftp://x/a.obo -O a.obo", Netrc::WhenAsked),
            ("wget http://x/a.owl -O a.owl", Netrc::WhenAsked),
            ("curl ftp://x/a.obo -o a.obo", Netrc::Never),
            ("curl -sSn ftp://x/a.obo -o a.obo", Netrc::Sent),
            ("curl --netrc http://x/a.owl -o a.owl", Netrc::Sent),
            ("curl --netrc-optional https://x/a.owl -o a.owl", Netrc::Sent),
        ] {
            let Some(FileOp::Fetch { netrc, .. }) = FileOp::parse(&tok(line)) else { panic!("not a fetch: {line}") };
            assert_eq!(netrc, expected, "{line}");
        }
    }

    /// Every command word the shim directory serves is one of [`PROGRAMS`], so a
    /// shell step that names one asks the machine for nothing.
    #[test]
    fn every_shimmed_tool_is_served() {
        let dir = crate::scratch::dir().join("shims_served");
        std::fs::create_dir_all(&dir).unwrap();
        install_shims(&dir, Path::new("/bin/true"), &["--shim-test".to_string()]).unwrap();
        let mut names: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        // `java` is served for the launchers of the ontology command and of
        // `owltools` alone, `perl` for the OBO stanza filter alone, and `amm` for
        // the check of the ID ranges alone: any other use of one is the machine's.
        // What owlmake puts into a line itself no recipe names.
        let of_its_own = [BY_PATH, SERVED, SERVED_WORD, GIVEN];
        let missing: Vec<&String> = names
            .iter()
            .filter(|n| !of_its_own.contains(&n.as_str()))
            .filter(|n| !serves(n) && !matches!(n.as_str(), "java" | "perl" | "amm"))
            .collect();
        assert!(missing.is_empty(), "shimmed and not served: {missing:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A command's words and the redirections owlmake applies to the program
    /// it starts, as `run_sub` reads them.
    fn read(s: &str) -> (Vec<String>, Redirects) {
        let command = robot::SimpleCommand::read(s).expect(s);
        (command.words, Redirects::of(&command.redirections).expect(s))
    }

    #[test]
    fn a_quoted_iri_selector_is_not_a_redirection() {
        // MONDO's `mondo-base.owl` recipe passes
        // `--select "<http://purl.obolibrary.org/obo/BFO_*>"`. Unquoted that
        // WOULD be an input redirection; quoted it is an argument, and losing the
        // distinction fails the rule with "No such file or directory".
        let (argv, redir) = read("remove --select \"<http://purl.obolibrary.org/obo/BFO_*>\" --select classes");
        assert_eq!(
            argv,
            vec!["remove", "--select", "<http://purl.obolibrary.org/obo/BFO_*>", "--select", "classes"]
        );
        assert!(redir.stdin.is_none());
    }

    #[test]
    fn strips_stderr_redirects() {
        // `2>/dev/null` (combined) and `2> file` (split) are pulled off the argv,
        // not passed through as bogus arguments to the dispatched tool.
        let (argv, redir) = read("query -i x.owl -q q.rq out.tsv 2>/dev/null");
        assert_eq!(argv, tok("query -i x.owl -q q.rq out.tsv"));
        assert_eq!(redir.stderr, Some(ErrorOutput::File("/dev/null".to_string(), false)));

        let (argv, redir) = read("robot foo 2> errs.log");
        assert_eq!(argv, tok("robot foo"));
        assert_eq!(redir.stderr, Some(ErrorOutput::File("errs.log".to_string(), false)));
    }

    #[test]
    fn shell_seq_operators_and_shortcircuit() {
        use crate::odk::robot::{split_shell_seq, ShellSep};
        let seq = split_shell_seq("a 2>/dev/null || true");
        assert_eq!(seq.len(), 2);
        assert_eq!(seq[0].1, Some(ShellSep::Or));
        assert_eq!(seq[1].0.trim(), "true");

        let seq = split_shell_seq("make x && make y ; echo done");
        assert_eq!(seq.iter().map(|(_, s)| *s).collect::<Vec<_>>(),
            vec![Some(ShellSep::And), Some(ShellSep::Semi), None]);
    }

    #[test]
    fn parses_file_ops() {
        assert!(matches!(
            FileOp::parse(&tok("cp a.owl b.owl")),
            Some(FileOp::Copy { .. })
        ));
        assert!(matches!(
            FileOp::parse(&tok("mv tmp/x.owl x.owl")),
            Some(FileOp::Move { .. })
        ));
        assert!(matches!(
            FileOp::parse(&tok("rm -rf build")),
            Some(FileOp::Remove { recursive: true, force: true, .. })
        ));
        assert!(matches!(
            FileOp::parse(&tok("mkdir -p a/b")),
            Some(FileOp::Mkdir { parents: true, .. })
        ));
        assert!(matches!(FileOp::parse(&tok("touch done")), Some(FileOp::Touch { .. })));
        // Not a file op.
        assert!(FileOp::parse(&tok("grep -v x f")).is_none());
        // A `cp` with an unmodelled flag falls back (None) rather than misfiring.
        assert!(FileOp::parse(&tok("cp --reflink=auto a b")).is_none());
    }

    /// A curl that POSTs url-encoded form fields with request headers is a
    /// fetch. OBA's SwissLipids rule POSTs its query as the field `query`, asking for
    /// Turtle.
    #[test]
    fn a_curl_post_of_a_form_is_a_fetch() {
        let line = "curl -L -H 'accept:text/turtle' 'https://beta.sparql.swisslipids.org/sparql/'  \
             --data-urlencode 'query=SELECT * WHERE { ?s ?p ?o }' -o tmp/sl_subclassof.ttl";
        let Some(FileOp::Fetch { url, dst, coding, headers, form, server_time, create_dirs, .. }) = FileOp::parse(&tok(line)) else {
            panic!("not a fetch: {line}")
        };
        assert_eq!(url, "https://beta.sparql.swisslipids.org/sparql/");
        assert_eq!(dst, "tmp/sl_subclassof.ttl");
        assert_eq!(coding, crate::io::Coding::AsSent, "the answer is written as sent");
        assert!(!server_time, "and dated when it is written");
        assert!(!create_dirs, "into a folder that is there");
        assert_eq!(headers, ["accept:text/turtle"]);
        let query = FormField { name: "query".into(), value: Some("SELECT * WHERE { ?s ?p ?o }".into()), file: None };
        assert_eq!(form, [query]);

        // A field splits at its first `=`, else at its first `@`, else is a
        // bare value; a file read from standard input is not one a step names.
        let value = |name: &str, value: &str| {
            Some(FormField { name: name.into(), value: Some(value.into()), file: None })
        };
        assert_eq!(FormField::from_curl("a=b@c"), value("a", "b@c"));
        assert_eq!(FormField::from_curl("a@b=c"), value("a@b", "c"));
        assert_eq!(FormField::from_curl("=x y"), value("", "x y"));
        assert_eq!(FormField::from_curl("bare"), value("", "bare"));
        assert_eq!(
            FormField::from_curl("q@q.sparql"),
            Some(FormField { name: "q".into(), value: None, file: Some("q.sparql".into()) })
        );
        assert_eq!(FormField::from_curl("q@-"), None);
        // A header is `Name: value`; anything else is not a fetch's.
        assert!(FileOp::parse(&tok("curl -H @headers.txt https://example.org/x -o x")).is_none());
        assert!(FileOp::parse(&tok("curl -H 'Accept:' https://example.org/x -o x")).is_none());
        // wget's `-H` spans hosts; it is not a header.
        assert!(FileOp::parse(&tok("wget -H https://example.org/x -O x")).is_none());
    }

    /// A form is sent as curl 8.5.0 sends `--data-urlencode` fields, measured
    /// byte for byte: ASCII letters and digits and `-._~` as they are, a space
    /// as `+`, every other byte `%XX`, a name as written, and the fields joined
    /// by `&`.
    #[test]
    fn a_form_is_sent_as_curl_sends_it() {
        let every = " !\"#$%&()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_`\
                     abcdefghijklmnopqrstuvwxyz{|}~\t\r\u{e9}\u{20ac}\u{1f600}";
        assert_eq!(
            form_encode(every.as_bytes()),
            "+%21%22%23%24%25%26%28%29%2A%2B%2C-.%2F0123456789%3A%3B%3C%3D%3E%3F%40\
             ABCDEFGHIJKLMNOPQRSTUVWXYZ%5B%5C%5D%5E_%60abcdefghijklmnopqrstuvwxyz%7B%7C%7D~\
             %09%0D%C3%A9%E2%82%AC%F0%9F%98%80"
        );

        let dir = crate::scratch::dir().join("form-test");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("q.sparql"), "\n \tPREFIX a: <http://x/#> SELECT ?s\r\nWHERE { ?s ?p ?o }\n\n").unwrap();
        let body = |args: &[&str]| -> String {
            let form: Vec<FormField> = args.iter().map(|a| FormField::from_curl(a).unwrap()).collect();
            String::from_utf8(form_body(&form, &dir).unwrap()).unwrap()
        };
        let file = "%0A+%09PREFIX+a%3A+%3Chttp%3A%2F%2Fx%2F%23%3E+SELECT+%3Fs%0D%0AWHERE+%7B+%3Fs+%3Fp+%3Fo+%7D%0A%0A";
        assert_eq!(
            body(&["q@q.sparql", "=x y", "a@b=c", "a=b@c", "bare", "@q.sparql"]),
            format!("q={file}&x+y&a@b=c&a=b%40c&bare&{file}")
        );

        // A file the step reads that nothing wrote fails the step, by name.
        let gone = [FormField::from_curl("query@gone.sparql").unwrap()];
        let err = format!("{:#}", form_body(&gone, &dir).unwrap_err());
        assert!(err.contains("gone.sparql"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn runs_file_ops() {
        let dir = crate::scratch::dir().join("recipe-test");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.txt"), "hello").unwrap();

        FileOp::parse(&tok("cp a.txt b.txt")).unwrap().run(&dir).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("b.txt")).unwrap(), "hello");

        FileOp::parse(&tok("mkdir -p sub/deep")).unwrap().run(&dir).unwrap();
        assert!(dir.join("sub/deep").is_dir());

        FileOp::parse(&tok("mv b.txt sub/c.txt")).unwrap().run(&dir).unwrap();
        assert!(!dir.join("b.txt").exists());
        assert_eq!(std::fs::read_to_string(dir.join("sub/c.txt")).unwrap(), "hello");

        FileOp::parse(&tok("touch marker")).unwrap().run(&dir).unwrap();
        assert!(dir.join("marker").exists());

        FileOp::parse(&tok("rm -rf sub")).unwrap().run(&dir).unwrap();
        assert!(!dir.join("sub").exists());
        // `rm -f` on a missing path is a no-op.
        FileOp::parse(&tok("rm -f gone.txt")).unwrap().run(&dir).unwrap();

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A source and destination that are one file — under two spellings, through
    /// a hard link or a symbolic link — are refused by `cp` and `mv` and left by
    /// `rsync`, and the file keeps its bytes.
    #[cfg(unix)]
    #[test]
    fn a_file_is_never_copied_onto_itself() {
        let dir = crate::scratch::dir().join("onto-itself");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.txt"), "hello\n").unwrap();
        std::fs::hard_link(dir.join("a.txt"), dir.join("hard.txt")).unwrap();
        std::os::unix::fs::symlink("a.txt", dir.join("soft.txt")).unwrap();
        let run = |line: &str| FileOp::parse(&tok(line)).unwrap().run(&dir);
        for (line, says) in [
            ("cp a.txt ./a.txt", "cp: 'a.txt' and './a.txt' are the same file"),
            ("cp -a a.txt hard.txt", "cp: 'a.txt' and 'hard.txt' are the same file"),
            ("cp a.txt soft.txt", "cp: 'a.txt' and 'soft.txt' are the same file"),
            ("mv a.txt hard.txt", "mv: 'a.txt' and 'hard.txt' are the same file"),
        ] {
            let err = run(line).expect_err(line);
            assert_eq!(format!("{err:#}"), says, "{line}");
            assert_eq!(std::fs::read_to_string(dir.join("a.txt")).unwrap(), "hello\n", "{line}");
        }
        assert!(matches!(FileOp::parse(&tok("rsync a.txt hard.txt")), Some(FileOp::Copy { rsync: true, .. })));
        for line in ["rsync a.txt ./a.txt", "rsync a.txt hard.txt", "rsync -R a.txt ."] {
            run(line).expect(line);
            assert_eq!(std::fs::read_to_string(dir.join("a.txt")).unwrap(), "hello\n", "{line}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Several files go into a directory. `cp` and `mv` touch none of them where there is
    /// none, and `rsync` makes it, as it does for a name that ends in `/`, but not in the
    /// place of a file.
    #[test]
    fn several_files_go_into_a_directory() {
        for (line, left) in [
            ("cp a.txt b.txt nowhere", Err("cp: target 'nowhere' is not a directory")),
            ("mv a.txt b.txt nowhere", Err("mv: target 'nowhere' is not a directory")),
            ("mv a.txt b.txt c.txt", Err("mv: target 'c.txt' is not a directory")),
            ("rsync a.txt b.txt c.txt", Err("rsync: target 'c.txt' is not a directory")),
            ("rsync a.txt b.txt nowhere", Ok(["nowhere/a.txt", "nowhere/b.txt"])),
            ("rsync -a a.txt nowhere/", Ok(["nowhere/a.txt", "a.txt"])),
            ("mv a.txt b.txt there", Ok(["there/a.txt", "there/b.txt"])),
        ] {
            let dir = crate::scratch::dir().join("several-files");
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("there")).unwrap();
            for name in ["a.txt", "b.txt", "c.txt"] {
                std::fs::write(dir.join(name), name).unwrap();
            }
            let ran = FileOp::parse(&tok(line)).unwrap().run(&dir);
            let holds = |file: &str| std::fs::read_to_string(dir.join(file)).unwrap_or_default();
            match left {
                Ok(files) => {
                    ran.unwrap();
                    for file in files {
                        assert_eq!(holds(file), file.rsplit('/').next().unwrap(), "{line}: {file}");
                    }
                }
                Err(why) => {
                    assert_eq!(ran.unwrap_err().to_string(), why, "{line}");
                    for name in ["a.txt", "b.txt", "c.txt"] {
                        assert_eq!(holds(name), name, "{line}: {name}");
                    }
                    assert!(!dir.join("nowhere").exists(), "{line}");
                }
            }
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn pipe_and_redirect_parsing() {
        assert!(has_pipe("robot convert -i x | jq ."));
        assert!(!has_pipe("a || b"));
        assert!(!has_pipe("echo hi"));

        let (argv, redir) = read("jq -r .id < in.json > out.txt");
        assert_eq!(argv, vec!["jq", "-r", ".id"]);
        assert_eq!(redir.stdin.as_deref(), Some("in.json"));
        assert_eq!(redir.stdout, Some(("out.txt".to_string(), false)));

        let (_, redir2) = read("echo x >> log");
        assert_eq!(redir2.stdout, Some(("log".to_string(), true)));

        // `>|` writes a file; it starts no pipeline.
        assert!(!has_pipe("echo hi >| out.txt"));
    }

    /// A program owlmake starts takes the redirections it applies as `sh`
    /// applies them. `2>&1` after `> FILE` sends standard error into that
    /// file; before it, standard error goes where standard output went first,
    /// which is no file, so that order, a descriptor other than the first
    /// three, and a descriptor redirected twice are the shell's.
    #[test]
    fn a_program_owlmake_starts_takes_only_the_redirections_it_applies() {
        let (_, redir) = read("robot report -i x.owl > out.txt 2>&1");
        assert_eq!(redir.stdout, Some(("out.txt".to_string(), false)));
        assert_eq!(redir.stderr, Some(ErrorOutput::Stdout));
        for line in [
            "robot report -i x.owl 2>&1 > out.txt",
            "robot report -i x.owl >&2",
            "robot report -i x.owl 3> out.txt",
            "robot report -i x.owl > a.txt > b.txt",
            "robot report -i x.owl < a.owl < b.owl",
        ] {
            let command = robot::SimpleCommand::read(line).expect(line);
            assert!(Redirects::of(&command.redirections).is_none(), "{line}");
        }
    }

    /// A file operation takes a command's redirections only where it does what
    /// they say: its standard output written to one file, by an operation
    /// whose output is what it prints. Anything else leaves the command to the
    /// shell, and so does an option of `cat`, whose words are otherwise files.
    #[test]
    fn a_file_operation_takes_only_the_redirections_it_does() {
        let op = |line: &str| {
            let command = robot::SimpleCommand::read(line).expect(line);
            FileOp::of_command(&command.words, &command.redirections)
        };
        assert!(matches!(op("echo hi >> log"), Some(FileOp::Print { dst: Some(d), append: true, .. }) if d == "log"));
        assert!(matches!(op("echo hi"), Some(FileOp::Print { dst: None, .. })));
        assert!(matches!(op("cat a b > c"), Some(FileOp::Concat { dst, append: false, .. }) if dst == "c"));
        assert!(matches!(op("sort -u a > b"), Some(FileOp::Sort { output, unique: true, .. }) if output == "b"));
        assert!(matches!(op("curl -sSL https://x/a.owl > a.owl"), Some(FileOp::Fetch { dst, .. }) if dst == "a.owl"));
        assert!(matches!(op("cp a b"), Some(FileOp::Copy { .. })));
        for line in [
            "echo hi > b.txt 2>/dev/null",
            "echo hi >&2",
            "echo hi < in.txt",
            "echo hi 2> b.txt",
            "cat a",
            "cat < a > b",
            "cat -n a > b",
            "cat a - > b",
            "cat -- a >> b",
            "sort a >> b",
            "sort -o a b > c",
            "sort < a > b",
            "curl -sSL https://x/a.owl >> a.owl",
            "cp a b > log",
            "rm -f a 2>/dev/null",
            "mkdir -p d 2>/dev/null",
            "touch a > /dev/null",
        ] {
            assert!(op(line).is_none(), "{line}: {:?}", op(line));
        }
    }

    #[test]
    fn rewrite_substitutes_robot_prefix() {
        let exe = Path::new("/opt/owlmake");
        let r = rewrite_tools("java -jar robot.jar merge -i a -o b", exe, "java -jar robot.jar");
        assert_eq!(r, "/opt/owlmake robot merge -i a -o b");
    }

    #[test]
    fn rewrite_bare_robot_only_at_command_position() {
        let exe = Path::new("/opt/owlmake");
        // The launcher word at the start is rewritten…
        let r = rewrite_tools("robot merge -i robot.owl -o out.owl", exe, "robot");
        assert_eq!(r, "/opt/owlmake robot merge -i robot.owl -o out.owl");
        // …but a filename containing the word is left intact.
        assert!(r.contains("robot.owl"));
    }

    #[test]
    fn rewrite_routes_bundled_text_utilities() {
        let exe = Path::new("/opt/owlmake");
        // `sed`/`grep`/`comm` at a command position become `<exe> <tool>`, in a
        // pipeline too — so recipe pipelines use the in-binary implementations.
        let r = rewrite_tools("grep foo a.txt | sed 's/x/y/' | comm -12 - b.txt", exe, "robot");
        assert_eq!(
            r,
            "/opt/owlmake grep foo a.txt | /opt/owlmake sed 's/x/y/' | /opt/owlmake comm -12 - b.txt"
        );
        // A filename that merely contains a tool word is left untouched.
        let r = rewrite_tools("cp sed.txt grep.bak", exe, "robot");
        assert_eq!(r, "cp sed.txt grep.bak");
    }

    /// A file called `robot` is the ontology command under any path, one called
    /// `owltools` is this binary's `owltools`, and one called
    /// `ontology-release-runner` its release runner: as a command word,
    /// whatever the launcher is. An assignment ahead of a command is no
    /// command word.
    #[test]
    fn a_command_owlmake_serves_by_name_is_this_binary_under_any_path() {
        let exe = Path::new("/opt/owlmake");
        for (line, launcher, expected) in [
            ("../../bin/robot merge -i a.owl -o b.owl", "robot", "/opt/owlmake robot merge -i a.owl -o b.owl"),
            ("../../bin/robot merge -i a.owl -o b.owl", "../../bin/robot", "/opt/owlmake robot merge -i a.owl -o b.owl"),
            ("cd x && /tools/robot convert -i robot.owl -o tmp/robot", "robot", "cd x && /opt/owlmake robot convert -i robot.owl -o tmp/robot"),
            ("X=1 ./robot --version | cat", "robot", "X=1 /opt/owlmake robot --version | cat"),
            ("ROBOT=../../bin/robot python3 x.py", "../../bin/robot", "ROBOT=../../bin/robot python3 x.py"),
            ("ROBOT=robot python3 x.py", "robot", "ROBOT=robot python3 x.py"),
            ("cp ../../bin/robot backup/robot", "robot", "cp ../../bin/robot backup/robot"),
            ("../../bin/owltools a.owl -o b.owl", "robot", "/opt/owlmake owltools a.owl -o b.owl"),
            ("OWLTOOLS_MEMORY=20G owltools a.owl -o b.owl", "robot", "OWLTOOLS_MEMORY=20G /opt/owlmake owltools a.owl -o b.owl"),
            ("OWLTOOLS=../../bin/owltools sh x.sh", "robot", "OWLTOOLS=../../bin/owltools sh x.sh"),
            (
                "mkdir -p oort && /tools/ontology-release-runner a.owl --outdir oort",
                "robot",
                "mkdir -p oort && /opt/owlmake ontology-release-runner a.owl --outdir oort",
            ),
        ] {
            assert_eq!(rewrite_tools(line, exe, launcher), expected, "{line}");
        }
    }

    /// Quoted text that names a tool is no command, whatever stands ahead of the name; the
    /// commands of a `$(…)`, of backquotes and of the line a shell is given are.
    #[test]
    fn quoted_text_that_names_a_tool_is_left_as_it_is() {
        let exe = Path::new("/om");
        let robot = "robot --catalog c.xml";
        for line in [
            r#"echo "say; robot x" | cat > o"#,
            r#"echo 'a | jq b' "(make c)" "d && sed e" | cat"#,
            r#"echo a\; robot x"#,
            r#"echo "a \"b; robot x\"" | cat"#,
            r#"printf '%s' "one; ../../bin/robot x; ../scripts/obo-grep.pl y" | cat"#,
            r#"awk '{ x = 1; sed = 2; print (sed + 1) }' f | cat"#,
            r#"echo "robot --catalog c.xml says no" | cat"#,
            r#"V="(robot x)" && echo "${V:-a; robot b}" | cat"#,
            r#"python3 -c 'x = 1; sed = 2' | cat"#,
            r#"cat a # don't; it's a word"#,
        ] {
            assert_eq!(rewrite_tools(line, exe, robot), line, "{line}");
        }
        for (line, expected) in [
            (
                r#"echo "q; sed $(echo 'r; sed s' | sed s/r/R/); sed t""#,
                r#"echo "q; sed $(echo 'r; sed s' | /om sed s/r/R/); sed t""#,
            ),
            (r#"echo "`echo 'q; sed r'; sed s f`""#, r#"echo "`echo 'q; sed r'; /om sed s f`""#),
            (r#"sh -c 'echo "a; sed b"; ../../bin/robot x'"#, r#"sh -c 'echo "a; sed b"; /om robot x'"#),
            (
                r#"xargs /bin/bash -ec "echo \"a; sed b\"; robot x""#,
                r#"xargs /bin/bash -ec "echo \"a; sed b\"; /om robot x""#,
            ),
            (r#"eval "cd x; robot y"; trap 'cd z; make z' EXIT"#, r#"eval "cd x; /om robot y"; trap 'cd z; /om make z' EXIT"#),
            (r#"X="a; b" ../../bin/robot x"#, r#"X="a; b" /om robot x"#),
            (
                r#"if robot --catalog c.xml x; then echo "robot --catalog c.xml"; fi"#,
                r#"if /om robot --catalog c.xml x; then echo "robot --catalog c.xml"; fi"#,
            ),
        ] {
            assert_eq!(rewrite_tools(line, exe, robot), expected, "{line}");
        }
        // A launcher that names its program by a path is one a script is handed.
        let launcher = "../../bin/robot --catalog c.xml";
        let line = format!("python3 x.py \"{launcher}\"; echo \"{launcher} says\"");
        let expected = format!("python3 x.py \"/om robot --catalog c.xml\"; echo \"{launcher} says\"");
        assert_eq!(rewrite_tools(&line, exe, launcher), expected);
        let said = r#"echo "x; ROBOT=../../bin/robot y" | cat"#;
        assert_eq!(served_in_text(said, Path::new("."), Path::new("/shims")).unwrap(), said);
    }

    /// A command is replaced wherever a shell runs one, whatever words stand ahead of it and
    /// with whatever quotes it is written.
    #[test]
    fn a_program_named_by_a_path_is_served_wherever_a_line_has_a_command() {
        for (line, expected) in [
            ("for i in a b; do ../bin/robot $i; done", "for i in a b; do OM $i; done"),
            ("if ../bin/robot a; then ../bin/robot b; else ../bin/robot c; fi", "if OM a; then OM b; else OM c; fi"),
            ("{ ../bin/robot a; } && ! ../bin/robot b", "{ OM a; } && ! OM b"),
            ("case a in a) ../bin/robot a;; esac", "case a in a) OM a;; esac"),
            (r#""../bin/robot" a; ../"bin"/robot b; "$D/robot" c"#, "OM a; OM b; OM c"),
            (r#"X=$(../bin/robot a) && echo "b `../bin/robot c`""#, r#"X=$(OM a) && echo "b `OM c`""#),
            (r#"echo "${A:-x; $(../bin/robot a)} ${B:-../bin/robot}""#, r#"echo "${A:-x; $(OM a)} ${B:-../bin/robot}""#),
            (r#"sh -c 'for i in a; do "../bin/robot" $i; done'"#, "sh -c 'for i in a; do OM $i; done'"),
            (r#"sh -c "true; \"../bin/robot\" a""#, r#"sh -c "true; OM a""#),
            (r#"sh -c 'true; ../bin'"/robot a""#, r#"sh -c 'true; OM'" a""#),
            ("eval ../bin/robot a; eval cp ../bin/robot b", "eval OM a; eval cp ../bin/robot b"),
            ("env -i A=b ../bin/robot a; timeout 5 ../bin/robot b", "env -i A=b OM a; timeout 5 OM b"),
            ("echo a | xargs -n 1 ../bin/robot b", "echo a | xargs -n 1 OM b"),
            (r"find . -exec ../bin/robot {} \; -print", r"find . -exec OM {} \; -print"),
            ("bash -o pipefail -c '../bin/robot a' ../bin/robot", "bash -o pipefail -c 'OM a' ../bin/robot"),
            ("cp ../bin/robot a; for r in ../bin/robot; do ls ../bin/robot; done # ../bin/robot", ""),
            (r#"echo ../bin/robot "a; ../bin/robot b" | cat; X="a; ../bin/robot b""#, ""),
        ] {
            let expected = if expected.is_empty() { line } else { expected };
            assert_eq!(replace_command_basename(line, "robot", "OM"), expected, "{line}");
        }
    }

    /// A program named by a path in text that something of the line may run is named by its
    /// shim. Text that is only written, searched or worked on is left as it is.
    #[test]
    fn a_program_named_by_a_path_in_text_that_may_run_names_its_shim() {
        let served = |line: &str| served_in_text(line, Path::new("."), Path::new("/shims")).unwrap();
        for (line, expected) in [
            (r#"R="a; ../bin/robot b" sh -c 'eval "$R"'"#, r#"R="a; /shims/robot b" sh -c 'eval "$(/shims/om-served $? $R) $R"'"#),
            (r#"R='$(../bin/robot b)'; sh -c "$R""#, r#"R='$(/shims/robot b)'; sh -c "$(/shims/om-served $? $R) $R""#),
            (r#"R="a; ../bin/robot b" ./x.sh"#, r#"R="a; /shims/robot b" ./x.sh"#),
            (r#"export R="a; ../bin/robot b"; ./x.sh"#, r#"export R="a; /shims/robot b"; ./x.sh"#),
            (r#"echo "a; ../bin/robot b" | sh"#, r#"echo "a; /shims/robot b" | sh"#),
            ("echo -n ../bin/robot b | tee c | bash -s d", "echo -n /shims/robot b | tee c | bash -s d"),
            (r"printf 'a\n../bin/robot b\n' | sh", r"printf 'a\n/shims/robot b\n' | sh"),
            (r#"{ echo a; (echo "../bin/robot b"); } | sh"#, r#"{ echo a; (echo "/shims/robot b"); } | sh"#),
            (r#"./x.sh "a; ../bin/robot b" ../bin/robot"#, r#"./x.sh "a; /shims/robot b" ../bin/robot"#),
            (r#"python3 -c "run(['../bin/robot', 'b'])""#, r#"python3 -c "run(['/shims/robot', 'b'])""#),
            (r#"awk 'BEGIN { system("../bin/robot b") }'"#, r#"awk 'BEGIN { system("/shims/robot b") }'"#),
            (r#"echo "a; ../bin/robot b" > c; sh c"#, ""),
            (r#"echo "a; ../bin/robot b"; echo d | sh"#, ""),
            (r#"R="a; ../bin/robot b"; echo "$R" | cat"#, ""),
            (r#"R="a; ../bin/robot b" sh -c 'echo "$R"'"#, ""),
            (r#"R="a; ../bin/robot b" sh -c "echo \"\$R\"""#, ""),
            (r#"awk '{ print "a; ../bin/robot b" }' c | grep "; ../bin/robot""#, ""),
            ("echo cp ../bin/robot b | sh", ""),
        ] {
            assert_eq!(served(line), if expected.is_empty() { line } else { expected }, "{line}");
        }
        let given = |run: bool| {
            let variables = vec![("R".to_string(), Some("a; ../bin/robot b".to_string()))];
            let shell = Default::default();
            exported(&Environment { variables, shell }, run, Path::new("."), Path::new("/shims"))[0].1.clone().unwrap()
        };
        assert_eq!([given(false), given(true)], ["a; ../bin/robot b", "a; /shims/robot b"]);
    }

    /// A command whose name a shell puts together is told as the shell does it, by a word
    /// put ahead of it that asks for no more than the command does. One that no value can
    /// make the name of a served program, and one the line starts nothing by, is left alone.
    #[test]
    fn a_command_named_as_the_line_runs_is_told_then() {
        for (line, expected) in [
            ("$B/$t a", "$(/s/om-served $? $B/$t) $B/$t a"),
            (r#""$r" a | $c"#, r#"$(/s/om-served $? "$r") "$r" a | $(/s/om-served $? $c) $c"#),
            (r#"sh -c '$1 a' x"#, r#"sh -c '$(/s/om-served $? $1) $1 a' x"#),
            (r#"sh -c "$r a""#, r#"sh -c "$(/s/om-served $? $r) $r a""#),
            (r#"sh -c "\$r a""#, r#"sh -c "\$(/s/om-served \$? \$r) \$r a""#),
            (r#"sh -c "sh -c \"\\\$r a\"""#, r#"sh -c "sh -c \"\\\$(/s/om-served \\\$? \\\$r) \\\$r a\"""#),
            (r#"eval "$B/\$t a""#, r#"eval "\$(/s/om-served \$? $B/\$t) $B/\$t a""#),
            (r#""$(dirname a/b)/$t" c"#, r#""$(/s/om-served-word $? "$(dirname a/b)/$t")" c"#),
            ("$(echo $c | $d) e", "$(/s/om-served-word $? $(echo $c | $(/s/om-served $? $d) $d)) e"),
            ("$c$((i=i+1)) a", "$(/s/om-served $? $c$((i=i+1))) $c$((i=i+1)) a"),
            (r"find . -exec {} a \;", r"find . -exec /s/om-by-path {} a \;"),
            (r"$B/tool a; $B/robot b; echo $c; cp $a {}; find . -exec cp {} b \;", ""),
            ("X=$c; for i in $c; do echo $i; done; case $c in $d) echo a;; esac", ""),
            ("cat <<END > a\n$c d\nEND", ""),
        ] {
            assert_eq!(told_as_it_runs(line, Path::new("/s")), if expected.is_empty() { line } else { expected }, "{line}");
        }
        assert_eq!(told_as_it_runs("$c a", Path::new("/my shims")), "$(om-served $? $c) $c a");
    }

    /// A path that a script is given as a word of its own is the shim's where a file that can
    /// be run is there, from the folder the line is in by then. Given to any other program it
    /// is a file.
    #[test]
    fn a_path_a_script_is_given_names_its_shim_where_a_program_is_there() {
        use std::os::unix::fs::PermissionsExt;
        let dir = crate::scratch::dir().join("robot_given");
        for (folder, mode) in [("bin", 0o755), ("reports", 0o644)] {
            std::fs::create_dir_all(dir.join(folder)).unwrap();
            let file = dir.join(folder).join("robot");
            std::fs::write(&file, "#!/bin/sh\n").unwrap();
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(mode)).unwrap();
        }
        for (line, expected) in [
            ("./x.sh bin/robot a", "./x.sh /s/given/robot a"),
            ("python3.11 x.py --robot=bin/robot", "python3.11 x.py --robot=/s/given/robot"),
            (r#"sh -c 'python3 x.py "bin/robot"' y"#, r#"sh -c 'python3 x.py "/s/given/robot"' y"#),
            ("uv run x.py bin/robot", "uv run x.py /s/given/robot"),
            ("sh bin/robot a; sh reports/robot", "sh /s/given/robot a; sh /s/given/robot"),
            ("(cd bin && ../x.sh ./robot); ./x.sh ./robot", "(cd bin && ../x.sh /s/given/robot); ./x.sh ./robot"),
            ("./x.sh reports/robot none/robot bin", ""),
            ("md5sum bin/robot; cp bin/robot a.sh; tar cf x.tar bin/robot; /usr/bin/stat bin/robot", ""),
        ] {
            let served = served_in_text(line, &dir, Path::new("/s")).unwrap();
            assert_eq!(served, if expected.is_empty() { line } else { expected }, "{line}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An assignment ahead of a command that names a program called `robot` or
    /// `owltools` by a path names the shim of that name; a bare name, a
    /// directory, an argument and a file of another name are left as they are.
    #[test]
    fn an_assignment_naming_a_served_program_by_a_path_names_its_shim() {
        let dir = crate::scratch::dir().join("robot_named");
        std::fs::create_dir_all(dir.join("reports/robot")).unwrap();
        let shims = Path::new("/shims");
        for (line, expected) in [
            ("ROBOT=../../bin/robot python3 x.py", "ROBOT=/shims/robot python3 x.py"),
            ("OWLTOOLS=../../bin/owltools sh x.sh", "OWLTOOLS=/shims/owltools sh x.sh"),
            ("A=1 ROBOT=./robot sh x.sh; R=/tools/robot sh y.sh", "A=1 ROBOT=/shims/robot sh x.sh; R=/shims/robot sh y.sh"),
            ("ROBOT=\"bin/robot\" sh x.sh", "ROBOT=\"/shims/robot\" sh x.sh"),
            ("ROBOT='bin/robot --catalog c.xml' sh x.sh", "ROBOT='/shims/robot --catalog c.xml' sh x.sh"),
            ("ROBOT=robot sh x.sh", "ROBOT=robot sh x.sh"),
            ("OUT=reports/robot sh x.sh", "OUT=reports/robot sh x.sh"),
            ("sh x.sh ROBOT=bin/robot", "sh x.sh ROBOT=bin/robot"),
            ("ROBOT=bin/robot.jar sh x.sh", "ROBOT=bin/robot.jar sh x.sh"),
        ] {
            assert_eq!(served_in_text(line, &dir, shims).unwrap(), expected, "{line}");
        }
        let unwritable = served_in_text("ROBOT=bin/robot sh x.sh", &dir, Path::new("/my shims"));
        assert!(format!("{:#}", unwritable.unwrap_err()).contains("cannot be written in a command line"));
        let given = |value: &str| {
            let variables = vec![("ROBOT".to_string(), Some(value.to_string()))];
            let shell = Default::default();
            exported(&Environment { variables, shell }, false, &dir, shims)[0].1.clone().unwrap()
        };
        assert_eq!(given("../../bin/robot"), "/shims/robot");
        assert_eq!(given("../../bin/owltools"), "/shims/owltools");
        assert_eq!(given("bin/ontology-release-runner"), "/shims/ontology-release-runner");
        assert_eq!(given("bin/robot --catalog catalog-v001.xml"), "/shims/robot --catalog catalog-v001.xml");
        assert_eq!(given("robot --catalog catalog-v001.xml"), "robot --catalog catalog-v001.xml");
        assert_eq!(given("reports/robot"), "reports/robot");
        assert_eq!(given("-Xmx6G"), "-Xmx6G");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// make starts `echo`, `printf` and `pwd` itself where the line needs no shell. The
    /// fixture `command-make-starts-itself` holds what they print to make's.
    #[test]
    fn a_line_with_nothing_for_a_shell_is_a_program_make_starts() {
        for line in ["echo 'a\\tb'", " echo -e a\\tb ", "pwd", "printf '%s;$x' a=b", "echo '\"' \\; \\$x", "echo 'a\nb'"] {
            assert!(is_a_program_make_starts(line), "{line}");
        }
        for line in ["echo \"a\"", "echo a; pwd", "X=1 echo a", "cat f", "echo ~", "echo 'a", "echo $x", "echo a\nb", "/bin/echo a"] {
            assert!(!is_a_program_make_starts(line), "{line}");
        }
    }

    #[test]
    fn shim_dir_has_bundled_tools() {
        let _dirs = super::super::RunDirs::within();
        let cmd = step_shell("true", Path::new("."), &owlmake_exe(), "robot", &Environment::default()).unwrap().cmd;
        let path = cmd
            .get_envs()
            .find(|(k, _)| *k == std::ffi::OsStr::new("PATH"))
            .and_then(|(_, v)| v)
            .expect("PATH set")
            .to_string_lossy()
            .into_owned();
        let first = Path::new(path.split(':').next().unwrap());
        for tool in PROGRAMS.iter().map(|(name, _)| *name).chain(["java", "perl", "amm"]) {
            assert!(first.join(tool).is_file(), "shim dir missing {tool}");
        }
    }
}

#[cfg(test)]
mod robot_prefix_tests {
    /// A recipe's launcher usually carries options (`robot --catalog
    /// catalog-v001.xml`). Substituting the whole prefix with the owlmake binary
    /// must not drop them: without the catalog, `owl:imports` resolution goes to
    /// the network instead of the catalog's local files.
    #[test]
    fn robot_prefix_options_survive_substitution() {
        let exe = std::path::Path::new("/opt/om");
        let got = super::rewrite_tools(
            "robot --catalog catalog-v001.xml merge -i x.obo -o y.owl",
            exe,
            "robot --catalog catalog-v001.xml",
        );
        assert_eq!(got, "/opt/om robot --catalog catalog-v001.xml merge -i x.obo -o y.owl");
    }

    /// A command whose text is not ASCII is rewritten around that text and keeps
    /// it as written: UBERON's check echoes `changes — please normalise`, and the
    /// second byte of `à` is the byte a no-break space is.
    #[test]
    fn a_command_that_is_not_ascii_keeps_its_text() {
        let exe = std::path::Path::new("/opt/om");
        let got = super::rewrite_tools(
            "robot convert -i à.owl && echo \"changes — please normalise\" | jq .",
            exe,
            "robot",
        );
        assert_eq!(
            got,
            "/opt/om robot convert -i à.owl && echo \"changes — please normalise\" | /opt/om jq ."
        );
    }

    /// A JVM launcher has no option tail to keep (`-jar` is single-dash).
    #[test]
    fn jvm_launcher_has_no_option_tail() {
        let exe = std::path::Path::new("/opt/om");
        let got = super::rewrite_tools(
            "java -jar robot.jar merge -i x.obo",
            exe,
            "java -jar robot.jar",
        );
        assert_eq!(got, "/opt/om robot merge -i x.obo");
    }
}

#[cfg(test)]
mod command_basename_tests {
    use super::*;

    /// A script called by path is rewritten at command position only, and in
    /// every command of a pipeline.
    #[test]
    fn a_script_is_rewritten_wherever_it_commands() {
        let line = "../scripts/obo-grep.pl -r Term x.obo | obo-grep.pl -c -r 'id: ../scripts/obo-grep.pl' - > out";
        assert_eq!(
            replace_command_basename(line, "obo-grep.pl", "OM obo-grep"),
            "OM obo-grep -r Term x.obo | OM obo-grep -c -r 'id: ../scripts/obo-grep.pl' - > out"
        );
        assert_eq!(
            replace_command_basename("X=1 ./obo-grep.pl -r a - && (@obo-grep.pl -c -r b -)", "obo-grep.pl", "OM"),
            "X=1 OM -r a - && (@OM -c -r b -)"
        );
    }
}

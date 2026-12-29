//! `odk-helper` — the helper commands a repository's recipes call by one name.
//!
//! | command | what a recipe does with it |
//! |---------|----------------------------|
//! | `download` | fetches a mirror, a component, a mapping set or a pattern, where the one the repository has is not current |
//! | `check-rdfxml` | gates each release product on its being RDF/XML |
//! | `apply-patches` | works the patches of a folder into the edit file |
//! | `check-robot-profile` | names the standard QC rules a repository's own profile leaves out |
//! | `context2csv` | makes the prefix table of a JSON-LD context |
//! | `info` | prints what the tools are |
//!
//! A command line it cannot read exits with 2, and so does one that names a
//! file which is not there; a command that fails exits with 1.
//!
//! ## `download`
//!
//! `odk-helper download --output tmp/x.owl --reference mirror/x.owl URL` writes
//! `tmp/x.owl` where there is something newer at URL than `mirror/x.owl` was
//! made from, and otherwise leaves no `tmp/x.owl`: the recipe makes the mirror
//! again if the file is there. What the last download was is kept beside the
//! output, in `tmp/x.owl.info`:
//!
//! ```text
//! sha256: 9dd2067550…
//! etag: "e1"
//! time: Fri, 25 Dec 2026 09:38:49 GMT
//! ```
//!
//! The server is given the tag and the time to compare, and a document it sends
//! all the same is compared by its checksum. With no reference file, what the
//! last download was counts for nothing.
//!
//! A URL that names no compressed file is asked for with `.gz` after it first,
//! and as it is where that fails. A download that fails leaves neither the
//! output nor a part of it.

use std::ffi::OsString;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use clap::{Args, Parser, Subcommand};

use crate::io::spool::{pour, Spool, Stopped, Store as _};

#[derive(Parser)]
#[command(name = "odk-helper", about = "Helper commands for a repository's recipes", args_override_self = true)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Work the patches of a folder into an ontology.
    ApplyPatches(ApplyPatches),
    /// Check that a file is valid RDF/XML.
    CheckRdfxml(CheckRdfxml),
    /// Name the standard QC rules a report profile leaves out.
    CheckRobotProfile(CheckRobotProfile),
    /// Convert a JSON-LD context file to CSV.
    #[command(name = "context2csv")]
    Context2csv {
        #[arg(value_name = "CONTEXT", value_parser = there)]
        context: PathBuf,
    },
    /// Download a file, where the one at hand is not current.
    Download(Download),
    /// Print what the tools a recipe calls are.
    Info {
        /// Name each tool.
        #[arg(long, overrides_with = "no_tools")]
        tools: bool,
        #[arg(long)]
        no_tools: bool,
    },
}

/// A path that has to be there for the command line to be one that can run.
fn there(path: &str) -> std::result::Result<PathBuf, String> {
    let path = PathBuf::from(path);
    if path.exists() { Ok(path) } else { Err("there is no such file".to_string()) }
}

fn a_folder(path: &str) -> std::result::Result<PathBuf, String> {
    let path = there(path)?;
    if path.is_dir() { Ok(path) } else { Err("it is a file, not a folder".to_string()) }
}

/// Entry point for the `odk-helper` command name.
pub fn main(args: &[String]) -> i32 {
    let words = std::iter::once("odk-helper").chain(args.iter().map(String::as_str));
    let command = match Cli::try_parse_from(words) {
        Ok(cli) => cli.command,
        Err(e) => {
            let _ = e.print();
            return e.exit_code();
        }
    };
    let ran = match command {
        Command::ApplyPatches(a) => a.run(),
        Command::CheckRdfxml(a) => a.run(),
        Command::CheckRobotProfile(a) => a.run(),
        Command::Context2csv { context } => std::fs::read_to_string(&context)
            .with_context(|| format!("reading {}", context.display()))
            .and_then(|text| super::context2csv::table(&text))
            .map(|table| print!("{table}")),
        Command::Download(a) => a.run(),
        Command::Info { no_tools, .. } => {
            let named: &[String] = if no_tools { &[] } else { &["--tools".to_string()] };
            super::config_check::odk_info_main(named);
            Ok(())
        }
    };
    match ran {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("odk-helper: {e:#}");
            1
        }
    }
}

// ───────────────────────────────── download ─────────────────────────────────

#[derive(Args)]
struct Download {
    url: String,
    /// The file to write. The default is named after the URL.
    #[arg(short, long, value_name = "PATH")]
    output: Option<PathBuf>,
    /// The file that was made from the last download. The default is the output.
    #[arg(short, long, value_name = "PATH")]
    reference: Option<PathBuf>,
    /// Where what the last download was is kept. The default is the output's
    /// name with `.info` after it.
    #[arg(short = 'i', long, value_name = "PATH")]
    cache_info: Option<PathBuf>,
    /// How often to ask again a server that is busy, failing or stalled.
    #[arg(long, value_name = "N", default_value_t = 4, allow_negative_numbers = true)]
    max_retry: i64,
    /// Ask for the URL with `.gz` after it first (the default).
    #[arg(long, overrides_with = "no_try_gzip")]
    try_gzip: bool,
    /// Ask for the URL as it is alone.
    #[arg(long)]
    no_try_gzip: bool,
}

/// What a downloaded file was, as the file beside it says.
#[derive(Default)]
struct Info {
    sha256: Option<String>,
    etag: Option<String>,
    time: Option<String>,
}

impl Info {
    /// What `path` says, and nothing where it is not there.
    fn read(path: &Path) -> Result<Info> {
        let mut info = Info::default();
        if !path.exists() {
            return Ok(info);
        }
        let text = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        for line in text.lines().filter(|line| !line.starts_with('#')) {
            let Some((key, value)) = line.trim().split_once(": ") else { continue };
            let value = Some(value.to_string());
            match key {
                "sha256" => info.sha256 = value,
                "etag" => info.etag = value,
                "time" => info.time = value,
                _ => {}
            }
        }
        if let Some(time) = &info.time {
            if crate::build::recipe::http_date_secs(time).is_none() {
                bail!("{}: `{time}` is not a time", path.display());
            }
        }
        Ok(info)
    }

    fn text(&self) -> String {
        [("sha256", &self.sha256), ("etag", &self.etag), ("time", &self.time)]
            .into_iter()
            .filter_map(|(key, value)| value.as_ref().map(|value| format!("{key}: {value}\n")))
            .collect()
    }
}

/// How the document a URL names is compressed.
#[derive(Clone, Copy, PartialEq)]
enum Compression {
    None,
    Gzip,
    /// Only a URL that names a bzip2 file is read as one, so no other address
    /// is left to ask where it is none.
    Bzip2,
}

/// Why a URL gave no document.
enum Failed {
    /// The next address may give it.
    Here(anyhow::Error),
    /// No other address is asked.
    Altogether(anyhow::Error),
}

impl Download {
    fn run(&self) -> Result<()> {
        let path = path_of(&self.url);
        let compression = match Path::new(path).extension().and_then(|e| e.to_str()) {
            Some("gz") => Compression::Gzip,
            Some("bz2") => Compression::Bzip2,
            _ => Compression::None,
        };
        let mut addresses = vec![(self.url.clone(), compression)];
        if compression == Compression::None && !self.no_try_gzip {
            addresses.insert(0, (format!("{}.gz", self.url), Compression::Gzip));
        }
        let output = match &self.output {
            Some(output) => output.clone(),
            None => match Path::new(path).file_name() {
                Some(name) => PathBuf::from(name),
                None => bail!("{} names no file: say what to write with --output", self.url),
            },
        };
        let reference = self.reference.as_ref().unwrap_or(&output);
        let kept = self.cache_info.clone().unwrap_or_else(|| with_after(&output, ".info"));

        let last = if reference.exists() { Info::read(&kept)? } else { Info::default() };
        if reference.exists() && !reference.components().eq(output.components()) && output.exists() {
            std::fs::remove_file(&output).with_context(|| format!("removing {}", output.display()))?;
        }
        let shown = output.display();
        let folder = output.parent().unwrap_or(Path::new("."));
        for (i, (url, compression)) in addresses.iter().enumerate() {
            match self.fetch(url, *compression, &last, folder) {
                Ok(None) => {
                    status!("{shown}: {url} has nothing newer");
                    return Ok(());
                }
                Ok(Some((mut document, info))) => {
                    write_whole(&output, &mut document)?;
                    std::fs::write(&kept, info.text()).with_context(|| format!("writing {}", kept.display()))?;
                    status!("fetched {url} → {shown} ({} bytes)", document.held());
                    return Ok(());
                }
                Err(Failed::Here(e)) if i + 1 < addresses.len() => status!("{shown}: {url}: {e:#}"),
                Err(Failed::Here(e) | Failed::Altogether(e)) => return Err(e.context(format!("cannot download {url}"))),
            }
        }
        Ok(())
    }

    /// The document at `url` and what it is, or `None` where it is what `last`
    /// says the last one was. It is held in `folder` meanwhile.
    fn fetch(
        &self,
        url: &str,
        compression: Compression,
        last: &Info,
        folder: &Path,
    ) -> std::result::Result<Option<(Spool, Info)>, Failed> {
        let retries = self.max_retry.max(0) as u32;
        let (etag, time) = (last.etag.as_deref(), last.time.as_deref());
        let mut sent = Spool::new(folder);
        let answer = crate::io::http_get_unless_current(url, etag, time, retries, &mut sent);
        let Some(answer) = answer.map_err(Failed::Here)? else { return Ok(None) };
        let mut document = Spool::new(folder);
        match compression {
            Compression::None => document = sent,
            Compression::Gzip => {
                gunzip(&mut std::io::BufReader::with_capacity(1 << 16, sent.read().map_err(unheld)?), &mut document)?
            }
            Compression::Bzip2 => {
                let file = std::io::BufReader::with_capacity(1 << 16, sent.read().map_err(unheld)?);
                let read = crate::util::bunzip2::bunzip2(file, &mut document);
                read.context("reading the bzip2 file it answers with").map_err(Failed::Altogether)?
            }
        }
        let hashed = document.read().map_err(unheld)?;
        let sha256 = Some(super::config_check::hash_reader(&mut { hashed }).map_err(Failed::Altogether)?);
        if sha256 == last.sha256 {
            return Ok(None);
        }
        let time = Some(jiff::Timestamp::now().strftime("%a, %d %b %Y %H:%M:%S GMT").to_string());
        Ok(Some((document, Info { sha256, etag: answer.etag, time })))
    }
}

/// The path of `url`, without its query and fragment.
fn path_of(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let rest = rest.split(['?', '#']).next().unwrap_or(rest);
    match url.contains("://") {
        true => rest.find('/').map_or("", |at| &rest[at..]),
        false => rest,
    }
}

/// `path` with `more` after its name.
fn with_after(path: &Path, more: &str) -> PathBuf {
    let mut name = OsString::from(path);
    name.push(more);
    PathBuf::from(name)
}

/// Write `document` to `path` whole, or leave what is there: it goes to a file
/// beside it that then takes its name.
fn write_whole(path: &Path, document: &mut Spool) -> Result<()> {
    let beside = with_after(path, ".tmp");
    let written = std::fs::File::create(&beside)
        .and_then(|mut to| document.copy_to(&mut to))
        .and_then(|()| std::fs::rename(&beside, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&beside);
    }
    written.with_context(|| format!("writing {}", path.display()))
}

/// The failure of a download that this machine cannot hold.
fn unheld(e: std::io::Error) -> Failed {
    Failed::Altogether(anyhow::Error::new(e).context("holding what it answers with"))
}

/// Put the document that `file` holds as a gzip file into `document`: that of each
/// member after the other, with zeros between and after them passed over, and nothing
/// where there are no bytes. A server that has no `.gz` may answer for one with a page
/// that says so, so bytes that are no gzip file leave the next address to be asked.
/// One that stops part-way is a download that failed.
fn gunzip(file: &mut impl std::io::BufRead, document: &mut Spool) -> std::result::Result<(), Failed> {
    use std::io::Read as _;
    loop {
        let mut opening = Vec::new();
        file.by_ref().take(2).read_to_end(&mut opening).map_err(unheld)?;
        match opening.as_slice() {
            [] => return Ok(()),
            [0x1f, 0x8b] => {}
            _ => return Err(Failed::Here(anyhow::anyhow!("what it answers with is not a gzip file"))),
        }
        let member = flate2::bufread::GzDecoder::new(opening.as_slice().chain(&mut *file));
        pour(member, 0, document).map_err(|stopped| match stopped {
            Stopped::Reading(e) => {
                let cut_short = e.kind() == std::io::ErrorKind::UnexpectedEof;
                let e = anyhow::Error::new(e).context("reading the gzip file it answers with");
                if cut_short { Failed::Altogether(e) } else { Failed::Here(e) }
            }
            Stopped::Writing(e) => unheld(e),
        })?;
        loop {
            let next = file.fill_buf().map_err(unheld)?;
            let zeros = next.iter().take_while(|b| **b == 0).count();
            let more = zeros > 0 && zeros == next.len();
            file.consume(zeros);
            if !more {
                break;
            }
        }
    }
}

// ─────────────────────────────── check-rdfxml ───────────────────────────────

/// Each check is one owlmake's own RDF/XML parser makes. The first is made
/// unless it is turned off, and asks that the file be RDF/XML with no relative
/// IRI left for its reader to resolve. The other two ask that it be a whole
/// document too, where the first passes one that stops between two elements.
#[derive(Args)]
struct CheckRdfxml {
    #[arg(value_name = "FILE", value_parser = there)]
    file: PathBuf,
    /// Check that the file is RDF/XML by itself (the default).
    #[arg(long, overrides_with = "no_lightrdf")]
    lightrdf: bool,
    #[arg(long)]
    no_lightrdf: bool,
    /// Check that the file is a whole RDF/XML document.
    #[arg(long, overrides_with = "no_rdflib")]
    rdflib: bool,
    #[arg(long)]
    no_rdflib: bool,
    /// Check that the file is a whole RDF/XML document.
    #[arg(long, overrides_with = "no_jena")]
    jena: bool,
    #[arg(long)]
    no_jena: bool,
}

impl CheckRdfxml {
    fn run(&self) -> Result<()> {
        let whole = self.rdflib || self.jena;
        if !self.no_lightrdf {
            super::check_rdfxml::check_absolute(&self.file)?;
        } else if whole {
            super::check_rdfxml::check(&self.file)?;
        }
        if whole {
            super::check_rdfxml::check_whole(&self.file)?;
        }
        Ok(())
    }
}

// ─────────────────────────── check-robot-profile ────────────────────────────

#[derive(Args)]
struct CheckRobotProfile {
    /// The profile to check.
    #[arg(short, long, value_name = "PATH", default_value = "profile.txt")]
    profile: PathBuf,
}

impl CheckRobotProfile {
    /// The rules are named in the order the standard profile has them. That one
    /// is left out is a repository's own choice, and fails nothing.
    fn run(&self) -> Result<()> {
        if !self.profile.exists() {
            bail!("the report profile {} is missing", self.profile.display());
        }
        let text = std::fs::read_to_string(&self.profile)
            .with_context(|| format!("reading {}", self.profile.display()))?;
        let has: std::collections::HashSet<&str> = text.lines().map(str::trim).collect();
        let missing: Vec<&str> =
            crate::report::PROFILE.lines().map(str::trim).filter(|rule| !has.contains(rule)).collect();
        if !missing.is_empty() {
            println!("Missing rules in current ROBOT profile:");
            println!("{}", missing.join("\n"));
        }
        Ok(())
    }
}

// ────────────────────────────── apply-patches ───────────────────────────────

#[derive(Args)]
struct ApplyPatches {
    /// The ontology to patch, which is written back in place.
    #[arg(value_parser = there)]
    ontology: PathBuf,
    /// The folder the patches are in: OBO files to merge (`.obo`) and template
    /// tables (`.tsv`). Each is removed once it is applied.
    #[arg(value_name = "PATCHES_DIRECTORY", value_parser = a_folder)]
    patches: PathBuf,
    /// The XML catalog imports are resolved by.
    #[arg(long, value_name = "PATH", value_parser = there)]
    catalog: Option<PathBuf>,
    /// The JSON-LD context CURIEs are read by.
    #[arg(long, value_name = "PATH", value_parser = there)]
    context: Option<PathBuf>,
    /// The format the ontology is written back in.
    #[arg(long, default_value = "obo")]
    format: String,
}

impl ApplyPatches {
    /// Apply each patch by a command of its own, in the order of their names, so
    /// that one that cannot be applied leaves the ontology as it was and is told
    /// from those that were: it stays in the folder, and the others go.
    fn run(&self) -> Result<()> {
        let entries = std::fs::read_dir(&self.patches).with_context(|| format!("reading {}", self.patches.display()))?;
        let mut patches: Vec<PathBuf> = Vec::new();
        for entry in entries {
            let path = entry?.path();
            let kind = path.extension().and_then(|e| e.to_str()).unwrap_or_default();
            if !path.is_dir() && matches!(kind, "obo" | "tsv" | "kgcl") {
                patches.push(path);
            }
        }
        patches.sort();
        let mut applied = 0;
        for patch in &patches {
            match crate::build::recipe::run_owlmake_args(&self.command(patch), Path::new("."), &Default::default()) {
                Ok(()) => {
                    std::fs::remove_file(patch).with_context(|| format!("removing {}", patch.display()))?;
                    applied += 1;
                }
                Err(e) => eprintln!("odk-helper: failed to apply {}: {e:#}", patch.display()),
            }
        }
        if applied > 0 {
            status!("applied {applied} of {} patches to {}", patches.len(), self.ontology.display());
        }
        Ok(())
    }

    fn command(&self, patch: &Path) -> Vec<String> {
        let path = |p: &Path| p.to_string_lossy().into_owned();
        let mut out: Vec<String> = Vec::new();
        let mut say = |words: &[&str]| out.extend(words.iter().map(|w| w.to_string()));
        if let Some(catalog) = &self.catalog {
            say(&["--catalog", &path(catalog)]);
        }
        if let Some(context) = &self.context {
            say(&["--add-prefixes", &path(context)]);
        }
        let (ontology, patch_path) = (path(&self.ontology), path(patch));
        let read = ["--input", &ontology, "--collapse-import-closure", "false"];
        match patch.extension().and_then(|e| e.to_str()) {
            Some("obo") => {
                say(&["merge"]);
                say(&read);
                say(&["--input", &patch_path]);
            }
            // One that states a change that cannot be made is not applied at all.
            Some("kgcl") => {
                say(&["kgcl:apply", "--input", &ontology, "--kgcl-file", &patch_path]);
                say(&["--fail-on-reject", "--no-partial-apply"]);
            }
            _ => {
                say(&["template"]);
                say(&read);
                say(&["--template", &patch_path, "--merge-before"]);
            }
        }
        say(&["convert", "--format", &self.format, "--output", &ontology]);
        if self.format == "obo" {
            say(&["--check", "false"]);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The members of a gzip file are read one after the other, with the zeros between and
    /// after them passed over, wherever one ends in what is read of the file at a time.
    #[test]
    fn a_gzip_file_of_several_members_is_read_whole() {
        let member = |text: &str| {
            let mut coded = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
            coded.write_all(text.as_bytes()).unwrap();
            coded.finish().unwrap()
        };
        let zeros = |n: usize| vec![0; n];
        let file = [member("one\n"), zeros(5), member(""), member("two\n"), zeros(9)].concat();
        let read = |file: &[u8], at_a_time: usize| {
            let mut document = Spool::new(Path::new("."));
            let outcome = gunzip(&mut std::io::BufReader::with_capacity(at_a_time, file), &mut document);
            let mut text = Vec::new();
            document.copy_to(&mut text).unwrap();
            outcome.map(|()| String::from_utf8(text).unwrap())
        };
        for at_a_time in 1..=file.len() + 1 {
            assert!(read(&file, at_a_time).is_ok_and(|text| text == "one\ntwo\n"), "{at_a_time} at a time");
            assert!(read(&[], at_a_time).is_ok_and(|text| text.is_empty()));
            assert!(matches!(read(b"x", at_a_time), Err(Failed::Here(_))));
            assert!(matches!(read(&file[..file.len() - 12], at_a_time), Err(Failed::Altogether(_))));
        }
    }
}

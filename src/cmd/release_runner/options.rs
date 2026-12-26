//! What a command line of `ontology-release-runner` asks for.

use std::collections::BTreeSet;
use std::path::PathBuf;

use anyhow::{bail, Result};

use crate::cmd::reason::ReasonerKind;

/// The names `--skip-format` knows, one for each file a variant is written as.
const FORMATS: [&str; 5] = ["owl", "owx", "obo", "json", "metadata"];

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Options {
    /// The ontology, a file or an IRI.
    pub input: String,
    /// `--outdir`.
    pub outdir: PathBuf,
    /// `--reasoner`, or `None` with `--no-reasoner`.
    pub reasoner: Option<ReasonerKind>,
    pub asserted: bool,
    pub relaxed: bool,
    pub simple: bool,
    /// Whether `--no-subsets` is left out.
    pub subsets: bool,
    pub allow_overwrite: bool,
    pub allow_equivalent_pairs: bool,
    /// `--ignore-selected-equivalent-pairs`: the ids of the classes whose
    /// equivalences are no finding.
    pub ignored_equivalents: BTreeSet<String>,
    /// `--force`: a finding stops nothing.
    pub force: bool,
    /// `--ignoreLock`.
    pub ignore_lock: bool,
    /// Whether `--skip-release-folder` is left out.
    pub release_folder: bool,
    /// `--skip-format`.
    pub skipped: BTreeSet<String>,
    /// `--prefix`: the id spaces whose classes are the ontology's own. They are
    /// compared with id spaces in lower case.
    pub prefixes: BTreeSet<String>,
    /// `--catalog-xml`.
    pub catalog: Option<PathBuf>,
}

/// A command line as it is read, before it is known to ask for a release.
pub(super) struct CommandLine {
    options: Options,
    inputs: Vec<String>,
    /// The options owlmake does not implement, as the line has them.
    pub unread: Vec<String>,
    /// The option that ends the line and is to be given a value.
    unfinished: Option<String>,
}

impl CommandLine {
    pub fn read(args: &[String]) -> CommandLine {
        let mut o = Options {
            input: String::new(),
            outdir: PathBuf::from("."),
            reasoner: Some(ReasonerKind::Hermit),
            asserted: false,
            relaxed: false,
            simple: false,
            subsets: true,
            allow_overwrite: false,
            allow_equivalent_pairs: false,
            ignored_equivalents: BTreeSet::new(),
            force: false,
            ignore_lock: false,
            release_folder: true,
            skipped: BTreeSet::new(),
            prefixes: BTreeSet::new(),
            catalog: None,
        };
        let (mut inputs, mut unread) = (Vec::new(), Vec::new());
        let mut unfinished = None;
        let mut args = args.iter().peekable();
        while let Some(arg) = args.next() {
            let value = match arg.as_str() {
                "--outdir" | "-outdir" | "--reasoner" | "-reasoner" | "--skip-format" | "--prefix"
                | "--catalog-xml" => match args.next() {
                    Some(value) => value.as_str(),
                    None => {
                        unfinished = Some(arg.clone());
                        break;
                    }
                },
                _ => "",
            };
            match arg.as_str() {
                "--outdir" | "-outdir" => o.outdir = PathBuf::from(value),
                "--reasoner" | "-reasoner" => match value {
                    "elk" => o.reasoner = Some(ReasonerKind::Elk),
                    "hermit" => o.reasoner = Some(ReasonerKind::Hermit),
                    _ => unread.push(format!("{arg} {value}")),
                },
                "--no-reasoner" => o.reasoner = None,
                "--asserted" => o.asserted = true,
                "--relaxed" => o.relaxed = true,
                "--simple" => o.simple = true,
                "--no-subsets" => o.subsets = false,
                "--allow-overwrite" => o.allow_overwrite = true,
                "--allow-equivalent-pairs" => o.allow_equivalent_pairs = true,
                "--force" => o.force = true,
                "--ignoreLock" => o.ignore_lock = true,
                "--skip-release-folder" => o.release_folder = false,
                "--skip-format" => {
                    o.skipped.insert(value.to_string());
                }
                "--prefix" => {
                    o.prefixes.insert(value.to_string());
                }
                "--catalog-xml" => o.catalog = Some(PathBuf::from(value)),
                // The list runs to the next option, or to a `//`.
                "--ignore-selected-equivalent-pairs" => {
                    while let Some(id) = args.next_if(|a| !a.starts_with('-') && *a != "//") {
                        o.ignored_equivalents.insert(id.clone());
                    }
                    args.next_if(|a| *a == "//");
                }
                other if other.starts_with('-') => unread.push(other.to_string()),
                file => inputs.push(file.to_string()),
            }
        }
        CommandLine { options: o, inputs, unread, unfinished }
    }
}

impl Options {
    pub fn parse(args: &[String]) -> Result<Options> {
        let CommandLine { mut options, inputs, unread, unfinished } = CommandLine::read(args);
        if !unread.is_empty() {
            bail!("owlmake does not implement `{}`", unread.join("`, `"));
        }
        if let Some(option) = unfinished {
            bail!("`{option}` is given no value");
        }
        match inputs.as_slice() {
            [one] => options.input = one.clone(),
            [] => bail!("no ontology is named"),
            [first, rest @ ..] => bail!(
                "owlmake releases one ontology at a time, and beside `{first}` the command names `{}`",
                rest.join("`, `")
            ),
        }
        for format in options.skipped.iter().filter(|f| !FORMATS.contains(&f.as_str())) {
            eprintln!(
                "ontology-release-runner: --skip-format {format} skips nothing: the formats are {}",
                FORMATS.join(", ")
            );
        }
        Ok(options)
    }

    /// Whether a file of `format` is written.
    pub fn writes(&self, format: &str) -> bool {
        !self.skipped.contains(format)
    }
}

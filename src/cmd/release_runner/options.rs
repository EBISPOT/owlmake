//! What a command line of `ontology-release-runner` asks for.

use std::collections::BTreeSet;
use std::path::PathBuf;

use anyhow::{bail, Context, Result};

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

impl Options {
    pub fn parse(args: &[String]) -> Result<Options> {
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
        let mut inputs: Vec<&str> = Vec::new();
        let mut i = 0;
        while i < args.len() {
            let arg = args[i].as_str();
            i += 1;
            let mut value = || {
                let v = args.get(i).with_context(|| format!("{arg} is given no value"))?;
                i += 1;
                Ok::<&String, anyhow::Error>(v)
            };
            match arg {
                "--outdir" | "-outdir" => o.outdir = PathBuf::from(value()?),
                "--reasoner" | "-reasoner" => {
                    o.reasoner = Some(match value()?.as_str() {
                        "elk" => ReasonerKind::Elk,
                        "hermit" => ReasonerKind::Hermit,
                        other => bail!("unknown reasoner `{other}`: the reasoners are `elk` and `hermit`"),
                    });
                }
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
                    let format = value()?;
                    if !FORMATS.contains(&format.as_str()) {
                        eprintln!(
                            "ontology-release-runner: --skip-format {format} skips nothing: the formats are {}",
                            FORMATS.join(", ")
                        );
                    }
                    o.skipped.insert(format.clone());
                }
                "--prefix" => {
                    o.prefixes.insert(value()?.clone());
                }
                "--catalog-xml" => o.catalog = Some(PathBuf::from(value()?)),
                "--ignore-selected-equivalent-pairs" => {
                    // The list runs to the next option.
                    while let Some(id) = args.get(i).filter(|a| !a.starts_with('-')) {
                        o.ignored_equivalents.insert(id.clone());
                        i += 1;
                    }
                }
                other if other.starts_with('-') => bail!("owlmake does not implement the option `{other}`"),
                file => inputs.push(file),
            }
        }
        match inputs.as_slice() {
            [one] => o.input = one.to_string(),
            [] => bail!("no ontology is named"),
            [first, rest @ ..] => bail!(
                "owlmake releases one ontology at a time, and beside `{first}` the command names `{}`",
                rest.join("`, `")
            ),
        }
        Ok(o)
    }

    /// Whether a file of `format` is written.
    pub fn writes(&self, format: &str) -> bool {
        !self.skipped.contains(format)
    }
}

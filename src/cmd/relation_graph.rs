//! `relation-graph --ontology-file FILE --property IRI --output-file FILE --mode rdf`: every
//! entailed link between two named classes by a property, one triple for each.
//!
//! A line `<C> <P> <D> .` says that every C is `P some D`: stated, inherited, by a property
//! below P, by a chain, or because P is reflexive. The links are those the classification of
//! the ontology and of what it imports gives ([`edges`]). OBA's `phenotype_mappings` merges
//! them into the ontology and reduces that.
//!
//! The lines are in sorted order, so one input gives one file.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, Context, Result};

use crate::ubergraph::{edges, iri_triples_to_ntriples};

pub fn main(args: &[String]) -> i32 {
    match Options::read(args).and_then(|options| run(&options)) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("relation-graph: {e:#}");
            1
        }
    }
}

struct Options {
    ontology: PathBuf,
    output: PathBuf,
    /// The properties whose links are written. None is every property.
    properties: HashSet<String>,
}

impl Options {
    fn read(args: &[String]) -> Result<Options> {
        let (mut ontology, mut output, mut properties) = (None, None, HashSet::new());
        let mut stray = None;
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            let (option, given) = match arg.split_once('=') {
                Some((option, value)) => (option, Some(value.to_string())),
                None => (arg.as_str(), None),
            };
            if !arg.starts_with('-') {
                stray.get_or_insert(arg);
                continue;
            }
            if !["--ontology-file", "--output-file", "--property", "--mode"].contains(&option) {
                bail!("unsupported option `{option}` (--ontology-file, --output-file, --property, --mode)");
            }
            let value = given.or_else(|| args.next().cloned()).ok_or_else(|| anyhow!("`{option}` needs a value"))?;
            match option {
                "--ontology-file" => ontology = Some(PathBuf::from(value)),
                "--output-file" => output = Some(PathBuf::from(value)),
                "--property" => {
                    properties.insert(value);
                }
                _ if value.eq_ignore_ascii_case("rdf") => {}
                _ => bail!("unsupported --mode `{value}` (rdf)"),
            }
        }
        if let Some(word) = stray {
            bail!("`{word}` belongs to no option");
        }
        Ok(Options {
            ontology: ontology.context("no --ontology-file is given")?,
            output: output.context("no --output-file is given")?,
            properties,
        })
    }
}

fn run(options: &Options) -> Result<()> {
    let model = edges::followed(super::take_or_load(None, Some(&options.ontology), &Default::default())?);
    let links = edges::links(&model, &edges::classify(&model, true), &options.properties);
    write(&options.output, &iri_triples_to_ntriples(&links))
}

fn write(path: &Path, text: &str) -> Result<()> {
    std::fs::write(path, text).with_context(|| format!("writing {}", path.display()))
}

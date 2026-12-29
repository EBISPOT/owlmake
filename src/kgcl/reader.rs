//! The changes a command line names: as they are (`-k`), in files of the language (`-K`) and
//! in YAML files (`-Y`), in that order.

use std::collections::HashMap;
use std::path::PathBuf;

use anyhow::{bail, Context, Result};
use clap::Args as ClapArgs;
use horned_owl::model::{AnnotationValue, Component};

use super::parse::Labels;
use super::{apply, ids, parse, yaml, Change, Prefixes};
use crate::cmd::reason::log_error;
use crate::model::Model;

#[derive(ClapArgs)]
pub struct Given {
    /// A change, in KGCL (repeatable).
    #[arg(short = 'k', long, value_name = "CHANGE")]
    pub kgcl: Vec<String>,
    /// A file of changes, in KGCL (repeatable).
    #[arg(short = 'K', long, value_name = "FILE")]
    pub kgcl_file: Vec<PathBuf>,
    /// A file of changes, as a YAML list (repeatable).
    #[arg(short = 'Y', long, value_name = "FILE")]
    pub kgcl_yaml: Vec<PathBuf>,
}

impl Given {
    /// The changes named, for `model`. What is no change is told of as an error of `command`.
    pub(crate) fn read(&self, model: &Model, prefixes: &Prefixes, command: &str) -> Result<Vec<Change>> {
        let mut labels = OfAnOntology { model, new: HashMap::new(), known: None, count: 0 };
        let (mut changes, mut errors) = (Vec::new(), Vec::new());
        let mut read = |text: &str| {
            let (read, wrong) = parse::parse(text, prefixes, &mut labels);
            changes.extend(read);
            errors.extend(wrong);
        };
        self.kgcl.iter().for_each(|change| read(change));
        for file in &self.kgcl_file {
            read(&std::fs::read_to_string(file).with_context(|| format!("reading {}", file.display()))?);
        }
        for file in &self.kgcl_yaml {
            let text = std::fs::read_to_string(file).with_context(|| format!("reading {}", file.display()))?;
            changes.extend(yaml::read(&text, prefixes).with_context(|| format!("reading {}", file.display()))?);
        }
        if !errors.is_empty() {
            errors.iter().for_each(|error| log_error(command, &format!("KGCL syntax error: {error}")));
            bail!("Invalid KGCL input, aborting");
        }
        Ok(changes)
    }
}

/// The labels the ontology gives its nodes, and those of the nodes that changes create, which
/// come first. `is_a` is `rdfs:subClassOf`, unless a node has it as its label. A label of
/// several nodes names none.
struct OfAnOntology<'a> {
    model: &'a Model,
    new: HashMap<String, String>,
    known: Option<HashMap<&'a str, Option<&'a str>>>,
    count: usize,
}

const SHORTHAND: &str = "http://www.geneontology.org/formats/oboInOwl#shorthand";

fn known(model: &Model) -> HashMap<&str, Option<&str>> {
    let nodes = apply::names(model);
    let mut known: HashMap<&str, Option<&str>> = HashMap::new();
    for ac in apply::own(model) {
        let Component::AnnotationAssertion(ax) = &ac.component else { continue };
        let property = ax.ann.ap.0.as_ref();
        if property != "http://www.w3.org/2000/01/rdf-schema#label" && property != SHORTHAND {
            continue;
        }
        let (horned_owl::model::AnnotationSubject::IRI(node), AnnotationValue::Literal(label)) = (&ax.subject, &ax.ann.av)
        else {
            continue;
        };
        if nodes.contains(node.as_ref() as &str) {
            let of = known.entry(label.literal()).or_insert(Some(node.as_ref()));
            if *of != Some(node.as_ref()) {
                *of = None;
            }
        }
    }
    known
}

impl Labels for OfAnOntology<'_> {
    fn resolve(&mut self, label: &str) -> Option<String> {
        if let Some(iri) = self.new.get(label) {
            return Some(iri.clone());
        }
        let known = self.known.get_or_insert_with(|| known(self.model));
        match known.get(label).copied().flatten() {
            None if label == "is_a" => Some(apply::SUBCLASS_OF.to_string()),
            iri => iri.map(str::to_string),
        }
    }

    fn add(&mut self, label: &str, iri: &str) {
        self.new.insert(label.to_string(), iri.to_string());
    }

    fn new_node(&mut self, label: &str) -> String {
        self.count += 1;
        // No node a change names is under a label's own number.
        let iri = format!("{}new/{}", ids::BASE, self.count);
        self.add(label, &iri);
        iri
    }
}

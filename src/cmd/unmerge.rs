//! `unmerge` — remove the axioms of a second ontology, and those of what it imports,
//! from the first, leaving only what the base ontology asserts on its own.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use anyhow::Context;
use clap::Args as ClapArgs;
use horned_owl::model::{AnnotatedComponent, MutableOntology, RcStr};
use horned_owl::ontology::set::SetOntology;

use crate::io;
use crate::model::{Model, ReadFrom};

#[derive(ClapArgs)]
pub struct Args {
    /// Input ontology files (repeatable). The FIRST is the base; every
    /// subsequent input has its axioms, and those of what it imports,
    /// subtracted from it. When a model is piped in, the piped model is the
    /// base and all `-i` inputs are subtracted.
    #[arg(short, long)]
    pub input: Vec<PathBuf>,
    /// The ontology whose axioms are subtracted from the input (owlmake alias;
    /// equivalent to giving a second `-i`).
    #[arg(long)]
    pub second_input: Option<PathBuf>,
    /// Subtract every ontology matching this glob pattern.
    #[arg(short = 'p', long = "inputs", value_name = "PATTERN")]
    pub inputs: Option<String>,
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    #[arg(short, long)]
    pub format: Option<String>,

    #[command(flatten)]
    pub common: crate::cmd::CommonArgs,
}

pub fn run(args: Args) -> anyhow::Result<()> {
    step(None, &args)?;
    Ok(())
}

/// What is subtracted: all that the documents given say, their strings stating their
/// datatype where it is `xsd:string` ([`crate::strings`]).
#[derive(Default)]
pub(crate) struct Subtrahends {
    stated: HashSet<AnnotatedComponent<RcStr>>,
    /// How many ontologies were named as they were read ([`crate::model::Opened`]).
    named: u32,
}

impl Subtrahends {
    /// Add an ontology, and `closure`, what it imports at any depth: an ontology is
    /// subtracted with all it imports.
    pub(crate) fn add(&mut self, ontology: Model, closure: Option<Model>) {
        self.named += ontology.opened.named;
        for mut document in std::iter::once(ontology).chain(closure) {
            crate::strings::state(&mut document);
            self.stated.extend(document.ont);
        }
    }
}

/// Subtract `to_remove` from `base`, returning the result and how many axioms went.
///
/// The ONE implementation of unmerge — `om unmerge` and a plan's unmerge step
/// both come through here, so the two cannot say different things.
///
/// Only axioms are subtracted. What the base says of itself — its IRI, its
/// ontology annotations and its imports — stays, whatever a subtrahend says of
/// itself. It matters whenever the two say the same, which is the shape of any
/// component EXTRACTED from the ontology it is later subtracted from: the result
/// keeps its own name and annotations rather than becoming anonymous.
///
/// Matching is on the WHOLE annotated component, not the bare component: in OWL
/// an axiom and the same axiom carrying different annotations are different
/// axioms, and only the one actually present in the subtrahend goes. When two are one
/// is for [`crate::identity`] to say.
pub(crate) fn subtract(mut base: Model, to_remove: &Subtrahends) -> (Model, usize) {
    use horned_owl::model::Component;
    crate::strings::state(&mut base);
    let named = to_remove.named;
    let to_remove: HashSet<_> = to_remove.stated.iter().map(crate::identity::compared).collect();
    let mut ont = SetOntology::new();
    let mut removed = 0usize;
    for ac in base.ont.iter() {
        let axiom = !matches!(
            ac.component,
            Component::OntologyID(_) | Component::DocIRI(_) | Component::OntologyAnnotation(_) | Component::Import(_)
        );
        if axiom && to_remove.contains(&crate::identity::compared(ac)) {
            removed += 1;
            continue;
        }
        ont.insert(ac.clone());
    }
    // `from_parts` REBUILDS the model, so document metadata is carried over
    // explicitly — `rdf_prefixes` above all, the verbatim xmlns block the RDF/XML
    // writer reproduces. Carrying it keeps the document's own prefix names: two
    // namespaces can generate the same name (`…/efo/` and `…/efo/#` both want
    // `efo`), and only the input's declaration says which holds it.
    let mut out = Model::of_axioms(ont, &base);
    out.carry_meta_from(&base);
    out.opened.others_are_named(named);
    (out, removed)
}

pub fn step(
    piped: Option<crate::model::Model>,
    args: &Args,
) -> anyhow::Result<Option<crate::model::Model>> {
    // Every `--input` is read, then every `-I/--input-iri`, then the files `--inputs`
    // names. The first is the base and the rest are subtracted; if a model is piped
    // in, that is the base and every one is subtracted. With nothing to subtract the
    // base is the result.
    let named = match &args.inputs {
        Some(pattern) => crate::cmd::merge::expand_glob(pattern, std::path::Path::new(""))?,
        None => Vec::new(),
    };
    let mut named = named.into_iter();
    let mut files = args.input.iter();
    let mut iris = args.common.input_iri.iter();
    let mut base = match piped {
        Some(piped) => crate::cmd::take_or_load_no_imports(Some(piped), None, &args.common)?,
        None => {
            let file = files.next();
            let input_iri = if file.is_none() { iris.next().cloned().into_iter().collect() } else { Vec::new() };
            let of_the_pattern = if file.is_none() && input_iri.is_empty() { named.next() } else { None };
            let common = crate::cmd::CommonArgs { input_iri, ..args.common.clone() };
            let file = file.or(of_the_pattern.as_ref());
            crate::cmd::take_or_load_no_imports(None, file.map(PathBuf::as_path), &common)?
        }
    };
    let mut subtrahends: Vec<PathBuf> = files.cloned().collect();
    let iris: Vec<&String> = iris.collect();
    args.common.apply(&mut base)?;

    if let Some(p) = &args.second_input {
        subtrahends.push(p.clone());
    }
    subtrahends.extend(named);

    // Read as every input is, with its imports closure: an import that resolves
    // nowhere fails the load.
    let mut to_remove = Subtrahends::default();
    let mut subtrahend = |mut second: Model, path: Option<&Path>, from: ReadFrom| -> anyhow::Result<()> {
        second.opened_from(from);
        let closure = crate::cmd::read_imports(&mut second, path, None, &args.common)?;
        to_remove.add(second, closure);
        Ok(())
    };
    for path in &subtrahends {
        subtrahend(io::load(path)?, Some(path), ReadFrom::File(path.clone()))?;
    }
    if !iris.is_empty() {
        let catalog = match args.common.catalog.as_deref() {
            Some(c) => crate::cmd::parse_catalog(c).with_context(|| format!("reading catalog {}", c.display()))?,
            None => Default::default(),
        };
        for iri in iris {
            let format = args.common.input_format.as_deref();
            let second = crate::cmd::load_iri_via_catalog(iri, format, &catalog)?;
            subtrahend(second, None, ReadFrom::Iri(iri.clone()))?;
        }
    }

    let (mut result, removed) = subtract(base, &to_remove);
    status!("unmerge: removed {removed} shared axiom(s)");

    crate::cmd::maybe_save(&mut result, args.output.as_deref(), args.format.as_deref())?;
    Ok(Some(result))
}

#[cfg(test)]
mod tests {
    use super::*;
    use horned_owl::model::{Build, Component, OntologyID};

    /// A subtrahend that shares the base's ontology IRI does not take it away.
    ///
    /// A component extracted from an ontology keeps that ontology's IRI, so
    /// subtracting one back out meets its own `OntologyID`. The result keeps its
    /// name: an anonymous ontology gives the RDF/XML writer no namespace to use
    /// as the default `xmlns`, which renames every element in the document.
    #[test]
    fn unmerge_keeps_the_base_ontology_iri_a_subtrahend_shares() {
        let b = Build::new_rc();
        let id = OntologyID {
            iri: Some(b.iri("http://www.ebi.ac.uk/efo")),
            viri: None,
        };
        let mut base_ont = SetOntology::new();
        base_ont.insert(AnnotatedComponent::from(Component::OntologyID(id.clone())));
        base_ont.insert(AnnotatedComponent::from(Component::DeclareClass(
            horned_owl::model::DeclareClass(b.class("http://example.org/Keep")),
        )));
        base_ont.insert(AnnotatedComponent::from(Component::DeclareClass(
            horned_owl::model::DeclareClass(b.class("http://example.org/Drop")),
        )));
        let base = Model::from_parts(base_ont, Default::default());

        // The subtrahend carries the SAME OntologyID, plus one shared axiom.
        let mut shared = SetOntology::new();
        shared.insert(AnnotatedComponent::from(Component::OntologyID(id)));
        shared.insert(AnnotatedComponent::from(Component::DeclareClass(
            horned_owl::model::DeclareClass(b.class("http://example.org/Drop")),
        )));
        let mut to_remove = Subtrahends::default();
        to_remove.add(Model::from_parts(shared, Default::default()), None);

        let (out, removed) = subtract(base, &to_remove);
        assert_eq!(removed, 1, "only the shared axiom is subtracted");
        let iri = out.ont.iter().find_map(|ac| match &ac.component {
            Component::OntologyID(i) => i.iri.clone(),
            _ => None,
        });
        assert_eq!(
            iri.map(|i| i.to_string()).as_deref(),
            Some("http://www.ebi.ac.uk/efo"),
            "the base keeps its own ontology IRI"
        );
        assert!(out.ont.iter().any(|ac| matches!(&ac.component,
            Component::DeclareClass(d) if d.0.0.to_string().ends_with("Keep"))));
        assert!(!out.ont.iter().any(|ac| matches!(&ac.component,
            Component::DeclareClass(d) if d.0.0.to_string().ends_with("Drop"))));
    }

    /// The document's verbatim xmlns block survives the subtraction.
    ///
    /// `from_parts` rebuilds the model and blanks `rdf_prefixes`, so the metadata
    /// is carried over. It decides the prefix NAMES: two namespaces can generate
    /// the same one — `http://www.ebi.ac.uk/efo/` and `.../efo/#` both want
    /// `efo` — and only the document's own declaration settles which holds it.
    #[test]
    fn unmerge_keeps_the_documents_own_prefix_block() {
        let b = Build::new_rc();
        let mut base_ont = SetOntology::new();
        base_ont.insert(AnnotatedComponent::from(Component::DeclareClass(
            horned_owl::model::DeclareClass(b.class("http://example.org/Keep")),
        )));
        let mut base = Model::from_parts(base_ont, Default::default());
        base.rdf_prefixes = vec![
            ("efo".to_string(), "http://www.ebi.ac.uk/efo/".to_string()),
            ("efo1".to_string(), "http://www.ebi.ac.uk/efo/#".to_string()),
        ];

        let (out, _) = subtract(base, &Subtrahends::default());
        assert_eq!(
            out.rdf_prefixes,
            vec![
                ("efo".to_string(), "http://www.ebi.ac.uk/efo/".to_string()),
                ("efo1".to_string(), "http://www.ebi.ac.uk/efo/#".to_string()),
            ],
            "the input's xmlns block is reproduced, not regenerated"
        );
    }
}

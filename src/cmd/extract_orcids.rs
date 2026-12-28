//! `extract-orcids` — what ORCIDIO says of the people an ontology names.
//!
//! An ontology that credits its contributors by ORCID names individuals it says
//! nothing about. ORCIDIO describes each as a named individual, with a label;
//! this writes an ontology of those descriptions, for the people the input names
//! and nobody else. It is the standard build's `orcidio` import module.
//!
//! A person is named by an annotation whose value is their IRI: one on the
//! ontology itself, on an entity, or on an axiom, in the input or in anything it
//! imports. With `--property`, only annotations of those properties count.

use std::collections::HashSet;
use std::path::PathBuf;

use anyhow::Result;
use clap::Args as ClapArgs;
use horned_owl::model::{
    Annotation, AnnotationSubject, AnnotationValue, Component as C, Individual, MutableOntology,
};

use crate::cmd::select;
use crate::model::{Model, Str};

/// Where ORCIDIO is published.
const ORCIDIO: &str = "https://w3id.org/orcidio/orcidio.owl";

#[derive(ClapArgs)]
pub struct Args {
    #[arg(short, long)]
    pub input: Option<PathBuf>,
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    #[arg(long)]
    pub format: Option<String>,
    /// The ontology file that describes the people (default: ORCIDIO, where it is published).
    #[arg(long = "orcid-file")]
    pub orcid_file: Option<PathBuf>,
    /// The IRI of the ontology that describes the people, where no `--orcid-file` is given.
    #[arg(long = "orcid-iri")]
    pub orcid_iri: Option<String>,
    /// Look only at annotations of this property (CURIE/IRI, repeatable). Default: of any.
    #[arg(long)]
    pub property: Vec<String>,
    #[command(flatten)]
    pub common: crate::cmd::CommonArgs,
}

pub fn run(args: Args) -> Result<()> {
    step(None, &args)?;
    Ok(())
}

pub fn step(piped: Option<Model>, args: &Args) -> Result<Option<Model>> {
    let mut model = crate::cmd::take_or_load(piped, args.input.as_deref(), &args.common)?;
    args.common.apply(&mut model)?;
    let mut properties = HashSet::new();
    for property in &args.property {
        properties.insert(crate::cmd::annotate::iri(&model, property, "property")?);
    }
    let named = named_in_annotations(&model, &properties);

    let mut people = match &args.orcid_file {
        Some(file) => crate::io::load(file)?,
        None => crate::io::load_iri(args.orcid_iri.as_deref().unwrap_or(ORCIDIO), None)?,
    };
    let imported = crate::cmd::read_imports(&mut people, args.orcid_file.as_deref(), None, &args.common)?;

    let mut out = descriptions(&named, &people, imported.as_ref());
    crate::cmd::maybe_save(&mut out, args.output.as_deref(), args.format.as_deref())?;
    Ok(Some(out))
}

/// Every IRI that is the value of an annotation of one of `properties`, or of any
/// where there are none.
fn named_in_annotations(model: &Model, properties: &HashSet<String>) -> HashSet<Str> {
    let mut named = HashSet::new();
    let mut note = |annotation: &Annotation<Str>| {
        if properties.is_empty() || properties.contains(&*annotation.ap.0) {
            if let AnnotationValue::IRI(iri) = &annotation.av {
                named.insert(iri.underlying());
            }
        }
    };
    for ac in model.ont.iter() {
        match &ac.component {
            C::OntologyAnnotation(a) => note(&a.0),
            C::AnnotationAssertion(a) => note(&a.ann),
            _ => {}
        }
        ac.ann.iter().for_each(&mut note);
    }
    named
}

/// A new ontology of what `people` says of the individuals among `named`: the
/// assertions about each, those of the ontologies it imports with them, and the
/// annotations it gives each itself.
fn descriptions(named: &HashSet<Str>, people: &Model, imported: Option<&Model>) -> Model {
    let known = select::signature_entities(people).individuals;
    let wanted = |iri: &str| named.contains(iri) && known.contains(iri);
    let is_wanted = |i: &Individual<Str>| matches!(i, Individual::Named(i) if wanted(&i.0));

    let mut out = Model::new();
    out.new_document_format();
    let imported = imported.into_iter().flat_map(|m| m.ont.iter()).map(|ac| (ac, false));
    for (ac, own) in people.ont.iter().map(|ac| (ac, true)).chain(imported) {
        let describes = match &ac.component {
            C::ClassAssertion(a) => is_wanted(&a.i),
            C::ObjectPropertyAssertion(a) => is_wanted(&a.from),
            C::NegativeObjectPropertyAssertion(a) => is_wanted(&a.from),
            C::DataPropertyAssertion(a) => is_wanted(&a.from),
            C::NegativeDataPropertyAssertion(a) => is_wanted(&a.from),
            C::SameIndividual(a) => a.0.iter().any(is_wanted),
            C::DifferentIndividuals(a) => a.0.iter().any(is_wanted),
            C::AnnotationAssertion(a) => matches!(&a.subject, AnnotationSubject::IRI(s) if own && wanted(s)),
            _ => false,
        };
        if describes {
            out.ont.insert(ac.clone());
        }
    }
    out
}

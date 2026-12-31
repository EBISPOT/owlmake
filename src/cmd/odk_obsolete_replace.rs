//! `odk:obsolete-replace` — obsolete an entity in favour of another.
//!
//! Every axiom of the ontology that has the obsolete entity in it has the replacement there
//! instead, its declaration too. The obsolete entity is declared again, and is said to be
//! deprecated and, under `term replaced by` (`IAO:0100001`), what replaces it. It loses its labels,
//! comments and definitions for a label of its own, `obsolete` and the label it had, and the replacement has that label as an exact synonym,
//! with the obsolete entity as its cross-reference. Any other annotation of the obsolete
//! entity stays with it.
//!
//! Both are entities the ontology or something it imports names, and of one kind. What the
//! imports state is left as it is.

use std::collections::BTreeSet;
use std::path::PathBuf;

use anyhow::{bail, Result};
use clap::Args as ClapArgs;
use horned_owl::model::{
    AnnotatedComponent, Annotation, AnnotationAssertion, AnnotationProperty, AnnotationSubject, AnnotationValue,
    Class, Component as C, DataProperty, Datatype, DeclareAnnotationProperty, DeclareClass, DeclareDataProperty,
    DeclareDatatype, DeclareNamedIndividual, DeclareObjectProperty, Literal, NamedIndividual, ObjectProperty,
};

use crate::changes::{self, Change};
use crate::cmd::CommonArgs;
use crate::emulation::Behaviour;
use crate::model::{Model, Str, OWL_DEPRECATED};
use crate::sig::{kind, typed_signature};

const RDFS_LABEL: &str = "http://www.w3.org/2000/01/rdf-schema#label";
const RDFS_COMMENT: &str = "http://www.w3.org/2000/01/rdf-schema#comment";
const DEFINITION: &str = "http://purl.obolibrary.org/obo/IAO_0000115";
const REPLACED_BY: &str = "http://purl.obolibrary.org/obo/IAO_0100001";
const EXACT_SYNONYM: &str = "http://www.geneontology.org/formats/oboInOwl#hasExactSynonym";
const DB_XREF: &str = "http://www.geneontology.org/formats/oboInOwl#hasDbXref";
const XSD_BOOLEAN: &str = "http://www.w3.org/2001/XMLSchema#boolean";

#[derive(ClapArgs)]
pub struct Args {
    #[arg(short, long)]
    pub input: Option<PathBuf>,
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    #[arg(long)]
    pub format: Option<String>,
    /// The entity to obsolete (CURIE/IRI).
    #[arg(long, value_name = "TERM")]
    pub obsolete: String,
    /// The entity to put in its place (CURIE/IRI).
    #[arg(long, value_name = "TERM")]
    pub replacement: String,
    #[command(flatten)]
    pub common: CommonArgs,
}

pub fn step(piped: Option<Model>, args: &Args) -> Result<Option<Model>> {
    let mut model = crate::cmd::take_or_load(piped, args.input.as_deref(), &args.common)?;
    args.common.apply(&mut model)?;
    let obsolete = crate::cmd::annotate::iri(&model, &args.obsolete, "obsolete")?;
    let replacement = crate::cmd::annotate::iri(&model, &args.replacement, "replacement")?;
    let kind = kind_of_both(&model, &obsolete, &replacement)?;
    let changes = replace(&model, kind, &obsolete, &replacement);
    changes::make(&mut model, changes);
    crate::cmd::maybe_save(&mut model, args.output.as_deref(), args.format.as_deref())?;
    Ok(Some(model))
}

/// What kind of entity both IRIs name in the ontology or its imports. An IRI may name several, so it is the
/// first kind, a class before a property, that both are of.
fn kind_of_both(model: &Model, obsolete: &str, replacement: &str) -> Result<u8> {
    let (mut of_obsolete, mut of_replacement) = (0, 0);
    for ac in model.ont.iter() {
        for (kind, iri) in typed_signature(&ac.component) {
            if iri == obsolete {
                of_obsolete |= kind;
            }
            if iri == replacement {
                of_replacement |= kind;
            }
        }
    }
    if of_obsolete == 0 {
        bail!("Entity not found: {obsolete}");
    }
    if of_replacement == 0 {
        bail!("Replacement entity not found: {replacement}");
    }
    match of_obsolete & of_replacement {
        0 => bail!("<{obsolete}> cannot be replaced by <{replacement}>, which is not an entity of its kind"),
        both => Ok(both & both.wrapping_neg()),
    }
}

/// The changes that obsolete one entity, `of` a kind, in favour of another.
fn replace(model: &Model, of: u8, obsolete: &str, replacement: &str) -> Vec<Change> {
    let build = &model.build;
    let lost = |ac: &AnnotatedComponent<Str>| {
        matches!(&ac.component, C::AnnotationAssertion(ax)
            if matches!(&ax.subject, AnnotationSubject::IRI(iri) if iri.as_ref() == obsolete)
                && [RDFS_LABEL, RDFS_COMMENT, DEFINITION].contains(&ax.ann.ap.0.as_ref()))
    };
    let own = || model.ont.iter().filter(|ac| !model.imported_components.contains(ac));
    let labels = crate::io::entities::labels_in_order(model, own());
    let label = labels.get(obsolete).and_then(|labels| labels.iter().find_map(|label| text_of(label)));
    // What is annotated with a property that is obsoleted is annotated with its replacement.
    let annotates = of == kind::ANNOTATION_PROPERTY && !Behaviour::ObsoletePropertyStaysInUse.is_reproduced();
    let mut changes = Vec::new();
    let mut rewritten = Vec::new();
    for ac in own() {
        if lost(ac) {
            changes.push(Change::Remove(ac.clone()));
        } else if annotates {
            if let Some(is) = changes::annotated_in_place_of(ac, obsolete, replacement, build) {
                changes.push(Change::Remove(ac.clone()));
                rewritten.push(Change::Become { was: ac.clone(), is });
            }
        } else if typed_signature(&ac.component).iter().any(|(kind, iri)| *kind == of && iri == obsolete) {
            changes.push(Change::Remove(ac.clone()));
            let is = changes::in_place_of(ac, of, obsolete, replacement, build);
            rewritten.push(Change::Become { was: ac.clone(), is });
        }
    }
    changes.extend(rewritten);

    let text = |text: &str| AnnotationValue::Literal(crate::strings::stated(build, text));
    let annotation = |property: &str, av: AnnotationValue<Str>| Annotation {
        ap: AnnotationProperty(build.iri(property)),
        av,
        ann: BTreeSet::new(),
    };
    let assertion = |subject: &str, property: &str, av: AnnotationValue<Str>, ann: BTreeSet<Annotation<Str>>| {
        let component = C::AnnotationAssertion(AnnotationAssertion {
            subject: AnnotationSubject::IRI(build.iri(subject)),
            ann: annotation(property, av),
        });
        Change::Add(AnnotatedComponent { component, ann })
    };
    changes.push(Change::Add(declaration(of, build.iri(obsolete)).into()));
    let yes = Literal::Datatype { literal: "true".to_string(), datatype_iri: build.iri(XSD_BOOLEAN) };
    changes.push(assertion(obsolete, OWL_DEPRECATED, AnnotationValue::Literal(yes), BTreeSet::new()));
    let named = label.map_or_else(|| last_part(obsolete).replace('_', ":"), str::to_string);
    changes.push(assertion(obsolete, RDFS_LABEL, text(&format!("obsolete {named}")), BTreeSet::new()));
    if let Some(label) = label {
        let from = annotation(DB_XREF, text(last_part(obsolete)));
        changes.push(assertion(replacement, EXACT_SYNONYM, text(label), [from].into()));
    }
    let by = match Behaviour::ReplacementIsNamedInAText.is_reproduced() {
        true => text(last_part(replacement)),
        false => AnnotationValue::IRI(build.iri(replacement)),
    };
    changes.push(assertion(obsolete, REPLACED_BY, by, BTreeSet::new()));
    changes
}

fn text_of(value: &AnnotationValue<Str>) -> Option<&str> {
    match value {
        AnnotationValue::Literal(literal) => Some(literal.literal()),
        _ => None,
    }
}

/// What an IRI ends with after its last `#`, or where it has none its last `/`.
fn last_part(iri: &str) -> &str {
    iri.rsplit_once('#').or_else(|| iri.rsplit_once('/')).map_or(iri, |(_, last)| last)
}

fn declaration(kind: u8, iri: horned_owl::model::IRI<Str>) -> C<Str> {
    match kind {
        kind::CLASS => DeclareClass(Class(iri)).into(),
        kind::OBJECT_PROPERTY => DeclareObjectProperty(ObjectProperty(iri)).into(),
        kind::DATA_PROPERTY => DeclareDataProperty(DataProperty(iri)).into(),
        kind::NAMED_INDIVIDUAL => DeclareNamedIndividual(NamedIndividual(iri)).into(),
        kind::DATATYPE => DeclareDatatype(Datatype(iri)).into(),
        _ => DeclareAnnotationProperty(AnnotationProperty(iri)).into(),
    }
}

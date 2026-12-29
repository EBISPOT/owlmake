//! Changes kept in an ontology until they are applied: each an annotation of the node it is
//! of, `kgcl:PendingChange`, whose value is the kind of change and whose own annotations say
//! the rest, and when.
//!
//! A new synonym, an obsoletion and a new edge can be kept so.

use std::collections::{BTreeSet, HashSet};

use horned_owl::model::{
    AnnotatedComponent, Annotation, AnnotationProperty, AnnotationSubject, AnnotationValue, Component, Literal, RcStr,
};

use super::{apply, write, Change, Prefixes, Text, What};
use crate::changes::Change as Edit;
use crate::model::Model;

type Axiom = AnnotatedComponent<RcStr>;

const KGCL: &str = "https://w3id.org/kgcl/";
const DATE: &str = "http://purl.org/dc/terms/date";
const XSD_DATE_TIME: &str = "http://www.w3.org/2001/XMLSchema#dateTime";

/// The edit that keeps `change` in `model`. One made at no time that is said is made `now`.
/// An error is why it cannot be kept.
pub(crate) fn keep(
    model: &Model,
    names: &HashSet<String>,
    change: &Change,
    now: &jiff::Zoned,
    prefixes: &Prefixes,
) -> Result<Edit, String> {
    let build = &model.build;
    let said = |property: &str, av| Annotation { ap: AnnotationProperty(build.iri(property)), av, ann: BTreeSet::new() };
    let iri = |name: &str, iri: &str| said(&format!("{KGCL}{name}"), AnnotationValue::IRI(build.iri(iri)));
    let (node, kind, mut annotations) = match &change.what {
        What::NewSynonym { node, qualifier } => {
            let value = change.new.value.clone().unwrap_or_default();
            let text = match change.new.lang.as_deref().unwrap_or_default() {
                "" => Literal::Simple { literal: value },
                lang => crate::model::literal_as_made(Literal::Language { literal: value, lang: lang.to_string() }),
            };
            let mut annotations = vec![said(&format!("{KGCL}new_value"), AnnotationValue::Literal(text))];
            annotations.extend(qualifier.as_ref().map(|qualifier| {
                said(&format!("{KGCL}qualifier"), AnnotationValue::Literal(crate::strings::stated(build, qualifier)))
            }));
            (node, "NewSynonym", annotations)
        }
        What::Obsolete { node, replacement: Some(replacement), .. } => {
            (node, "NodeObsoletion", vec![iri("has_direct_replacement", replacement)])
        }
        What::Obsolete { node, alternatives, .. } => {
            (node, "NodeObsoletion", alternatives.iter().map(|other| iri("has_nondirect_replacement", other)).collect())
        }
        What::NewEdge { subject, predicate, object } => {
            (subject, "EdgeCreation", vec![iri("predicate", predicate), iri("object", object)])
        }
        _ => {
            let told = write::line(change, prefixes).unwrap_or_else(|| format!("{:?}", change.what));
            return Err(format!(
                "`{told}` cannot be stored: a new synonym, an obsoletion and a new edge can, and nothing else"
            ));
        }
    };
    if !names.contains(node) {
        return Err(format!("Node <{node}> not found in signature"));
    }
    let date = change.date.as_ref().unwrap_or(now).timestamp().strftime("%Y-%m-%dT%H:%M:%SZ").to_string();
    let date = Literal::Datatype { literal: date, datatype_iri: build.iri(XSD_DATE_TIME) };
    annotations.push(said(DATE, AnnotationValue::Literal(date)));
    let kind = AnnotationValue::IRI(build.iri(format!("{KGCL}{kind}")));
    let pending = format!("{KGCL}PendingChange");
    Ok(Edit::Add(apply::assertion(model, node, &pending, kind, annotations.into_iter().collect())))
}

/// The changes kept in `model` that were made before `before`, in the order the ontology
/// holds them, each with the axiom that keeps it.
pub(crate) fn kept(model: &Model, before: &jiff::Zoned) -> Vec<(Change, Axiom)> {
    let order = model.natural_order();
    let mut assertions = 0;
    let mut found: Vec<(i32, Change, &Axiom)> = Vec::new();
    for ac in apply::own(model) {
        let Component::AnnotationAssertion(ax) = &ac.component else { continue };
        assertions += 1;
        if ax.ann.ap.0.strip_prefix(KGCL) != Some("PendingChange") || !made_before(ac, before) {
            continue;
        }
        if let Some(change) = read(ac) {
            found.push((crate::owlapi_hash::annotation_assertion_of_hash(ax, &ac.ann, order), change, ac));
        }
    }
    found.sort_by(|a, b| a.2.cmp(b.2));
    let hashes: Vec<i32> = found.iter().map(|(hash, _, _)| *hash).collect();
    let mut found: Vec<Option<(Change, Axiom)>> =
        found.into_iter().map(|(_, change, ac)| Some((change, ac.clone()))).collect();
    let order = crate::owlapi_hash::hashset_order_of(&hashes, assertions);
    order.into_iter().filter_map(|at| found[at].take()).collect()
}

fn made_before(ac: &Axiom, before: &jiff::Zoned) -> bool {
    ac.ann.iter().filter(|a| a.ap.0.as_ref() == DATE).any(|a| match &a.av {
        AnnotationValue::Literal(Literal::Datatype { literal, datatype_iri }) if datatype_iri.as_ref() == XSD_DATE_TIME => {
            super::yaml::moment(literal).is_some_and(|moment| moment < *before)
        }
        _ => false,
    })
}

/// The change an axiom keeps, where it says all of it.
fn read(ac: &Axiom) -> Option<Change> {
    let Component::AnnotationAssertion(ax) = &ac.component else { return None };
    let (AnnotationSubject::IRI(node), AnnotationValue::IRI(kind)) = (&ax.subject, &ax.ann.av) else { return None };
    let node = node.to_string();
    let said = |name: &'static str| ac.ann.iter().filter(move |a| a.ap.0.strip_prefix(KGCL) == Some(name)).map(|a| &a.av);
    let iris = |name: &'static str| -> Vec<String> {
        let iri = |av: &AnnotationValue<RcStr>| match av {
            AnnotationValue::IRI(iri) => Some(iri.to_string()),
            _ => None,
        };
        said(name).filter_map(iri).collect()
    };
    let text = |name: &'static str| {
        said(name).find_map(|av| match av {
            AnnotationValue::Literal(literal) => Some(literal),
            _ => None,
        })
    };
    Some(match kind.strip_prefix(KGCL)? {
        "NewSynonym" => {
            let value = text("new_value")?;
            let qualifier = text("qualifier").map(|qualifier| qualifier.literal().to_string());
            let lang = Some(apply::lang_of(value).to_string());
            let new = Text { value: Some(value.literal().to_string()), lang, datatype: None };
            Change { new, ..What::NewSynonym { node, qualifier }.into() }
        }
        "NodeObsoletion" => What::Obsolete {
            node,
            replacement: iris("has_direct_replacement").pop(),
            alternatives: iris("has_nondirect_replacement"),
        }
        .into(),
        "EdgeCreation" | "PlaceUnder" => What::NewEdge {
            subject: node,
            predicate: iris("predicate").pop().unwrap_or_else(|| apply::SUBCLASS_OF.to_string()),
            object: iris("object").pop()?,
        }
        .into(),
        _ => return None,
    })
}

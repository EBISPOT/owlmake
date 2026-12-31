//! How the OWL API 4.5.6 RDF/XML profile spells a text that one entity's frame
//! holds both as a plain literal and as an `xsd:string` one.
//!
//! A frame is translated into triples axiom by axiom, in the natural order of its
//! axioms: the entity's declaration, the axioms about it and its annotation
//! assertions. The two literals are equal, so both are written as the one that is
//! translated first: with its datatype where that is the `xsd:string` one, bare
//! where it is the plain one. An axiom's own annotations are part of its frame,
//! after what the axiom says.

use std::collections::{BTreeMap, HashMap, HashSet};

use horned_owl::model::{
    AnnotatedComponent, Annotation, AnnotationSubject, AnnotationValue, ClassExpression as CE, Component, Individual,
    Literal, MutableOntology, ObjectPropertyExpression as OPE, RcStr,
};

use crate::model::Model;
use crate::io::genid::cmp_annotated_axiom;

const XSD_STRING: &str = "http://www.w3.org/2001/XMLSchema#string";

type Axiom = AnnotatedComponent<RcStr>;

/// The text of a plain literal or of an `xsd:string` one, and whether it is the
/// second.
fn string(av: &AnnotationValue<RcStr>) -> Option<(&str, bool)> {
    match av {
        AnnotationValue::Literal(Literal::Simple { literal }) => Some((literal, false)),
        AnnotationValue::Literal(Literal::Datatype { literal, datatype_iri }) if &**datatype_iri == XSD_STRING => {
            Some((literal, true))
        }
        _ => None,
    }
}

/// The annotation values of an axiom in the order they are translated: what the
/// axiom says, then its annotations.
fn values(ac: &Axiom) -> Vec<&AnnotationValue<RcStr>> {
    fn nested<'a>(anns: impl IntoIterator<Item = &'a Annotation<RcStr>>, out: &mut Vec<&'a AnnotationValue<RcStr>>) {
        for a in anns {
            out.push(&a.av);
            nested(&a.ann, out);
        }
    }
    let mut out = Vec::new();
    if let Component::AnnotationAssertion(aa) = &ac.component {
        out.push(&aa.ann.av);
    }
    nested(&ac.ann, &mut out);
    out
}

/// The entities whose frames hold `c`, an axiom that is no annotation assertion.
pub(crate) fn framed_by(c: &Component<RcStr>) -> Vec<String> {
    let property = |ope: &OPE<RcStr>| match ope {
        OPE::ObjectProperty(p) | OPE::InverseObjectProperty(p) => p.0.to_string(),
    };
    let data = |ps: &[horned_owl::model::DataProperty<RcStr>]| ps.iter().map(|p| p.0.to_string()).collect();
    let classes = |ces: &[CE<RcStr>]| -> Vec<String> {
        ces.iter().filter_map(|ce| if let CE::Class(c) = ce { Some(c.0.to_string()) } else { None }).collect()
    };
    match c {
        Component::DeclareClass(d) => vec![d.0 .0.to_string()],
        Component::DeclareObjectProperty(d) => vec![d.0 .0.to_string()],
        Component::DeclareDataProperty(d) => vec![d.0 .0.to_string()],
        Component::DeclareAnnotationProperty(d) => vec![d.0 .0.to_string()],
        Component::DeclareNamedIndividual(d) => vec![d.0 .0.to_string()],
        Component::DeclareDatatype(d) => vec![d.0 .0.to_string()],
        Component::SubClassOf(a) => classes(std::slice::from_ref(&a.sub)),
        Component::EquivalentClasses(a) => classes(&a.0),
        Component::DisjointClasses(a) if a.0.len() < 3 => classes(&a.0),
        Component::DisjointUnion(a) => vec![a.0 .0.to_string()],
        Component::SubObjectPropertyOf(a) => match &a.sub {
            horned_owl::model::SubObjectPropertyExpression::ObjectPropertyExpression(sub) => vec![property(sub)],
            horned_owl::model::SubObjectPropertyExpression::ObjectPropertyChain(_) => vec![property(&a.sup)],
        },
        Component::EquivalentObjectProperties(a) => a.0.iter().map(property).collect(),
        Component::DisjointObjectProperties(a) if a.0.len() < 3 => a.0.iter().map(property).collect(),
        Component::InverseObjectProperties(a) => vec![property(&a.0), property(&a.1)],
        Component::EquivalentDataProperties(a) => data(&a.0),
        Component::DisjointDataProperties(a) if a.0.len() < 3 => data(&a.0),
        Component::SameIndividual(a) => a
            .0
            .iter()
            .filter_map(|i| if let Individual::Named(i) = i { Some(i.0.to_string()) } else { None })
            .collect(),
        Component::ObjectPropertyDomain(a) => vec![property(&a.ope)],
        Component::ObjectPropertyRange(a) => vec![property(&a.ope)],
        Component::FunctionalObjectProperty(a) => vec![property(&a.0)],
        Component::InverseFunctionalObjectProperty(a) => vec![property(&a.0)],
        Component::ReflexiveObjectProperty(a) => vec![property(&a.0)],
        Component::IrreflexiveObjectProperty(a) => vec![property(&a.0)],
        Component::SymmetricObjectProperty(a) => vec![property(&a.0)],
        Component::AsymmetricObjectProperty(a) => vec![property(&a.0)],
        Component::TransitiveObjectProperty(a) => vec![property(&a.0)],
        Component::SubAnnotationPropertyOf(a) => vec![a.sub.0.to_string()],
        Component::AnnotationPropertyDomain(a) => vec![a.ap.0.to_string()],
        Component::AnnotationPropertyRange(a) => vec![a.ap.0.to_string()],
        _ => vec![],
    }
}

/// Spell the literals of each frame of `model` as they are written, and give back
/// each axiom that changed with what it was.
pub(crate) fn respell(model: &mut Model) -> Vec<(Axiom, Axiom)> {
    // The frames that hold one text both ways.
    let mut seen: HashMap<(String, &str), (bool, bool)> = HashMap::new();
    let frames_of = |ac: &Axiom| match &ac.component {
        Component::AnnotationAssertion(aa) => match &aa.subject {
            AnnotationSubject::IRI(iri) => vec![iri.to_string()],
            AnnotationSubject::AnonymousIndividual(_) => vec![],
        },
        other => framed_by(other),
    };
    for ac in model.ont.iter() {
        for (text, typed) in values(ac).into_iter().filter_map(string) {
            for frame in frames_of(ac) {
                let held = seen.entry((frame, text)).or_default();
                if typed {
                    held.1 = true;
                } else {
                    held.0 = true;
                }
            }
        }
    }
    let twins: HashSet<String> =
        seen.into_iter().filter(|(_, held)| *held == (true, true)).map(|((frame, _), _)| frame).collect();
    if twins.is_empty() {
        return Vec::new();
    }

    let mut frames: BTreeMap<String, Vec<&Axiom>> = BTreeMap::new();
    for ac in model.ont.iter() {
        for frame in frames_of(ac).into_iter().filter(|f| twins.contains(f)) {
            frames.entry(frame).or_default().push(ac);
        }
    }
    let mut changed: Vec<(Axiom, Axiom)> = Vec::new();
    let mut done: HashSet<&Axiom> = HashSet::new();
    for mut held in frames.into_values() {
        held.sort_by(|a, b| cmp_annotated_axiom(a, b));
        let mut spelled: HashMap<&str, &AnnotationValue<RcStr>> = HashMap::new();
        for av in held.iter().flat_map(|ac| values(ac)) {
            if let Some((text, _)) = string(av) {
                spelled.entry(text).or_insert(av);
            }
        }
        for ac in held {
            let mut new = ac.clone();
            if let Component::AnnotationAssertion(aa) = &mut new.component {
                respell_value(&mut aa.ann.av, &spelled);
            }
            new.ann = new.ann.into_iter().map(|a| respell_annotation(a, &spelled)).collect();
            // One two frames hold is spelled as the first of them has it.
            if new != *ac && done.insert(ac) {
                changed.push((ac.clone(), new));
            }
        }
    }
    replace(model, changed.iter().map(|(old, new)| (old, new)));
    changed
}

/// Undo a [`respell`], whose result this is given.
pub(crate) fn restore(model: &mut Model, changed: &[(Axiom, Axiom)]) {
    replace(model, changed.iter().map(|(old, new)| (new, old)));
}

fn replace<'a>(model: &mut Model, with: impl Iterator<Item = (&'a Axiom, &'a Axiom)>) {
    for (old, new) in with {
        model.ont.remove(old);
        model.ont.insert(new.clone());
    }
}

fn respell_value(av: &mut AnnotationValue<RcStr>, spelled: &HashMap<&str, &AnnotationValue<RcStr>>) {
    if let Some(as_spelled) = string(av).and_then(|(text, _)| spelled.get(text)) {
        *av = (*as_spelled).clone();
    }
}

fn respell_annotation(
    mut a: Annotation<RcStr>,
    spelled: &HashMap<&str, &AnnotationValue<RcStr>>,
) -> Annotation<RcStr> {
    respell_value(&mut a.av, spelled);
    a.ann = a.ann.into_iter().map(|a| respell_annotation(a, spelled)).collect();
    a
}

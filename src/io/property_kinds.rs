//! What an axiom says of a property it uses as an annotation property, where the
//! property is declared as another kind.
//!
//! A property that an ontology and all it imports declare as one kind only, an
//! object or a data property, is of that kind wherever they use it as an
//! annotation property. The axiom that uses it so is the one of its own kind:
//! an annotation of an individual is an assertion about it, a domain or a range
//! is a class's or a datatype's, and a sub-property axiom between two such
//! properties is theirs. An axiom that cannot be one of that kind is left as it
//! is: a literal as the value of an object property, an IRI as that of a data
//! property, a property under one of another kind, a property that annotates an
//! axiom or the ontology.

use std::collections::{HashMap, HashSet};

use horned_owl::model::{
    self as m, AnnotatedComponent, Annotation, AnnotationSubject, AnnotationValue, Component, Individual,
    MutableOntology, RcStr,
};

use super::entities::Kind;
use crate::model::Model;

/// The kind of each property that is declared as one kind only and used as an
/// annotation property: an object or a data property.
pub(crate) type Declared = HashMap<String, Kind>;

/// The annotation properties the axiom `ac` names, those of its annotations
/// among them.
fn annotation_properties<'a>(ac: &'a AnnotatedComponent<RcStr>, each: &mut impl FnMut(&'a str)) {
    fn of<'a>(a: &'a Annotation<RcStr>, each: &mut impl FnMut(&'a str)) {
        each(a.ap.0.as_ref());
        a.ann.iter().for_each(|a| of(a, each));
    }
    match &ac.component {
        // An annotation of the ontology is no axiom.
        Component::OntologyAnnotation(_) => return,
        Component::AnnotationAssertion(x) => of(&x.ann, each),
        Component::AnnotationPropertyDomain(x) => each(x.ap.0.as_ref()),
        Component::AnnotationPropertyRange(x) => each(x.ap.0.as_ref()),
        Component::SubAnnotationPropertyOf(x) => {
            each(x.sub.0.as_ref());
            each(x.sup.0.as_ref());
        }
        Component::DeclareAnnotationProperty(x) => each(x.0 .0.as_ref()),
        _ => {}
    }
    ac.ann.iter().for_each(|a| of(a, each));
}

/// The annotation properties the axioms of `model` name.
pub(crate) fn used_as_annotation(model: &Model) -> HashSet<&str> {
    let mut used = HashSet::new();
    for ac in model.ont.iter() {
        annotation_properties(ac, &mut |iri| {
            used.insert(iri);
        });
    }
    used
}

/// Make each axiom of `model` that uses a property of `declared` as an
/// annotation property the one of the property's own kind, where there is one.
/// Whether any axiom uses one, made so or not.
pub(crate) fn correct(model: &mut Model, declared: &Declared) -> bool {
    if declared.is_empty() {
        return false;
    }
    let using: Vec<AnnotatedComponent<RcStr>> = model
        .ont
        .iter()
        .filter(|ac| {
            let mut uses = false;
            annotation_properties(ac, &mut |iri| uses |= declared.contains_key(iri));
            uses
        })
        .cloned()
        .collect();
    for ac in &using {
        if let Some(component) = of_its_kind(model, &ac.component, declared) {
            model.ont.remove(ac);
            model.ont.insert(AnnotatedComponent { component, ann: ac.ann.clone() });
        }
    }
    !using.is_empty()
}

/// The axiom that `component` is where its property is of the kind `declared`
/// has it as, if it can be one.
fn of_its_kind(model: &Model, component: &Component<RcStr>, declared: &Declared) -> Option<Component<RcStr>> {
    use Kind::{DataProperty as Data, ObjectProperty as Object};
    let b = &model.build;
    let kind = |ap: &m::AnnotationProperty<RcStr>| declared.get(ap.0.as_ref()).copied();
    let object = |ap: &m::AnnotationProperty<RcStr>| m::ObjectPropertyExpression::ObjectProperty(b.object_property(ap.0.as_ref()));
    let data = |ap: &m::AnnotationProperty<RcStr>| b.data_property(ap.0.as_ref());
    let class = |iri: &m::IRI<RcStr>| m::ClassExpression::Class(b.class(iri.as_ref()));
    let named = |iri: &m::IRI<RcStr>| Individual::Named(b.named_individual(iri.as_ref()));
    Some(match component {
        Component::AnnotationAssertion(x) => {
            let from = match &x.subject {
                AnnotationSubject::IRI(iri) => named(iri),
                AnnotationSubject::AnonymousIndividual(a) => Individual::Anonymous(a.clone()),
            };
            match (kind(&x.ann.ap)?, &x.ann.av) {
                (Object, AnnotationValue::IRI(iri)) => {
                    m::ObjectPropertyAssertion { ope: object(&x.ann.ap), from, to: named(iri) }.into()
                }
                (Object, AnnotationValue::AnonymousIndividual(a)) => {
                    m::ObjectPropertyAssertion { ope: object(&x.ann.ap), from, to: Individual::Anonymous(a.clone()) }.into()
                }
                (Data, AnnotationValue::Literal(to)) => {
                    m::DataPropertyAssertion { dp: data(&x.ann.ap), from, to: to.clone() }.into()
                }
                _ => return None,
            }
        }
        Component::AnnotationPropertyDomain(x) => match kind(&x.ap)? {
            Object => m::ObjectPropertyDomain { ope: object(&x.ap), ce: class(&x.iri) }.into(),
            _ => m::DataPropertyDomain { dp: data(&x.ap), ce: class(&x.iri) }.into(),
        },
        Component::AnnotationPropertyRange(x) => match kind(&x.ap)? {
            Object => m::ObjectPropertyRange { ope: object(&x.ap), ce: class(&x.iri) }.into(),
            _ => {
                let dr = m::DataRange::Datatype(b.datatype(x.iri.as_ref()));
                m::DataPropertyRange { dp: data(&x.ap), dr }.into()
            }
        },
        Component::SubAnnotationPropertyOf(x) => match (kind(&x.sub)?, kind(&x.sup)?) {
            (Object, Object) => {
                let sub = m::SubObjectPropertyExpression::ObjectPropertyExpression(object(&x.sub));
                m::SubObjectPropertyOf { sub, sup: object(&x.sup) }.into()
            }
            (Data, Data) => m::SubDataPropertyOf { sub: data(&x.sub), sup: data(&x.sup) }.into(),
            _ => return None,
        },
        _ => return None,
    })
}

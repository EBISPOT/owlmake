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
//!
//! A property that one RDF document types as several kinds is each of them, and
//! which of them a statement uses it as depends on the statement ([`Several`]).

use std::collections::{HashMap, HashSet};

use horned_owl::model::{
    self as m, AnnotatedComponent, Annotation, AnnotationSubject, AnnotationValue, Component, Individual,
    MutableOntology, RcStr,
};

use super::entities::Kind;
use super::imports::KindSet;
use super::rdfxml;
use crate::model::{Model, Onto};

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

/// The properties an RDF document types as more than one kind, or types as a data
/// property and gives an inverse, which makes it an object property too, and the kind of
/// property each `rdfs:domain` and `rdfs:range` statement of it is about.
///
/// A property that is an object and a data property is an object property to every
/// statement but one of a literal, of a datatype or that it is functional, which
/// is of both unless it is annotated. A literal is the value of an annotation where the property is an
/// annotation property as well as a data property.
#[derive(Default)]
pub(crate) struct Several {
    object_and_data: HashSet<String>,
    data_and_annotation: HashSet<String>,
    sides: HashMap<SideOf, Kind>,
}

/// A domain or a range (`true`) of a property: the property, and the class or the
/// datatype by its IRI, where it is a named one.
type SideOf = (String, bool, Option<String>);

const DATATYPE_PROPERTY: &str = "http://www.w3.org/2002/07/owl#DatatypeProperty";

impl Several {
    /// Those of `statements`, whose domains and ranges are read as `sides` says and
    /// which has the properties of `by_inverse` as object properties by an
    /// `owl:inverseOf`.
    pub(crate) fn of(
        statements: &rdfxml::Triples,
        sides: &[rdfxml::order::Side],
        by_inverse: &[rdfxml::order::Term],
    ) -> Several {
        const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
        let rdf_type = statements.term(RDF_TYPE);
        let types: Vec<_> = rdfxml::DECLARED
            .iter()
            .filter(|(_, kind)| matches!(kind, Kind::ObjectProperty | Kind::DataProperty | Kind::AnnotationProperty))
            .filter_map(|(name, kind)| Some((statements.term(name)?, *kind)))
            .collect();
        let mut typed: rustc_hash::FxHashMap<rdfxml::order::Term, KindSet> = Default::default();
        for (s, p, o) in statements.stated() {
            let rdfxml::Object::Node(o) = o else { continue };
            if Some(p) != rdf_type || statements.is_blank(s) {
                continue;
            }
            if let Some((_, kind)) = types.iter().find(|(t, _)| *t == o) {
                typed.entry(s).or_default().add(*kind);
            }
        }
        for t in by_inverse {
            typed.entry(*t).or_default().add(Kind::ObjectProperty);
        }
        let typed_both = |one: Kind, other: Kind| {
            let both = typed.iter().filter(move |(_, kinds)| kinds.has(one) && kinds.has(other));
            both.map(|(t, _)| statements.name(*t).to_string()).collect()
        };
        let sides = sides
            .iter()
            .filter(|side| !statements.is_blank(side.property))
            .map(|side| {
                let filler = (!statements.is_blank(side.object)).then(|| statements.name(side.object).to_string());
                ((statements.name(side.property).to_string(), side.range, filler), side.kind)
            })
            .collect();
        Several {
            object_and_data: typed_both(Kind::ObjectProperty, Kind::DataProperty),
            data_and_annotation: typed_both(Kind::DataProperty, Kind::AnnotationProperty),
            sides,
        }
    }

    /// Whether the translation is to be given `statement`. That a property is a data
    /// property is not told of one that is an object property too: the translation
    /// reads a property as one kind, and [`Several::restate`] says the rest.
    pub(crate) fn states(&self, statement: &oxigraph::model::Triple) -> bool {
        use oxigraph::model::{NamedOrBlankNode as Node, Term};
        self.object_and_data.is_empty()
            || !matches!((&statement.subject, &statement.object), (Node::NamedNode(s), Term::NamedNode(o))
                if o.as_str() == DATATYPE_PROPERTY && self.object_and_data.contains(s.as_str()))
    }

    /// Restate each axiom of `ont` that is of another kind than its statement
    /// uses the property as, keeping its annotations.
    pub(crate) fn restate(&self, b: &m::Build<RcStr>, ont: &mut Onto) {
        if self.object_and_data.is_empty() && self.data_and_annotation.is_empty() && self.sides.is_empty() {
            return;
        }
        // An annotated declaration is an axiom node's, which the translation has.
        let mut undeclared: HashSet<&str> = self.object_and_data.iter().map(String::as_str).collect();
        let mut functional = Vec::new();
        let mut restated = Vec::new();
        for ac in ont.iter() {
            if let Component::DeclareDataProperty(p) = &ac.component {
                undeclared.remove(p.0 .0.as_ref());
            } else if let Component::FunctionalObjectProperty(m::FunctionalObjectProperty(
                m::ObjectPropertyExpression::ObjectProperty(p),
            )) = &ac.component
            {
                if ac.ann.is_empty() && self.object_and_data.contains(p.0.as_ref()) {
                    functional.push(m::FunctionalDataProperty(b.data_property(p.0.as_ref())));
                }
            } else if let Some(component) = self.literal(b, &ac.component).or_else(|| self.side(b, &ac.component)) {
                restated.push((ac.clone(), AnnotatedComponent { component, ann: ac.ann.clone() }));
            }
        }
        for iri in undeclared {
            ont.insert(m::DeclareDataProperty(b.data_property(iri)));
        }
        for property in functional {
            ont.insert(property);
        }
        for (stated, ac) in restated {
            ont.remove(&stated);
            ont.insert(ac);
        }
    }

    /// What `component` is, if it states a literal of an individual or an entity
    /// and is of another kind than the statement.
    fn literal(&self, b: &m::Build<RcStr>, component: &Component<RcStr>) -> Option<Component<RcStr>> {
        match component {
            Component::DataPropertyAssertion(x) if self.data_and_annotation.contains(x.dp.0.as_ref()) => {
                let subject = match &x.from {
                    Individual::Named(i) => AnnotationSubject::IRI(i.0.clone()),
                    Individual::Anonymous(a) => AnnotationSubject::AnonymousIndividual(a.clone()),
                };
                let ap = b.annotation_property(x.dp.0.as_ref());
                let ann = Annotation { ap, av: AnnotationValue::Literal(x.to.clone()), ann: Default::default() };
                Some(m::AnnotationAssertion { subject, ann }.into())
            }
            Component::AnnotationAssertion(x)
                if self.object_and_data.contains(x.ann.ap.0.as_ref())
                    && !self.data_and_annotation.contains(x.ann.ap.0.as_ref()) =>
            {
                let AnnotationValue::Literal(to) = &x.ann.av else { return None };
                let from = match &x.subject {
                    AnnotationSubject::IRI(iri) => Individual::Named(b.named_individual(iri.as_ref())),
                    AnnotationSubject::AnonymousIndividual(a) => Individual::Anonymous(a.clone()),
                };
                let dp = b.data_property(x.ann.ap.0.as_ref());
                Some(m::DataPropertyAssertion { dp, from, to: to.clone() }.into())
            }
            _ => None,
        }
    }

    /// What `component` is, if it is a domain or a range of another kind than the
    /// statement.
    fn side(&self, b: &m::Build<RcStr>, component: &Component<RcStr>) -> Option<Component<RcStr>> {
        use m::{ClassExpression as Ce, DataRange, ObjectPropertyExpression as Ope};
        /// What the property is limited to.
        enum Filler {
            Class(Ce<RcStr>),
            Data(DataRange<RcStr>),
            Named(String),
        }
        let of_class = |ce: &Ce<RcStr>| match ce {
            Ce::Class(c) => Filler::Named(c.0.to_string()),
            ce => Filler::Class(ce.clone()),
        };
        let (property, read, range, filler) = match component {
            Component::ObjectPropertyDomain(m::ObjectPropertyDomain { ope: Ope::ObjectProperty(p), ce }) => {
                (&p.0, Kind::ObjectProperty, false, of_class(ce))
            }
            Component::ObjectPropertyRange(m::ObjectPropertyRange { ope: Ope::ObjectProperty(p), ce }) => {
                (&p.0, Kind::ObjectProperty, true, of_class(ce))
            }
            Component::DataPropertyDomain(ax) => (&ax.dp.0, Kind::DataProperty, false, of_class(&ax.ce)),
            Component::DataPropertyRange(ax) => {
                let filler = match &ax.dr {
                    DataRange::Datatype(d) => Filler::Named(d.0.to_string()),
                    dr => Filler::Data(dr.clone()),
                };
                (&ax.dp.0, Kind::DataProperty, true, filler)
            }
            Component::AnnotationPropertyDomain(ax) => {
                (&ax.ap.0, Kind::AnnotationProperty, false, Filler::Named(ax.iri.to_string()))
            }
            Component::AnnotationPropertyRange(ax) => {
                (&ax.ap.0, Kind::AnnotationProperty, true, Filler::Named(ax.iri.to_string()))
            }
            _ => return None,
        };
        let named = match &filler {
            Filler::Named(iri) => Some(iri.clone()),
            _ => None,
        };
        let kind = *self.sides.get(&(property.to_string(), range, named))?;
        if kind == read {
            return None;
        }
        let class = |filler: Filler| match filler {
            Filler::Class(ce) => Some(ce),
            Filler::Named(iri) => Some(Ce::Class(b.class(iri))),
            Filler::Data(_) => None,
        };
        let property = property.as_ref();
        Some(match (kind, range) {
            (Kind::ObjectProperty, false) => {
                m::ObjectPropertyDomain { ope: b.object_property(property).into(), ce: class(filler)? }.into()
            }
            (Kind::ObjectProperty, true) => {
                m::ObjectPropertyRange { ope: b.object_property(property).into(), ce: class(filler)? }.into()
            }
            (Kind::DataProperty, false) => {
                m::DataPropertyDomain { dp: b.data_property(property), ce: class(filler)? }.into()
            }
            (Kind::DataProperty, true) => {
                let dr = match filler {
                    Filler::Data(dr) => dr,
                    Filler::Named(iri) => DataRange::Datatype(b.datatype(iri)),
                    Filler::Class(_) => return None,
                };
                m::DataPropertyRange { dp: b.data_property(property), dr }.into()
            }
            (_, range) => {
                let Filler::Named(iri) = filler else { return None };
                let (ap, iri) = (b.annotation_property(property), b.iri(iri));
                match range {
                    false => m::AnnotationPropertyDomain { ap, iri }.into(),
                    true => m::AnnotationPropertyRange { ap, iri }.into(),
                }
            }
        })
    }
}

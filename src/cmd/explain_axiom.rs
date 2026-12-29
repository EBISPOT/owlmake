//! `explain --axiom`: the axiom read as a Manchester-syntax axiom whose names
//! are the names the ontology gives its entities, and what a reasoner is asked
//! to find out whether the ontology entails it.
//!
//! A name is looked up as the quoted-entity checker looks one up: among the
//! names of the ontology's entities of the kind wanted as written, then without
//! a single quote at either end, then without a double quote either; else as
//! the IRI the command line's context ([`crate::context`]) makes of it. An
//! entity goes by the short form of its IRI and by each `rdfs:label` it has.
//!
//! What is explained is an axiom that says of some class expression that it has no
//! member ([`counterexamples`]): one between two classes, one that a property is below
//! another or the inverse of another, what its domain or its range is, one of the kinds
//! a property may be, or that an individual is of a class. An axiom that two properties
//! are the same or disjoint, that a property is symmetric or asymmetric, or that a chain
//! of them is below one says that of none, and is refused.

use std::collections::HashMap;

use anyhow::bail;
use horned_owl::model::{
    AnnotationSubject, AnnotationValue, Build, ClassExpression as CE, Component, DataRange, Literal,
    ObjectPropertyExpression as OPE, RcStr, SubClassOf, SubObjectPropertyExpression as SOPE,
};

use crate::io::entities::Kind;
use crate::io::manchester_parse::{parse_axiom, Lookup};
use crate::model::Model;

const RDFS_LABEL: &str = "http://www.w3.org/2000/01/rdf-schema#label";
const OWL_THING: &str = "http://www.w3.org/2002/07/owl#Thing";
const OWL_NOTHING: &str = "http://www.w3.org/2002/07/owl#Nothing";
const RDFS_LITERAL: &str = "http://www.w3.org/2000/01/rdf-schema#Literal";

/// The axiom `text` states.
pub(crate) fn read(model: &Model, text: &str) -> anyhow::Result<Component<RcStr>> {
    let axiom = parse_axiom(&model.build, text, &Names::of(model)).map_err(|e| anyhow::anyhow!("--axiom: {e}"))?;
    if let Component::EquivalentClasses(horned_owl::model::EquivalentClasses(members))
    | Component::DisjointClasses(horned_owl::model::DisjointClasses(members)) = &axiom
    {
        let order = model.natural_order();
        if members.iter().skip(1).all(|m| order.ce(m, &members[0]).is_eq()) {
            bail!("--axiom: {text} names one class, and says nothing of two")
        }
    }
    if counterexamples(&axiom).is_none() {
        bail!("--axiom: no axiom of the kind {} is explained: {text}", kind(&axiom));
    }
    Ok(axiom)
}

/// The axiom that the class `sub` is below the class `sup`.
pub(crate) fn subsumption(b: &Build<RcStr>, sub: &str, sup: &str) -> Component<RcStr> {
    Component::SubClassOf(SubClassOf { sub: CE::Class(b.class(sub)), sup: CE::Class(b.class(sup)) })
}

/// The two classes of an axiom that one named class is below another.
pub(crate) fn named(axiom: &Component<RcStr>) -> Option<(&str, &str)> {
    match axiom {
        Component::SubClassOf(SubClassOf { sub: CE::Class(sub), sup: CE::Class(sup) }) => {
            Some((sub.0.as_ref(), sup.0.as_ref()))
        }
        _ => None,
    }
}

/// The class expression that has no member exactly where `axiom` holds, or `None` for
/// an axiom of a kind that has none.
///
/// What a property axiom says of anything, it says of the members of a class nothing
/// else is said of: `p` is below `q` where all that have `p` to a member of such a class
/// have `q` to one.
pub(crate) fn counterexamples(axiom: &Component<RcStr>) -> Option<CE<RcStr>> {
    let b = Build::new_rc();
    let is = |ce: &CE<RcStr>, iri: &str| matches!(ce, CE::Class(c) if c.0.as_ref() == iri);
    let not = |ce: &CE<RcStr>| CE::ObjectComplementOf(Box::new(ce.clone()));
    let both = |a: CE<RcStr>, b: CE<RcStr>| CE::ObjectIntersectionOf(vec![a, b]);
    let thing = || CE::Class(b.class(OWL_THING));
    let any_member = || CE::Class(b.class("urn:owlmake:explained#member"));
    let another_member = || CE::Class(b.class("urn:owlmake:explained#other"));
    let some = |ope: &OPE<RcStr>, ce: CE<RcStr>| CE::ObjectSomeValuesFrom { ope: ope.clone(), bce: Box::new(ce) };
    let inverse = |ope: &OPE<RcStr>| match ope {
        OPE::ObjectProperty(p) => OPE::InverseObjectProperty(p.clone()),
        OPE::InverseObjectProperty(p) => OPE::ObjectProperty(p.clone()),
    };
    let at_most_one = |ope: OPE<RcStr>| CE::ObjectMaxCardinality { n: 1, ope, bce: Box::new(thing()) };
    let literals = || DataRange::Datatype(b.datatype(RDFS_LITERAL));
    Some(match axiom {
        Component::SubClassOf(ax) if is(&ax.sup, OWL_NOTHING) => ax.sub.clone(),
        Component::SubClassOf(ax) => both(ax.sub.clone(), not(&ax.sup)),
        Component::EquivalentClasses(ax) => match (&ax.0[0], &ax.0[1]) {
            (a, b) if is(a, OWL_NOTHING) => b.clone(),
            (a, b) if is(b, OWL_NOTHING) => a.clone(),
            (a, b) if is(a, OWL_THING) => not(b),
            (a, b) if is(b, OWL_THING) => not(a),
            (a, b) => CE::ObjectUnionOf(vec![both(a.clone(), not(b)), both(not(a), b.clone())]),
        },
        Component::DisjointClasses(ax) => CE::ObjectIntersectionOf(ax.0.clone()),
        Component::ObjectPropertyDomain(ax) => both(some(&ax.ope, thing()), not(&ax.ce)),
        Component::ObjectPropertyRange(ax) => {
            let only = CE::ObjectAllValuesFrom { ope: ax.ope.clone(), bce: Box::new(ax.ce.clone()) };
            both(thing(), not(&only))
        }
        Component::SubObjectPropertyOf(ax) => {
            let SOPE::ObjectPropertyExpression(sub) = &ax.sub else { return None };
            both(some(sub, any_member()), not(&some(&ax.sup, any_member())))
        }
        Component::InverseObjectProperties(ax) => {
            let of = |p: &OPE<RcStr>, q: &OPE<RcStr>, member: CE<RcStr>| {
                both(some(p, member.clone()), not(&some(&inverse(q), member)))
            };
            CE::ObjectUnionOf(vec![of(&ax.0, &ax.1, any_member()), of(&ax.1, &ax.0, another_member())])
        }
        Component::TransitiveObjectProperty(ax) => {
            both(some(&ax.0, some(&ax.0, any_member())), not(&some(&ax.0, any_member())))
        }
        Component::FunctionalObjectProperty(ax) => both(thing(), not(&at_most_one(ax.0.clone()))),
        Component::InverseFunctionalObjectProperty(ax) => both(thing(), not(&at_most_one(inverse(&ax.0)))),
        Component::ReflexiveObjectProperty(ax) => not(&CE::ObjectHasSelf(ax.0.clone())),
        Component::IrreflexiveObjectProperty(ax) => both(thing(), not(&not(&CE::ObjectHasSelf(ax.0.clone())))),
        Component::DataPropertyDomain(ax) => {
            both(CE::DataSomeValuesFrom { dp: ax.dp.clone(), dr: literals() }, not(&ax.ce))
        }
        Component::DataPropertyRange(ax) => {
            both(thing(), not(&CE::DataAllValuesFrom { dp: ax.dp.clone(), dr: ax.dr.clone() }))
        }
        Component::SubDataPropertyOf(ax) => {
            let has = |dp: &horned_owl::model::DataProperty<RcStr>| CE::DataHasValue {
                dp: dp.clone(),
                l: Literal::Simple { literal: "x".to_string() },
            };
            both(has(&ax.sub), not(&has(&ax.sup)))
        }
        Component::FunctionalDataProperty(ax) => {
            both(thing(), not(&CE::DataMaxCardinality { n: 1, dp: ax.0.clone(), dr: literals() }))
        }
        Component::ClassAssertion(ax) => both(CE::ObjectOneOf(vec![ax.i.clone()]), not(&ax.ce)),
        _ => return None,
    })
}

/// The axiom in words, for the lines that say what is being explained.
pub(crate) fn described(axiom: &Component<RcStr>) -> String {
    match named(axiom) {
        Some((sub, sup)) => format!("{sub} ⊑ {sup}"),
        None => kind(axiom),
    }
}

/// What kind of axiom it is, as functional syntax calls it.
fn kind(axiom: &Component<RcStr>) -> String {
    let kind = format!("{:?}", horned_owl::model::Kinded::kind(axiom));
    kind.rsplit("::").next().unwrap_or(&kind).to_string()
}

/// The names of the ontology's entities, by kind, each with the IRI of the
/// entity it names. An entity goes by the short form of its IRI and by each
/// `rdfs:label` it has, and the entities are taken in the order a hash set of
/// them iterates in, so that of two with one name the later has it.
struct Names<'m> {
    model: &'m Model,
    by_kind: HashMap<Kind, HashMap<String, String>>,
}

impl<'m> Names<'m> {
    fn of(model: &'m Model) -> Names<'m> {
        let signature = crate::io::entities::signature(model);
        let cap = crate::cmd::explain_blackbox::presized_capacity(16, signature.len());
        let hash = |k: Kind, iri: &str| {
            use crate::sig::kind;
            let kind = match k {
                Kind::Class => kind::CLASS,
                Kind::ObjectProperty => kind::OBJECT_PROPERTY,
                Kind::DataProperty => kind::DATA_PROPERTY,
                Kind::NamedIndividual => kind::NAMED_INDIVIDUAL,
                Kind::AnnotationProperty => kind::ANNOTATION_PROPERTY,
                Kind::Datatype => kind::DATATYPE,
            };
            crate::owlapi_hash::entity_hash(kind, iri)
        };
        let bucket = |k: Kind, iri: &str| crate::cmd::explain_blackbox::bucket(hash(k, iri), cap);
        let mut order: Vec<(Kind, &str)> = signature.iter().map(|(k, iri)| (*k, iri.as_str())).collect();
        order.sort_by(|a, b| {
            bucket(a.0, a.1).cmp(&bucket(b.0, b.1)).then_with(|| crate::owlapi_hash::iri_cmp(a.1, b.1))
        });
        let mut labels: HashMap<&str, Vec<&str>> = HashMap::new();
        for ac in model.ont.iter() {
            if let Component::AnnotationAssertion(aa) = &ac.component {
                if let (AnnotationSubject::IRI(s), AnnotationValue::Literal(l)) = (&aa.subject, &aa.ann.av) {
                    if aa.ann.ap.0.as_ref() == RDFS_LABEL {
                        labels.entry(s.as_ref()).or_default().push(l.literal());
                    }
                }
            }
        }
        let mut by_kind: HashMap<Kind, HashMap<String, String>> = HashMap::new();
        for (kind, iri) in order {
            let names = by_kind.entry(kind).or_default();
            names.insert(crate::owlapi_hash::iri_short_form(iri), iri.to_string());
            for l in labels.get(iri).into_iter().flatten() {
                names.insert(l.to_string(), iri.to_string());
            }
        }
        Names { model, by_kind }
    }

    /// The IRI of the ontology's entity of `kind` that `name` names.
    fn known(&self, kind: Kind, name: &str) -> Option<String> {
        let names = self.by_kind.get(&kind)?;
        let unquoted = |name: &'_ str, quote: char| {
            let name = crate::java_number::trim(name);
            let name = name.strip_prefix(quote).unwrap_or(name);
            name.strip_suffix(quote).unwrap_or(name).to_string()
        };
        let single = unquoted(name, '\'');
        let double = unquoted(&single, '"');
        names.get(name).or_else(|| names.get(&single)).or_else(|| names.get(&double)).cloned()
    }

    /// The IRI of the entity of `kind` that `name` names, or that the context
    /// makes of it.
    fn entity(&self, kind: Kind, name: &str) -> Option<String> {
        self.known(kind, name).or_else(|| self.model.context.iri(name))
    }

    /// As [`Self::entity`], for a property that is none of `other`'s kind.
    fn property(&self, kind: Kind, other: Kind, name: &str) -> Option<String> {
        self.known(kind, name).or_else(|| {
            let iri = self.model.context.iri(name)?;
            let others = self.by_kind.get(&other);
            let is_other = others.is_some_and(|names| names.contains_key(name) || names.values().any(|v| *v == iri));
            (!is_other).then_some(iri)
        })
    }
}

impl Lookup for Names<'_> {
    /// An axiom begins with a class where the context makes an IRI of its first
    /// name, whatever else that IRI names.
    fn class(&self, name: &str, _create: bool) -> Option<String> {
        self.entity(Kind::Class, name)
    }
    fn object_property(&self, name: &str) -> Option<String> {
        self.property(Kind::ObjectProperty, Kind::DataProperty, name)
    }
    fn data_property(&self, name: &str) -> Option<String> {
        self.property(Kind::DataProperty, Kind::ObjectProperty, name)
    }
    fn datatype(&self, name: &str) -> Option<String> {
        self.entity(Kind::Datatype, name)
    }
    fn individual(&self, name: &str) -> Option<String> {
        self.entity(Kind::NamedIndividual, name)
    }
}

#[cfg(test)]
mod tests {
    use super::Names;
    use crate::io::manchester_parse::Lookup;

    /// Of two classes with one name, the one later in the order a hash set of
    /// the ontology's entities iterates in has it. Each `C_k` of the fixture is
    /// one class's short form and another's label; the class each goes to is
    /// the one ROBOT 1.9.11's quoted-entity checker gives it.
    #[test]
    fn a_name_two_classes_share_goes_to_the_one_robot_gives_it() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/robot-1.9.11/explain-name-collisions.ofn");
        let model = crate::io::load(&path).unwrap();
        let names = Names::of(&model);
        let robot = [
            36, 2, 34, 4, 9, 6, 7, 15, 9, 10, 11, 12, 13, 14, 15, 16, 13, 18, 19, 8, 35, 30, 23, 32, 19, 26, 38, 37, 1,
            16, 14, 33, 33, 34, 35, 36, 37, 18, 39, 3,
        ];
        for (k, class) in robot.iter().enumerate() {
            let name = format!("C_{}", k + 1);
            let want = format!("http://purl.obolibrary.org/obo/C_{class}");
            assert_eq!(names.class(&name, true).as_deref(), Some(want.as_str()), "{name}");
        }
    }
}

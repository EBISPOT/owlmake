//! `*-metadata.txt`: counts over the ontology being released, one a line.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use horned_owl::model::{Annotation, AnnotationSubject, Component};

use super::render::Names;
use crate::io::entities::Kind;
use crate::model::{Model, Str};
use crate::owlapi_hash::{axiom_hash, hashset_order, java_hashset_capacity, java_string_hash};

const OWL_DEPRECATED: &str = "http://www.w3.org/2002/07/owl#deprecated";

/// The name of an axiom's type, as the table spells it.
fn axiom_type(c: &Component<Str>) -> Option<&'static str> {
    use horned_owl::model::SubObjectPropertyExpression as SOPE;
    use Component as C;
    Some(match c {
        C::DeclareClass(_)
        | C::DeclareObjectProperty(_)
        | C::DeclareDataProperty(_)
        | C::DeclareNamedIndividual(_)
        | C::DeclareAnnotationProperty(_)
        | C::DeclareDatatype(_) => "Declaration",
        C::SubClassOf(_) => "SubClassOf",
        C::EquivalentClasses(_) => "EquivalentClasses",
        C::DisjointClasses(_) => "DisjointClasses",
        C::DisjointUnion(_) => "DisjointUnion",
        C::SubObjectPropertyOf(x) => match x.sub {
            SOPE::ObjectPropertyExpression(_) => "SubObjectPropertyOf",
            SOPE::ObjectPropertyChain(_) => "SubPropertyChainOf",
        },
        C::EquivalentObjectProperties(_) => "EquivalentObjectProperties",
        C::DisjointObjectProperties(_) => "DisjointObjectProperties",
        C::InverseObjectProperties(_) => "InverseObjectProperties",
        C::ObjectPropertyDomain(_) => "ObjectPropertyDomain",
        C::ObjectPropertyRange(_) => "ObjectPropertyRange",
        C::FunctionalObjectProperty(_) => "FunctionalObjectProperty",
        C::InverseFunctionalObjectProperty(_) => "InverseFunctionalObjectProperty",
        C::ReflexiveObjectProperty(_) => "ReflexiveObjectProperty",
        C::IrreflexiveObjectProperty(_) => "IrrefexiveObjectProperty",
        C::SymmetricObjectProperty(_) => "SymmetricObjectProperty",
        C::AsymmetricObjectProperty(_) => "AsymmetricObjectProperty",
        C::TransitiveObjectProperty(_) => "TransitiveObjectProperty",
        C::SubDataPropertyOf(_) => "SubDataPropertyOf",
        C::EquivalentDataProperties(_) => "EquivalentDataProperties",
        C::DisjointDataProperties(_) => "DisjointDataProperties",
        C::DataPropertyDomain(_) => "DataPropertyDomain",
        C::DataPropertyRange(_) => "DataPropertyRange",
        C::FunctionalDataProperty(_) => "FunctionalDataProperty",
        C::DatatypeDefinition(_) => "DatatypeDefinition",
        C::HasKey(_) => "HasKey",
        C::SameIndividual(_) => "SameIndividual",
        C::DifferentIndividuals(_) => "DifferentIndividuals",
        C::ClassAssertion(_) => "ClassAssertion",
        C::ObjectPropertyAssertion(_) => "ObjectPropertyAssertion",
        C::NegativeObjectPropertyAssertion(_) => "NegativeObjectPropertyAssertion",
        C::DataPropertyAssertion(_) => "DataPropertyAssertion",
        C::NegativeDataPropertyAssertion(_) => "NegativeDataPropertyAssertion",
        C::Rule(_) => "Rule",
        C::AnnotationAssertion(_) => "AnnotationAssertion",
        C::SubAnnotationPropertyOf(_) => "SubAnnotationPropertyOf",
        C::AnnotationPropertyRange(_) => "AnnotationPropertyRangeOf",
        C::AnnotationPropertyDomain(_) => "AnnotationPropertyDomain",
        C::OntologyID(_) | C::DocIRI(_) | C::OntologyAnnotation(_) | C::Import(_) => return None,
    })
}

/// `names` in the order a hash table keyed by the name of an axiom type holds
/// them.
fn in_table_order(names: &[&'static str]) -> Vec<&'static str> {
    let hashes: Vec<i32> = names.iter().map(|n| java_string_hash(n)).collect();
    hashset_order(&hashes).into_iter().map(|i| names[i]).collect()
}

/// `names`, which are types of axioms of `root`, in the order of a hash table
/// of every type `root` has an axiom of. Two in one bucket stand in the order
/// the ontology's own table of axioms first gives an axiom of each.
fn in_order_met(root: &Model, names: &[&'static str]) -> Vec<&'static str> {
    let order = root.natural_order();
    let axioms: Vec<_> = root.ont.iter().filter_map(|ac| Some((axiom_type(&ac.component)?, ac))).collect();
    let bucket = |hash: i32, capacity: usize| (hash as u32 ^ (hash as u32 >> 16)) as usize & (capacity - 1);
    let held = java_hashset_capacity(axioms.len());
    let mut met: HashMap<&str, usize> = HashMap::new();
    for (name, ac) in axioms {
        let at = axiom_hash(&ac.component, &ac.ann, order).map_or(usize::MAX, |hash| bucket(hash, held));
        let first = met.entry(name).or_insert(at);
        *first = at.min(*first);
    }
    let types = java_hashset_capacity(met.len());
    let mut names = names.to_vec();
    names.sort_by_key(|name| (bucket(java_string_hash(name), types), met.get(name).copied()));
    names
}

/// `n` with its share of `of` as a single-precision number: `88 (0.01300813)`.
fn with_share(n: usize, of: usize) -> String {
    format!("{n} ({})", crate::java_number::float_to_string(n as f32 / of as f32))
}

/// The table for `root`, whose imports are `imports`.
pub(super) fn table(root: &Model, imports: &[Model], names: &Names) -> String {
    let mut out = String::new();
    let mut line = |field: &str, values: &[String]| {
        out.push_str(field);
        for v in values {
            out.push('\t');
            out.push_str(v);
        }
        out.push('\n');
    };

    let own = crate::io::entities::signature(root);
    let of_kind = |signature: &BTreeSet<(Kind, String)>, kind: Kind| -> BTreeSet<String> {
        signature.iter().filter(|(k, _)| *k == kind).map(|(_, iri)| iri.clone()).collect()
    };
    let own_classes = of_kind(&own, Kind::Class);
    let mut all_classes = own_classes.clone();
    for import in imports {
        all_classes.extend(of_kind(&crate::io::entities::signature(import), Kind::Class));
    }

    // Any `owl:deprecated` annotation counts here, whatever its value.
    let deprecated: HashSet<&str> = std::iter::once(root)
        .chain(imports)
        .flat_map(|m| m.ont.iter())
        .filter_map(|ac| match &ac.component {
            Component::AnnotationAssertion(aa) if aa.ann.ap.0.as_ref() == OWL_DEPRECATED => match &aa.subject {
                AnnotationSubject::IRI(i) => Some(i.as_ref()),
                AnnotationSubject::AnonymousIndividual(_) => None,
            },
            _ => None,
        })
        .collect();
    let live = |classes: &BTreeSet<String>| classes.iter().filter(|c| !deprecated.contains(c.as_str())).count();
    for (with_imports, classes) in [(true, &all_classes), (false, &own_classes)] {
        line(&format!("NUMBER_OF_CLASSES.INCLUDE_IMPORT_CLOSURE={with_imports}"), &[classes.len().to_string()]);
        line(
            &format!("NUMBER_OF_NON_DEPRECATED_CLASSES.INCLUDE_IMPORT_CLOSURE={with_imports}"),
            &[live(classes).to_string()],
        );
    }

    // An axiom two ontologies of the closure state is two axioms.
    let count = |m: &Model, name: &str| m.ont.iter().filter(|ac| axiom_type(&ac.component) == Some(name)).count();
    for with_imports in [true, false] {
        for name in in_table_order(&["SubClassOf", "EquivalentClasses", "DisjointClasses", "AnnotationAssertion"]) {
            let mut n = count(root, name);
            if with_imports {
                n += imports.iter().map(|m| count(m, name)).sum::<usize>();
            }
            line(&format!("NUMBER_OF_AXIOMS.AXIOM_TYPE={name}"), &[n.to_string()]);
        }
    }

    // How many of the live classes each annotation property annotates, and how
    // many more than once.
    let mut annotated: BTreeMap<&str, BTreeMap<&str, HashSet<&Annotation<Str>>>> = BTreeMap::new();
    for ac in root.ont.iter() {
        let Component::AnnotationAssertion(aa) = &ac.component else { continue };
        let AnnotationSubject::IRI(subject) = &aa.subject else { continue };
        if own_classes.contains(subject.as_ref()) && !deprecated.contains(subject.as_ref()) {
            annotated.entry(aa.ann.ap.0.as_ref()).or_default().entry(subject.as_ref()).or_default().insert(&aa.ann);
        }
    }
    let live_classes = live(&own_classes);
    let mut properties: Vec<&str> = annotated.keys().copied().collect();
    properties.sort_by(|a, b| crate::owlapi_hash::iri_cmp(a, b));
    for p in properties {
        let subjects = &annotated[p];
        let some = subjects.len();
        let several = subjects.values().filter(|a| a.len() > 1).count();
        line(
            &format!("NUMBER_OF_NON_DEPRECATED_CLASSES.ANNOTATION_PROPERTY={}", names.entity(p)),
            &[
                format!("0:  {}", with_share(some, live_classes)),
                format!("1+: {}", with_share(live_classes - some, live_classes)),
                format!(">1: {}", with_share(several, live_classes)),
            ],
        );
    }

    // How many axioms of each type each object property is in, the types that
    // hold none left out.
    let mut uses: BTreeMap<&'static str, HashMap<String, usize>> = BTreeMap::new();
    for ac in root.ont.iter() {
        let Some(name) = axiom_type(&ac.component) else { continue };
        let in_axiom: BTreeSet<String> = crate::sig::typed_signature(&ac.component)
            .into_iter()
            .filter(|(k, _)| *k == crate::sig::kind::OBJECT_PROPERTY)
            .map(|(_, iri)| iri)
            .collect();
        for p in in_axiom {
            *uses.entry(name).or_default().entry(p).or_default() += 1;
        }
    }
    let types = in_order_met(root, &uses.keys().copied().collect::<Vec<_>>());
    line("AXIOM_TYPE", &types.iter().map(|t| t.to_string()).collect::<Vec<_>>());
    let mut object_properties: Vec<String> = of_kind(&own, Kind::ObjectProperty).into_iter().collect();
    object_properties.sort_by(|a, b| crate::owlapi_hash::iri_cmp(a, b));
    for p in object_properties {
        let counts: Vec<String> =
            types.iter().map(|t| uses[t].get(&p).copied().unwrap_or_default().to_string()).collect();
        line(&format!("NUMBER_OF_AXIOMS.OBJECT_PROPERTY={}", names.entity(&p)), &counts);
    }
    out
}

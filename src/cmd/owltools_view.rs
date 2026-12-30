//! `owltools --build-property-view-ontology` (`--bpvo`): the ontology of what is
//! related to each class by one property — of `brain part`, all that is part of a
//! brain, for `brain`.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use horned_owl::model::{
    Annotation, AnnotationAssertion, AnnotationSubject, AnnotationValue, ClassExpression as CE, Component,
    DeclareClass, EquivalentClasses, Literal, MutableOntology as _, ObjectPropertyExpression as OPE, OntologyID,
    SubClassOf, SubObjectPropertyExpression,
};

use crate::cmd::owltools_ops::{is_builtin_class, owltools_texts, RDFS_LABEL};
use crate::io::obo::iri_identifier;
use crate::model::{Model, Str};

const OWL_THING: &str = "http://www.w3.org/2002/07/owl#Thing";
const XSD_STRING: &str = "http://www.w3.org/2001/XMLSchema#string";

/// What the view is made over, and what its classes are called.
pub(crate) struct View {
    /// `-p`: the property.
    pub property: String,
    /// `--prefix` and `--suffix`: what goes before and after a class's label.
    pub prefix: String,
    pub suffix: String,
    /// `--view-iri`: the ontology's IRI.
    pub iri: String,
}

type Chain = Vec<OPE<Str>>;

/// The chains of properties that imply `property`, each property of a chain that is
/// itself implied by chains replaced with each of those. A property `within` one of
/// whose chains this one stands is left as it is.
fn chains_of(stated: &BTreeMap<OPE<Str>, Vec<Chain>>, property: &OPE<Str>, within: &mut Vec<OPE<Str>>) -> BTreeSet<Chain> {
    let mut chains = BTreeSet::new();
    within.push(property.clone());
    for chain in stated.get(property).into_iter().flatten() {
        chains.insert(chain.clone());
        if chain.contains(property) {
            continue;
        }
        let mut expanded: BTreeSet<Chain> = BTreeSet::from([Vec::new()]);
        for link in chain {
            let of_link = match within.contains(link) {
                true => BTreeSet::new(),
                false => chains_of(stated, link, within),
            };
            let ways = if of_link.is_empty() { BTreeSet::from([vec![link.clone()]]) } else { of_link };
            expanded = expanded
                .iter()
                .flat_map(|head| ways.iter().map(move |way| [head.as_slice(), way.as_slice()].concat()))
                .collect();
        }
        chains.extend(expanded);
    }
    within.pop();
    chains
}

/// The view of `model` over [`View::property`]: a new ontology with a class for each
/// class of `model` that something can be so related to, `X_1-BFO-0000050` for `X:1`
/// and `part_of`, equivalent to `part_of some X:1`. It states the label of each and
/// how they are related to each other: which are equivalent, and which stand
/// directly above which.
///
/// `held` is how many annotation assertions `model` has had at most, which decides the
/// label of a class that has several.
///
/// The classes of what `model` imports count in what is inferred and are not in the
/// view. Those of `support`, whose elements the view is to sort, are in it as they are
/// where the property relates them to anything.
pub(crate) fn property_view(model: &Model, support: &[&Model], view: &View, held: usize) -> Model {
    let build = &model.build;
    let own = |ac: &horned_owl::model::AnnotatedComponent<Str>| !model.imported_components.contains(ac);
    let mut classes: BTreeSet<String> = BTreeSet::from([OWL_THING.to_string()]);
    let mut stated: BTreeMap<OPE<Str>, Vec<Chain>> = BTreeMap::new();
    for ac in model.ont.iter().filter(|ac| own(ac)) {
        classes.extend(crate::cmd::owltools_ops::entities_of(&ac.component, crate::sig::kind::CLASS));
        if let Component::SubObjectPropertyOf(sub) = &ac.component {
            if let SubObjectPropertyExpression::ObjectPropertyChain(chain) = &sub.sub {
                stated.entry(sub.sup.clone()).or_default().push(chain.clone());
            }
        }
    }
    let over = OPE::ObjectProperty(build.object_property(view.property.as_str()));
    let chains = chains_of(&stated, &over, &mut Vec::new());
    let some = |ope: &OPE<Str>, filler: CE<Str>| CE::ObjectSomeValuesFrom { ope: ope.clone(), bce: Box::new(filler) };

    // The class of each class is reasoned over with everything the ontologies state.
    let mut all = model.clone();
    let known: HashSet<String> = model
        .ont
        .iter()
        .flat_map(|ac| crate::cmd::owltools_ops::entities_of(&ac.component, crate::sig::kind::CLASS))
        .collect();
    for ac in support.iter().flat_map(|other| other.ont.iter()) {
        if crate::cmd::merge::is_axiom(&ac.component) {
            all.ont.insert(ac.clone());
        }
    }
    let related = iri_identifier(&view.property).replace(['_', ':'], "-");
    let view_iri = |class: &str| {
        format!("http://purl.obolibrary.org/obo/{}-{related}", iri_identifier(class).replace(':', "_"))
    };
    // Two classes with one identifier have one class in the view.
    let mut made: BTreeMap<String, Vec<&String>> = BTreeMap::new();
    for class in &classes {
        made.entry(view_iri(class)).or_default().push(class);
        let named = CE::Class(build.class(view_iri(class)));
        let filler = CE::Class(build.class(class.as_str()));
        all.ont.insert(Component::EquivalentClasses(EquivalentClasses(vec![named.clone(), some(&over, filler.clone())])));
        for chain in &chains {
            let sup = chain.iter().rev().fold(filler.clone(), |sup, link| some(link, sup));
            all.ont.insert(Component::SubClassOf(SubClassOf { sub: named.clone(), sup }));
        }
    }
    let reasoner = crate::reason::Reasoner::classify(&all);
    let root = view_iri(OWL_THING);
    // An unsatisfiable class is below every other.
    let impossible = reasoner.unsatisfiable();
    let above_root: HashSet<&str> = reasoner.superclasses(&root).collect();
    let in_view: BTreeSet<String> = reasoner
        .subclasses(&root)
        .into_iter()
        .chain(impossible.iter().cloned())
        .filter(|class| !known.contains(class) && !is_builtin_class(class) && !above_root.contains(class.as_str()))
        .collect();

    let labels = {
        let mut own = model.clone();
        crate::cmd::set_imports_apart(&mut own);
        owltools_texts(&own, RDFS_LABEL, held)
    };
    let elements: HashMap<String, String> = support.iter().flat_map(|other| owltools_texts(other, RDFS_LABEL, 0)).collect();
    let label = |class: &str| {
        labels.get(class).cloned().unwrap_or_else(|| {
            let (_, name) = crate::owlapi_hash::iri_split(class);
            match name {
                "" => class.rsplit('/').next().unwrap_or(class).to_string(),
                name => name.to_string(),
            }
        })
    };
    let mut ont = crate::model::Onto::new();
    ont.insert(Component::OntologyID(OntologyID { iri: Some(build.iri(view.iri.as_str())), viri: None }));
    let class = |iri: &str| CE::Class(build.class(iri));
    let impossible: HashSet<&str> = impossible.iter().map(String::as_str).collect();
    // What an unsatisfiable class stands directly below: a class that no other, of the
    // view or not, is below.
    let lowest: Vec<&String> = match impossible.iter().any(|iri| in_view.contains(*iri)) {
        true => {
            let satisfiable = reasoner.satisfiable_named_classes();
            let mut above: HashSet<&str> = HashSet::new();
            for iri in &satisfiable {
                above.extend(reasoner.superclasses(iri).filter(|sup| !reasoner.is_subsumed(sup, iri)));
            }
            in_view.iter().filter(|iri| !impossible.contains(iri.as_str()) && !above.contains(iri.as_str())).collect()
        }
        false => Vec::new(),
    };
    for iri in &in_view {
        ont.insert(Component::DeclareClass(DeclareClass(build.class(iri.as_str()))));
        let text = match made.get(iri) {
            Some(of) => Some(format!("{}{}{}", view.prefix, label(of[0]), view.suffix)),
            None => elements.get(iri).cloned(),
        };
        let labelled = text.map(|text| Component::AnnotationAssertion(AnnotationAssertion {
            subject: AnnotationSubject::IRI(build.iri(iri.as_str())),
            ann: Annotation {
                ap: build.annotation_property(RDFS_LABEL),
                av: AnnotationValue::Literal(Literal::Datatype { literal: text, datatype_iri: build.iri(XSD_STRING) }),
                ann: Default::default(),
            },
        }));
        if let Some(labelled) = labelled {
            ont.insert(labelled);
        }
        if impossible.contains(iri.as_str()) {
            let others = impossible.iter().filter(|other| in_view.contains(**other) && iri.as_str() < **other);
            for other in others {
                ont.insert(Component::EquivalentClasses(EquivalentClasses(vec![class(iri), class(other)])));
            }
            for lowest in &lowest {
                ont.insert(Component::SubClassOf(SubClassOf { sub: class(iri), sup: class(lowest) }));
            }
            continue;
        }
        let above: BTreeSet<&str> = reasoner.superclasses(iri).filter(|c| in_view.contains(*c)).collect();
        let reaches = |from: &str, to: &str| reasoner.is_subsumed(from, to);
        for sup in &above {
            if reaches(sup, iri) {
                if iri.as_str() < *sup {
                    ont.insert(Component::EquivalentClasses(EquivalentClasses(vec![class(iri), class(sup)])));
                }
                continue;
            }
            let between = |mid: &&str| mid != sup && reaches(mid, sup) && !reaches(sup, mid) && !reaches(mid, iri);
            if !above.iter().any(between) {
                ont.insert(Component::SubClassOf(SubClassOf { sub: class(iri), sup: class(sup) }));
            }
        }
    }
    let mut out = Model::from_parts(ont, Default::default());
    out.new_document_format();
    out
}

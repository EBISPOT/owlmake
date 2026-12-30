//! An axiom that an RDF document states more than once, with annotations and without.
//!
//! An axiom that an axiom node (`owl:Axiom`) annotates is the annotated one alone, whichever
//! statement of it stands without annotations and whatever nodes that statement is over
//! ([`Twins::settle`]). An axiom that is stated on a node of its own has its annotations
//! there: `owl:AllDisjointClasses`, `owl:AllDisjointProperties`, `owl:AllDifferent` or
//! `owl:NegativePropertyAssertion`. Two such nodes, one with annotations and one without,
//! are two axioms. The translation gives the axioms and not the nodes they were stated on,
//! so each of these nodes is given an annotation that says so ([`Twins::mark`]).

use horned_owl::model::{AnnotatedComponent, Component, MutableOntology, RcStr};
use rustc_hash::FxHashSet;

use super::rdfxml::{order::Term, Object, Read};
use crate::model::Onto;

/// The annotation property that an axiom stated on a node of its own has while the document
/// is read, and the value it has.
const ON_A_NODE: &str = "urn:owlmake:stated-on-a-node";

const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const NODES: [&str; 4] = [
    "http://www.w3.org/2002/07/owl#AllDisjointClasses",
    "http://www.w3.org/2002/07/owl#AllDisjointProperties",
    "http://www.w3.org/2002/07/owl#AllDifferent",
    "http://www.w3.org/2002/07/owl#NegativePropertyAssertion",
];
/// The predicates that state the axiom of such a node.
const PARTS: [&str; 7] = [
    "http://www.w3.org/2002/07/owl#members",
    "http://www.w3.org/2002/07/owl#distinctMembers",
    "http://www.w3.org/2002/07/owl#sourceIndividual",
    "http://www.w3.org/2002/07/owl#assertionProperty",
    "http://www.w3.org/2002/07/owl#targetIndividual",
    "http://www.w3.org/2002/07/owl#targetValue",
    RDF_TYPE,
];
/// The statements that say of two what such a node says of its members.
const PAIRS: [&str; 3] = [
    "http://www.w3.org/2002/07/owl#disjointWith",
    "http://www.w3.org/2002/07/owl#propertyDisjointWith",
    "http://www.w3.org/2002/07/owl#differentFrom",
];

/// The axioms of a document that may be stated with annotations and without.
pub(crate) struct Twins {
    /// Whether the document states an axiom plainly that an axiom node annotates, over
    /// other nodes ([`super::shared_key::Sharing::twice`]).
    over_nodes: bool,
    marked: bool,
}

impl Twins {
    /// Mark the axioms that `read` states on nodes of their own, where one of them may be
    /// one that is annotated too.
    pub fn mark(read: &mut Read, over_nodes: bool) -> Twins {
        let statements = &read.statements;
        let terms = |names: &[&str]| -> Vec<Term> { names.iter().filter_map(|name| statements.term(name)).collect() };
        let (types, parts, pairs) = (terms(&NODES), terms(&PARTS), terms(&PAIRS));
        let mut nodes: FxHashSet<Term> = FxHashSet::default();
        let mut annotated_pair = false;
        if let Some(rdf_type) = statements.term(RDF_TYPE) {
            for (s, p, o) in statements.stated() {
                let Object::Node(o) = o else { continue };
                if p == rdf_type && types.contains(&o) {
                    nodes.insert(s);
                }
                // The property that an axiom node annotates a statement with is its object.
                annotated_pair |= pairs.contains(&o);
            }
        }
        let annotated: FxHashSet<Term> = match nodes.is_empty() {
            true => FxHashSet::default(),
            false => statements
                .stated()
                .filter(|(s, p, _)| nodes.contains(s) && !parts.contains(p))
                .map(|(s, ..)| s)
                .collect(),
        };
        let marked = annotated.len() < nodes.len() && (annotated_pair || !annotated.is_empty());
        if marked {
            let mut nodes: Vec<Term> = nodes.into_iter().collect();
            nodes.sort_unstable();
            read.state_of_each(&nodes, ON_A_NODE);
        }
        Twins { over_nodes, marked }
    }

    /// Leave each axiom of `ont` the statements it is, and none marked.
    pub fn settle(self, ont: &mut Onto) {
        if !self.marked && !self.over_nodes {
            return;
        }
        let mut on_nodes: Vec<AnnotatedComponent<RcStr>> = Vec::new();
        if self.marked {
            let is_mark = |a: &horned_owl::model::Annotation<RcStr>| a.ap.0.as_ref() == ON_A_NODE;
            on_nodes.extend(ont.iter().filter(|ac| ac.ann.iter().any(is_mark)).cloned());
            for ac in &mut on_nodes {
                ont.remove(ac);
                ac.ann.retain(|a| !is_mark(a));
            }
        }
        let canonical = |c: &Component<RcStr>| super::canonical_component(c).unwrap_or_else(|| c.clone());
        let may_be_twice = |c: &Component<RcStr>| if self.over_nodes { is_logical(c) } else { is_of_members(c) };
        let annotated = ont.iter().filter(|ac| !ac.ann.is_empty() && may_be_twice(&ac.component));
        let annotated: FxHashSet<Component<RcStr>> = annotated.map(|ac| canonical(&ac.component)).collect();
        if self.over_nodes {
            let bare = ont.iter().filter(|ac| ac.ann.is_empty() && is_logical(&ac.component));
            let bare: Vec<AnnotatedComponent<RcStr>> =
                bare.filter(|ac| annotated.contains(&canonical(&ac.component))).cloned().collect();
            for ac in &bare {
                ont.remove(ac);
            }
        }
        for ac in on_nodes {
            if !ac.ann.is_empty() || !annotated.contains(&canonical(&ac.component)) {
                ont.insert(ac);
            }
        }
    }
}

/// Whether a component is an axiom that one of [`PAIRS`] states, and one of [`NODES`] too.
fn is_of_members(c: &Component<RcStr>) -> bool {
    matches!(
        c,
        Component::DisjointClasses(_)
            | Component::DisjointObjectProperties(_)
            | Component::DisjointDataProperties(_)
            | Component::DifferentIndividuals(_)
    )
}

/// Whether a component is an axiom that an axiom node may annotate over other nodes than
/// those another statement of it is over.
fn is_logical(c: &Component<RcStr>) -> bool {
    !matches!(
        c,
        Component::OntologyID(_)
            | Component::DocIRI(_)
            | Component::OntologyAnnotation(_)
            | Component::Import(_)
            | Component::AnnotationAssertion(_)
            | Component::SubAnnotationPropertyOf(_)
            | Component::AnnotationPropertyDomain(_)
            | Component::AnnotationPropertyRange(_)
            | Component::DeclareClass(_)
            | Component::DeclareObjectProperty(_)
            | Component::DeclareAnnotationProperty(_)
            | Component::DeclareDataProperty(_)
            | Component::DeclareNamedIndividual(_)
            | Component::DeclareDatatype(_)
            | Component::Rule(_)
    )
}

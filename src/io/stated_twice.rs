//! An axiom that an RDF document states more than once, with annotations and without.
//!
//! An axiom that an axiom node (`owl:Axiom`) annotates is the annotated one alone, whichever
//! statement of it stands without annotations and whatever nodes that statement is over
//! ([`Twins::settle`]). An axiom that is stated on a node of its own has its annotations
//! there: `owl:AllDisjointClasses`, `owl:AllDisjointProperties`, `owl:AllDifferent` or
//! `owl:NegativePropertyAssertion`. Two such nodes, one with annotations and one without,
//! are two axioms. The translation gives the axioms and not the nodes they were stated on,
//! so each of these nodes is given an annotation that says so ([`Twins::mark`]).
//!
//! The range of a data property that is an expression, such as a list of values, is stated
//! without annotations too where an axiom node names the very node of the statement as what
//! it annotates. A document has one node for the expression that several axioms share, and it
//! is the same document whether one of them has no annotations or each of them has some: read
//! as all of them, it loses none. Such an axiom node is given an annotation as well.

use horned_owl::model::{AnnotatedComponent, Component, MutableOntology, RcStr};
use rustc_hash::{FxHashMap, FxHashSet};

use super::rdfxml::{order::Term, Object, Read};
use crate::model::Onto;

/// The annotation property that an axiom stated on a node of its own has while the document
/// is read, and the value it has.
const ON_A_NODE: &str = "urn:owlmake:stated-on-a-node";

/// The one that an axiom has whose axiom node names the node of the range that a statement
/// gives a property.
const OF_THE_RANGE: &str = "urn:owlmake:annotates-the-range";

const RANGE: &str = "http://www.w3.org/2000/01/rdf-schema#range";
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
    /// Whether an axiom node names the node of a range.
    of_a_range: bool,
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
        let of_ranges = annotating_ranges(read);
        if !of_ranges.is_empty() {
            read.state_of_each(&of_ranges, OF_THE_RANGE);
        }
        Twins { over_nodes, marked, of_a_range: !of_ranges.is_empty() }
    }

    /// Leave each axiom of `ont` the statements it is, and none marked.
    pub fn settle(self, ont: &mut Onto) {
        let of_ranges = if self.of_a_range { take_marked(ont, OF_THE_RANGE) } else { Vec::new() };
        ont.extend(of_ranges.iter().cloned());
        if self.marked || self.over_nodes {
            self.settle_nodes(ont);
        }
        for ac in of_ranges {
            if matches!(ac.component, Component::DataPropertyRange(_)) {
                ont.insert(ac.component);
            }
        }
    }

    fn settle_nodes(self, ont: &mut Onto) {
        let on_nodes = if self.marked { take_marked(ont, ON_A_NODE) } else { Vec::new() };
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

/// Take the axioms that have the annotation `mark` out of `ont`, and it out of them.
fn take_marked(ont: &mut Onto, mark: &str) -> Vec<AnnotatedComponent<RcStr>> {
    let is_mark = |a: &horned_owl::model::Annotation<RcStr>| a.ap.0.as_ref() == mark;
    let mut marked: Vec<_> = ont.iter().filter(|ac| ac.ann.iter().any(is_mark)).cloned().collect();
    for ac in &mut marked {
        ont.remove(ac);
        ac.ann.retain(|a| !is_mark(a));
    }
    marked
}

/// The axiom nodes of `read` that annotate the range a statement gives a property and name
/// the same blank node for it.
fn annotating_ranges(read: &Read) -> Vec<Term> {
    let statements = &read.statements;
    let part = |name: &str| statements.term(&format!("http://www.w3.org/2002/07/owl#{name}"));
    let (Some(range), Some(source), Some(property), Some(target)) =
        (statements.term(RANGE), part("annotatedSource"), part("annotatedProperty"), part("annotatedTarget"))
    else {
        return Vec::new();
    };
    let mut ranges: FxHashSet<(Term, Term)> = FxHashSet::default();
    let mut of_ranges: FxHashSet<Term> = FxHashSet::default();
    for (s, p, o) in statements.stated() {
        match o {
            Object::Node(o) if p == range && statements.is_blank(o) => _ = ranges.insert((s, o)),
            Object::Node(o) if p == property && o == range => _ = of_ranges.insert(s),
            _ => {}
        }
    }
    if ranges.is_empty() || of_ranges.is_empty() {
        return Vec::new();
    }
    let mut parts: FxHashMap<Term, (Option<Term>, Option<Term>)> = FxHashMap::default();
    for (s, p, o) in statements.stated().filter(|(s, ..)| of_ranges.contains(s)) {
        let Object::Node(o) = o else { continue };
        if p == source {
            parts.entry(s).or_default().0 = Some(o);
        } else if p == target {
            parts.entry(s).or_default().1 = Some(o);
        }
    }
    let names_it = |parts: (Option<Term>, Option<Term>)| Some(ranges.contains(&(parts.0?, parts.1?)));
    let mut nodes: Vec<Term> =
        parts.into_iter().filter(|(_, parts)| names_it(*parts) == Some(true)).map(|(node, _)| node).collect();
    nodes.sort_unstable();
    nodes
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

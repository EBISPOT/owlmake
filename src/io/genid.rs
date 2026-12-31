//! `genidN` blank-node numbering for the RDF/XML writer.
//!
//! Every anonymous node (class expression, RDF list cell, reified `owl:Axiom`
//! node, anonymous individual) takes an integer id from a single counter starting
//! at 1, in the order the RDF graph is built: per-entity in render order
//! (ontology header → annotation properties → datatypes → object properties →
//! data properties → classes → individuals, each IRI-sorted), each entity's
//! axioms in (axiom-type, structural) order, and within an axiom the triples in a
//! fixed per-construct order. Shared nodes (referenced by more than one triple,
//! e.g. an annotated axiom's anonymous filler) are emitted as
//! `rdf:nodeID="genidN"`; the rest are inlined but STILL consume a counter value,
//! so the whole traversal has to be walked to get any id right.
//!
//! These ids are the ones released OBO RDF/XML files carry, and they are keyed on
//! the whole preceding traversal, so a counter that drifts by one rewrites every
//! blank-node line of every release diff. This module runs that counter and
//! records, for each shared anonymous class expression, the genid the writer must
//! emit for it.

use std::cmp::Ordering;
use std::collections::HashMap;

use horned_owl::model::{
    AnnotatedComponent, Annotation, AnnotationSubject, AnnotationValue, ClassExpression as CE,
    Component, Individual, Literal, ObjectPropertyExpression as OPE, RcStr,
    SubObjectPropertyExpression as SOPE,
};

use crate::emulation::Behaviour;
use crate::io::owlfunc::{cmp_ce, cmp_component, cmp_individual};
use crate::io::rdf_graph::{Graph, Kind, Node, Reader, Recording, Statement};
use crate::io::shared_key;
use crate::io::stated_order::StatedOrder;
use crate::model::Model;

const OWL_THING: &str = "http://www.w3.org/2002/07/owl#Thing";

/// The key of the ontology header's graph.
pub const HEADER_GRAPH: &str = "\u{1}header";
/// The prefix of the key of an anonymous individual's own graph.
pub const ANON_GRAPH: &str = "\u{1}anon\u{1}";
/// The prefix of the key of a general axiom's graph, before its identity.
pub const GENERAL_GRAPH: &str = "\u{1}general\u{1}";
/// The key of the rules' graph.
pub const RULES_GRAPH: &str = "\u{1}rules";

/// Whether `graph` is the key of an entity's graph: the entity's IRI.
pub fn is_entity_graph(graph: &str) -> bool {
    !graph.starts_with('\u{1}')
}

// annotatedProperty IRIs for edge reifications, matching the writer's output.
const P_SUBCLASS: &str = "http://www.w3.org/2000/01/rdf-schema#subClassOf";
const P_EQUIV: &str = "http://www.w3.org/2002/07/owl#equivalentClass";
const P_DISJOINT: &str = "http://www.w3.org/2002/07/owl#disjointWith";
const P_DOMAIN: &str = "http://www.w3.org/2000/01/rdf-schema#domain";
const P_RANGE: &str = "http://www.w3.org/2000/01/rdf-schema#range";
const P_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const P_SUB_PROPERTY: &str = "http://www.w3.org/2000/01/rdf-schema#subPropertyOf";
const P_INVERSE_OF: &str = "http://www.w3.org/2002/07/owl#inverseOf";
const P_EQUIV_PROPERTY: &str = "http://www.w3.org/2002/07/owl#equivalentProperty";
const P_PROPERTY_DISJOINT: &str = "http://www.w3.org/2002/07/owl#propertyDisjointWith";
const PROPERTY_CHAIN: &str = "http://www.w3.org/2002/07/owl#propertyChainAxiom";
const MEMBERS: &str = "http://www.w3.org/2002/07/owl#members";
const RDF_LIST: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#List";

/// annotatedTarget signature for an annotation value, matching the target part of
/// `owlrdf::reif_signature` applied to a rendered reification block: a named IRI
/// becomes `R⊕esc_attr(iri)`, any literal `L⊕text(lexical)` (datatype/lang dropped,
/// as reif_signature keeps only the text).
fn ann_value_tsig(av: &AnnotationValue<RcStr>) -> String {
    match av {
        AnnotationValue::IRI(i) => format!("R\u{1}{}", crate::io::owlrdf::esc_attr(i.as_ref())),
        AnnotationValue::Literal(Literal::Simple { literal })
        | AnnotationValue::Literal(Literal::Language { literal, .. })
        | AnnotationValue::Literal(Literal::Datatype { literal, .. }) => {
            format!("L\u{1}{}", crate::io::owlrdf::text(literal))
        }
        AnnotationValue::AnonymousIndividual(_) => String::new(),
    }
}

/// A stable identity for an axiom as a structure, so a step that rebuilds some
/// axioms can name them to the numbering pass (`Model::shared_occurrences`).
/// Every set-valued position — the members of an n-ary axiom, the operands of
/// an intersection or union — is put in one order first, so the identity does
/// not depend on the order a step happened to build them in.
pub fn axiom_identity(ac: &AnnotatedComponent<RcStr>) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    canonical_component(&ac.component).hash(&mut h);
    ac.ann.hash(&mut h);
    h.finish()
}

/// `ce` with every operand list in signature order, recursively.
fn canonical_ce(ce: &CE<RcStr>) -> CE<RcStr> {
    let sorted = |ops: &Vec<CE<RcStr>>| -> Vec<CE<RcStr>> {
        let mut v: Vec<CE<RcStr>> = ops.iter().map(canonical_ce).collect();
        v.sort_by(|a, b| cmp_ce(a, b));
        v
    };
    match ce {
        CE::ObjectIntersectionOf(ops) => CE::ObjectIntersectionOf(sorted(ops)),
        CE::ObjectUnionOf(ops) => CE::ObjectUnionOf(sorted(ops)),
        CE::ObjectComplementOf(b) => CE::ObjectComplementOf(Box::new(canonical_ce(b))),
        CE::ObjectSomeValuesFrom { ope, bce } => {
            CE::ObjectSomeValuesFrom { ope: ope.clone(), bce: Box::new(canonical_ce(bce)) }
        }
        CE::ObjectAllValuesFrom { ope, bce } => {
            CE::ObjectAllValuesFrom { ope: ope.clone(), bce: Box::new(canonical_ce(bce)) }
        }
        CE::ObjectMinCardinality { n, ope, bce } => {
            CE::ObjectMinCardinality { n: *n, ope: ope.clone(), bce: Box::new(canonical_ce(bce)) }
        }
        CE::ObjectMaxCardinality { n, ope, bce } => {
            CE::ObjectMaxCardinality { n: *n, ope: ope.clone(), bce: Box::new(canonical_ce(bce)) }
        }
        CE::ObjectExactCardinality { n, ope, bce } => {
            CE::ObjectExactCardinality { n: *n, ope: ope.clone(), bce: Box::new(canonical_ce(bce)) }
        }
        other => other.clone(),
    }
}

/// `c` with every class expression in canonical form and every n-ary member
/// list in signature order.
fn canonical_component(c: &Component<RcStr>) -> Component<RcStr> {
    use horned_owl::model::{DisjointClasses, EquivalentClasses, SubClassOf};
    let sorted = |v: &Vec<CE<RcStr>>| -> Vec<CE<RcStr>> {
        let mut out: Vec<CE<RcStr>> = v.iter().map(canonical_ce).collect();
        out.sort_by(|a, b| cmp_ce(a, b));
        out
    };
    match c {
        Component::SubClassOf(ax) => Component::SubClassOf(SubClassOf {
            sub: canonical_ce(&ax.sub),
            sup: canonical_ce(&ax.sup),
        }),
        Component::EquivalentClasses(ax) => Component::EquivalentClasses(EquivalentClasses(sorted(&ax.0))),
        Component::DisjointClasses(ax) => Component::DisjointClasses(DisjointClasses(sorted(&ax.0))),
        other => other.clone(),
    }
}

/// Full axiom-type index (0–38), the first key an entity's axioms are ordered by.
fn full_type_index(c: &Component<RcStr>) -> i32 {
    use Component::*;
    match c {
        DeclareClass(_) | DeclareObjectProperty(_) | DeclareAnnotationProperty(_)
        | DeclareDataProperty(_) | DeclareNamedIndividual(_) | DeclareDatatype(_) => 0,
        EquivalentClasses(_) => 1,
        SubClassOf(_) => 2,
        DisjointClasses(_) => 3,
        DisjointUnion(_) => 4,
        ClassAssertion(_) => 5,
        SameIndividual(_) => 6,
        DifferentIndividuals(_) => 7,
        ObjectPropertyAssertion(_) => 8,
        NegativeObjectPropertyAssertion(_) => 9,
        DataPropertyAssertion(_) => 10,
        NegativeDataPropertyAssertion(_) => 11,
        EquivalentObjectProperties(_) => 12,
        SubObjectPropertyOf(_) => 13,
        InverseObjectProperties(_) => 14,
        FunctionalObjectProperty(_) => 15,
        InverseFunctionalObjectProperty(_) => 16,
        SymmetricObjectProperty(_) => 17,
        AsymmetricObjectProperty(_) => 18,
        TransitiveObjectProperty(_) => 19,
        ReflexiveObjectProperty(_) => 20,
        IrreflexiveObjectProperty(_) => 21,
        ObjectPropertyDomain(_) => 22,
        ObjectPropertyRange(_) => 23,
        DisjointObjectProperties(_) => 24,
        // SubPropertyChainOf is a SubObjectPropertyOf with a chain sub-expression
        // in horned; index 25 is applied in `axiom_index` below.
        EquivalentDataProperties(_) => 26,
        SubDataPropertyOf(_) => 27,
        FunctionalDataProperty(_) => 28,
        DataPropertyDomain(_) => 29,
        DataPropertyRange(_) => 30,
        DisjointDataProperties(_) => 31,
        HasKey(_) => 32,
        Rule(_) => 33,
        AnnotationAssertion(_) => 34,
        SubAnnotationPropertyOf(_) => 35,
        AnnotationPropertyRange(_) => 36,
        AnnotationPropertyDomain(_) => 37,
        DatatypeDefinition(_) => 38,
        _ => 99,
    }
}

/// Axiom-type index, distinguishing a property-chain SubObjectPropertyOf (25).
fn axiom_index(c: &Component<RcStr>) -> i32 {
    if let Component::SubObjectPropertyOf(ax) = c {
        if matches!(ax.sub, SOPE::ObjectPropertyChain(_)) {
            return 25;
        }
    }
    full_type_index(c)
}

/// Does this axiom contain the SAME anonymous class expression (by structural
/// equality) more than once?
///
/// Each occurrence inside such an axiom is a node of its own — repeating a
/// structure within one axiom does not make it one blank node — and those nodes
/// are not reuse targets for any other axiom either, because blank-node identity
/// follows the source object rather than the structure: a `relax`-derived
/// `SubClassOf` built from one of these operands gets a whole fresh subtree.
/// Only the axiom's own class expressions are walked, never its annotations.
pub(crate) fn has_shared_structure(c: &Component<RcStr>) -> bool {
    has_one_twice(&component_class_expressions(c))
}

/// Whether `expressions`, those of one axiom, have the same anonymous class expression
/// more than once ([`has_shared_structure`]).
pub(crate) fn has_one_twice(expressions: &[&CE<RcStr>]) -> bool {
    fn anonymous<'a>(ce: &'a CE<RcStr>, found: &mut Vec<&'a CE<RcStr>>) {
        if !matches!(ce, CE::Class(_)) {
            found.push(ce);
        }
        // The operands of an expression are a set.
        let operands = sub_expressions(ce);
        for (at, sub) in operands.iter().enumerate() {
            if !operands[..at].contains(sub) {
                anonymous(sub, found);
            }
        }
    }
    let mut found = Vec::new();
    for ce in expressions {
        anonymous(ce, &mut found);
    }
    if found.len() < 16 {
        return found.iter().enumerate().any(|(at, ce)| found[..at].contains(ce));
    }
    let mut seen = rustc_hash::FxHashSet::default();
    !found.into_iter().all(|ce| seen.insert(ce))
}

/// The group of every recorded node of an axiom, by signature hash: each
/// recorded node takes its own group, and every anonymous node inside it is
/// one object with the same node wherever that node's object reaches, so it
/// takes [`crate::model::descendant_group`] of the node's object. Within an
/// axiom that is numbered from its record a structure occurs once — one that
/// occurs twice makes the whole axiom a copy — so a signature names one node.
pub(crate) fn shared_groups(
    nodes: &[crate::model::SharedNode],
    c: &Component<RcStr>,
) -> HashMap<u64, u64> {
    fn walk(ce: &CE<RcStr>, nodes: &[crate::model::SharedNode], out: &mut HashMap<u64, u64>) {
        if matches!(ce, CE::Class(_)) {
            return;
        }
        let sig = crate::io::anon_sig_hash(&ce_sig(ce));
        if let Some(n) = nodes.iter().find(|n| n.sig == sig) {
            out.insert(sig, n.node_group());
            for d in anonymous_descendants(ce) {
                let ds = crate::io::anon_sig_hash(&ce_sig(d));
                out.insert(ds, crate::model::descendant_group(n.group, ds));
            }
            return;
        }
        for sub in sub_expressions(ce) {
            walk(sub, nodes, out);
        }
    }
    let mut out = HashMap::new();
    for ce in component_class_expressions(c) {
        walk(ce, nodes, &mut out);
    }
    out
}

/// Every anonymous class expression nested inside `ce`, in walk order; `ce`
/// itself is not included.
pub(crate) fn anonymous_descendants(ce: &CE<RcStr>) -> Vec<&CE<RcStr>> {
    let mut out = Vec::new();
    fn walk<'a>(ce: &'a CE<RcStr>, out: &mut Vec<&'a CE<RcStr>>) {
        for sub in sub_expressions(ce) {
            if !matches!(sub, CE::Class(_)) {
                out.push(sub);
                walk(sub, out);
            }
        }
    }
    walk(ce, &mut out);
    out
}

/// The direct class-expression children of a class expression.
pub(crate) fn sub_expressions(ce: &CE<RcStr>) -> Vec<&CE<RcStr>> {
    match ce {
        CE::ObjectIntersectionOf(v) | CE::ObjectUnionOf(v) => v.iter().collect(),
        CE::ObjectComplementOf(b) => vec![b],
        CE::ObjectSomeValuesFrom { bce, .. } | CE::ObjectAllValuesFrom { bce, .. } => vec![bce],
        CE::ObjectMinCardinality { bce, .. }
        | CE::ObjectMaxCardinality { bce, .. }
        | CE::ObjectExactCardinality { bce, .. } => vec![bce],
        _ => Vec::new(),
    }
}

/// The top-level class expressions an axiom carries.
fn component_class_expressions(c: &Component<RcStr>) -> Vec<&CE<RcStr>> {
    match c {
        Component::SubClassOf(ax) => vec![&ax.sub, &ax.sup],
        Component::EquivalentClasses(ax) => ax.0.iter().collect(),
        Component::DisjointClasses(ax) => ax.0.iter().collect(),
        Component::DisjointUnion(du) => du.1.iter().collect(),
        _ => Vec::new(),
    }
}

/// Axiom order within an entity: axiom-type index, then per-type field order.
pub(crate) fn cmp_axiom(a: &Component<RcStr>, b: &Component<RcStr>) -> Ordering {
    axiom_index(a)
        .cmp(&axiom_index(b))
        .then_with(|| cmp_component(a, b))
}

/// [`cmp_axiom`], with two axioms that differ only in their annotations ordered
/// by them.
pub(crate) fn cmp_annotated_axiom(a: &AnnotatedComponent<RcStr>, b: &AnnotatedComponent<RcStr>) -> Ordering {
    cmp_axiom(&a.component, &b.component).then_with(|| cmp_annotations(&a.ann, &b.ann))
}

/// The order of two axioms that say the same, by the annotations of each.
pub(crate) fn cmp_annotations(
    a: &std::collections::BTreeSet<Annotation<RcStr>>,
    b: &std::collections::BTreeSet<Annotation<RcStr>>,
) -> Ordering {
    let list = |anns: &std::collections::BTreeSet<Annotation<RcStr>>| {
        let mut v: Vec<(String, AnnotationValue<RcStr>)> =
            anns.iter().map(|x| (x.ap.0.as_ref().to_string(), x.av.clone())).collect();
        v.sort_by(crate::io::owlrdf::cmp_ann);
        v
    };
    crate::io::owlrdf::cmp_ann_list(&list(a), &list(b))
}

/// The result of the numbering pass.
#[derive(Default)]
pub struct Genids {
    /// Final counter value (total anonymous nodes + 1).
    pub counter: u64,
    /// The anonymous individuals already given their node: one per individual
    /// for the whole document, wherever it first appears.
    seen_anon: std::collections::HashSet<String>,
    /// For each owning entity IRI, the shared anonymous CE fillers of its
    /// annotated axioms, mapped by a structural signature to the emitted genid.
    pub shared: HashMap<String, HashMap<String, u64>>,
    /// The same nodes as `shared`, but as an ORDERED list per owner, in allocation
    /// order. Two annotated axioms over structurally-equal anonymous expressions
    /// are two DISTINCT blank nodes, which a signature-keyed map cannot represent;
    /// the writer consumes this positionally, in the order it renders them
    /// (equivalentClass then subClassOf, each in [`cmp_ce`] order).
    pub shared_seq: HashMap<String, Vec<(String, u64)>>,
    /// Signatures the pass actually REUSED, per owner — i.e. where two axioms
    /// resolved to one blank node. The writer keys its operand-reference map on
    /// this rather than re-deriving "is this shared?" with its own predicate: the
    /// two must agree exactly, or an operand renders as a reference to a node the
    /// pass never shared (or inline where it did).
    pub reused: HashMap<String, std::collections::HashSet<String>>,
    /// The nodes that lie inside an expression an axiom of an owner states and that another
    /// axiom has too (`Model::shared_occurrences`, `Model::cross_shared`): by the owner and
    /// the signature of the expression, for each predicate it is stated with, the signature of
    /// each node and its id. An expression of the same structure that another axiom of the
    /// owner states is another object.
    pub held_inside: HashMap<(String, String), Vec<(&'static str, HashMap<String, u64>)>>,
    /// The node an axiom of an owner states with a predicate, by the owner, the predicate
    /// and the expression's signature, where the source names that node from another place
    /// too and the owner has another node of the same signature.
    pub stated_with: HashMap<(String, &'static str, String), u64>,
    /// What the walk states of the ontology, where its graph is wanted and not
    /// only the numbers ([`crate::io::rdf_graph`]).
    recording: Option<Recording>,
    /// The individuals of the ontology's signature, where the graph is wanted.
    individuals: std::collections::HashSet<String>,
    /// Debug: genid → description, populated only within `debug_lo..debug_hi`.
    pub debug: HashMap<u64, String>,
    debug_lo: u64,
    debug_hi: u64,
    /// Whether a node belongs to the graph that numbers it, and an expression that a
    /// later graph names too takes another there, as one that another axiom of the
    /// same graph states does. An axiom is then in the graph of each entity it is
    /// about.
    nodes_of_one_graph: bool,
    /// The anonymous individuals called by the number of their node in such a graph.
    called: std::collections::HashSet<String>,
    /// The nodes of the graph being made that are called by their numbers: those
    /// individuals, and each axiom whose annotations are annotated.
    called_nodes: rustc_hash::FxHashSet<u64>,
    /// The node of each annotated annotation of the graph being made, where each graph
    /// numbers its own nodes: every axiom of it with such an annotation has that one.
    annotated_annotations: HashMap<Annotation<RcStr>, u64>,
    /// The number of the next node of a statement that the other nodes are numbered
    /// without ([`Self::out_of_count`]).
    uncounted: u64,
    /// [`crate::model::Model::one_target`].
    one_target: std::collections::HashSet<(String, String)>,
    /// If set, the counter value at the start of each owning entity (owner → id).
    pub entity_start: HashMap<String, u64>,
    trace: Option<String>,
    cur_owner: String,
    /// Per-entity interning of anonymous class expressions by structural
    /// signature: a blank node shared between two of a class's axioms (the relax
    /// pattern — a differentia asserted both in the `EquivalentClasses`
    /// intersection and as a `SubClassOf`) is ONE object, so it takes ONE genid
    /// and renders as a shared `rdf:nodeID`. Reset per entity; structurally-equal
    /// CEs in DIFFERENT classes are distinct source nodes.
    intern: HashMap<String, u64>,
    /// Signatures already given a genid by a `SubClassOf` super in this entity.
    /// Two `SubClassOf` axioms over a structurally-equal anonymous super are ONE
    /// blank node — the writer emits the edge once — so the second must reuse
    /// rather than burn a counter value. `span_gaps` makes this routine: it adds a
    /// plain twin of every annotated `∃R.X` super, and allocating for both instead
    /// of reusing drifts the counter ~10,668 ids past the right value over
    /// `mondo-base.owl`, shifting every later genid in the file. Kept separate from
    /// `intern`, which also holds equiv-intersection operands that a BARE super must
    /// NOT reuse.
    sub_sigs: std::collections::HashSet<String>,
    /// Signature hashes that shared ONE blank node in the RDF this model came from,
    /// carried across a hand-over in OFN (`Model::shared_anon`). Structural equality
    /// alone cannot decide this — see the note on that field.
    carried_shared: std::collections::HashSet<u64>,
    /// True when THIS owner's RDF source referenced one `rdf:nodeID` twice — see
    /// [`crate::model::Model::owl_shared_owners`]. Without that evidence an
    /// annotated axiom gets its own blank node.
    owner_shared_in_source: std::collections::HashSet<String>,
    /// The `equivalentClass` and `disjointWith` analogue of `sub_sigs`: the node
    /// of each anonymous object an equivalence or disjointness stated, keyed by
    /// predicate, subject and object. An equal statement names that node; an
    /// equivalence and a disjointness over one structure are two statements, of
    /// a node each.
    eq_sigs: HashMap<String, Option<u64>>,
    /// Signatures contributed by an axiom that repeats one structure inside itself
    /// (`has_shared_structure`). Each occurrence is a fresh object with a node of
    /// its own, so no later axiom may reuse them.
    desharded_sigs: std::collections::HashSet<String>,
    /// Signature -> id for the expressions `spanGaps` re-linked from one source
    /// object (see [`crate::model::Model::span_shared`]). NOT reset per entity:
    /// the same object is referenced by several classes, so it takes one id, and
    /// each entity referring to it once still renders it inline.
    /// group id -> the blank node that group's re-links all take.
    /// Keyed by the span gap AND the expression's structure. A gap is re-linked
    /// from one source object, but two DIFFERENT expressions can be re-linked
    /// from the same one; keying on the gap alone handed the second the first's
    /// node, so an equivalence's intersection took a restriction's id and its own
    /// body was never written.
    span_intern: std::collections::HashMap<(u64, String), u64>,
    /// Document-shared structures (`shared_key`) -> the node the FIRST owner
    /// allocated; later owners' references resolve here rather than allocating.
    doc_shared_intern: std::collections::HashMap<String, u64>,
    /// `owner\u{1}signature` of each re-linked superclass -> its group.
    span_shared: std::collections::HashMap<String, u64>,
    /// `owner\u{1}key` -> group for nodes the source shared across classes.
    cross_shared: std::collections::HashMap<String, u64>,
    /// Whether `cross_shared` has nodes that axioms hold
    /// ([`shared_key::is_held_by_an_axiom`]), and a node keeps its number from one graph to
    /// the next.
    held_by_axioms: bool,
    /// The axiom being translated, as the holder of such a node.
    holder: Option<String>,
    /// Whether the axiom being translated has one structure twice, so that no node of it is
    /// one the source names from another place ([`has_shared_structure`]).
    copied_whole: bool,
    /// group -> the node of the atom that several rules have.
    atom_nodes: std::collections::HashMap<u64, u64>,
    /// Group of the re-link currently being translated, if any.
    span_pending: Option<u64>,
    /// Cross-owner group whose member is currently being translated, if any, and whether it
    /// is a group of the owner's: else one axiom alone is known to hold the member.
    cross_pending: Option<(u64, bool)>,
    /// group -> its allocated blank node, first member allocates.
    cross_intern: std::collections::HashMap<u64, u64>,
    /// The last graph each node of a group was stated in ([`Self::state_again`]).
    stated_in: std::collections::HashMap<u64, u64>,
    /// `Model::shared_occurrences`: per axiom, the expressions in it that are
    /// one object with every other recorded occurrence.
    shared_occurrences: HashMap<u64, Vec<crate::model::SharedNode>>,
    /// The shared occurrences of the axiom being translated: signature hash to
    /// group.
    axiom_shared: HashMap<u64, u64>,
    /// Whether `OM_SUBTREE_DEBUG` asks for every shared-occurrence event.
    subtree_debug: bool,
    /// For each shared group translated so far: its node, and the graph
    /// (`graph_seq`) that last reached it.
    subtree_nodes: HashMap<u64, (u64, u64)>,
    /// The graph being translated. Each entity's block is one graph, and so is
    /// each general axiom: an object reached again within a graph is not
    /// translated again, while the next graph re-walks it and re-spends its
    /// list cells around the nodes it already has.
    graph_seq: u64,
    /// How many times each carried-provenance signature has already been reused in
    /// this entity. `relax` derives ONE super from ONE equivalence operand, so the
    /// pair is one object and one id; a third structurally-equal occurrence is a
    /// separate object. Keyed by signature, reset per entity.
    carried_used: std::collections::HashSet<String>,
    /// True while translating an `EquivalentClasses` object: its direct
    /// intersection operands are recorded into `intern` so a later `SubClassOf`
    /// super can reuse them (the relax pattern). Only equiv operands are
    /// recorded — an inline `SubClassOf` restriction is NOT a reuse target.
    record_operands: bool,
    /// Signatures whose intern id was minted by a NESTED operand walk (an
    /// equivalence intersection member) rather than by an axiom-level target.
    /// A `SubClassOf` super never takes such a node: each axiom owns its
    /// expression's blank node, so the super mints a fresh one and the operand
    /// keeps rendering inline. Cleared for a signature once an axiom-level
    /// target claims it with its own id.
    operand_minted: std::collections::HashSet<String>,
    pub reuse_count: u64,
    /// Ablation: how many times each reuse clause fired (sub_sigs, carried
    /// provenance, wildcard, shared_key). Clauses overlap.
    pub by_clause: [u64; 4],
    /// Times reuse was REQUESTED but the id was not in `intern`, so a fresh node was
    /// allocated anyway — a reuse gate set without the `intern` entry it resolves
    /// through fails silently this way, doing nothing at all.
    /// A non-zero value here is a bug, and its size should track the counter drift.
    pub reuse_miss: u64,
    /// Of `reuse_miss`, those where this entity had ALREADY allocated a node for the
    /// same signature — i.e. genuine failures, not the legitimate first allocation.
    pub reuse_miss_repeat: u64,
    /// Anonymous expressions allocated a SECOND node within one entity on the
    /// `reuse = false` path — never counted by `reuse_miss`, which only sees
    /// reuse-requested calls. This is where the "a bare super must not reuse an
    /// equiv operand" rule sends things, so it is the one remaining place a
    /// duplicate allocation can happen silently.
    pub dup_alloc: u64,
    /// The duplicate allocations themselves (owner, signature), for ablation.
    pub dup_log: Vec<(String, String)>,
    /// Signatures allocated so far in this entity (reset per entity), to tell a
    /// first-occurrence miss from a repeat one.
    seen_sigs: std::collections::HashSet<String>,
    pub reuse_log: Vec<(String, u64)>,
    /// Diagnostic: (owner, signature) for each reuse request that missed while the
    /// entity had already allocated a node for that structure.
    pub miss_log: Vec<(String, String)>,
    /// For each owning entity IRI, the reified `owl:Axiom` nodes of its annotated
    /// axioms, as (signature, genid) in creation order. The signature matches
    /// `owlrdf::reif_signature` (annotatedProperty ⊕ annotatedTarget) so the writer
    /// can attach each rendered reification block to its genid and sort the blocks
    /// by genid STRING — root anonymous nodes are ordered lexicographically on
    /// `_:genidN`, so a digit-length boundary (`genid10000` before `genid9999`)
    /// reorders the blocks.
    pub reif: HashMap<String, Vec<(String, u64)>>,
    /// The genid of each SWRL rule's `swrl:Imp` node, in the order the rules are
    /// numbered (the natural order of axioms). The Rules section is emitted in the order
    /// those ids sort AS STRINGS, so `genid1000` precedes `genid868` and an id
    /// range crossing a power of ten rotates the whole section — which is why the
    /// writer cannot order the rules without first running this pass.
    pub rule_ids: Vec<u64>,
    /// Every reified axiom node whose annotations carry annotations of their
    /// own, with those annotations and the `owl:Annotation` nodes they take.
    pub nested: HashMap<u64, NestedAnnotations>,
    /// The ontology's annotations that carry annotations of their own, each
    /// with the `owl:Annotation` nodes it takes.
    pub ontology_nested: Vec<(Annotation<RcStr>, Vec<u64>)>,
    /// For each general axiom some of whose nodes are in `nested`, by its
    /// `axiom_identity`, those nodes.
    pub general_nested: HashMap<u64, Vec<u64>>,
    /// For each annotated general axiom, by its `axiom_identity`, the nodes it
    /// shares between the statement it makes and its reification: the
    /// anonymous expression named by both the edge and `owl:annotatedTarget`.
    pub general_shared: HashMap<u64, Vec<u64>>,
    /// For each annotated general axiom, by its `axiom_identity`, the node of
    /// the `owl:Axiom` that reifies it.
    pub general_reif: HashMap<u64, u64>,
    /// For each annotated equivalence or sameness of three or more members, by its
    /// `axiom_identity`, the nodes of the `owl:Axiom`s that reify its pairs: each by the
    /// place of the pair's first member among the ordered members.
    pub chain_reif: HashMap<(u64, usize), u64>,
    /// Each pair of those axioms, annotated or not, that an axiom before it states in the
    /// same graph, where its object is anonymous: the object is that axiom's node, the first
    /// of the two, and as the subject of the next pair, where there is one, a node of its
    /// own, the second.
    pub chain_stated: HashMap<(u64, usize), (u64, Option<u64>)>,
    /// The general axiom being numbered, by its `axiom_identity`, and how deep
    /// the axioms being translated are nested in it: the axioms it reaches
    /// through anonymous individuals are translated inside it.
    general_reif_for: Option<u64>,
    axiom_depth: usize,
    /// The node of each anonymous object the graph being numbered has stated
    /// with a subject and a predicate, by the three: a later statement of an
    /// equal object with the same subject and predicate — an axiom that differs
    /// from an earlier one only in its annotations — names that node and
    /// translates nothing of its object.
    twins: HashMap<String, Option<u64>>,
    /// The `axiom_identity` of every axiom whose annotations of annotations
    /// are in `nested`.
    pub nested_axioms: std::collections::HashSet<u64>,
    /// The `axiom_identity` of the axiom being numbered, when its annotations
    /// carry annotations of their own.
    cur_axiom: Option<u64>,
    /// The signature of the expression the axiom being translated states, where the axiom
    /// has a node in common with another.
    stating: Option<(&'static str, String)>,
    /// The axioms about each anonymous individual, in the order they are
    /// numbered where it is first reached: those it is the subject of — a class
    /// assertion, a property assertion or negative assertion, a sameness or
    /// difference it is a member of — then the annotation assertions about it.
    anon_axioms: HashMap<String, Vec<(u64, AnnotatedComponent<RcStr>)>>,
    /// The `axiom_identity` of every axiom in `anon_axioms`.
    reachable: std::collections::HashSet<u64>,
    /// Those of them already numbered.
    reached: std::collections::HashSet<u64>,
    /// The anonymous individuals being reached, innermost last.
    reaching: Vec<String>,
    /// For each axiom in `anon_axioms` (by `axiom_identity`), the graph it is
    /// numbered in: the graph that first reaches its individual.
    pub anon_home: HashMap<u64, String>,
    /// The kind of thing each of those graphs is about, where it is an entity's.
    pub anon_home_kind: HashMap<u64, Kind>,
    /// The axioms of `anon_home`, in the order they were numbered.
    pub anon_order: Vec<u64>,
    /// The place of each axiom of `anon_home`, and of each other sameness and difference of
    /// individuals, among those the pass has numbered, by its `axiom_identity`.
    pub places: HashMap<u64, usize>,
    /// The node of each anonymous individual.
    pub anon_ids: HashMap<String, u64>,
    /// For each axiom that names an anonymous individual (by
    /// `axiom_identity`), the nodes of its reifications, or of the negative
    /// assertion or `owl:AllDifferent` it is, in order.
    pub anon_reif: HashMap<u64, Vec<u64>>,
    /// Whether any axiom names an anonymous individual.
    anon_present: bool,
    /// The natural order of the document's objects, in which the axioms whose
    /// hashes order the pairs of a sameness store their sets.
    order: crate::io::natural_order::NaturalOrder,
    /// The graph being numbered: an entity's IRI, [`HEADER_GRAPH`],
    /// [`ANON_GRAPH`] and an individual, [`GENERAL_GRAPH`] and an axiom's
    /// identity, or [`RULES_GRAPH`].
    pub cur_graph: String,
    /// The kind the entity of that graph is, which an IRI that is only annotated has not.
    cur_kind: Option<Kind>,
    /// The graphs, in the order they are numbered and written.
    pub graphs: Vec<String>,
    /// For each graph and anonymous individual, how many of the graph's
    /// statements have the individual as their object.
    pub anon_objects: HashMap<(String, String), u32>,
    /// The first node of each general axiom, by its `axiom_identity`: the
    /// root of its graph.
    pub general_root: HashMap<u64, u64>,
    /// The node of each `owl:AllDisjointProperties` axiom, by its
    /// `axiom_identity`.
    pub all_disjoint_node: HashMap<u64, u64>,
    /// The node of the class expression of each annotated class assertion of
    /// an anonymous class about an anonymous individual, by its
    /// `axiom_identity`.
    pub anon_ce: HashMap<u64, u64>,
    /// The axiom being numbered, when it names an anonymous individual.
    cur_anon_axiom: Option<u64>,
    /// The anonymous individuals that are graphs of their own, in the order
    /// the anonymous section states them.
    pub anon_roots: Vec<String>,
    /// The nodes annotated annotations have taken, in the order numbered.
    annotation_nodes: Vec<u64>,
    /// Whether the statements being numbered are the reifications of annotated
    /// assertions on an inverse property, numbered after every other node: an
    /// individual they name is defined where the rest of the document names it,
    /// so they count toward no graph's objects.
    restating: bool,
}

/// The annotations on one node that carry annotations of their own: each
/// such annotation is an `owl:Annotation` node, and `ids` are those nodes in
/// the order they were numbered — an annotation before the ones on it, the
/// annotations of a node in order.
#[derive(Clone, Debug, Default)]
pub struct NestedAnnotations {
    pub anns: std::collections::BTreeSet<Annotation<RcStr>>,
    pub ids: Vec<u64>,
    /// The nodes of the later pairs of an axiom written as pairs, in order:
    /// its pairs carry the same annotations, which are one set of nodes, each
    /// annotating every pair.
    pub sources: Vec<u64>,
    /// The axiom that has the annotations, for the order they are in.
    pub of: crate::io::stated_order::Annotated,
}

impl Genids {
    /// The axioms about anonymous individuals that no graph reached.
    pub fn unreached(&self) -> impl Iterator<Item = u64> + '_ {
        self.reachable.iter().copied().filter(|k| !self.reached.contains(k))
    }

    /// Whether the axiom `key` is about an anonymous individual, and numbered
    /// where the individual is first reached.
    pub fn is_reachable(&self, key: u64) -> bool {
        self.reachable.contains(&key)
    }

    /// Start numbering the graph `key`.
    fn begin_graph(&mut self, key: String) {
        self.graphs.push(key.clone());
        self.cur_graph = key;
        self.cur_kind = None;
        self.twins.clear();
        if self.nodes_of_one_graph {
            self.subtree_nodes.clear();
            self.span_intern.clear();
            self.cross_intern.clear();
            self.doc_shared_intern.clear();
            self.seen_anon.clear();
            self.anon_ids.clear();
            self.reached.clear();
            self.called_nodes.clear();
            self.annotated_annotations.clear();
        }
    }

    /// Number the nodes that `f` takes apart from every other, after them.
    fn out_of_count<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> T {
        std::mem::swap(&mut self.counter, &mut self.uncounted);
        let made = f(self);
        std::mem::swap(&mut self.counter, &mut self.uncounted);
        made
    }

    /// The node of a literal.
    fn literal(&self, l: &Literal<RcStr>) -> Node {
        if self.nodes_of_one_graph {
            Node::Literal(l.clone())
        } else {
            Node::of_literal(l)
        }
    }

    /// State the ontology's header but for its annotations: its type, its
    /// version and what it imports; its node.
    fn state_header(&mut self, model: &Model) -> Node {
        let mut ids = model.ont.iter().filter_map(|ac| match &ac.component {
            Component::OntologyID(id) => Some(id),
            _ => None,
        });
        let id = ids.next();
        let node = match id.and_then(|id| id.iri.as_ref()) {
            Some(iri) => Node::Iri(iri.underlying()),
            None => Node::Blank(1),
        };
        if self.recording.is_none() {
            return node;
        }
        self.state_type(&node, "http://www.w3.org/2002/07/owl#Ontology");
        if let Some(version) = id.and_then(|id| id.viri.as_ref()) {
            self.state(&node, "http://www.w3.org/2002/07/owl#versionIRI", &Node::Iri(version.underlying()));
        }
        let mut imports: Vec<RcStr> = model
            .ont
            .iter()
            .filter_map(|ac| match &ac.component {
                Component::Import(i) => Some(i.0.underlying()),
                _ => None,
            })
            .collect();
        imports.sort_by(|a, b| crate::owlapi_hash::iri_cmp(a, b));
        for import in imports {
            self.state(&node, "http://www.w3.org/2002/07/owl#imports", &Node::Iri(import));
        }
        node
    }

    /// State the `annotations` of the ontology, `ontology`, in the graph of the header,
    /// and what the axioms that name an anonymous individual among their values say.
    /// The annotations of those annotations are no part of it where
    /// [`Behaviour::HeaderAnnotationsLoseTheirOwn`].
    fn state_ontology_annotations(&mut self, model: &Model, ontology: &Node, mut annotations: Vec<&Annotation<RcStr>>) {
        annotations.sort_by(|a, b| {
            crate::owlapi_hash::iri_cmp(a.ap.0.as_ref(), b.ap.0.as_ref())
                .then_with(|| crate::io::owlfunc::cmp_annotation_value(&a.av, &b.av))
        });
        for a in annotations {
            if let AnnotationValue::AnonymousIndividual(x) = &a.av {
                self.translate_anonymous(x.0.as_ref());
            }
            let value = self.value_node(&a.av);
            self.state_by(ontology, &a.ap.0.underlying(), &value);
            if !a.ann.is_empty() && !Behaviour::HeaderAnnotationsLoseTheirOwn.is_reproduced() {
                self.annotated_annotations.clear();
                let mark = self.annotation_nodes.len();
                let _written = crate::io::stated_order::writing_ontology_annotation(a);
                self.translate_annotation(ontology, a);
                // One whose own annotations are annotated is named by each of those.
                let nodes = self.annotation_nodes.split_off(mark);
                if nodes.len() > 1 {
                    self.called_nodes.extend(nodes);
                }
            }
            if let AnnotationValue::AnonymousIndividual(x) = &a.av {
                let mut naming: Vec<&AnnotatedComponent<RcStr>> = model
                    .ont
                    .iter()
                    .filter(|ac| !matches!(ac.component, Component::OntologyAnnotation(_)))
                    .filter(|ac| referenced_anonymous(ac).iter().any(|named| named == x.0.as_ref()))
                    .collect();
                naming.sort_by(|a, b| cmp_annotated_axiom(a, b));
                for ac in naming {
                    self.translate_axiom("", ac);
                }
            }
        }
    }

    /// The graph being made is whole: hand it on to whoever reads graphs, or write
    /// it, from `root` where it is about a node, and hand what is written on once
    /// there is a good deal of it.
    fn end_graph(&mut self, root: Option<&str>, to: &mut Reader) {
        const AT_ONCE: usize = 4096;
        let Some(r) = &mut self.recording else { return };
        let root = root.map(|iri| Node::Iri(RcStr::from(iri)));
        match to {
            Reader::Graphs(to) => {
                r.hand_on(&self.cur_graph, self.cur_kind, root.into_iter().collect(), &self.called_nodes, to)
            }
            Reader::Statements(to) => {
                r.finish(root);
                if r.statements.len() >= AT_ONCE {
                    to(std::mem::take(&mut r.statements));
                }
            }
            Reader::Nobody => {}
        }
    }

    /// State `s p o`, `p` being an IRI of the vocabulary.
    fn state(&mut self, s: &Node, p: &'static str, o: &Node) {
        if let Some(r) = &mut self.recording {
            let p = r.iri(p);
            r.state(s, &p, o);
        }
    }

    /// State `s p o`.
    fn state_by(&mut self, s: &Node, p: &RcStr, o: &Node) {
        if let Some(r) = &mut self.recording {
            r.state(s, p, o);
        }
    }

    /// State the type of `s`, an IRI of the vocabulary.
    fn state_type(&mut self, s: &Node, class: &'static str) {
        if let Some(r) = &mut self.recording {
            let (p, class) = (r.iri(P_TYPE), r.iri(class));
            r.state(s, &p, &Node::Iri(class));
        }
    }

    /// The node of a named entity, typed where the ontology names it and
    /// declares it nowhere.
    fn entity(&mut self, kind: Kind, iri: &horned_owl::model::IRI<RcStr>) -> Node {
        let node = Node::Iri(iri.underlying());
        if self.recording.as_ref().is_some_and(|r| r.untyped.contains(&(kind, iri.to_string()))) {
            self.state_type(&node, kind.type_iri());
        }
        node
    }

    /// The node of a class expression numbered `id`, or named.
    fn ce_node(&mut self, ce: &CE<RcStr>, id: Option<u64>) -> Node {
        match ce {
            CE::Class(c) => self.entity(Kind::Class, &c.0),
            _ => Node::Blank(id.unwrap_or(0)),
        }
    }

    /// The node of a data range numbered `id`, or named.
    fn dr_node(&mut self, dr: &horned_owl::model::DataRange<RcStr>, id: Option<u64>) -> Node {
        match dr {
            horned_owl::model::DataRange::Datatype(d) => self.entity(Kind::Datatype, &d.0),
            _ => Node::Blank(id.unwrap_or(0)),
        }
    }

    /// State an RDF list of `members` over `cells`, both in list order, each
    /// cell of type `class`; the list's node.
    fn state_list(&mut self, cells: &[u64], members: &[Node], class: &'static str) -> Node {
        let Some(r) = &mut self.recording else { return Node::Blank(0) };
        let (first, rest) = (r.iri("http://www.w3.org/1999/02/22-rdf-syntax-ns#first"), r.iri("http://www.w3.org/1999/02/22-rdf-syntax-ns#rest"));
        let mut list = Node::Iri(r.iri("http://www.w3.org/1999/02/22-rdf-syntax-ns#nil"));
        let (p, class) = (r.iri(P_TYPE), Node::Iri(r.iri(class)));
        for (cell, member) in cells.iter().zip(members).rev() {
            let cell = Node::Blank(*cell);
            r.state(&cell, &p, &class);
            r.state(&cell, &first, member);
            r.state(&cell, &rest, &list);
            list = cell;
        }
        list
    }

    /// State the node `rid` as the reification of `s p o`.
    fn state_reification(&mut self, rid: u64, s: &Node, p: &str, o: &Node) {
        if self.recording.is_none() {
            return;
        }
        let rid = Node::Blank(rid);
        self.state_type(&rid, "http://www.w3.org/2002/07/owl#Axiom");
        self.state(&rid, "http://www.w3.org/2002/07/owl#annotatedSource", s);
        self.state(&rid, "http://www.w3.org/2002/07/owl#annotatedProperty", &Node::Iri(RcStr::from(p)));
        self.state(&rid, "http://www.w3.org/2002/07/owl#annotatedTarget", o);
    }

    /// An IRI of the vocabulary, as a predicate.
    fn iri(&mut self, iri: &str) -> RcStr {
        RcStr::from(iri)
    }

    /// A statement of the current graph has the individual `i` as its object.
    fn object(&mut self, i: &Individual<RcStr>) {
        if let Individual::Anonymous(a) = i {
            self.object_anon(a.0.as_ref());
        }
    }

    fn object_anon(&mut self, x: &str) {
        if !self.restating {
            *self.anon_objects.entry((self.cur_graph.clone(), x.to_string())).or_default() += 1;
        }
    }

    /// The next id for an anonymous node.
    fn fresh(&mut self) -> u64 {
        let v = self.counter;
        self.counter += 1;
        if self.trace.as_deref() == Some(self.cur_owner.as_str()) {
            eprintln!("  [trace {}] genid{v}", self.cur_owner);
        }
        v
    }

    /// The next id for an RDF list cell. A cell belongs to one rendering of one
    /// collection: every rendering takes new cells around whatever nodes it
    /// reuses.
    fn fresh_cell(&mut self) -> u64 {
        let v = self.counter;
        self.counter += 1;
        if self.trace.as_deref() == Some(self.cur_owner.as_str()) {
            eprintln!("  [trace {}] genid{v}", self.cur_owner);
        }
        v
    }

    fn note(&mut self, id: u64, desc: impl FnOnce() -> String) {
        if id >= self.debug_lo && id < self.debug_hi {
            self.debug.insert(id, desc());
        }
    }
}

/// An RDF list as the walk numbers it: its cells and what they hold, both in
/// list order. The members are taken only where the graph is wanted.
#[derive(Default)]
struct CellsAndMembers {
    cells: Vec<u64>,
    members: Vec<Node>,
}

/// Is this data range the datatype of every literal, which a cardinality over
/// any value leaves unsaid?
fn is_any_literal(dr: &horned_owl::model::DataRange<RcStr>) -> bool {
    matches!(dr, horned_owl::model::DataRange::Datatype(d)
        if d.0.as_ref() == "http://www.w3.org/2000/01/rdf-schema#Literal")
}

/// Is this class expression the named class `owl:Thing`?
fn is_thing(ce: &CE<RcStr>) -> bool {
    matches!(ce, CE::Class(c) if c.0.as_ref() == OWL_THING)
}

impl Genids {
    /// Translate an object-property expression's own node, if anonymous: an
    /// `ObjectInverseOf` becomes a blank node (`_ owl:inverseOf P`).
    fn translate_ope(&mut self, ope: &OPE<RcStr>) -> Node {
        match ope {
            OPE::InverseObjectProperty(_) => {
                let id = self.fresh();
                self.ope_node(ope, id)
            }
            OPE::ObjectProperty(p) => self.entity(Kind::ObjectProperty, &p.0),
        }
    }

    /// The node of a property expression, stated where it is an inverse, which
    /// is numbered `id`.
    fn ope_node(&mut self, ope: &OPE<RcStr>, id: u64) -> Node {
        match ope {
            OPE::ObjectProperty(p) => self.entity(Kind::ObjectProperty, &p.0),
            OPE::InverseObjectProperty(p) => {
                let node = Node::Blank(id);
                let named = self.entity(Kind::ObjectProperty, &p.0);
                self.state(&node, P_INVERSE_OF, &named);
                node
            }
        }
    }

    fn translate_individual(&mut self, ind: &Individual<RcStr>) -> Node {
        match ind {
            Individual::Anonymous(a) => self.translate_anonymous(a.0.as_ref()),
            Individual::Named(i) => self.entity(Kind::NamedIndividual, &i.0),
        }
    }

    /// An anonymous individual's node, taken where the individual first appears.
    fn translate_anonymous(&mut self, id: &str) -> Node {
        if self.seen_anon.insert(id.to_string()) {
            let node = self.fresh();
            self.anon_ids.insert(id.to_string(), node);
            if self.called.contains(id) {
                self.called_nodes.insert(node);
            }
        }
        Node::Blank(self.anon_ids.get(id).copied().unwrap_or(0))
    }

    /// The node of an annotation's value.
    fn value_node(&mut self, value: &AnnotationValue<RcStr>) -> Node {
        match value {
            AnnotationValue::IRI(i) => Node::Iri(i.underlying()),
            AnnotationValue::Literal(l) => self.literal(l),
            AnnotationValue::AnonymousIndividual(a) => {
                Node::Blank(self.anon_ids.get(a.0.as_ref()).copied().unwrap_or(0))
            }
        }
    }

    /// Reach the anonymous individual `x` in the graph being numbered: every
    /// axiom about it not yet numbered is numbered here, but `from`, the axiom
    /// that reached it.
    fn reach(&mut self, x: &str, from: Option<u64>) {
        if self.reaching.iter().any(|r| r == x) {
            return;
        }
        let Some(axioms) = self.anon_axioms.get(x).cloned() else { return };
        self.reaching.push(x.to_string());
        let owner = self.cur_owner.clone();
        for (key, ac) in &axioms {
            if Some(*key) != from {
                self.translate_axiom(&owner, ac);
            }
        }
        self.reaching.pop();
    }

    /// An RDF list of class expressions — cells built from the LAST sorted element
    /// to the first; each cell takes an id, then its element is translated. When
    /// `record`, each anonymous operand's genid is recorded for later
    /// `SubClassOf`-super reuse.
    fn translate_ce_list(&mut self, ops: &[CE<RcStr>], record: bool) -> CellsAndMembers {
        let sorted = ordered_ces(ops);
        let mut list = CellsAndMembers::default();
        for i in (0..sorted.len()).rev() {
            list.cells.insert(0, self.fresh_cell()); // list cell
            // A conjunction LEAF is a reuse target however deeply it is nested.
            // `relax` flattens nested conjunctions, so `X ≡ A ⊓ (∃r.B ⊓ ∃s.C)`
            // derives `X ⊑ ∃r.B` and `X ⊑ ∃s.C` from the very objects inside the
            // INNER intersection: those are one blank node each, shared with the
            // equivalence. Re-armed per element because translating one consumes
            // the flag, and cleared after so a restriction FILLER — which relax
            // never reaches — cannot record.
            self.record_operands = record;
            let oid = self.translate_inner(sorted[i]);
            self.record_operands = false;
            if record {
                if let Some(oid) = oid {
                    let sig = ce_sig(sorted[i]);
                    if !self.intern.contains_key(&sig) {
                        self.operand_minted.insert(sig.clone());
                    }
                    self.intern.entry(sig).or_insert(oid);
                }
            }
            if self.recording.is_some() {
                let member = self.ce_node(sorted[i], oid);
                list.members.insert(0, member);
            }
        }
        list
    }

    /// Spend the RDF list cells of an expression whose blank node id was REUSED
    /// rather than freshly allocated.
    ///
    /// A reused id belongs to the expression NODE, which is one object for the
    /// whole document, so re-rendering an expression already seen hands back its
    /// old id. Its RDF list cells are not shared that way: a cell exists only as
    /// part of this rendering of this collection, so the expression is walked
    /// again and every cell takes a NEW id on every entity that renders it.
    /// Skipping them leaves the counter one id per collection cell per entity
    /// behind, invisible until two ids inside one entity straddle a digit-length
    /// boundary (`genid10000` sorts before `genid9999`) and the `owl:Axiom` blocks
    /// come out swapped.
    ///
    /// The expression is stated again in the graph being made, around the same
    /// node, numbered `id`, and the same nodes in it.
    fn spend_list_cells(&mut self, ce: &CE<RcStr>, id: u64) {
        let parts = self.recording.as_ref().and_then(|r| r.parts.get(&id)).cloned().unwrap_or_default();
        let part = |i: usize| match parts.get(i) {
            Some(Node::Blank(n)) => *n,
            _ => 0,
        };
        let mut cells = Vec::new();
        match ce {
            CE::ObjectIntersectionOf(ops) | CE::ObjectUnionOf(ops) => {
                // The list walks tail to head, translating each element between
                // cells, so a nested collection interleaves here too.
                let sorted = ordered_ces(ops);
                for i in (0..sorted.len()).rev() {
                    cells.insert(0, self.fresh_cell());
                    self.spend_inner_cells(sorted[i], part(i));
                }
            }
            CE::ObjectOneOf(inds) => {
                for _ in ordered_individuals(inds) {
                    cells.insert(0, self.fresh());
                }
            }
            CE::ObjectSomeValuesFrom { bce, .. } | CE::ObjectAllValuesFrom { bce, .. } => {
                self.spend_inner_cells(bce, part(1))
            }
            CE::ObjectMinCardinality { bce, .. }
            | CE::ObjectMaxCardinality { bce, .. }
            | CE::ObjectExactCardinality { bce, .. } => {
                if !is_thing(bce) {
                    self.spend_inner_cells(bce, part(1));
                }
            }
            CE::ObjectComplementOf(b) => self.spend_inner_cells(b, part(0)),
            _ => {}
        }
        self.state_ce(ce, id, parts, &cells);
    }

    /// [`Self::spend_list_cells`] of an expression inside another, numbered `id` where
    /// the graph is recorded. One the source names from another place too spends them
    /// once in a graph.
    fn spend_inner_cells(&mut self, ce: &CE<RcStr>, id: u64) {
        let node = self.group_inside(ce).and_then(|g| {
            self.span_intern.get(&(g, ce_sig(ce))).or_else(|| self.cross_intern.get(&g)).copied()
        });
        match node {
            Some(node) => {
                self.state_again(ce, node);
                self.hold_inside(ce, node);
                self.hold_nodes_of(ce);
            }
            None => self.spend_list_cells(ce, id),
        }
    }

    /// The group of `ce`, inside another expression of the current entity, where the
    /// source names its node from another place too.
    fn group_inside(&self, ce: &CE<RcStr>) -> Option<u64> {
        if self.cross_shared.is_empty() || self.copied_whole {
            return None;
        }
        let inside = self.cross_shared.get(&shared_key::inside(&self.cur_owner, &shared_key::of(ce)?));
        inside.copied().or_else(|| self.group_of_the_axiom(ce))
    }

    /// The axiom `c` as the holder of nodes it has in common with others. One that has one
    /// structure twice has none ([`has_shared_structure`]).
    fn as_holder(&self, c: &Component<RcStr>) -> Option<String> {
        if !self.held_by_axioms || self.copied_whole {
            return None;
        }
        shared_key::axiom(c)
    }

    /// The group of `ce`, which the axiom being translated holds, where a general axiom
    /// holds its node too.
    fn group_of_the_axiom(&self, ce: &CE<RcStr>) -> Option<u64> {
        let holder = self.holder.as_ref()?;
        self.cross_shared.get(&shared_key::held_by(holder, &shared_key::of(ce)?)).copied()
    }

    /// Reach the shared expression `ce`, numbered `id`, once more: a graph that did
    /// not have it states it again, with list cells of its own, and one that did
    /// has it already.
    fn state_again(&mut self, ce: &CE<RcStr>, id: u64) {
        if self.stated_in.insert(id, self.graph_seq) != Some(self.graph_seq) {
            self.spend_list_cells(ce, id);
        }
    }

    /// State the class expression `ce`, numbered `id`: its own statements over
    /// `parts`, the nodes they name — a restriction's property and its filler or
    /// value, a complement's class, a collection's members — and the `cells` of
    /// its collection.
    fn state_ce(&mut self, ce: &CE<RcStr>, id: u64, parts: Vec<Node>, cells: &[u64]) {
        let collection = matches!(ce, CE::ObjectIntersectionOf(_) | CE::ObjectUnionOf(_) | CE::ObjectOneOf(_));
        if self.recording.is_none() || (parts.is_empty() && !collection) {
            return;
        }
        const CLASS: &str = "http://www.w3.org/2002/07/owl#Class";
        let node = Node::Blank(id);
        let restricts = |g: &mut Self, p: &'static str| {
            g.state_type(&node, "http://www.w3.org/2002/07/owl#Restriction");
            g.state(&node, "http://www.w3.org/2002/07/owl#onProperty", &parts[0]);
            if let Some(filler) = parts.get(1) {
                g.state(&node, p, filler);
            }
        };
        let counts = |g: &mut Self, n: u32, qualified: &'static str, unqualified: &'static str, on: &'static str| {
            let count = g.recording.as_mut().map(|r| r.count(n));
            g.state_type(&node, "http://www.w3.org/2002/07/owl#Restriction");
            g.state(&node, "http://www.w3.org/2002/07/owl#onProperty", &parts[0]);
            let p = if parts.len() > 1 { qualified } else { unqualified };
            g.state(&node, p, &count.expect("a recording is being made"));
            if let Some(filler) = parts.get(1) {
                g.state(&node, on, filler);
            }
        };
        const SOME: &str = "http://www.w3.org/2002/07/owl#someValuesFrom";
        const ALL: &str = "http://www.w3.org/2002/07/owl#allValuesFrom";
        const VALUE: &str = "http://www.w3.org/2002/07/owl#hasValue";
        const ON_CLASS: &str = "http://www.w3.org/2002/07/owl#onClass";
        const ON_RANGE: &str = "http://www.w3.org/2002/07/owl#onDataRange";
        const MIN_Q: &str = "http://www.w3.org/2002/07/owl#minQualifiedCardinality";
        const MAX_Q: &str = "http://www.w3.org/2002/07/owl#maxQualifiedCardinality";
        const EXACT_Q: &str = "http://www.w3.org/2002/07/owl#qualifiedCardinality";
        const MIN: &str = "http://www.w3.org/2002/07/owl#minCardinality";
        const MAX: &str = "http://www.w3.org/2002/07/owl#maxCardinality";
        const EXACT: &str = "http://www.w3.org/2002/07/owl#cardinality";
        match ce {
            CE::Class(_) => {}
            CE::ObjectIntersectionOf(_) => {
                let list = self.state_list(cells, &parts, RDF_LIST);
                self.state(&node, "http://www.w3.org/2002/07/owl#intersectionOf", &list);
                self.state_type(&node, CLASS);
            }
            CE::ObjectUnionOf(_) | CE::ObjectOneOf(_) => {
                self.state_type(&node, CLASS);
                let list = self.state_list(cells, &parts, RDF_LIST);
                let p = match ce {
                    CE::ObjectUnionOf(_) => "http://www.w3.org/2002/07/owl#unionOf",
                    _ => "http://www.w3.org/2002/07/owl#oneOf",
                };
                self.state(&node, p, &list);
            }
            CE::ObjectComplementOf(_) => {
                self.state_type(&node, CLASS);
                self.state(&node, "http://www.w3.org/2002/07/owl#complementOf", &parts[0]);
            }
            CE::ObjectSomeValuesFrom { .. } | CE::DataSomeValuesFrom { .. } => restricts(self, SOME),
            CE::ObjectAllValuesFrom { .. } | CE::DataAllValuesFrom { .. } => restricts(self, ALL),
            CE::ObjectHasValue { .. } | CE::DataHasValue { .. } => restricts(self, VALUE),
            CE::ObjectHasSelf(_) => {
                restricts(self, VALUE);
                let truth = self.recording.as_mut().map(|r| r.truth()).expect("a recording is being made");
                self.state(&node, "http://www.w3.org/2002/07/owl#hasSelf", &truth);
            }
            CE::ObjectMinCardinality { n, .. } => counts(self, *n, MIN_Q, MIN, ON_CLASS),
            CE::ObjectMaxCardinality { n, .. } => counts(self, *n, MAX_Q, MAX, ON_CLASS),
            CE::ObjectExactCardinality { n, .. } => counts(self, *n, EXACT_Q, EXACT, ON_CLASS),
            CE::DataMinCardinality { n, .. } => counts(self, *n, MIN_Q, MIN, ON_RANGE),
            CE::DataMaxCardinality { n, .. } => counts(self, *n, MAX_Q, MAX, ON_RANGE),
            CE::DataExactCardinality { n, .. } => counts(self, *n, EXACT_Q, EXACT, ON_RANGE),
        }
        if let Some(r) = &mut self.recording {
            r.parts.insert(id, parts);
        }
    }

    fn translate_ind_list(&mut self, inds: &[Individual<RcStr>]) -> CellsAndMembers {
        // Individuals in a list are sorted; cells built back-to-front.
        let sorted = ordered_individuals(inds);
        let mut list = CellsAndMembers::default();
        for i in (0..sorted.len()).rev() {
            list.cells.insert(0, self.fresh_cell()); // list cell
            let member = self.translate_individual(sorted[i]);
            list.members.insert(0, member);
        }
        list
    }

    /// Translate a class expression, assigning this node's id first (if
    /// anonymous), then its children in the graph's triple order. Returns the node
    /// id if anonymous.
    fn translate_ce(&mut self, ce: &CE<RcStr>) -> Option<u64> {
        self.translate_ce_maybe_reuse(ce, false)
    }

    /// [`Self::translate_ce`] of an expression inside another. One the source names
    /// from another place too is that node.
    fn translate_inner(&mut self, ce: &CE<RcStr>) -> Option<u64> {
        self.span_pending = self.group_inside(ce);
        self.translate_ce(ce)
    }

    /// Translate a class expression. When `reuse` and this anonymous CE's
    /// structure was already created in this entity (an `EquivalentClasses`
    /// intersection operand — the relax differentia), reuse that genid: the shared
    /// source blank node is ONE object. Otherwise create a fresh node, recording
    /// its signature so a later `SubClassOf` super can reuse it.
    fn translate_ce_maybe_reuse(&mut self, ce: &CE<RcStr>, reuse: bool) -> Option<u64> {
        if matches!(ce, CE::Class(_)) {
            return None;
        }
        // A shared occurrence is one object however many axioms and owners
        // hold it, so it has one node. The graph that first reaches it
        // translates it; a later graph walks it again and spends its list cells
        // around the nodes it already has; the same graph reaching it twice
        // spends nothing.
        if !self.axiom_shared.is_empty() {
            let h = crate::io::anon_sig_hash(&ce_sig(ce));
            if let Some(&group) = self.axiom_shared.get(&h) {
                if let Some(&(id, graph)) = self.subtree_nodes.get(&group) {
                    if self.subtree_debug {
                        eprintln!(
                            "[subtree] reuse owner={} same_graph={} id={id} sig={}",
                            self.cur_owner,
                            graph == self.graph_seq,
                            &ce_sig(ce)[..ce_sig(ce).len().min(160)]
                        );
                    }
                    if graph != self.graph_seq {
                        // Reached again in a new graph: the node keeps its id,
                        // its own list cells are new, and its children are
                        // reached again in turn — each keeping its node, and
                        // each interned here so that an axiom derived from one
                        // of them resolves to it.
                        self.rewalk_children(ce, id);
                        self.subtree_nodes.insert(group, (id, self.graph_seq));
                    }
                    self.hold_inside(ce, id);
                    return Some(id);
                }
                // An axiom that says what an earlier one of the entity says, with other
                // annotations, makes one statement with it, of one node.
                let sig = ce_sig(ce);
                let stated = self.intern.get(&sig).copied().filter(|_| reuse && !self.operand_minted.contains(&sig));
                let id = match stated {
                    Some(id) => id,
                    None => self.translate_ce_fresh(ce)?,
                };
                if self.subtree_debug {
                    eprintln!(
                        "[subtree] first owner={} id={id} sig={}",
                        self.cur_owner,
                        &ce_sig(ce)[..ce_sig(ce).len().min(160)]
                    );
                }
                self.subtree_nodes.insert(group, (id, self.graph_seq));
                self.hold_inside(ce, id);
                return Some(id);
            }
        }
        // A cross-owner GROUP member (an ANNOTATED axiom whose target is one
        // minted object shared across owners) takes the group's node ahead of
        // every per-owner reuse rule: the per-owner intern may hold a bare
        // twin's own inline node, and the reification must not point there.
        if let Some((g, of_owner)) = self.cross_pending.take() {
            let id = match self.cross_intern.get(&g) {
                Some(&id) => {
                    self.state_again(ce, id);
                    id
                }
                None => {
                    // The group's node may already exist under another route: a
                    // BARE member at an earlier owner took it through the span
                    // path (keyed by group and structure), or this owner's own
                    // bare statement translated first and interned it. One
                    // object, one node: take it rather than minting a second.
                    let id = match self.span_intern.get(&(g, ce_sig(ce))) {
                        Some(&id) => {
                            self.state_again(ce, id);
                            id
                        }
                        None => match self.intern.get(&ce_sig(ce)).filter(|_| of_owner) {
                            Some(&id) => id,
                            None => self.translate_ce_fresh(ce)?,
                        },
                    };
                    self.stated_in.insert(id, self.graph_seq);
                    self.cross_intern.insert(g, id);
                    id
                }
            };
            return Some(id);
        }
        if self.trace.as_deref() == Some(self.cur_owner.as_str()) {
            eprintln!("  [trace {}] CE reuse={reuse} {}", self.cur_owner, &ce_sig(ce)[..ce_sig(ce).len().min(70)]);
        }
        if reuse {
            let sig_dbg = ce_sig(ce);
            if self.intern.get(&sig_dbg).is_none() {
                self.reuse_miss += 1;
                if self.seen_sigs.contains(&sig_dbg) {
                    self.reuse_miss_repeat += 1;
                    if self.miss_log.len() < 40000 {
                        self.miss_log.push((self.cur_owner.clone(), sig_dbg.clone()));
                    }
                }
            }
            if let Some(&id) = self.intern.get(&ce_sig(ce)).filter(|_| {
                // An operand-minted node is not a reuse target on structural
                // equality alone — each axiom owns its expression — but identity
                // evidence shares the node: carried provenance (relax made the
                // operand and the derived super one object), or the source
                // document referencing one `rdf:nodeID` from both positions.
                !self.operand_minted.contains(&ce_sig(ce))
                    || self.carried_shared.contains(&crate::io::anon_sig_hash(&ce_sig(ce)))
                    || self.source_shares(ce)
            }) {
                if self.trace.as_deref() == Some(self.cur_owner.as_str()) {
                    eprintln!("  [trace {}] REUSE-intern genid{id}", self.cur_owner);
                }
                self.reuse_count += 1;
                if self.reuse_log.len() < 20 {
                    self.reuse_log.push((self.cur_owner.clone(), id));
                }
                return Some(id);
            }
            // A node the source names from another place too, already allocated
            // earlier in the same owner.
            //
            // A `shared_key` names no owner, and `owner_shared_in_source` says only
            // that this owner holds such a node, so the id is kept under the owner
            // and the key: MONDO_0013920 and MONDO_0013921 each share a node with
            // themselves and each carry `predisposes_towards some MONDO_0100198`,
            // and those are two nodes. Which node several owners share is what
            // `cross_shared` says, by group.
            if let Some(k) = shared_key::of(ce).map(|k| format!("{}\u{1}{k}", self.cur_owner)) {
                if self.owner_shared_in_source.contains(&k[self.cur_owner.len() + 1..]) {
                    if let Some(&id) = self.doc_shared_intern.get(&k) {
                        if self.trace.as_deref() == Some(self.cur_owner.as_str()) {
                            eprintln!("  [trace {}] REUSE-doc genid{id}", self.cur_owner);
                        }
                        self.reuse_count += 1;
                        self.reused
                            .entry(self.cur_owner.clone())
                            .or_default()
                            .insert(ce_sig(ce));
                        return Some(id);
                    }
                }
            }
        }
        // Take an existing id for this structure without marking it shared, so
        // rendering is unaffected and only the counter moves. An expression
        // `spanGaps` re-linked from ONE source object is one blank node however
        // many classes now carry it. Take the id silently — it is not recorded as
        // "shared", because each entity references it once and so still renders it
        // inline.
        if let Some(g) = self.span_pending.take().or_else(|| self.group_of_the_axiom(ce)) {
            if let Some(&id) = self.span_intern.get(&(g, ce_sig(ce))) {
                if self.trace.as_deref() == Some(self.cur_owner.as_str()) {
                    eprintln!("  [trace {}] REUSE-span genid{id}", self.cur_owner);
                }
                self.state_again(ce, id);
                self.hold_inside(ce, id);
                self.hold_nodes_of(ce);
                return Some(id);
            }
            // A cross-owner group is ONE node whichever member reaches it first,
            // and its two members take different routes: an annotated member
            // interns under `cross_intern` (by group), a bare one here (by group
            // AND structure). Take the group's node when it already has one —
            // otherwise the bare member mints a second id, and that id is then
            // wasted, because the WRITER resolves the edge to the group's node
            // either way. Every later blank node moves along by one, which is the
            // whole of `merged-partonomy`'s renumbering.
            if let Some(&id) = self.cross_intern.get(&g) {
                if self.trace.as_deref() == Some(self.cur_owner.as_str()) {
                    eprintln!("  [trace {}] REUSE-cross-as-span genid{id}", self.cur_owner);
                }
                self.state_again(ce, id);
                self.span_intern.insert((g, ce_sig(ce)), id);
                self.hold_inside(ce, id);
                self.hold_nodes_of(ce);
                return Some(id);
            }
            let out = self.translate_ce_fresh(ce);
            if let Some(id) = out {
                self.span_intern.insert((g, ce_sig(ce)), id);
                self.stated_in.insert(id, self.graph_seq);
                self.hold_inside(ce, id);
            }
            return out;
        }
        // A cross-owner GROUP member: one minted object asserted for several
        // classes, so one blank node, allocated at the first member. Unlike a
        // span re-link the WRITER must know — every member's edge renders as an
        // `rdf:nodeID` reference and the definition is emitted once at the first
        // referencing owner — so the id is published per owner in `group_refs`.
        // It is NOT pushed into `shared_seq`: that is a positional contract over
        // annotated axioms, which the caller's own record keeps.
        self.translate_ce_fresh(ce)
    }

    /// The nodes the expression being stated has inside it, of [`Self::held_inside`].
    fn held_by_the_stated(&mut self) -> &mut HashMap<String, u64> {
        let (pred, stating) = self.stating.clone().unwrap_or_default();
        let held = self.held_inside.entry((self.cur_owner.clone(), stating)).or_default();
        let at = held.iter().position(|(with, _)| *with == pred).unwrap_or(held.len());
        if at == held.len() {
            held.push((pred, HashMap::new()));
        }
        &mut held[at].1
    }

    /// Record what the expression an axiom states has inside it, where the expression is a node
    /// that an axiom before it has, and so is not translated for this one.
    fn hold_what_is_reused(&mut self, ac: &AnnotatedComponent<RcStr>) {
        let Some((pred, stating)) = self.stating.clone().filter(|_| self.holder.is_some()) else { return };
        let held = self.held_inside.get(&(self.cur_owner.clone(), stating));
        if held.is_some_and(|held| held.iter().any(|(with, _)| *with == pred)) {
            return;
        }
        for ce in component_class_expressions(&ac.component) {
            self.hold_nodes_of(ce);
        }
    }

    /// Record of each node that the source names from another place too and that lies in `ce`
    /// that the expression being stated has it inside.
    fn hold_nodes_of(&mut self, ce: &CE<RcStr>) {
        for inner in anonymous_descendants(ce) {
            let Some(group) = self.group_inside(inner) else { continue };
            let node = self.span_intern.get(&(group, ce_sig(inner))).or_else(|| self.cross_intern.get(&group));
            if let Some(node) = node.copied() {
                self.hold_inside(inner, node);
            }
        }
    }

    /// Record that the expression being stated has `ce`, the node `id`, inside it.
    fn hold_inside(&mut self, ce: &CE<RcStr>, id: u64) {
        let sig = ce_sig(ce);
        if self.stating.as_ref().is_some_and(|(_, stating)| *stating != sig) {
            self.held_by_the_stated().insert(sig, id);
        }
    }

    /// Walk the children of an expression whose own node is kept, exactly as a
    /// fresh translation would, so that each child is reached (and reused or
    /// allocated on its own account) and this level's list cells are spent.
    fn rewalk_children(&mut self, ce: &CE<RcStr>, id: u64) {
        let record = std::mem::take(&mut self.record_operands);
        let mut parts = self.recording.as_ref().and_then(|r| r.parts.get(&id)).cloned().unwrap_or_default();
        let mut cells = Vec::new();
        match ce {
            CE::ObjectIntersectionOf(ops) => {
                CellsAndMembers { cells, members: parts } = self.translate_ce_list(ops, record);
            }
            CE::ObjectUnionOf(ops) => {
                CellsAndMembers { cells, members: parts } = self.translate_ce_list(ops, false);
            }
            CE::ObjectSomeValuesFrom { bce, .. } | CE::ObjectAllValuesFrom { bce, .. } => {
                self.translate_inner(bce);
            }
            CE::ObjectComplementOf(b) => {
                self.translate_inner(b);
            }
            CE::ObjectMinCardinality { bce, .. }
            | CE::ObjectMaxCardinality { bce, .. }
            | CE::ObjectExactCardinality { bce, .. } => {
                if !is_thing(bce) {
                    self.translate_inner(bce);
                }
            }
            CE::ObjectOneOf(_) => return self.spend_list_cells(ce, id),
            _ => {}
        }
        self.state_ce(ce, id, parts, &cells);
    }

    /// Translate an anonymous CE that has not been interned this entity.
    fn translate_ce_fresh(&mut self, ce: &CE<RcStr>) -> Option<u64> {
        // Reuse-target recording covers THIS expression's own conjuncts. Taking
        // the flag here bounds it to them: everything reached through a
        // restriction filler, a union or a complement is outside the conjunction
        // relax flattens, so it seeds no reuse target.
        let record = std::mem::take(&mut self.record_operands);
        if !matches!(ce, CE::Class(_)) {
            let s = ce_sig(ce);
            // An expression stated anew holds what is inside it and nothing of another of its
            // text.
            if self.stating.as_ref().is_some_and(|(_, stating)| *stating == s) {
                self.held_by_the_stated();
            }
            if !self.seen_sigs.insert(s.clone()) {
                self.dup_alloc += 1;
                if self.dup_log.len() < 60000 {
                    self.dup_log.push((self.cur_owner.clone(), s));
                }
            }
        }
        if matches!(ce, CE::Class(_)) {
            return None;
        }
        let id = self.fresh();
        let mut parts = Vec::new();
        let mut cells = Vec::new();
        match ce {
            CE::Class(_) => {}
            CE::ObjectSomeValuesFrom { ope, bce } | CE::ObjectAllValuesFrom { ope, bce } => {
                self.note(id, || format!("Restriction({ce:?})"));
                parts.push(self.translate_ope(ope));
                let filler = self.translate_inner(bce);
                parts.push(self.ce_node(bce, filler));
            }
            CE::ObjectHasValue { ope, i } => {
                parts.push(self.translate_ope(ope));
                parts.push(self.translate_individual(i));
                self.object(i);
                if let Individual::Anonymous(a) = i {
                    self.reach(a.0.as_ref(), None);
                }
            }
            CE::ObjectHasSelf(ope) => {
                parts.push(self.translate_ope(ope));
            }
            CE::ObjectMinCardinality { ope, bce, .. }
            | CE::ObjectMaxCardinality { ope, bce, .. }
            | CE::ObjectExactCardinality { ope, bce, .. } => {
                parts.push(self.translate_ope(ope));
                if !is_thing(bce) {
                    let filler = self.translate_inner(bce);
                    parts.push(self.ce_node(bce, filler));
                }
            }
            CE::ObjectIntersectionOf(ops) => {
                self.note(id, || format!("IntersectionOf({} ops)", ops.len()));
                CellsAndMembers { cells, members: parts } = self.translate_ce_list(ops, record);
            }
            CE::ObjectUnionOf(ops) => {
                CellsAndMembers { cells, members: parts } = self.translate_ce_list(ops, false);
            }
            CE::ObjectComplementOf(b) => {
                let class = self.translate_inner(b);
                parts.push(self.ce_node(b, class));
            }
            CE::ObjectOneOf(inds) => {
                CellsAndMembers { cells, members: parts } = self.translate_ind_list(inds);
                let mut members: Vec<&Individual<RcStr>> = inds.iter().collect();
                members.sort_by(|a, b| cmp_individual(a, b));
                for m in &members {
                    self.object(m);
                }
                for m in members {
                    if let Individual::Anonymous(a) = m {
                        self.reach(a.0.as_ref(), None);
                    }
                }
            }
            // Data restrictions: the restriction node, then the DATA RANGE, which
            // is a subtree of its own whenever it is not a bare datatype.
            CE::DataSomeValuesFrom { dp, dr } | CE::DataAllValuesFrom { dp, dr } => {
                parts.push(self.entity(Kind::DataProperty, &dp.0));
                let range = self.translate_dr(dr);
                parts.push(self.dr_node(dr, range));
            }
            CE::DataHasValue { dp, l } => {
                parts.push(self.entity(Kind::DataProperty, &dp.0));
                parts.push(self.literal(l));
            }
            CE::DataMinCardinality { dp, dr, .. }
            | CE::DataMaxCardinality { dp, dr, .. }
            | CE::DataExactCardinality { dp, dr, .. } => {
                parts.push(self.entity(Kind::DataProperty, &dp.0));
                let range = self.translate_dr(dr);
                if !is_any_literal(dr) {
                    parts.push(self.dr_node(dr, range));
                }
            }
        }
        self.state_ce(ce, id, parts, &cells);
        Some(id)
    }

    /// A data range's own anonymous nodes. A bare `Datatype` is an IRI and costs
    /// nothing; every other form is a blank node with a list or a subtree under it.
    ///
    /// A `DatatypeRestriction` is three nodes for one facet — the `rdfs:Datatype`
    /// node, one `owl:withRestrictions` list cell, and the facet's own node — and
    /// all three have to be counted, or every later genid in a document holding
    /// one comes out short by three: twenty of them move the counter by sixty.
    /// Translate a data range, returning its own node's id when it has one.
    fn translate_dr(&mut self, dr: &horned_owl::model::DataRange<RcStr>) -> Option<u64> {
        use horned_owl::model::DataRange as DR;
        if matches!(dr, DR::Datatype(_)) {
            return None;
        }
        let id = self.fresh();
        let node = Node::Blank(id);
        self.state_type(&node, "http://www.w3.org/2000/01/rdf-schema#Datatype");
        match dr {
            DR::Datatype(_) => {}
            DR::DataIntersectionOf(v) | DR::DataUnionOf(v) => {
                let mut sorted: Vec<&horned_owl::model::DataRange<RcStr>> = v.iter().collect();
                sorted.sort_by(|a, b| crate::io::owlfunc::cmp_dr(a, b));
                sorted.dedup();
                let mut list = CellsAndMembers::default();
                for d in sorted.into_iter().rev() {
                    list.cells.insert(0, self.fresh_cell());
                    let member = self.translate_dr(d);
                    let member = self.dr_node(d, member);
                    list.members.insert(0, member);
                }
                let list = self.state_list(&list.cells, &list.members, RDF_LIST);
                let p = match dr {
                    DR::DataUnionOf(_) => "http://www.w3.org/2002/07/owl#unionOf",
                    _ => "http://www.w3.org/2002/07/owl#intersectionOf",
                };
                self.state(&node, p, &list);
            }
            DR::DataComplementOf(d) => {
                let of = self.translate_dr(d);
                let of = self.dr_node(d, of);
                self.state(&node, "http://www.w3.org/2002/07/owl#datatypeComplementOf", &of);
            }
            DR::DataOneOf(lits) => {
                let mut sorted: Vec<&Literal<RcStr>> = lits.iter().collect();
                sorted.sort_by(|a, b| crate::io::owlfunc::cmp_literal(a, b));
                sorted.dedup();
                let mut list = CellsAndMembers::default();
                for l in sorted.into_iter().rev() {
                    list.cells.insert(0, self.fresh_cell());
                    list.members.insert(0, self.literal(l));
                }
                let list = self.state_list(&list.cells, &list.members, RDF_LIST);
                self.state(&node, "http://www.w3.org/2002/07/owl#oneOf", &list);
            }
            DR::DatatypeRestriction(of, facets) => {
                let of = self.entity(Kind::Datatype, &of.0);
                self.state(&node, "http://www.w3.org/2002/07/owl#onDatatype", &of);
                let mut sorted: Vec<&horned_owl::model::FacetRestriction<RcStr>> = facets.iter().collect();
                sorted.sort_by(|a, b| crate::io::owlfunc::cmp_facet(a, b));
                sorted.dedup();
                let mut list = CellsAndMembers::default();
                for facet in sorted.into_iter().rev() {
                    list.cells.insert(0, self.fresh_cell());
                    let member = Node::Blank(self.fresh());
                    let p = self.iri(facet.f.as_ref());
                    self.state_by(&member, &p, &self.literal(&facet.l));
                    list.members.insert(0, member);
                }
                let list = self.state_list(&list.cells, &list.members, RDF_LIST);
                self.state(&node, "http://www.w3.org/2002/07/owl#withRestrictions", &list);
            }
        }
        Some(id)
    }

    /// The single-triple axiom `owner pred <data range>`: the range's nodes, then
    /// the reification node of an annotated one, recorded with its target — and
    /// for an anonymous range, the range's own id, which the writer names it by.
    fn single_triple_dr_reif(
        &mut self,
        owner: &str,
        subject: &Node,
        dr: &horned_owl::model::DataRange<RcStr>,
        anns: &std::collections::BTreeSet<Annotation<RcStr>>,
        pred: &'static str,
    ) {
        use horned_owl::model::DataRange as DR;
        let twin = format!("{pred}\u{1}{owner}\u{1}{}", dr_sig(dr));
        let id = match self.twins.get(&twin) {
            Some(&id) => id,
            None => {
                let id = self.translate_dr(dr);
                self.twins.insert(twin, id);
                id
            }
        };
        let object = self.dr_node(dr, id);
        self.state(subject, pred, &object);
        if anns.is_empty() {
            return;
        }
        let rid = self.fresh();
        self.state_reification(rid, subject, pred, &object);
        let tsig = match (dr, id) {
            (DR::Datatype(d), _) => format!("R\u{1}{}", crate::io::owlrdf::esc_attr(d.0.as_ref())),
            (_, Some(id)) => format!("N\u{1}genid{id}"),
            (_, None) => String::new(),
        };
        self.reif.entry(self.cur_owner.clone()).or_default().push((format!("{pred}\u{1}{tsig}"), rid));
        if let Some(id) = id {
            self.shared_seq.entry(owner.to_string()).or_default().push((dr_sig(dr), id));
        }
        self.translate_node_annotations(rid, anns);
    }

    /// Translate the annotations reified on an axiom/annotation node: each may
    /// carry an anonymous value or nested annotations (a further reified node).
    fn translate_annotations(&mut self, subject: &Node, anns: &std::collections::BTreeSet<Annotation<RcStr>>) {
        for anno in ordered_annotations(anns) {
            self.translate_annotation(subject, anno);
        }
    }

    fn translate_annotation(&mut self, subject: &Node, anno: &Annotation<RcStr>) {
        // The annotation's own statement. An anonymous-individual value gets a
        // node; nested annotations reify the annotation itself.
        if let AnnotationValue::AnonymousIndividual(a) = &anno.av {
            self.translate_anonymous(a.0.as_ref());
        }
        let value = self.value_node(&anno.av);
        self.state_by(subject, &anno.ap.0.underlying(), &value);
        if !self.nodes_of_one_graph {
            self.entity(Kind::AnnotationProperty, &anno.ap.0);
        }
        if let AnnotationValue::AnonymousIndividual(a) = &anno.av {
            self.object_anon(a.0.as_ref());
            if !anno.ann.is_empty() {
                // …and the target of the annotation's own node.
                self.object_anon(a.0.as_ref());
            }
            self.reach(a.0.as_ref(), None);
        }
        // An annotation CAN carry its own annotations — horned's `Annotation` has an
        // `ann` set — and each nesting level reifies as a further `owl:Annotation`
        // node, so each one consumes an id.
        if !anno.ann.is_empty() {
            let id = match self.annotated_annotations.get(anno) {
                Some(&id) => id,
                None => {
                    let id = self.fresh();
                    if self.nodes_of_one_graph {
                        self.annotated_annotations.insert(anno.clone(), id);
                    }
                    id
                }
            };
            self.annotation_nodes.push(id);
            self.state_annotation_node(id, subject, anno, &value);
            self.translate_annotations(&Node::Blank(id), &anno.ann);
        }
    }

    /// State the node `id` as the annotation `anno` of `subject`.
    fn state_annotation_node(&mut self, id: u64, subject: &Node, anno: &Annotation<RcStr>, value: &Node) {
        let node = Node::Blank(id);
        self.state_type(&node, "http://www.w3.org/2002/07/owl#Annotation");
        self.state(&node, "http://www.w3.org/2002/07/owl#annotatedSource", subject);
        self.state(&node, "http://www.w3.org/2002/07/owl#annotatedProperty", &Node::Iri(anno.ap.0.underlying()));
        self.state(&node, "http://www.w3.org/2002/07/owl#annotatedTarget", value);
    }

    /// State `anns` of one more `subject`, the annotated among them being the
    /// nodes `ids`, in the order they were numbered.
    fn restate_annotations(
        &mut self,
        subject: &Node,
        anns: &std::collections::BTreeSet<Annotation<RcStr>>,
        ids: &mut std::vec::IntoIter<u64>,
    ) {
        for anno in ordered_annotations(anns) {
            let value = self.value_node(&anno.av);
            self.state_by(subject, &anno.ap.0.underlying(), &value);
            if let Some(id) = (!anno.ann.is_empty()).then(|| ids.next()).flatten() {
                self.state_annotation_node(id, subject, anno, &value);
                self.restate_annotations(&Node::Blank(id), &anno.ann, ids);
            }
        }
    }

    /// The annotations of the reified axiom `node`, recording those that carry
    /// annotations of their own for the writer.
    fn translate_node_annotations(&mut self, node: u64, anns: &std::collections::BTreeSet<Annotation<RcStr>>) {
        if self.nodes_of_one_graph && anns.iter().any(|a| !a.ann.is_empty()) {
            self.called_nodes.insert(node);
        }
        if let (Some(general), 1) = (self.general_reif_for, self.axiom_depth) {
            self.general_reif.entry(general).or_insert(node);
        }
        if let Some(axiom) = self.cur_anon_axiom {
            let nodes = self.anon_reif.entry(axiom).or_default();
            if nodes.last() != Some(&node) {
                nodes.push(node);
            }
        }
        let mark = self.annotation_nodes.len();
        self.translate_annotations(&Node::Blank(node), anns);
        if self.annotation_nodes.len() > mark {
            let ids = self.annotation_nodes.split_off(mark);
            let of = crate::io::stated_order::being_written();
            self.nested.insert(node, NestedAnnotations { anns: anns.clone(), ids, sources: Vec::new(), of });
            if let Some(axiom) = self.cur_axiom {
                self.nested_axioms.insert(axiom);
            }
        }
    }

    /// The annotations of the node `node` of one pair of an axiom written as
    /// pairs. The pairs carry the same annotations, so the first pair numbers
    /// the nodes of the annotated ones, and each later pair is one more source
    /// of those nodes.
    fn translate_pair_annotations(
        &mut self,
        first: &mut Option<u64>,
        node: u64,
        anns: &std::collections::BTreeSet<Annotation<RcStr>>,
    ) {
        if self.nodes_of_one_graph {
            return self.translate_node_annotations(node, anns);
        }
        match *first {
            None => {
                *first = Some(node);
                self.translate_node_annotations(node, anns);
            }
            Some(f) => match self.nested.get_mut(&f) {
                Some(n) => {
                    n.sources.push(node);
                    if self.recording.is_some() {
                        let ids = self.nested[&f].ids.clone();
                        self.restate_annotations(&Node::Blank(node), anns, &mut ids.into_iter());
                    }
                }
                None => self.translate_annotations(&Node::Blank(node), anns),
            },
        }
    }

    /// The single-triple axiom `subject pred object`, whose subject has its node
    /// already: the object's node (+subtree, if anon), then — when the axiom is
    /// annotated — the reified `owl:Axiom` node and its annotations. Returns the
    /// object CE's id if it was anonymous. Records the reification node's
    /// (signature, genid) under `cur_owner` when `reif_prop` names the
    /// annotatedProperty. The target signature is derived from the object CE and
    /// its genid, matching `owlrdf::reif_signature` (named class → `R⊕iri`, anon →
    /// `N⊕genidN`).
    fn single_triple_ce_reif(
        &mut self,
        subject: &Node,
        pred: &'static str,
        object: &CE<RcStr>,
        anns: &std::collections::BTreeSet<Annotation<RcStr>>,
        reuse_object: bool,
        reif_prop: Option<&str>,
    ) -> Option<u64> {
        let obj_id = self.translate_ce_maybe_reuse(object, reuse_object);
        let node = self.ce_node(object, obj_id);
        self.state(subject, pred, &node);
        self.reify_ce_statement(subject, pred, object, obj_id, anns, reif_prop);
        obj_id
    }

    /// [`Self::single_triple_ce_reif`] for an axiom of `owner` whose object takes
    /// no node but one the source names from it and from another place.
    fn single_triple_ce_of(
        &mut self,
        owner: &str,
        subject: &Node,
        pred: &'static str,
        object: &CE<RcStr>,
        anns: &std::collections::BTreeSet<Annotation<RcStr>>,
        reif_prop: Option<&str>,
    ) -> Option<u64> {
        let shared = self.source_shares(object);
        self.arm_cross_group(owner, object, !anns.is_empty());
        let id = self.single_triple_ce_reif(subject, pred, object, anns, shared, reif_prop)?;
        if shared {
            let sig = ce_sig(object);
            self.reused.entry(owner.to_string()).or_default().insert(sig.clone());
            self.intern.entry(sig).or_insert(id);
        }
        Some(id)
    }

    /// The reification of the annotated statement `subject pred object`, the
    /// object being of node `obj_id` when anonymous: its node, then its
    /// annotations'.
    fn reify_ce_statement(
        &mut self,
        subject: &Node,
        pred: &'static str,
        object: &CE<RcStr>,
        obj_id: Option<u64>,
        anns: &std::collections::BTreeSet<Annotation<RcStr>>,
        reif_prop: Option<&str>,
    ) {
        if anns.is_empty() {
            return;
        }
        let rid = self.fresh(); // owl:Axiom reification node
        let node = self.ce_node(object, obj_id);
        self.state_reification(rid, subject, pred, &node);
        if let Some(prop) = reif_prop {
            let tsig = match object {
                CE::Class(c) => format!("R\u{1}{}", crate::io::owlrdf::esc_attr(c.0.as_ref())),
                _ => format!("N\u{1}genid{}", obj_id.unwrap_or(0)),
            };
            self.reif
                .entry(self.cur_owner.clone())
                .or_default()
                .push((format!("{prop}\u{1}{tsig}"), rid));
        }
        self.translate_node_annotations(rid, anns);
    }
}

/// Run the numbering pass over the model, in the writer's graph-build order.
/// A class frame holding a plain/`xsd:string` twin numbers its annotation
/// assertions in the order the frame writes them, which `frame_orders` gives
/// ([`crate::io::frame_twins::assertion_orders`]).
pub fn compute(model: &Model, frame_orders: &FrameOrders, debug_lo: u64, debug_hi: u64) -> Genids {
    walk_in(model, frame_orders, debug_lo, debug_hi, None, &mut Reader::Nobody)
}

/// Hand each graph of a document in the profile of [`Model::owlapi_456`] to `to`, in the
/// order of the document. No node is of two graphs there. An axiom is in the graph of
/// each entity it is about, and what is said of an anonymous individual in each graph
/// that names it. The axioms about anonymous individuals that no graph reached come
/// back.
pub(crate) fn graphs<'m>(
    model: &'m Model,
    frame_orders: &FrameOrders,
    to: &mut dyn FnMut(Graph<'_>),
) -> Vec<&'m AnnotatedComponent<RcStr>> {
    let walked = walk_in(model, frame_orders, 0, 0, Some(Recording::default()), &mut Reader::Graphs(to));
    let unreached: std::collections::HashSet<u64> =
        walked.reachable.iter().copied().filter(|k| !walked.anon_home.contains_key(k)).collect();
    model
        .ont
        .iter()
        .filter(|ac| !unreached.is_empty() && names_anonymous(&ac.component) && unreached.contains(&axiom_identity(ac)))
        .collect()
}

/// Hand on the statements of `model`'s graph, in order, some at a time
/// ([`crate::io::statements`]).
pub(crate) fn statements(model: &Model, to: &mut dyn FnMut(Vec<Statement>)) {
    let frame_orders = crate::io::frame_twins::assertion_orders(model);
    let walked =
        walk_in(model, &frame_orders, 0, 0, Some(Recording::default()), &mut Reader::Statements(&mut *to));
    to(walked.recording.map(|r| r.statements).unwrap_or_default());
}

/// Put the IRIs of a section in the order of their `iri_key`s, each once. Where the
/// key divides an IRI is found once for each, and not for each comparison: a section
/// can hold millions.
fn in_render_order(section: &mut Vec<String>) {
    let mut divided: Vec<(usize, String)> =
        section.drain(..).map(|iri| (crate::io::owlrdf::iri_key(&iri).0.len(), iri)).collect();
    divided.sort_unstable_by(|(i, a), (j, b)| (&a[..*i], &a[*i..]).cmp(&(&b[..*j], &b[*j..])));
    divided.dedup();
    section.extend(divided.into_iter().map(|(_, iri)| iri));
}

/// The annotation assertions of each frame that writes them in an order of its
/// own, by subject.
type FrameOrders<'a> = std::collections::HashMap<String, Vec<&'a AnnotatedComponent<RcStr>>>;

/// Walk the ontology, graph by graph, and hand what it states to `to`. A reader of
/// whole graphs is given a document where each graph numbers its own nodes
/// ([`Genids::nodes_of_one_graph`]); any other, one whose expressions share nodes across
/// its graphs.
fn walk_in(
    model: &Model,
    frame_orders: &FrameOrders,
    debug_lo: u64,
    debug_hi: u64,
    recording: Option<Recording>,
    to: &mut Reader,
) -> Genids {
    let nodes_of_one_graph = matches!(to, Reader::Graphs(_));
    // An ANONYMOUS ontology is itself a blank node, so it takes the first id and
    // every other node in the document shifts by one. (A 25-line fixture through
    // both writers: the same shared restriction is `genid2` when the ontology is
    // anonymous and `genid1` when it carries an IRI.) One missed id here rewrites
    // every genid in the file AND rotates the reification blocks wherever the
    // string sort crosses a digit-length boundary — `"genid1000" < "genid999"`.
    let anon_ontology = !model.ont.iter().any(|ac| {
        matches!(&ac.component, Component::OntologyID(id) if id.iri.is_some())
    });
    let mut g = Genids {
        counter: if anon_ontology { 2 } else { 1 },
        reuse_miss: 0,
        reuse_miss_repeat: 0,
        dup_alloc: 0,
        by_clause: [0; 4],
        dup_log: Vec::new(),
        miss_log: Vec::new(),
        seen_sigs: Default::default(),
        sub_sigs: Default::default(),
        shared_seq: Default::default(),
        reused: Default::default(),
        held_inside: Default::default(),
        stating: None,
        operand_minted: Default::default(),
        owner_shared_in_source: Default::default(),
        carried_shared: Default::default(),
        eq_sigs: Default::default(),
        desharded_sigs: Default::default(),
        carried_used: Default::default(),
        span_intern: Default::default(),
        stated_in: Default::default(),
        doc_shared_intern: Default::default(),
        span_shared: model.span_shared.clone(),
        held_by_axioms: !nodes_of_one_graph
            && model.cross_shared.keys().any(|k| shared_key::is_held_by_an_axiom(k)),
        cross_shared: model.cross_shared.clone(),
        shared_occurrences: model.shared_occurrences.clone(),
        order: model.natural_order(),
        subtree_debug: std::env::var("OM_SUBTREE_DEBUG").is_ok(),
        span_pending: None,
        debug_lo,
        debug_hi,
        nodes_of_one_graph,
        one_target: if nodes_of_one_graph { model.one_target.clone() } else { Default::default() },
        called: if nodes_of_one_graph { crate::io::owlrdf::anonymous_multiples(model) } else { Default::default() },
        uncounted: 1 << 32,
        trace: std::env::var("OM_GENID_TRACE").ok(),
        recording,
        ..Default::default()
    };

    // Anonymous individuals are numbered from the model: their axioms are
    // reached from the graphs that name them, and the anonymous section states
    // the rest.
    g.anon_present = model.ont.iter().any(|ac| names_anonymous(&ac.component));
    if g.anon_present {
        // The axioms each anonymous individual is reached with: those it is the
        // subject of, and the samenesses and differences it is a member of, in
        // axiom order; then the annotation assertions about it.
        let mut own: HashMap<String, Vec<&AnnotatedComponent<RcStr>>> = HashMap::new();
        let mut about: HashMap<String, Vec<&AnnotatedComponent<RcStr>>> = HashMap::new();
        for ac in StatedOrder::axioms(model) {
            let anon = |i: &Individual<RcStr>| match i {
                Individual::Anonymous(a) => Some(a.0.as_ref().to_string()),
                Individual::Named(_) => None,
            };
            let subjects: Vec<String> = match &ac.component {
                Component::ClassAssertion(ax) => anon(&ax.i).into_iter().collect(),
                Component::ObjectPropertyAssertion(ax) if nodes_of_one_graph => anon(&ax.from).into_iter().collect(),
                Component::ObjectPropertyAssertion(ax) => anon(assertion_about(ax)).into_iter().collect(),
                Component::DataPropertyAssertion(ax) => anon(&ax.from).into_iter().collect(),
                Component::NegativeObjectPropertyAssertion(ax) => anon(&ax.from).into_iter().collect(),
                Component::NegativeDataPropertyAssertion(ax) => anon(&ax.from).into_iter().collect(),
                Component::SameIndividual(ax) => ax.0.iter().filter_map(anon).collect(),
                Component::DifferentIndividuals(ax) => ax.0.iter().filter_map(anon).collect(),
                Component::AnnotationAssertion(ax) => {
                    if let AnnotationSubject::AnonymousIndividual(a) = &ax.subject {
                        about.entry(a.0.as_ref().to_string()).or_default().push(ac);
                    }
                    Vec::new()
                }
                _ => Vec::new(),
            };
            for x in subjects {
                own.entry(x).or_default().push(ac);
            }
        }
        let individuals: std::collections::BTreeSet<String> = own.keys().chain(about.keys()).cloned().collect();
        for x in individuals {
            let mut axioms = own.remove(&x).unwrap_or_default();
            axioms.sort_by(|a, b| cmp_annotated_axiom(a, b));
            axioms.dedup_by(|a, b| std::ptr::eq(*a, *b));
            let mut assertions = about.remove(&x).unwrap_or_default();
            assertions.sort_by(|a, b| cmp_annotated_axiom(a, b));
            let list: Vec<(u64, AnnotatedComponent<RcStr>)> =
                axioms.into_iter().chain(assertions).map(|ac| (axiom_identity(ac), ac.clone())).collect();
            g.reachable.extend(list.iter().map(|(k, _)| *k));
            g.anon_axioms.insert(x, list);
        }
    }

    // Bucket components by owning entity IRI and by section kind.
    let mut by_entity: rustc_hash::FxHashMap<String, Vec<&AnnotatedComponent<RcStr>>> = Default::default();
    let mut ann_props: Vec<String> = Vec::new();
    let mut datatypes: Vec<String> = Vec::new();
    let mut obj_props: Vec<String> = Vec::new();
    let mut data_props: Vec<String> = Vec::new();
    let mut classes: Vec<String> = Vec::new();
    let mut individuals: Vec<String> = Vec::new();
    let mut general: Vec<&AnnotatedComponent<RcStr>> = Vec::new();
    // Entities whose graph is non-empty here — the writer gives each of these a
    // section whether or not it is declared and whether or not it is built-in.
    let mut bodied_entities: rustc_hash::FxHashSet<String> = Default::default();

    for ac in StatedOrder::axioms(model) {
        // Record declared entities for the section lists.
        match &ac.component {
            Component::DeclareAnnotationProperty(d) => ann_props.push(d.0 .0.as_ref().to_string()),
            Component::DeclareDatatype(d) => datatypes.push(d.0 .0.as_ref().to_string()),
            Component::DeclareObjectProperty(d) => obj_props.push(d.0 .0.as_ref().to_string()),
            Component::DeclareDataProperty(d) => data_props.push(d.0 .0.as_ref().to_string()),
            Component::DeclareClass(d) => classes.push(d.0 .0.as_ref().to_string()),
            Component::DeclareNamedIndividual(d) => individuals.push(d.0 .0.as_ref().to_string()),
            _ => {}
        }
        if let Some(owner) = body_owner(&ac.component) {
            bodied_entities.insert(owner);
        }
        let mut owner = owner_iri(&ac.component);
        if nodes_of_one_graph {
            match &ac.component {
                Component::DifferentIndividuals(_) => owner = None,
                // A chain that gives an inverse is in the graph of the property that
                // names.
                Component::SubObjectPropertyOf(ax) if matches!(ax.sub, SOPE::ObjectPropertyChain(_)) => {
                    owner = Some(ope_owner(&ax.sup))
                }
                _ => {}
            }
            let mut framed: std::collections::BTreeSet<String> =
                crate::io::frame_literals::framed_by(&ac.component).into_iter().collect();
            // An assertion on an inverse is in the graph of the individual it is made
            // of too.
            if let Component::ObjectPropertyAssertion(ax) = &ac.component {
                framed.extend(named_individual(&ax.from));
            }
            for other in framed.into_iter().filter(|other| owner.as_ref() != Some(other)) {
                by_entity.entry(other).or_default().push(ac);
            }
        }
        // A disjointness of three or more properties is a general axiom, and in the graph
        // of a property that one of them is the inverse of too.
        let general_too = nodes_of_one_graph
            && matches!(&ac.component, Component::DisjointObjectProperties(ax) if ax.0.len() > 2);
        if general_too && owner.is_some() {
            general.push(ac);
        }
        if let Some(owner) = owner {
            by_entity.entry(owner).or_default().push(ac);
        } else if is_general_axiom(&ac.component) {
            general.push(ac);
        }
    }
    // The writer's per-kind sections are driven by the SIGNATURE, not by
    // `Declaration` axioms (see `owlrdf::try_save`), so the numbering pass must walk
    // exactly the same entity list — otherwise a referenced-but-undeclared entity
    // gets rendered without ever having been numbered.
    {
        let sig = crate::cmd::select::signature_entities(model);
        // A BUILT-IN entity never gets a stub either: an ontology using
        // `rdfs:label`, `rdfs:seeAlso`, `owl:deprecated` and `owl:versionInfo`
        // without declaring any of them renders stubs for none, while its
        // undeclared `IAO_0000115` and `RO_0002200` both get one.
        // `mondo-international.owl` is annotated `owl:versionInfo <date>`, which
        // puts that property in the signature and nowhere else.
        use crate::io::entities::Kind as Of;
        let own = |kind: Of, i: &String| match kind {
            Of::Datatype => !crate::io::owlrdf::is_builtin_datatype(i),
            _ => !crate::io::entities::is_builtin(kind, i),
        };
        // Where each graph numbers its own nodes, an entity that only the ontology's own
        // annotations name is none of the document's.
        let header_only =
            if nodes_of_one_graph { crate::io::entities::header_only(model) } else { Default::default() };
        let undeclared = |kind: &str, iri: &String| -> bool {
            let key = format!("{kind}\u{0}{iri}");
            !model.imports_have(&key) && !header_only.contains(&key)
        };
        let sig_datatypes: std::collections::HashSet<String> =
            sig.datatypes.iter().chain(&sig.literal_datatypes).cloned().collect();
        if let Some(r) = &mut g.recording {
            let named = [
                (Kind::AnnotationProperty, Of::AnnotationProperty, "ap", &sig.annotation_properties, &ann_props),
                (Kind::Datatype, Of::Datatype, "dt", &sig_datatypes, &datatypes),
                (Kind::ObjectProperty, Of::ObjectProperty, "op", &sig.object_properties, &obj_props),
                (Kind::DataProperty, Of::DataProperty, "dp", &sig.data_properties, &data_props),
                (Kind::Class, Of::Class, "class", &sig.classes, &classes),
                (Kind::NamedIndividual, Of::NamedIndividual, "ni", &sig.individuals, &individuals),
            ];
            for (kind, of, key, named, declared) in named {
                let declared: std::collections::HashSet<&String> = declared.iter().collect();
                r.untyped.extend(
                    named
                        .iter()
                        .filter(|i| own(of, i) && !declared.contains(i) && undeclared(key, i))
                        .map(|i| (kind, i.clone())),
                );
            }
            g.individuals = sig.individuals.iter().cloned().collect();
        }
        // …with one relaxation, matching the writer's `bodied` test: a built-in
        // never gets a STUB, but one that carries a BODY still gets a section — and
        // a section that is rendered is a section that must be numbered. RO
        // annotates `rdfs:isDefinedBy` with an `IAO_0000589` assertion that is
        // itself annotated, so that block reifies and takes the document's FIRST
        // blank node.
        //
        // An entity that an imported ontology has is walked for the axioms this
        // one states about it: RO's edit file states chains of properties its
        // components declare.
        let keep = |of: Of, key: &str, i: &String| bodied_entities.contains(i) || (undeclared(key, i) && own(of, i));
        let stated = |of: Of, key: &str, i: &String| keep(of, key, i) || (by_entity.contains_key(i) && own(of, i));
        ann_props.extend(sig.annotation_properties.iter().filter(|i| keep(Of::AnnotationProperty, "ap", i)).cloned());
        obj_props.extend(sig.object_properties.iter().filter(|i| stated(Of::ObjectProperty, "op", i)).cloned());
        data_props.extend(sig.data_properties.iter().filter(|i| stated(Of::DataProperty, "dp", i)).cloned());
        classes.extend(
            sig.classes.iter().filter(|i| by_entity.contains_key(*i) || keep(Of::Class, "class", i)).cloned(),
        );
        individuals.extend(sig.individuals.iter().filter(|i| stated(Of::NamedIndividual, "ni", i)).cloned());
        let axioms_name = |i: &String| !header_only.contains(&format!("dt\u{0}{i}"));
        datatypes.extend(
            sig_datatypes
                .iter()
                .filter(|i| own(Of::Datatype, i) && stated(Of::Datatype, "dt", i) && axioms_name(i))
                .cloned(),
        );
        // …and one that is built in, or that only literals name, for what is said of it.
        if nodes_of_one_graph {
            let named = crate::io::entities::signature(model);
            let named = named.into_iter().filter(|(kind, _)| *kind == Of::Datatype).map(|(_, iri)| iri);
            datatypes.extend(named.filter(|i| by_entity.contains_key(i) && axioms_name(i)));
        }
    }

    // Each section is ordered by its IRI split at the NCName boundary — the same
    // `iri_key` the writer sorts by. The numbering pass has to walk the entities in
    // exactly the order they are rendered in: a byte-wise sort yields the same TOTAL
    // node count but distributes the ids differently across entities, which is enough
    // to put 30 lines of `owl:Axiom` blocks in a different order in a filtered UBERON
    // import whose construct counts are identical either way.
    for section in [&mut ann_props, &mut datatypes, &mut obj_props, &mut data_props, &mut classes, &mut individuals] {
        in_render_order(section);
    }
    // An IRI that names two kinds of entity has a graph for each, of the axioms
    // about it as that kind. The annotations of the IRI are in neither.
    let mut kinds_of: HashMap<&str, u32> = HashMap::new();
    for section in [&ann_props, &datatypes, &obj_props, &data_props, &classes, &individuals] {
        for iri in section.iter().filter(|_| !nodes_of_one_graph) {
            *kinds_of.entry(iri.as_str()).or_default() += 1;
        }
    }
    let signature = if nodes_of_one_graph { crate::io::entities::signature(model) } else { Default::default() };
    for (_, iri) in &signature {
        *kinds_of.entry(iri.as_str()).or_default() += 1;
    }
    let punned = |iri: &str| kinds_of.get(iri).is_some_and(|n| *n > 1);
    let illegal = match &g.recording {
        Some(_) => crate::io::entities::undeclarable(model),
        None => Default::default(),
    };

    // Ontology header: annotations on the ontology (rarely anonymous), in the
    // order the ontology hands them to its readers.
    let ont_anns = crate::owlapi_annotations::held_by(&model.ont);
    g.begin_graph(HEADER_GRAPH.to_string());
    let ontology = g.state_header(model);
    if nodes_of_one_graph {
        g.state_ontology_annotations(model, &ontology, ont_anns.iter().collect());
    }
    for oa in ont_anns.iter().filter(|_| !nodes_of_one_graph) {
        let mark = g.annotation_nodes.len();
        let _written = crate::io::stated_order::writing_ontology_annotation(oa);
        g.translate_annotation(&ontology, oa);
        if g.annotation_nodes.len() > mark {
            let ids = g.annotation_nodes.split_off(mark);
            g.ontology_nested.push((oa.clone(), ids));
        }
    }
    match (&mut g.recording, &mut *to) {
        (Some(r), Reader::Graphs(to)) => r.hand_on(HEADER_GRAPH, None, vec![ontology], &g.called_nodes, to),
        (Some(r), _) => r.finish_header(&ontology),
        (None, _) => {}
    }

    // Entities in render order; each entity's axioms by axiom-type index, then
    // per-type field order.
    for (kind, section) in [
        (Kind::AnnotationProperty, &ann_props),
        (Kind::Datatype, &datatypes),
        (Kind::ObjectProperty, &obj_props),
        (Kind::DataProperty, &data_props),
        (Kind::Class, &classes),
        (Kind::NamedIndividual, &individuals),
    ] {
        for iri in section.iter() {
            let axioms = if punned(iri) {
                let of_kind = |ac: &&AnnotatedComponent<RcStr>| owner_kind(&ac.component) == Some(kind);
                by_entity.get_mut(iri).map(|all| {
                    let (own, other) = std::mem::take(all).into_iter().partition(of_kind);
                    *all = other;
                    own
                })
            } else {
                by_entity.remove(iri)
            };
            if let Some(mut axioms) = axioms.filter(|axioms: &Vec<_>| !axioms.is_empty()) {
                axioms.sort_by(|a, b| cmp_annotated_axiom(a, b));
                let assertion = |ac: &&AnnotatedComponent<RcStr>| matches!(ac.component, Component::AnnotationAssertion(_));
                if let Some(order) = frame_orders.get(iri.as_str()).filter(|_| axioms.iter().any(assertion)) {
                    axioms.retain(|ac| !assertion(ac));
                    axioms.extend(order.iter().copied());
                }
                g.entity_start.insert(iri.clone(), g.counter);
                if g.subtree_debug {
                    eprintln!("[start] {iri} {}", g.counter);
                }
                g.cur_owner = iri.clone();
                g.begin_graph(iri.clone());
                g.cur_kind = Some(kind);
                g.intern.clear();
                g.graph_seq += 1;
                g.sub_sigs.clear();
                g.eq_sigs.clear();
                g.desharded_sigs.clear();
                for ac in &axioms {
                    if has_shared_structure(&ac.component) {
                        for ce in component_class_expressions(&ac.component) {
                            if !matches!(ce, CE::Class(_)) {
                                g.desharded_sigs.insert(ce_sig(ce));
                            }
                        }
                    }
                }
                g.seen_sigs.clear();
                g.carried_used.clear();
                g.carried_shared =
                    model.shared_anon.get(iri).cloned().unwrap_or_default();
                g.owner_shared_in_source =
                    model.owl_shared_owners.get(iri).cloned().unwrap_or_default();
                // An entity nothing but annotations state is declared where it is
                // named and declared nowhere.
                if axioms.iter().all(assertion) && !illegal.contains(iri) {
                    if let Some(of) = g.recording.as_ref().filter(|r| r.untyped.contains(&(kind, iri.clone()))).map(|_| kind) {
                        g.state_type(&Node::Iri(RcStr::from(iri.as_str())), of.type_iri());
                    }
                }
                // Where each graph numbers its own nodes, a datatype's definitions are
                // numbered once ahead of all that is said of it, and again in their place.
                if g.nodes_of_one_graph && kind == Kind::Datatype {
                    g.counter += definition_nodes(&axioms);
                }
                for ac in axioms {
                    if g.trace.as_deref() == Some(iri.as_str()) {
                        eprintln!(
                            "  [trace {}] AXIOM idx={} {:?}",
                            iri,
                            axiom_index(&ac.component),
                            std::mem::discriminant(&ac.component)
                        );
                    }
                    let gives_inverse = matches!(&ac.component, Component::SubObjectPropertyOf(ax)
                        if matches!((&ax.sub, &ax.sup), (SOPE::ObjectPropertyChain(_), OPE::InverseObjectProperty(_))));
                    if nodes_of_one_graph && gives_inverse {
                        g.out_of_count(|g| g.translate_axiom(iri, ac));
                    } else {
                        g.translate_axiom(iri, ac);
                    }
                }
                g.end_graph(Some(iri), to);
            } else if !illegal.contains(iri)
                && g.recording.as_ref().is_some_and(|r| r.untyped.contains(&(kind, iri.clone())))
            {
                g.begin_graph(iri.clone());
                g.cur_kind = Some(kind);
                g.state_type(&Node::Iri(RcStr::from(iri.as_str())), kind.type_iri());
                g.end_graph(Some(iri), to);
            }
        }
    }

    // Anonymous individuals come between the entity sections and the general
    // axioms: each is a blank node of its own, and the assertions hung off it are
    // its block's body. One id per individual, taken in the order the writer emits
    // the blocks in.
    g.cur_owner = "__anon_individuals__".to_string();
    {
        // An individual that every statement naming it is about is a graph
        // of its own, of those statements, in node order. A difference of
        // more than two, or of two of which it is the second, is passed
        // over.
        let mut naming: HashMap<String, Vec<&AnnotatedComponent<RcStr>>> = HashMap::new();
        for ac in StatedOrder::axioms(model) {
            // The annotations of the ontology are of no axiom. An individual that only
            // they name besides has its graph where each graph numbers its own nodes.
            if nodes_of_one_graph && matches!(ac.component, Component::OntologyAnnotation(_)) {
                continue;
            }
            for x in referenced_anonymous(ac) {
                naming.entry(x).or_default().push(ac);
            }
        }
        let mut ids: Vec<String> = naming.keys().cloned().collect();
        ids.sort();
        for x in ids {
            let mut refs = naming[&x].clone();
            refs.sort_by(|a, b| cmp_annotated_axiom(a, b));
            refs.dedup_by(|a, b| std::ptr::eq(*a, *b));
            let mut axioms = Vec::new();
            let mut root = true;
            for ac in refs {
                if let Component::DifferentIndividuals(d) = &ac.component {
                    if nodes_of_one_graph {
                        continue;
                    }
                    let first = d.0.iter().min_by(|a, b| cmp_individual(a, b));
                    if d.0.len() != 2 || !matches!(first, Some(Individual::Anonymous(a)) if a.0.as_ref() == x) {
                        continue;
                    }
                }
                let subject = match &ac.component {
                    Component::ObjectPropertyAssertion(ax) if nodes_of_one_graph => anonymous_id(&ax.from),
                    c => axiom_subject(c),
                };
                if subject.as_deref() != Some(x.as_str()) {
                    root = false;
                    break;
                }
                axioms.push(ac);
            }
            if !root {
                continue;
            }
            g.begin_graph(format!("{ANON_GRAPH}{x}"));
            g.intern.clear();
            g.graph_seq += 1;
            let before = g.anon_order.len();
            for ac in axioms {
                g.translate_axiom("__anon_individuals__", ac);
            }
            g.end_graph(None, to);
            if g.anon_order.len() > before {
                g.anon_roots.push(x);
            }
        }
    }

    // Annotation assertions on an IRI that no entity block carried — the IRI is
    // punned, or in no signature at all — are their own pass, after the anonymous
    // individuals and before the general axioms. Only an ANNOTATED one takes an
    // id, for its `owl:Axiom` node.
    {
        let typed: std::collections::HashSet<&String> = ann_props
            .iter()
            .chain(datatypes.iter())
            .chain(obj_props.iter())
            .chain(data_props.iter())
            .chain(classes.iter())
            .chain(individuals.iter())
            .collect();
        let ont_iri = model.ont.iter().find_map(|ac| match &ac.component {
            Component::OntologyID(id) => id.iri.as_ref().map(|i| i.as_ref().to_string()),
            _ => None,
        });
        let mut untyped: Vec<String> = by_entity
            .keys()
            .filter(|k| {
                (punned(k) || !typed.contains(*k))
                    && Some(k.as_str()) != ont_iri.as_deref()
                    // `owl:Thing` is a class like any other where the document declares it.
                    && !(k.as_str() == OWL_THING && classes.iter().any(|c| c == OWL_THING))
                    && by_entity[*k]
                        .iter()
                        .any(|ac| matches!(ac.component, Component::AnnotationAssertion(_)))
            })
            .cloned()
            .collect();
        // Where each graph numbers its own nodes, they come as the ontology holds them.
        let mut held = if nodes_of_one_graph {
            crate::io::owlrdf::held_assertions(model, &untyped)
        } else {
            Default::default()
        };
        untyped.sort_by(|a, b| {
            crate::io::owlrdf::iri_key(a).cmp(&crate::io::owlrdf::iri_key(b))
        });
        for iri in untyped {
            let mut axioms = by_entity.remove(&iri).unwrap_or_default();
            axioms.sort_by(|a, b| cmp_annotated_axiom(a, b));
            if let Some(held) = held.remove(&iri) {
                axioms = held;
            }
            g.entity_start.insert(iri.clone(), g.counter);
            if g.subtree_debug {
                eprintln!("[start] {iri} {}", g.counter);
            }
            g.cur_owner = iri.clone();
            g.begin_graph(iri.clone());
            g.intern.clear();
            g.graph_seq += 1;
            g.sub_sigs.clear();
            g.eq_sigs.clear();
            g.desharded_sigs.clear();
            g.seen_sigs.clear();
            g.carried_used.clear();
            for ac in axioms {
                if matches!(ac.component, Component::AnnotationAssertion(_)) {
                    g.translate_axiom(&iri, ac);
                }
            }
            g.end_graph(Some(&iri), to);
        }
    }

    // General axioms (GCIs, 3+ disjoint, DifferentIndividuals) render last, each
    // numbered as a graph of its own (its own intern), in axiom order.
    general.sort_by(|a, b| cmp_annotated_axiom(a, b));
    g.cur_owner = "__general__".to_string();
    for ac in general {
        g.begin_graph(format!("{GENERAL_GRAPH}{}", axiom_identity(ac)));
        g.intern.clear();
        g.graph_seq += 1;
        g.sub_sigs.clear();
        g.eq_sigs.clear();
        let start = g.counter;
        g.general_root.insert(axiom_identity(ac), start);
        let recorded = g.shared_seq.get("__general__").map_or(0, Vec::len);
        g.general_reif_for = Some(axiom_identity(ac));
        g.translate_axiom("__general__", ac);
        g.end_graph(None, to);
        g.general_reif_for = None;
        let shared: Vec<u64> = g
            .shared_seq
            .get("__general__")
            .map(|seq| seq[recorded..].iter().map(|(_, id)| *id).collect())
            .unwrap_or_default();
        if !shared.is_empty() {
            g.general_shared.insert(axiom_identity(ac), shared);
        }
        let nodes: Vec<u64> = (start..g.counter).filter(|n| g.nested.contains_key(n)).collect();
        if !nodes.is_empty() {
            g.general_nested.insert(axiom_identity(ac), nodes);
        }
    }

    // Rules run last, one graph for the whole section. A rule's own node comes
    // first, then its body and head lists — one cell and one atom node per atom.
    // The anonymous individuals the rules name, in the order they name them.
    let mut ruled: Vec<String> = Vec::new();
    let mut rules: Vec<&AnnotatedComponent<RcStr>> = model
        .ont
        .iter()
        .filter(|ac| matches!(ac.component, Component::Rule(_)))
        .collect();
    if !rules.is_empty() {
        let order = g.order;
        rules.sort_by(|a, b| order.component(&a.component, &b.component));
        g.cur_owner = "__rules__".to_string();
        g.begin_graph(RULES_GRAPH.to_string());
        g.intern.clear();
        g.graph_seq += 1;
        // The graph is written from the rules' variables first, in the order the
        // rules name them.
        let mut variables: Vec<Node> = Vec::new();
        for ac in rules {
            if let Component::Rule(r) = &ac.component {
                let id = g.fresh();
                g.rule_ids.push(id);
                g.cur_axiom = ac.ann.iter().any(|a| !a.ann.is_empty()).then(|| axiom_identity(ac));
                let _written = crate::io::stated_order::writing_axiom(ac);
                g.copied_whole = !g.cross_shared.is_empty() && has_shared_structure(&ac.component);
                g.holder = g.as_holder(&ac.component);
                g.translate_node_annotations(id, &ac.ann);
                for v in r.body.iter().chain(&r.head).flat_map(atom_variables) {
                    if !variables.contains(&v) {
                        variables.push(v);
                    }
                }
                let rule = Node::Blank(id);
                g.state_type(&rule, "http://www.w3.org/2003/11/swrl#Imp");
                let body = g.translate_atom_list(&r.body);
                g.state(&rule, "http://www.w3.org/2003/11/swrl#body", &body);
                let head = g.translate_atom_list(&r.head);
                g.state(&rule, "http://www.w3.org/2003/11/swrl#head", &head);
                let mut named = Vec::new();
                component_anonymous(&ac.component, &mut named);
                for x in named {
                    if !ruled.contains(&x) {
                        ruled.push(x);
                    }
                }
            }
        }
        match (&mut g.recording, &mut *to) {
            (Some(r), Reader::Graphs(to)) => r.hand_on(RULES_GRAPH, None, variables, &g.called_nodes, to),
            (Some(r), _) => {
                variables.iter().for_each(|v| r.write_from(v));
                g.end_graph(None, to);
            }
            (None, _) => {}
        }
    }
    if nodes_of_one_graph {
        return g;
    }

    // An annotated chain whose super-property is an inverse is stated under the
    // property the inverse names, as the nested source of its reification. Its
    // nodes come after every other: the list's cells, then the reification.
    let mut inverse_chains: Vec<&AnnotatedComponent<RcStr>> = model
        .ont
        .iter()
        .filter(|ac| {
            !ac.ann.is_empty()
                && matches!(&ac.component, Component::SubObjectPropertyOf(ax)
                    if matches!(ax.sub, SOPE::ObjectPropertyChain(_)) && matches!(ax.sup, OPE::InverseObjectProperty(_)))
        })
        .collect();
    inverse_chains.sort_by(|a, b| cmp_annotated_axiom(a, b));
    for ac in inverse_chains {
        let Component::SubObjectPropertyOf(ax) = &ac.component else { continue };
        let (SOPE::ObjectPropertyChain(chain), OPE::InverseObjectProperty(sup)) = (&ax.sub, &ax.sup) else {
            continue;
        };
        let owner = sup.0.as_ref().to_string();
        g.cur_owner = owner.clone();
        g.begin_graph(owner.clone());
        g.cur_axiom = ac.ann.iter().any(|a| !a.ann.is_empty()).then(|| axiom_identity(ac));
        let _written = crate::io::stated_order::writing_axiom(ac);
        g.intern.clear();
        g.graph_seq += 1;
        let (head, object) = g.translate_ope_list(chain);
        let rid = g.fresh();
        if g.recording.is_some() {
            // The layout nests the inverse and gives its node no number.
            let inverse = g.translate_ope(&ax.sup);
            g.state(&inverse, PROPERTY_CHAIN, &object);
            g.state_reification(rid, &inverse, PROPERTY_CHAIN, &object);
        }
        let members: String = chain
            .iter()
            .filter_map(|m| match m {
                OPE::ObjectProperty(p) => Some(format!("{}\u{2}", crate::io::owlrdf::esc_attr(p.0.as_ref()))),
                OPE::InverseObjectProperty(_) => None,
            })
            .collect();
        let pred = "http://www.w3.org/2002/07/owl#propertyChainAxiom";
        if let Some(head) = head {
            g.shared_seq.entry(owner.clone()).or_default().push((format!("LIST\u{1}{pred}\u{1}{members}"), head));
            g.reif.entry(owner.clone()).or_default().push((format!("~{pred}\u{1}N\u{1}genid{head}"), rid));
        }
        g.reif.entry(owner).or_default().push((format!("~{pred}\u{1}C\u{1}{members}"), rid));
        g.translate_node_annotations(rid, &ac.ann);
        g.end_graph(None, to);
    }

    // An annotated assertion on an inverse property is stated of the named
    // property, the other way round, where the assertion is stated, and its
    // annotations reify that statement. Its nodes come after every other: the
    // reification, then those its annotations take. Between named individuals
    // the reification is a root of the graph of its subject that way round;
    // naming an anonymous individual, it is a root of the graph that reached
    // the assertion, and names its anonymous members by id.
    let mut inverse_assertions: Vec<&AnnotatedComponent<RcStr>> = model
        .ont
        .iter()
        .filter(|ac| {
            !ac.ann.is_empty()
                && matches!(&ac.component, Component::ObjectPropertyAssertion(ax) if matches!(ax.ope, OPE::InverseObjectProperty(_)))
        })
        .collect();
    inverse_assertions.sort_by(|a, b| cmp_annotated_axiom(a, b));
    for ac in inverse_assertions {
        let Some((p, subject, target)) = inverse_assertion(&ac.component) else {
            let identity = axiom_identity(ac);
            // An assertion no graph reaches has no place in the layout.
            let Some(home) = g.anon_home.get(&identity).cloned() else { continue };
            g.cur_graph = home;
            g.cur_axiom = ac.ann.iter().any(|a| !a.ann.is_empty()).then_some(identity);
            let _written = crate::io::stated_order::writing_axiom(ac);
            let rid = g.fresh();
            if let Component::ObjectPropertyAssertion(ax) = &ac.component {
                let (s, o) = (g.translate_individual(&ax.to), g.translate_individual(&ax.from));
                g.state_reification(rid, &s, ope_iri(&ax.ope), &o);
            }
            g.cur_anon_axiom = Some(identity);
            g.restating = true;
            g.translate_node_annotations(rid, &ac.ann);
            g.restating = false;
            g.cur_anon_axiom = None;
            g.end_graph(None, to);
            continue;
        };
        let owner = subject.to_string();
        g.cur_owner = owner.clone();
        g.begin_graph(owner.clone());
        g.cur_axiom = ac.ann.iter().any(|a| !a.ann.is_empty()).then(|| axiom_identity(ac));
        let _written = crate::io::stated_order::writing_axiom(ac);
        g.intern.clear();
        g.graph_seq += 1;
        let rid = g.fresh();
        g.state_reification(rid, &Node::Iri(RcStr::from(subject)), p, &Node::Iri(RcStr::from(target)));
        let sig = format!(
            "{}\u{1}R\u{1}{}",
            crate::io::owlrdf::esc_attr(p),
            crate::io::owlrdf::esc_attr(target)
        );
        g.reif.entry(owner).or_default().push((sig, rid));
        g.restating = true;
        g.translate_node_annotations(rid, &ac.ann);
        g.restating = false;
        g.end_graph(None, to);
    }

    // The axioms about an individual a rule names that no graph reached are
    // stated in the rules' graph, their nodes after every other.
    if g.anon_present && !ruled.is_empty() {
        g.cur_owner = "__rules__".to_string();
        g.begin_graph(RULES_GRAPH.to_string());
        g.intern.clear();
        g.graph_seq += 1;
        for x in &ruled {
            g.reach(x, None);
        }
    }

    g
}

/// An assertion on an inverse property between named individuals, as the
/// statement of the named property it is: (property, subject, target).
fn inverse_assertion(c: &Component<RcStr>) -> Option<(&str, &str, &str)> {
    match c {
        Component::ObjectPropertyAssertion(ax) => match (&ax.ope, &ax.from, &ax.to) {
            (OPE::InverseObjectProperty(p), Individual::Named(target), Individual::Named(subject)) => {
                Some((p.0.as_ref(), subject.0.as_ref(), target.0.as_ref()))
            }
            _ => None,
        },
        _ => None,
    }
}

/// The entity whose rendered block this component becomes part of, when it
/// contributes one — the same set of component kinds the writer's `bodied` test
/// covers. A signature entity with a body gets a section whether or not it is
/// declared and whether or not it is built-in, so this is what decides that a
/// built-in like `rdfs:isDefinedBy` is walked.
fn body_owner(c: &Component<RcStr>) -> Option<String> {
    match c {
        Component::AnnotationAssertion(ax) => match &ax.subject {
            AnnotationSubject::IRI(i) => Some(i.as_ref().to_string()),
            _ => None,
        },
        Component::SubClassOf(ax) => match &ax.sub {
            CE::Class(s) => Some(s.0.as_ref().to_string()),
            _ => None,
        },
        Component::EquivalentClasses(ax) if ax.0.len() == 2 => match (&ax.0[0], &ax.0[1]) {
            (CE::Class(a), _) => Some(a.0.as_ref().to_string()),
            (_, CE::Class(b)) => Some(b.0.as_ref().to_string()),
            _ => None,
        },
        Component::DisjointClasses(ax) if ax.0.len() == 2 => match (&ax.0[0], &ax.0[1]) {
            (CE::Class(a), _) => Some(a.0.as_ref().to_string()),
            (_, CE::Class(b)) => Some(b.0.as_ref().to_string()),
            _ => None,
        },
        Component::DisjointUnion(ax) => Some(ax.0 .0.as_ref().to_string()),
        Component::ClassAssertion(ax) => match (&ax.ce, &ax.i) {
            (CE::Class(_), Individual::Named(i)) => Some(i.0.as_ref().to_string()),
            _ => None,
        },
        Component::SubAnnotationPropertyOf(ax) => Some(ax.sub.0.as_ref().to_string()),
        Component::SubObjectPropertyOf(ax) => match &ax.sub {
            SOPE::ObjectPropertyExpression(sub) => ope_named(sub),
            SOPE::ObjectPropertyChain(_) => None,
        },
        Component::InverseObjectProperties(ax) => match (ope_named(&ax.0), ope_named(&ax.1)) {
            (Some(a), Some(b)) => Some(if iri_order(&a, &b) == Ordering::Greater { b } else { a }),
            _ => None,
        },
        Component::AnnotationPropertyDomain(ax) => Some(ax.ap.0.as_ref().to_string()),
        Component::AnnotationPropertyRange(ax) => Some(ax.ap.0.as_ref().to_string()),
        _ => None,
    }
}

/// Whether the edge `c` states of `owner` is among `edges`, those of which a source
/// names one target for several axioms ([`crate::model::Model::one_target`]).
fn names_one_target(edges: &std::collections::HashSet<(String, String)>, owner: &str, c: &Component<RcStr>) -> bool {
    let property = match c {
        _ if edges.is_empty() => return false,
        Component::SubClassOf(_) => P_SUBCLASS,
        Component::EquivalentClasses(_) | Component::DatatypeDefinition(_) => P_EQUIV,
        Component::DisjointClasses(_) => P_DISJOINT,
        Component::ObjectPropertyDomain(_) | Component::DataPropertyDomain(_) => P_DOMAIN,
        Component::ObjectPropertyRange(_) | Component::DataPropertyRange(_) => P_RANGE,
        Component::ClassAssertion(_) => P_TYPE,
        _ => return false,
    };
    edges.contains(&(owner.to_string(), property.to_string()))
}

/// How many nodes the datatype definitions among `axioms` take: those of each one's data
/// range, and of an annotated one its `owl:Axiom` and each annotation that is annotated.
fn definition_nodes(axioms: &[&AnnotatedComponent<RcStr>]) -> u64 {
    use horned_owl::model::DataRange as DR;
    fn of_range(dr: &DR<RcStr>) -> u64 {
        match dr {
            DR::Datatype(_) => 0,
            DR::DataIntersectionOf(of) | DR::DataUnionOf(of) => 1 + of.iter().map(|dr| 1 + of_range(dr)).sum::<u64>(),
            DR::DataComplementOf(of) => 1 + of_range(of),
            DR::DataOneOf(literals) => 1 + literals.len() as u64,
            DR::DatatypeRestriction(_, facets) => 1 + 2 * facets.len() as u64,
        }
    }
    fn annotated(anns: &std::collections::BTreeSet<Annotation<RcStr>>) -> u64 {
        anns.iter().filter(|a| !a.ann.is_empty()).map(|a| 1 + annotated(&a.ann)).sum()
    }
    let definitions = axioms.iter().filter_map(|ac| match &ac.component {
        Component::DatatypeDefinition(ax) => Some((ax, &ac.ann)),
        _ => None,
    });
    definitions
        .map(|(ax, anns)| of_range(&ax.range) + if anns.is_empty() { 0 } else { 1 + annotated(anns) })
        .sum()
}

/// Whether every one of `members` is a named individual.
pub(crate) fn all_named(members: &[Individual<RcStr>]) -> bool {
    members.iter().all(|m| matches!(m, Individual::Named(_)))
}

/// A component rendered in the general-axioms section (not attributed to any
/// entity): a GCI (anonymous-subclass SubClassOf / all-anonymous Equivalent or
/// Disjoint classes), a 3+-operand DisjointClasses, or DifferentIndividuals.
fn is_general_axiom(c: &Component<RcStr>) -> bool {
    match c {
        Component::DisjointObjectProperties(ax) => ax.0.len() > 2,
        Component::DisjointDataProperties(ax) => ax.0.len() > 2,
        Component::HasKey(ax) => !matches!(ax.ce, CE::Class(_)),
        _ => matches!(
            c,
            Component::SubClassOf(_)
                | Component::EquivalentClasses(_)
                | Component::DisjointClasses(_)
                | Component::DisjointUnion(_)
                | Component::DifferentIndividuals(_)
        ),
    }
}

impl Genids {
    /// Translate one axiom, assigning genids to its anonymous nodes and, for an
    /// annotated axiom with an anonymous CE object, recording the shared genid.
    fn translate_axiom(&mut self, owner: &str, ac: &AnnotatedComponent<RcStr>) {
        // An axiom about an anonymous individual is numbered once, in the graph
        // that first reaches it.
        let anon_key = (self.anon_present && names_anonymous(&ac.component)).then(|| axiom_identity(ac));
        if let Some(key) = anon_key.filter(|k| self.reachable.contains(k)) {
            if !self.reached.insert(key) {
                return;
            }
            self.anon_home.insert(key, self.cur_graph.clone());
            self.anon_home_kind.extend(self.cur_kind.map(|kind| (key, kind)));
            self.anon_order.push(key);
        }
        let identifies = matches!(&ac.component, Component::SameIndividual(_) | Component::DifferentIndividuals(_));
        if let Some(axiom) = anon_key.or_else(|| identifies.then(|| axiom_identity(ac))) {
            let next = self.places.len();
            self.places.entry(axiom).or_insert(next);
        }
        // An axiom reached from an annotation is numbered inside the axiom
        // that annotation is on, which goes on after it.
        let outer = std::mem::replace(&mut self.cur_anon_axiom, anon_key);
        let outer_axiom = self.cur_axiom;
        let _written = crate::io::stated_order::writing_axiom(ac);
        self.axiom_depth += 1;
        self.translate_axiom_nodes(owner, ac);
        self.hold_what_is_reused(ac);
        self.axiom_depth -= 1;
        self.cur_anon_axiom = None;
        // …and, its own statements made, reaches the anonymous individuals it
        // names.
        if let Some(key) = anon_key {
            let reached = match &ac.component {
                Component::DifferentIndividuals(ax) if self.nodes_of_one_graph => {
                    ordered_individuals(&ax.0).into_iter().filter_map(anonymous_id).collect()
                }
                c => reached_individuals(c),
            };
            for x in reached {
                self.reach(&x, Some(key));
            }
        }
        self.cur_anon_axiom = outer;
        self.cur_axiom = outer_axiom;
    }

    fn translate_axiom_nodes(&mut self, owner: &str, ac: &AnnotatedComponent<RcStr>) {
        // Where no node is shared between graphs, none is between two axioms that
        // state the same thing either: each has an edge and an object of its own.
        // Only the axioms of which the source names one target do.
        if self.nodes_of_one_graph && !names_one_target(&self.one_target, owner, &ac.component) {
            self.twins.clear();
            self.eq_sigs.clear();
            self.sub_sigs.clear();
        }
        // An axiom in which one anonymous structure appears twice is copied
        // whole before it is translated, so nothing in it is the object another
        // axiom holds, whatever the record says.
        let sharing = !self.shared_occurrences.is_empty() || !self.cross_shared.is_empty();
        self.copied_whole = sharing && has_shared_structure(&ac.component);
        self.axiom_shared = if self.shared_occurrences.is_empty() || self.copied_whole {
            HashMap::new()
        } else {
            self.shared_occurrences
                .get(&axiom_identity(ac))
                .map(|nodes| shared_groups(nodes, &ac.component))
                .unwrap_or_default()
        };
        self.holder = self.as_holder(&ac.component);
        self.stating = match &ac.component {
            _ if self.axiom_shared.is_empty() && self.holder.is_none() => None,
            Component::SubClassOf(ax) => Some((P_SUBCLASS, ce_sig(&ax.sup))),
            Component::EquivalentClasses(horned_owl::model::EquivalentClasses(ops))
            | Component::DisjointClasses(horned_owl::model::DisjointClasses(ops)) => {
                let pred = if matches!(ac.component, Component::EquivalentClasses(_)) { P_EQUIV } else { P_DISJOINT };
                let mut anonymous = ops.iter().filter(|c| !matches!(c, CE::Class(_)));
                anonymous.next().filter(|_| anonymous.next().is_none()).map(|ce| (pred, ce_sig(ce)))
            }
            _ => None,
        };
        // A pending group belongs to ONE axiom's translation. A translation that
        // short-circuits before its take() leaves the flag armed, and the next
        // axiom — possibly another OWNER's equivalence — would hand its target
        // the group's node. The SubClassOf arm re-derives both below; every
        // other arm must start clean.
        self.span_pending = None;
        self.cross_pending = None;
        self.cur_axiom = ac.ann.iter().any(|a| !a.ann.is_empty()).then(|| axiom_identity(ac));
        match &ac.component {
            Component::SubClassOf(ax) => {
                let sub = if matches!(ax.sub, CE::Class(_)) {
                    None
                } else {
                    Some(&ax.sub)
                };
                // A super takes the node of an earlier super of this entity with
                // the same structure (`sub_sigs`): axioms that differ only in
                // their annotations make one statement, of one node. An
                // equivalence or a disjointness over the same structure states
                // another predicate, of a node of its own, so a super shares one
                // with it only on identity, where the model this was built from
                // held one object: `carried_shared` (a node an earlier write
                // shared, or an operand `relax` made a superclass) and
                // `owner_shared_in_source` (one `rdf:nodeID` the source names
                // from both places).
                //
                // `carried_shared` is matched by structural hash, so each entry
                // is spent once (`carried_used`): unspent, it would claim every
                // plain twin `relax` or `materialize` made — 51,425 of them on
                // `oba-full.owl`, against 3 nodes that are one object.
                let sup_sig = ce_sig(&ax.sup);
                let carried_here = self
                    .carried_shared
                    .contains(&crate::io::anon_sig_hash(&sup_sig))
                    && !self.carried_used.contains(&sup_sig);
                let c_sub = self.sub_sigs.contains(&sup_sig);
                let c_star = self.owner_shared_in_source.contains("*");
                let c_key = self.source_shares(&ax.sup);
                if c_sub { self.by_clause[0] += 1; }
                if carried_here { self.by_clause[1] += 1; }
                if c_star { self.by_clause[2] += 1; }
                if c_key { self.by_clause[3] += 1; }
                let identity = carried_here || c_star || c_key;
                // That one structure stands twice inside it changes nothing between two
                // axioms of one statement.
                let reuse = c_sub || (identity && !self.desharded_sigs.contains(&sup_sig));
                if carried_here {
                    self.carried_used.insert(sup_sig.clone());
                }
                // Sharing on identity is recorded for the writer: it is what lets
                // a node reach across predicates, and a structurally-equal
                // operand render as a reference to it.
                if identity && !matches!(ax.sup, CE::Class(_)) {
                    self.reused.entry(owner.to_string()).or_default().insert(sup_sig.clone());
                }
                // A `spanGaps` re-link shares one blank node with every other
                // re-link made from the same source expression.
                self.span_pending = if self.span_shared.is_empty() {
                    None
                } else {
                    self.span_shared.get(&format!("{}\u{1}{}", owner, sup_sig)).copied()
                };
                // Reset per axiom: an intern-reuse returns before the take(),
                // and a stale pending group must never leak into the NEXT
                // axiom's translation. Only an ANNOTATED member takes the
                // group's node: a reification must point at a labeled node, and
                // structurally-equal reified targets of one minted object share
                // it across owners. A BARE member renders its own inline copy —
                // one anonymous node per edge, fresh numbering — exactly as the
                // reference files do for bare minted edges.
                self.cross_pending = None;
                if self.trace.as_deref() == Some(owner) {
                    eprintln!(
                        "  [trace {owner}] sup={} span_pending={:?} cross={:?} cross_shared={}",
                        &sup_sig[..sup_sig.len().min(60)],
                        self.span_pending,
                        shared_key::of(&ax.sup)
                            .and_then(|k| self.cross_shared.get(&format!("{owner}\u{1}{k}")).copied()),
                        self.cross_shared.len()
                    );
                }
                if self.span_pending.is_none() {
                    self.arm_cross_group(owner, &ax.sup, !ac.ann.is_empty());
                }
                let subject = sub.and_then(|s| self.translate_ce(s));
                let subject = self.ce_node(&ax.sub, subject);
                if let Some(id) =
                    self.single_triple_ce_reif(&subject, P_SUBCLASS, &ax.sup, &ac.ann, reuse, Some(P_SUBCLASS))
                {
                    if !matches!(ax.sup, CE::Class(_)) {
                        // Record in BOTH: `sub_sigs` gates whether a bare super may
                        // reuse at all (an equiv operand must not be reused by one),
                        // while `intern` is what `translate_ce_maybe_reuse` actually
                        // looks the id up in. Setting the gate without the entry
                        // leaves `reuse = true` finding nothing and allocating
                        // anyway.
                        self.note_stated_with(owner, P_SUBCLASS, &ax.sup, id);
                        self.sub_sigs.insert(sup_sig.clone());
                        self.operand_minted.remove(&sup_sig);
                        self.intern.insert(sup_sig, id);
                    }
                    if !ac.ann.is_empty() {
                        self.record_shared(owner, &ax.sup, id);
                    }
                }
            }
            Component::EquivalentClasses(ax) => {
                // An equivalence that repeats one structure inside itself has a
                // fresh object per occurrence, so nothing else may reuse their
                // blank nodes — see `has_shared_structure`.
                let desharded = has_shared_structure(&ac.component);
                self.record_operands = !desharded;
                let members = ordered_ces(&ax.0);
                if members.len() > 2 {
                    self.chain_ce(owner, &members, ac);
                    for m in &members {
                        if let CE::Class(c) = m {
                            self.also_from(Kind::Class, &c.0);
                        }
                    }
                } else {
                    self.pairwise_ce(owner, &ax.0, &ac.ann, P_EQUIV);
                }
                self.record_operands = false;
            }
            Component::EquivalentObjectProperties(ax) if ordered_opes(&ax.0).len() > 2 => {
                let members = ordered_opes(&ax.0);
                self.chain_ope(owner, &members, ac);
                for m in members {
                    if let OPE::ObjectProperty(p) = m {
                        self.also_from(Kind::ObjectProperty, &p.0);
                    }
                }
            }
            // An equivalence that a command made one of one property is no statement, and
            // what annotates the axiom has none to be about.
            Component::EquivalentObjectProperties(ax) if ax.0.len() < 2 => {}
            Component::EquivalentDataProperties(ax) if ax.0.len() < 2 => {}
            // Three or more equivalent data properties are their consecutive
            // pairs, taken in the order of a hash set of those pairs.
            Component::EquivalentDataProperties(ax)
                if ax.0.iter().map(|d| d.0.as_ref()).collect::<std::collections::BTreeSet<&str>>().len() > 2 =>
            {
                let mut members: Vec<&horned_owl::model::DataProperty<RcStr>> = ax.0.iter().collect();
                members.sort_by(|a, b| crate::owlapi_hash::iri_cmp(a.0.as_ref(), b.0.as_ref()));
                members.dedup();
                if !ac.ann.is_empty() || self.recording.is_some() {
                    let hashes: Vec<i32> = members
                        .windows(2)
                        .map(|w| {
                            let pair = Component::EquivalentDataProperties(horned_owl::model::EquivalentDataProperties(
                                vec![w[0].clone(), w[1].clone()],
                            ));
                            crate::owlapi_hash::axiom_hash(&pair, &ac.ann, self.order).unwrap_or(0)
                        })
                        .collect();
                    let mut first = None;
                    let axiom = axiom_identity(ac);
                    for i in crate::owlapi_hash::hashset_order(&hashes) {
                        let (a, b) = (members[i], members[i + 1]);
                        let (a, b) = (self.entity(Kind::DataProperty, &a.0), self.entity(Kind::DataProperty, &b.0));
                        self.state(&a, P_EQUIV_PROPERTY, &b);
                        if ac.ann.is_empty() {
                            continue;
                        }
                        let rid = self.fresh();
                        self.state_reification(rid, &a, P_EQUIV_PROPERTY, &b);
                        self.chain_reif.entry((axiom, i)).or_insert(rid);
                        self.translate_pair_annotations(&mut first, rid, &ac.ann);
                    }
                }
                for m in members {
                    self.also_from(Kind::DataProperty, &m.0);
                }
            }
            Component::DisjointClasses(ax) => {
                if ax.0.len() == 2 {
                    self.pairwise_ce(owner, &ax.0, &ac.ann, P_DISJOINT);
                } else {
                    // AllDisjointClasses: node, then members list, then anns.
                    let node = self.fresh();
                    let list = self.translate_ce_list(&ax.0, false);
                    self.state_members(node, "http://www.w3.org/2002/07/owl#AllDisjointClasses", MEMBERS, &list);
                    self.translate_node_annotations(node, &ac.ann);
                }
            }
            Component::DisjointUnion(ax) => {
                // subject = named class, object = list of expressions.
                const DISJOINT_UNION: &str = "http://www.w3.org/2002/07/owl#disjointUnionOf";
                let subject = self.entity(Kind::Class, &ax.0 .0);
                let list = self.translate_ce_list(&ax.1, false);
                let head = list.cells.first().copied();
                let object = self.state_list(&list.cells, &list.members, RDF_LIST);
                self.state(&subject, DISJOINT_UNION, &object);
                if !ac.ann.is_empty() {
                    // The reification's target is the collection, whose named
                    // members are its signature.
                    let rid = self.fresh();
                    self.state_reification(rid, &subject, DISJOINT_UNION, &object);
                    let mut named: Vec<&str> = ax
                        .1
                        .iter()
                        .filter_map(|c| match c {
                            CE::Class(c) => Some(c.0.as_ref()),
                            _ => None,
                        })
                        .collect();
                    named.sort_by(|a, b| iri_order(a, b));
                    named.dedup();
                    let members: String =
                        named.iter().map(|iri| format!("{}\u{2}", crate::io::owlrdf::esc_attr(iri))).collect();
                    let pred = "http://www.w3.org/2002/07/owl#disjointUnionOf";
                    self.record_list(owner, pred, &members, head, rid);
                    self.reif.entry(self.cur_owner.clone()).or_default().push((format!("{pred}\u{1}C\u{1}{members}"), rid));
                    self.translate_node_annotations(rid, &ac.ann);
                }
            }
            // `P rdfs:range C` / `P rdfs:domain C`: the SUBJECT is the property
            // expression, and an `ObjectInverseOf` subject is a blank node of its
            // own, allocated before the object — a single-triple axiom resolves its
            // subject node first. Hence the explicit `translate_ope` call: the
            // subject passed to `single_triple_ce_reif` is `None`, so nothing else
            // would allocate that node and every genid after an inverse domain or
            // range would be short by one.
            // `i rdf:type C`: an anonymous C takes a genid (and its nested nodes
            // theirs), a named one takes none.
            Component::ClassAssertion(ax) => {
                let subject = self.translate_individual(&ax.i);
                let twin = format!("{P_TYPE}\u{1}{}\u{1}{}", individual_key(&ax.i), ce_sig(&ax.ce));
                let stated = self.twins.get(&twin).copied();
                if ac.ann.is_empty() {
                    if stated.is_none() {
                        let id = self.single_triple_ce_of(owner, &subject, P_TYPE, &ax.ce, &ac.ann, None);
                        self.twins.insert(twin, id);
                    }
                } else {
                    // The reification's source.
                    self.object(&ax.i);
                    let named = matches!(ax.i, Individual::Named(_));
                    let id = match stated {
                        Some(id) => {
                            self.reify_ce_statement(&subject, P_TYPE, &ax.ce, id, &ac.ann, named.then_some(P_TYPE));
                            id
                        }
                        None => {
                            let id = self.single_triple_ce_of(
                                owner,
                                &subject,
                                P_TYPE,
                                &ax.ce,
                                &ac.ann,
                                named.then_some(P_TYPE),
                            );
                            self.twins.insert(twin, id);
                            id
                        }
                    };
                    if let Some(id) = id {
                        if named {
                            self.record_shared(owner, &ax.ce, id);
                        } else if let Some(axiom) = self.cur_anon_axiom {
                            self.anon_ce.insert(axiom, id);
                        }
                    }
                }
            }
            // Property assertions are single triples, an assertion on an inverse
            // stated the other way round: the subject's node, the object's, then
            // the reification node of an annotated one.
            Component::ObjectPropertyAssertion(ax) => {
                let (from, to) = match &ax.ope {
                    OPE::ObjectProperty(_) => (&ax.from, &ax.to),
                    OPE::InverseObjectProperty(_) => (&ax.to, &ax.from),
                };
                let p = RcStr::from(ope_iri(&ax.ope));
                let s = self.translate_individual(from);
                match &ax.ope {
                    OPE::ObjectProperty(p) | OPE::InverseObjectProperty(p) => self.entity(Kind::ObjectProperty, &p.0),
                };
                let o = self.translate_individual(to);
                self.state_by(&s, &p, &o);
                self.object(to);
                // The assertion stated the other way round is a new axiom without
                // the annotations, so only an assertion on a named property
                // reifies here. The reification of one on an inverse takes its
                // nodes after every other (`inverse_assertion`).
                let about_another = named_individual(from).is_some_and(|iri| iri != self.cur_graph);
                if self.nodes_of_one_graph
                    && !ac.ann.is_empty()
                    && matches!(ax.ope, OPE::InverseObjectProperty(_))
                    && !about_another
                {
                    self.out_of_count(|g| {
                        let rid = g.fresh();
                        g.state_reification(rid, &s, &p, &o);
                        g.translate_node_annotations(rid, &ac.ann);
                    });
                }
                if !ac.ann.is_empty() && matches!(ax.ope, OPE::ObjectProperty(_)) {
                    self.object(from);
                    self.object(to);
                    let rid = self.fresh();
                    self.state_reification(rid, &s, &p, &o);
                    if let (Individual::Named(_), Individual::Named(o)) = (from, to) {
                        let p = ope_owner(&ax.ope);
                        let sig = format!(
                            "{}\u{1}R\u{1}{}",
                            crate::io::owlrdf::esc_attr(&p),
                            crate::io::owlrdf::esc_attr(o.0.as_ref())
                        );
                        self.reif.entry(self.cur_owner.clone()).or_default().push((sig, rid));
                    }
                    self.translate_node_annotations(rid, &ac.ann);
                }
            }
            Component::DataPropertyAssertion(ax) => {
                let (s, p) = (self.translate_individual(&ax.from), ax.dp.0.underlying());
                self.entity(Kind::DataProperty, &ax.dp.0);
                let o = self.literal(&ax.to);
                self.state_by(&s, &p, &o);
                if !ac.ann.is_empty() {
                    self.object(&ax.from);
                    let rid = self.fresh();
                    self.state_reification(rid, &s, &p, &o);
                    if matches!(ax.from, Individual::Named(_)) {
                        let sig = format!(
                            "{}\u{1}L\u{1}{}",
                            crate::io::owlrdf::esc_attr(ax.dp.0.as_ref()),
                            crate::io::owlrdf::text(ax.to.literal())
                        );
                        self.reif.entry(self.cur_owner.clone()).or_default().push((sig, rid));
                    }
                    self.translate_node_annotations(rid, &ac.ann);
                }
            }
            // A negative assertion is a node of its own, carrying its terms and
            // its annotations.
            Component::NegativeObjectPropertyAssertion(ax) => {
                let id = self.fresh();
                self.object(&ax.from);
                self.object(&ax.to);
                if let (Individual::Named(_), Individual::Named(o)) = (&ax.from, &ax.to) {
                    // An inverse property is nested, so the block names none.
                    let prop = ope_named(&ax.ope).map(|p| crate::io::owlrdf::esc_attr(&p)).unwrap_or_default();
                    let sig = format!("NPA\u{1}{prop}\u{1}R\u{1}{}", crate::io::owlrdf::esc_attr(o.0.as_ref()));
                    self.reif.entry(self.cur_owner.clone()).or_default().push((sig, id));
                }
                let from = self.translate_individual(&ax.from);
                let property = self.translate_ope(&ax.ope);
                let to = self.translate_individual(&ax.to);
                self.state_negative_assertion(id, &from, &property, "http://www.w3.org/2002/07/owl#targetIndividual", &to);
                self.translate_node_annotations(id, &ac.ann);
            }
            Component::NegativeDataPropertyAssertion(ax) => {
                let id = self.fresh();
                self.object(&ax.from);
                if matches!(ax.from, Individual::Named(_)) {
                    let sig = format!(
                        "NPA\u{1}{}\u{1}L\u{1}{}",
                        crate::io::owlrdf::esc_attr(ax.dp.0.as_ref()),
                        crate::io::owlrdf::text(ax.to.literal())
                    );
                    self.reif.entry(self.cur_owner.clone()).or_default().push((sig, id));
                }
                let from = self.translate_individual(&ax.from);
                let property = self.entity(Kind::DataProperty, &ax.dp.0);
                let to = self.literal(&ax.to);
                self.state_negative_assertion(id, &from, &property, "http://www.w3.org/2002/07/owl#targetValue", &to);
                self.translate_node_annotations(id, &ac.ann);
            }
            Component::ObjectPropertyRange(ax) => self.property_class(owner, &ax.ope, P_RANGE, &ax.ce, &ac.ann),
            Component::ObjectPropertyDomain(ax) => self.property_class(owner, &ax.ope, P_DOMAIN, &ax.ce, &ac.ann),
            Component::SubObjectPropertyOf(ax) => {
                if let SOPE::ObjectPropertyChain(chain) = &ax.sub {
                    // superProperty propertyChainAxiom (chain list).
                    let subject = self.translate_ope(&ax.sup);
                    // list of properties (each named → no node, but list cells count)
                    let (head, object) = self.translate_ope_list(chain);
                    self.state(&subject, PROPERTY_CHAIN, &object);
                    if !ac.ann.is_empty() {
                        // An annotated chain reifies to an `owl:Axiom` node whose
                        // target is the chain list. Record its signature like an
                        // annotated assertion's, so the writer can place the block
                        // by node id: without it the block has no id to sort on and
                        // falls to the end of the entity, putting RO's annotated
                        // `RO_0002432` chain after its `IAO_0000115` definition,
                        // when axiom-type order — chain (25) before annotation
                        // assertion (34) — puts it first.
                        let rid = self.fresh();
                        self.state_reification(rid, &subject, PROPERTY_CHAIN, &object);
                        let mut members = String::new();
                        for m in chain {
                            // Only a NAMED member carries `rdf:about`; an inverse is
                            // an anonymous node, which `reif_signature` skips.
                            if let OPE::ObjectProperty(p) = m {
                                members.push_str(&crate::io::owlrdf::esc_attr(p.0.as_ref()));
                                members.push('\u{2}');
                            }
                        }
                        let pred = "http://www.w3.org/2002/07/owl#propertyChainAxiom";
                        self.record_list(owner, pred, &members, head, rid);
                        self.reif.entry(self.cur_owner.clone()).or_default().push((format!("{pred}\u{1}C\u{1}{members}"), rid));
                        self.translate_node_annotations(rid, &ac.ann);
                    }
                } else {
                    // `sub rdfs:subPropertyOf super`. Either side may be an
                    // `ObjectInverseOf`, which is an anonymous node of its own —
                    // RO's `RO_0002378 ⊑ inverse(RO_0002376)` is one, and the id
                    // it takes shifts every later node in the document.
                    if let SOPE::ObjectPropertyExpression(sub) = &ax.sub {
                        self.property_edge(owner, sub, P_SUB_PROPERTY, EdgeObject::Property(&ax.sup), &ac.ann);
                    }
                }
            }
            Component::AnnotationAssertion(ax) => {
                // An anonymous subject or value is a node of its own; an annotated
                // assertion reifies to an owl:Axiom node. Record its (property ⊕
                // value) signature so the writer can order the block, unless it
                // names an anonymous individual: that block is ordered by its node
                // (`anon_reif`).
                let anon_subject = match &ax.subject {
                    AnnotationSubject::AnonymousIndividual(a) => Some(a.0.as_ref()),
                    AnnotationSubject::IRI(_) => None,
                };
                let anon_value = match &ax.ann.av {
                    AnnotationValue::AnonymousIndividual(a) => Some(a.0.as_ref()),
                    _ => None,
                };
                let s = match &ax.subject {
                    AnnotationSubject::AnonymousIndividual(a) => self.translate_anonymous(a.0.as_ref()),
                    AnnotationSubject::IRI(i) => Node::Iri(i.underlying()),
                };
                let p = ax.ann.ap.0.underlying();
                self.entity(Kind::AnnotationProperty, &ax.ann.ap.0);
                if let Some(x) = anon_value {
                    self.translate_anonymous(x);
                    self.object_anon(x);
                }
                let o = self.value_node(&ax.ann.av);
                self.state_by(&s, &p, &o);
                if !ac.ann.is_empty() {
                    // The reification's source and target.
                    for x in anon_subject.into_iter().chain(anon_value) {
                        self.object_anon(x);
                    }
                    let rid = self.fresh();
                    self.state_reification(rid, &s, &p, &o);
                    if anon_subject.is_none() && anon_value.is_none() {
                        let prop = crate::io::owlrdf::esc_attr(ax.ann.ap.0.as_ref());
                        let sig = format!("{prop}\u{1}{}", ann_value_tsig(&ax.ann.av));
                        self.reif.entry(self.cur_owner.clone()).or_default().push((sig, rid));
                    }
                    self.translate_node_annotations(rid, &ac.ann);
                }
            }
            // `P rdfs:range <data range>` / `rdfs:domain`: the range may be a whole
            // subtree, and RO's `RO_0002029` is one — an `rdfs:Datatype` node with
            // two `owl:withRestrictions` cells and two facet nodes, five ids in
            // all, so the range itself has to be walked and not just the
            // reification node.
            Component::DataPropertyRange(ax) => {
                let subject = self.entity(Kind::DataProperty, &ax.dp.0);
                self.single_triple_dr_reif(owner, &subject, &ax.dr, &ac.ann, P_RANGE);
            }
            Component::DatatypeDefinition(ax) => {
                let subject = self.entity(Kind::Datatype, &ax.kind.0);
                self.single_triple_dr_reif(owner, &subject, &ax.range, &ac.ann, P_EQUIV);
            }
            Component::DataPropertyDomain(ax) => {
                let subject = self.entity(Kind::DataProperty, &ax.dp.0);
                let twin = format!("{P_DOMAIN}\u{1}{}\u{1}{}", ax.dp.0.as_ref(), ce_sig(&ax.ce));
                let id = match self.twins.get(&twin) {
                    Some(&id) => {
                        self.reify_ce_statement(&subject, P_DOMAIN, &ax.ce, id, &ac.ann, Some(P_DOMAIN));
                        id
                    }
                    None => {
                        let id = self.single_triple_ce_of(owner, &subject, P_DOMAIN, &ax.ce, &ac.ann, Some(P_DOMAIN));
                        self.twins.insert(twin, id);
                        id
                    }
                };
                if let (false, Some(id)) = (ac.ann.is_empty(), id) {
                    self.record_shared(owner, &ax.ce, id);
                }
            }
            // A key is one list over its properties — object properties, then
            // inverses, then data properties — with a cell per property, after
            // the node of an anonymous class.
            Component::HasKey(ax) => {
                const HAS_KEY: &str = "http://www.w3.org/2002/07/owl#hasKey";
                let class = self.translate_ce(&ax.ce);
                let subject = self.ce_node(&ax.ce, class);
                let mut props: Vec<&horned_owl::model::PropertyExpression<RcStr>> = ax.vpe.iter().collect();
                props.sort_by(|a, b| key_rank(a).cmp(&key_rank(b)));
                let mut list = CellsAndMembers::default();
                for pe in props.iter().rev() {
                    list.cells.insert(0, self.fresh_cell());
                    let member = match pe {
                        horned_owl::model::PropertyExpression::ObjectPropertyExpression(ope) => self.translate_ope(ope),
                        horned_owl::model::PropertyExpression::DataProperty(d) => self.entity(Kind::DataProperty, &d.0),
                        horned_owl::model::PropertyExpression::AnnotationProperty(p) => {
                            self.entity(Kind::AnnotationProperty, &p.0)
                        }
                    };
                    list.members.insert(0, member);
                }
                let head = list.cells.first().copied();
                let object = self.state_list(&list.cells, &list.members, RDF_LIST);
                self.state(&subject, HAS_KEY, &object);
                if !ac.ann.is_empty() {
                    // The reification's target is the collection, whose named
                    // members are its signature.
                    let rid = self.fresh();
                    self.state_reification(rid, &subject, HAS_KEY, &object);
                    let members: String = props
                        .iter()
                        .filter_map(|pe| match pe {
                            horned_owl::model::PropertyExpression::ObjectPropertyExpression(OPE::ObjectProperty(p)) => {
                                Some(p.0.as_ref())
                            }
                            horned_owl::model::PropertyExpression::DataProperty(d) => Some(d.0.as_ref()),
                            _ => None,
                        })
                        .map(|iri| format!("{}\u{2}", crate::io::owlrdf::esc_attr(iri)))
                        .collect();
                    let pred = "http://www.w3.org/2002/07/owl#hasKey";
                    self.record_list(owner, pred, &members, head, rid);
                    self.reif.entry(self.cur_owner.clone()).or_default().push((format!("{pred}\u{1}C\u{1}{members}"), rid));
                    self.translate_node_annotations(rid, &ac.ann);
                }
            }
            // `AllDisjointProperties`, for any number of members but two: the
            // axiom's node, then its members list.
            Component::DisjointObjectProperties(ax) if ax.0.len() != 2 => {
                let node = self.fresh();
                self.all_disjoint_node.insert(axiom_identity(ac), node);
                let mut members: Vec<&OPE<RcStr>> = ax.0.iter().collect();
                members.sort_by(|a, b| crate::io::owlfunc::cmp_ope(a, b));
                self.translate_node_annotations(node, &ac.ann);
                let mut list = CellsAndMembers::default();
                for m in members.iter().rev() {
                    list.cells.insert(0, self.fresh_cell());
                    let member = self.translate_ope(m);
                    list.members.insert(0, member);
                }
                self.state_members(node, "http://www.w3.org/2002/07/owl#AllDisjointProperties", MEMBERS, &list);
            }
            Component::DisjointDataProperties(ax) if ax.0.len() != 2 => {
                let node = self.fresh();
                self.all_disjoint_node.insert(axiom_identity(ac), node);
                self.translate_node_annotations(node, &ac.ann);
                let mut members: Vec<&horned_owl::model::DataProperty<RcStr>> = ax.0.iter().collect();
                members.sort_by(|a, b| crate::owlapi_hash::iri_cmp(a.0.as_ref(), b.0.as_ref()));
                let mut list = CellsAndMembers::default();
                for m in members.into_iter().rev() {
                    list.cells.insert(0, self.fresh_cell());
                    let member = self.entity(Kind::DataProperty, &m.0);
                    list.members.insert(0, member);
                }
                self.state_members(node, "http://www.w3.org/2002/07/owl#AllDisjointProperties", MEMBERS, &list);
            }
            // A `DifferentIndividuals` of one member, or of three or more, is one
            // `owl:AllDifferent` node carrying an `owl:distinctMembers` list, so it
            // costs one id for the axiom node plus one per list cell. Two members
            // are written as a single `owl:differentFrom` edge instead, which costs
            // nothing but the reification node an annotated axiom needs.
            Component::DifferentIndividuals(ax) => {
                if self.nodes_of_one_graph || ax.0.len() != 2 {
                    let node = self.fresh();
                    let list = self.translate_ind_list(&ax.0);
                    self.state_members(
                        node,
                        "http://www.w3.org/2002/07/owl#AllDifferent",
                        "http://www.w3.org/2002/07/owl#distinctMembers",
                        &list,
                    );
                    for m in &ax.0 {
                        self.object(m);
                    }
                    let lost = self.nodes_of_one_graph && Behaviour::DifferencesLoseTheirAnnotations.is_reproduced();
                    if !lost {
                        self.translate_node_annotations(node, &ac.ann);
                    } else if ac.ann.iter().any(|a| !a.ann.is_empty()) {
                        self.called_nodes.insert(node);
                    }
                    self.also_from_individuals(&ax.0);
                } else {
                    self.individual_pairs(&ax.0, ac, false, "http://www.w3.org/2002/07/owl#differentFrom");
                }
            }
            // A sameness is one `owl:sameAs` edge per consecutive pair of its
            // members in order, each reified on its own when annotated.
            // Where no node is shared between graphs, it is an edge for every pair, and one
            // node reifies all of them where [`Behaviour::SamenessIsReifiedOnce`].
            Component::SameIndividual(ax) if self.nodes_of_one_graph => {
                const SAME_AS: &str = "http://www.w3.org/2002/07/owl#sameAs";
                let mut members: Vec<&Individual<RcStr>> = ax.0.iter().collect();
                members.sort_by(|a, b| cmp_individual(a, b));
                crate::io::lone_members::each_once(&mut members);
                let one_node = Behaviour::SamenessIsReifiedOnce.is_reproduced();
                let mut reified = None;
                for (i, a) in members.iter().enumerate() {
                    for b in &members[i + 1..] {
                        let (s, o) = (self.translate_individual(a), self.translate_individual(b));
                        self.state(&s, SAME_AS, &o);
                        if ac.ann.is_empty() {
                            continue;
                        }
                        let first = reified.is_none();
                        let node = match reified {
                            Some(node) if one_node => node,
                            _ => self.fresh(),
                        };
                        reified = Some(node);
                        self.state_reification(node, &s, SAME_AS, &o);
                        if first || !one_node {
                            if !first {
                                self.annotated_annotations.clear();
                            }
                            self.translate_node_annotations(node, &ac.ann);
                        }
                    }
                }
            }
            Component::SameIndividual(ax) => {
                self.individual_pairs(&ax.0, ac, true, "http://www.w3.org/2002/07/owl#sameAs");
                self.also_from_individuals(&ax.0);
            }
            // Declarations, property characteristics and the binary property
            // axioms: single triples, whose only nodes are the inverse property
            // expressions among their terms — in order, subject first — and the
            // reification node of an annotated one.
            _ => {
                if let Some((subject, pred, object)) = property_triple(&ac.component) {
                    self.property_edge(owner, subject, pred, object, &ac.ann);
                } else {
                    for ope in inverse_terms(&ac.component) {
                        self.translate_ope(ope);
                    }
                    let edge = self.edge(&ac.component);
                    if let Some((s, p, o)) = &edge {
                        self.state(s, p, o);
                    }
                    if !ac.ann.is_empty() {
                        let rid = self.fresh();
                        if let Some((s, p, o)) = &edge {
                            self.state_reification(rid, s, p, o);
                        }
                        if let Some(sig) = edge_reif_sig(&ac.component) {
                            self.reif.entry(self.cur_owner.clone()).or_default().push((sig, rid));
                        }
                        self.translate_node_annotations(rid, &ac.ann);
                    }
                }
            }
        }
    }

    /// The first cell of a list an annotated axiom names twice, as its object
    /// and as its reification's target: Turtle names the list by that id.
    /// Recorded by the predicate and the named members, and the reification
    /// `rid` under the signature it has when its target is named by that id.
    fn record_list(&mut self, owner: &str, pred: &str, members: &str, head: Option<u64>, rid: u64) {
        if let Some(head) = head {
            self.shared_seq.entry(owner.to_string()).or_default().push((format!("LIST\u{1}{pred}\u{1}{members}"), head));
            self.reif.entry(self.cur_owner.clone()).or_default().push((format!("{pred}\u{1}N\u{1}genid{head}"), rid));
        }
    }

    /// An object property's domain or range: the property's node when it is an
    /// inverse, then the class. An inverse subject's block is a root of the
    /// graph, or, annotated, the reification's nested source; an annotated
    /// anonymous class is named by id.
    fn property_class(
        &mut self,
        owner: &str,
        ope: &OPE<RcStr>,
        pred: &'static str,
        ce: &CE<RcStr>,
        anns: &std::collections::BTreeSet<Annotation<RcStr>>,
    ) {
        let subject = ope_key(ope);
        // An inverse subject is a node of its own in every axiom; an equal
        // object stated before with the same subject and predicate is not.
        let subject_id = matches!(ope, OPE::InverseObjectProperty(_)).then(|| self.fresh());
        let subject_node = self.ope_node(ope, subject_id.unwrap_or(0));
        let reif_prop = match subject_id {
            Some(_) => format!("~{pred}"),
            None => pred.to_string(),
        };
        let twin = format!("{pred}\u{1}{subject}\u{1}{}", ce_sig(ce));
        let object_id = match self.twins.get(&twin) {
            Some(&id) => {
                let class = self.ce_node(ce, id);
                self.state(&subject_node, pred, &class);
                self.reify_ce_statement(&subject_node, pred, ce, id, anns, Some(reif_prop.as_str()));
                id
            }
            None => {
                let id = self.single_triple_ce_of(owner, &subject_node, pred, ce, anns, Some(reif_prop.as_str()));
                self.twins.insert(twin, id);
                id
            }
        };
        if !anns.is_empty() {
            if let Some(id) = object_id {
                self.record_shared(owner, ce, id);
                // An inverse subject's axioms name the object by its id, the
                // unannotated among them too.
                if subject_id.is_some() {
                    self.shared_seq
                        .entry(owner.to_string())
                        .or_default()
                        .push((format!("INVCE\u{1}{pred}\u{1}{}", ce_sig(ce)), id));
                }
            }
        } else if let Some(sid) = subject_id {
            let target = match ce {
                CE::Class(c) => format!("R\u{1}{}", crate::io::owlrdf::esc_attr(c.0.as_ref())),
                _ => "A\u{1}".to_string(),
            };
            self.reif.entry(self.cur_owner.clone()).or_default().push((format!("INV\u{1}{pred}\u{1}{target}"), sid));
        }
    }

    /// An object property axiom's triple: the nodes of its inverse property
    /// terms, subject first, then the reification node of an annotated one. An
    /// inverse subject is a node of its own: unannotated, it is a root of the
    /// graph; annotated, it is the reification's nested source. An inverse
    /// object of an annotated axiom is named by id, so its id is recorded for
    /// the writer.
    fn property_edge(
        &mut self,
        owner: &str,
        subject: &OPE<RcStr>,
        pred: &'static str,
        object: EdgeObject<'_>,
        anns: &std::collections::BTreeSet<Annotation<RcStr>>,
    ) {
        let esc = crate::io::owlrdf::esc_attr;
        let subject_id = matches!(subject, OPE::InverseObjectProperty(_)).then(|| self.fresh());
        let s = self.ope_node(subject, subject_id.unwrap_or(0));
        // An inverse object stated before with the same subject and predicate
        // is that statement's node.
        let object_id = match object {
            EdgeObject::Property(OPE::InverseObjectProperty(q)) => {
                let twin = format!("{pred}\u{1}{}\u{1}~{}", ope_key(subject), q.0.as_ref());
                match self.twins.get(&twin) {
                    Some(&id) => id,
                    None => {
                        let id = Some(self.fresh());
                        self.twins.insert(twin, id);
                        id
                    }
                }
            }
            _ => None,
        };
        let named_object = match object {
            EdgeObject::Type(class) => Some(class),
            EdgeObject::Property(OPE::ObjectProperty(p)) => Some(p.0.as_ref()),
            EdgeObject::Property(OPE::InverseObjectProperty(_)) => None,
        };
        let owner_graph = self.cur_owner.clone();
        let o = match object {
            EdgeObject::Type(class) => Node::Iri(RcStr::from(class)),
            EdgeObject::Property(ope) => self.ope_node(ope, object_id.unwrap_or(0)),
        };
        self.state(&s, pred, &o);
        match (subject_id, anns.is_empty()) {
            (Some(sid), true) => {
                let target = named_object.map(|o| format!("R\u{1}{}", esc(o))).unwrap_or_else(|| "A\u{1}".to_string());
                self.reif.entry(owner_graph).or_default().push((format!("INV\u{1}{pred}\u{1}{target}"), sid));
            }
            (Some(_), false) => {
                let rid = self.fresh();
                self.state_reification(rid, &s, pred, &o);
                if let (EdgeObject::Property(OPE::InverseObjectProperty(q)), Some(oid)) = (object, object_id) {
                    self.shared_seq
                        .entry(owner.to_string())
                        .or_default()
                        .push((format!("~INV\u{1}{pred}\u{1}{}", q.0.as_ref()), oid));
                }
                let target = match (named_object, object_id) {
                    (Some(o), _) => format!("R\u{1}{}", esc(o)),
                    (None, Some(oid)) => format!("N\u{1}genid{oid}"),
                    (None, None) => String::new(),
                };
                self.reif.entry(owner_graph).or_default().push((format!("~{pred}\u{1}{target}"), rid));
                self.translate_node_annotations(rid, anns);
            }
            (None, false) => {
                let rid = self.fresh();
                self.state_reification(rid, &s, pred, &o);
                let sig = match (object, object_id) {
                    (EdgeObject::Property(OPE::InverseObjectProperty(q)), Some(oid)) => {
                        self.shared_seq
                            .entry(owner.to_string())
                            .or_default()
                            .push((format!("INV\u{1}{pred}\u{1}{}", q.0.as_ref()), oid));
                        Some(format!("{pred}\u{1}N\u{1}genid{oid}"))
                    }
                    _ => named_object.map(|o| format!("{pred}\u{1}R\u{1}{}", esc(o))),
                };
                if let Some(sig) = sig {
                    self.reif.entry(owner_graph).or_default().push((sig, rid));
                }
                self.translate_node_annotations(rid, anns);
            }
            (None, true) => {}
        }
    }

    /// The `pred` edges between the members of a sameness or difference, in
    /// order: consecutive pairs (`consecutive`) or the one pair of a binary axiom.
    /// Each edge is its subject's node, its object's, and the reification node of
    /// an annotated axiom.
    fn individual_pairs(
        &mut self,
        members: &[Individual<RcStr>],
        ac: &AnnotatedComponent<RcStr>,
        consecutive: bool,
        pred: &'static str,
    ) {
        let anns = &ac.ann;
        let pairs = individual_pair_list(members, anns, consecutive, self.order);
        // The pairs of three or more named members are a chain's.
        let chain = (pairs.len() > 1 && all_named(members)).then(|| axiom_identity(ac));
        let mut firsts: Vec<&Individual<RcStr>> = pairs.iter().map(|(a, _)| *a).collect();
        firsts.sort_by(|a, b| cmp_individual(a, b));
        let mut first = None;
        for (a, b) in pairs {
            let (s, o) = (self.translate_individual(a), self.translate_individual(b));
            self.state(&s, pred, &o);
            self.object(b);
            if !anns.is_empty() {
                self.object(a);
                self.object(b);
                let rid = self.fresh();
                self.state_reification(rid, &s, pred, &o);
                if let Some(axiom) = self.cur_anon_axiom {
                    self.anon_reif.entry(axiom).or_default().push(rid);
                }
                if let Some(axiom) = chain {
                    let place = firsts.iter().position(|first| *first == a).unwrap_or(0);
                    self.chain_reif.entry((axiom, place)).or_insert(rid);
                } else if let (None, Individual::Named(_), Individual::Named(o)) = (self.cur_anon_axiom, a, b) {
                    let sig = format!("{pred}\u{1}R\u{1}{}", crate::io::owlrdf::esc_attr(o.0.as_ref()));
                    self.reif.entry(self.cur_owner.clone()).or_default().push((sig, rid));
                }
                self.translate_pair_annotations(&mut first, rid, anns);
            }
        }
    }

    /// The node `node` of an axiom over a collection: its type, and the list of
    /// its members under `pred`.
    fn state_members(&mut self, node: u64, class: &'static str, pred: &'static str, list: &CellsAndMembers) {
        let node = Node::Blank(node);
        self.state_type(&node, class);
        let list = self.state_list(&list.cells, &list.members, RDF_LIST);
        self.state(&node, pred, &list);
    }

    /// The node `id` of a negative property assertion, whose target is `to`
    /// under `target`.
    fn state_negative_assertion(&mut self, id: u64, from: &Node, property: &Node, target: &'static str, to: &Node) {
        let node = Node::Blank(id);
        self.state_type(&node, "http://www.w3.org/2002/07/owl#NegativePropertyAssertion");
        self.state(&node, "http://www.w3.org/2002/07/owl#sourceIndividual", from);
        self.state(&node, "http://www.w3.org/2002/07/owl#assertionProperty", property);
        self.state(&node, target, to);
    }

    /// The graph being made is written from this entity too, a member of an
    /// axiom of it.
    fn also_from(&mut self, kind: Kind, iri: &horned_owl::model::IRI<RcStr>) {
        if let Some(r) = self.recording.as_mut().filter(|_| self.cur_graph != iri.as_ref()) {
            r.also_from(kind, &iri.underlying());
        }
    }

    fn also_from_individuals(&mut self, members: &[Individual<RcStr>]) {
        for m in members {
            if let Individual::Named(i) = m {
                self.also_from(Kind::NamedIndividual, &i.0);
            }
        }
    }

    /// The statement of an axiom of two named terms: a declaration, a data or
    /// annotation property axiom.
    fn edge(&mut self, c: &Component<RcStr>) -> Option<(Node, &'static str, Node)> {
        self.recording.as_ref()?;
        const FUNCTIONAL: &str = "http://www.w3.org/2002/07/owl#FunctionalProperty";
        let declared = |kind: Kind, iri: &horned_owl::model::IRI<RcStr>| {
            Some((Node::Iri(iri.underlying()), P_TYPE, Node::Iri(RcStr::from(kind.type_iri()))))
        };
        let pair = |g: &mut Self, members: &[horned_owl::model::DataProperty<RcStr>], pred: &'static str| {
            let mut sorted: Vec<&horned_owl::model::DataProperty<RcStr>> = members.iter().collect();
            sorted.sort_by(|a, b| crate::owlapi_hash::iri_cmp(a.0.as_ref(), b.0.as_ref()));
            crate::io::lone_members::each_once(&mut sorted);
            let [a, b] = sorted[..] else { return None };
            Some((g.entity(Kind::DataProperty, &a.0), pred, g.entity(Kind::DataProperty, &b.0)))
        };
        let annotation = |g: &mut Self, p: &horned_owl::model::AnnotationProperty<RcStr>| {
            g.entity(Kind::AnnotationProperty, &p.0)
        };
        match c {
            Component::DeclareClass(d) => declared(Kind::Class, &d.0 .0),
            Component::DeclareObjectProperty(d) => declared(Kind::ObjectProperty, &d.0 .0),
            Component::DeclareDataProperty(d) => declared(Kind::DataProperty, &d.0 .0),
            Component::DeclareAnnotationProperty(d) => declared(Kind::AnnotationProperty, &d.0 .0),
            Component::DeclareNamedIndividual(d) => declared(Kind::NamedIndividual, &d.0 .0),
            Component::DeclareDatatype(d) => declared(Kind::Datatype, &d.0 .0),
            Component::FunctionalDataProperty(ax) => {
                Some((self.entity(Kind::DataProperty, &ax.0 .0), P_TYPE, Node::Iri(RcStr::from(FUNCTIONAL))))
            }
            Component::SubDataPropertyOf(ax) => Some((
                self.entity(Kind::DataProperty, &ax.sub.0),
                P_SUB_PROPERTY,
                self.entity(Kind::DataProperty, &ax.sup.0),
            )),
            Component::EquivalentDataProperties(ax) => pair(self, &ax.0, P_EQUIV_PROPERTY),
            Component::DisjointDataProperties(ax) => pair(self, &ax.0, P_PROPERTY_DISJOINT),
            Component::SubAnnotationPropertyOf(ax) => {
                Some((annotation(self, &ax.sub), P_SUB_PROPERTY, annotation(self, &ax.sup)))
            }
            Component::AnnotationPropertyDomain(ax) => {
                Some((annotation(self, &ax.ap), P_DOMAIN, Node::Iri(ax.iri.underlying())))
            }
            Component::AnnotationPropertyRange(ax) => {
                Some((annotation(self, &ax.ap), P_RANGE, Node::Iri(ax.iri.underlying())))
            }
            _ => None,
        }
    }

    /// A SWRL body/head atom list: cells from the last atom back to the first,
    /// each cell taking an id before the atom node it carries.
    fn translate_atom_list(&mut self, atoms: &[horned_owl::model::Atom<RcStr>]) -> Node {
        let mut list = CellsAndMembers::default();
        for i in (0..atoms.len()).rev() {
            list.cells.insert(0, self.fresh());
            let group = self.holder.as_ref().and_then(|rule| {
                self.cross_shared.get(&shared_key::held_by(rule, &shared_key::of_atom(&atoms[i]))).copied()
            });
            let atom = match group.and_then(|group| self.atom_nodes.get(&group)) {
                Some(&atom) => atom,
                None => {
                    let atom = self.fresh();
                    self.translate_atom_parts(&atoms[i], &Node::Blank(atom));
                    self.atom_nodes.extend(group.map(|group| (group, atom)));
                    atom
                }
            };
            list.members.insert(0, Node::Blank(atom));
        }
        self.state_list(&list.cells, &list.members, "http://www.w3.org/2003/11/swrl#AtomList")
    }

    /// A rule's variable, typed as one unless the ontology has an individual of
    /// its name.
    fn variable(&mut self, v: &horned_owl::model::Variable<RcStr>) -> Node {
        let node = Node::Iri(v.0.underlying());
        if !self.individuals.contains(v.0.as_ref()) {
            self.state_type(&node, "http://www.w3.org/2003/11/swrl#Variable");
        }
        node
    }

    fn iarg(&mut self, a: &horned_owl::model::IArgument<RcStr>) -> Node {
        match a {
            horned_owl::model::IArgument::Individual(i) => {
                let node = self.translate_individual(i);
                self.object(i);
                node
            }
            horned_owl::model::IArgument::Variable(v) => self.variable(v),
        }
    }

    fn darg(&mut self, a: &horned_owl::model::DArgument<RcStr>) -> Node {
        match a {
            horned_owl::model::DArgument::Literal(l) => self.literal(l),
            horned_owl::model::DArgument::Variable(v) => self.variable(v),
        }
    }

    /// What the atom at `node` states, the anonymous parts its predicate and
    /// arguments can carry being nodes of their own. Every atom in an ODK
    /// ontology names its predicate and takes variables, so there are usually
    /// none.
    fn translate_atom_parts(&mut self, atom: &horned_owl::model::Atom<RcStr>, node: &Node) {
        use horned_owl::model::Atom;
        const FIRST: &str = "http://www.w3.org/2003/11/swrl#argument1";
        const SECOND: &str = "http://www.w3.org/2003/11/swrl#argument2";
        const PROPERTY: &str = "http://www.w3.org/2003/11/swrl#propertyPredicate";
        match atom {
            Atom::ClassAtom { pred, arg } => {
                self.state_type(node, "http://www.w3.org/2003/11/swrl#ClassAtom");
                let class = self.translate_ce(pred);
                let class = self.ce_node(pred, class);
                self.state(node, "http://www.w3.org/2003/11/swrl#classPredicate", &class);
                let arg = self.iarg(arg);
                self.state(node, FIRST, &arg);
            }
            Atom::DataRangeAtom { pred, arg } => {
                self.state_type(node, "http://www.w3.org/2003/11/swrl#DataRangeAtom");
                let range = self.translate_dr(pred);
                let range = self.dr_node(pred, range);
                self.state(node, "http://www.w3.org/2003/11/swrl#dataRange", &range);
                let arg = self.darg(arg);
                self.state(node, FIRST, &arg);
            }
            Atom::ObjectPropertyAtom { pred, args } => {
                self.state_type(node, "http://www.w3.org/2003/11/swrl#IndividualPropertyAtom");
                let property = self.translate_ope(pred);
                self.state(node, PROPERTY, &property);
                let (first, second) = (self.iarg(&args.0), self.iarg(&args.1));
                self.state(node, FIRST, &first);
                self.state(node, SECOND, &second);
            }
            Atom::DataPropertyAtom { pred, args } => {
                self.state_type(node, "http://www.w3.org/2003/11/swrl#DatavaluedPropertyAtom");
                let property = self.entity(Kind::DataProperty, &pred.0);
                self.state(node, PROPERTY, &property);
                let (first, second) = (self.iarg(&args.0), self.darg(&args.1));
                self.state(node, FIRST, &first);
                self.state(node, SECOND, &second);
            }
            Atom::BuiltInAtom { pred, args } => {
                self.state_type(node, "http://www.w3.org/2003/11/swrl#BuiltinAtom");
                let built_in = Node::Iri(pred.underlying());
                self.state(node, "http://www.w3.org/2003/11/swrl#builtin", &built_in);
                self.state_type(&built_in, "http://www.w3.org/2003/11/swrl#Builtin");
                // `swrl:arguments` is an RDF list, one cell per argument.
                let mut list = CellsAndMembers::default();
                for a in args.iter().rev() {
                    list.cells.insert(0, self.fresh());
                    let member = self.darg(a);
                    list.members.insert(0, member);
                }
                let list = self.state_list(&list.cells, &list.members, RDF_LIST);
                self.state(node, "http://www.w3.org/2003/11/swrl#arguments", &list);
            }
            Atom::SameIndividualAtom(a, b) | Atom::DifferentIndividualsAtom(a, b) => {
                self.state_type(
                    node,
                    match atom {
                        Atom::SameIndividualAtom(..) => "http://www.w3.org/2003/11/swrl#SameIndividualAtom",
                        _ => "http://www.w3.org/2003/11/swrl#DifferentIndividualsAtom",
                    },
                );
                let (first, second) = (self.iarg(a), self.iarg(b));
                self.state(node, FIRST, &first);
                self.state(node, SECOND, &second);
            }
        }
    }

    /// A property chain's list, cells back to front (a chain keeps its order);
    /// the id of its first cell, and its node.
    fn translate_ope_list(&mut self, chain: &[OPE<RcStr>]) -> (Option<u64>, Node) {
        let mut list = CellsAndMembers::default();
        for i in (0..chain.len()).rev() {
            list.cells.insert(0, self.fresh()); // list cell
            let member = self.translate_ope(&chain[i]);
            list.members.insert(0, member);
        }
        let node = self.state_list(&list.cells, &list.members, RDF_LIST);
        (list.cells.first().copied(), node)
    }

    /// An equivalence of three or more classes: one triple for each consecutive
    /// pair of its ordered members, all in this graph, each reified on its own
    /// when the axiom is annotated. A member in two pairs is one node, but for
    /// one that is the object of a pair an equal axiom stated before: the object
    /// names that axiom's node, and the subject of the next pair is a node of
    /// its own, nested in that pair's reification. Every anonymous member's id
    /// is recorded under `NARY⊕sig` for the writer.
    fn chain_ce(&mut self, owner: &str, members: &[&CE<RcStr>], ac: &AnnotatedComponent<RcStr>) {
        let (anns, axiom) = (&ac.ann, axiom_identity(ac));
        let record = self.record_operands;
        let mut first = None;
        let first_anon = !matches!(members[0], CE::Class(_));
        // The node of the member that is the next pair's subject.
        let mut subject_id = None;
        if first_anon {
            self.record_operands = record;
            subject_id = self.translate_ce(members[0]);
            if let Some(id) = subject_id {
                self.record_chain_member(owner, format!("NARY\u{1}{}", ce_sig(members[0])), id);
            }
        }
        let mut borrowed = false;
        for i in 0..members.len() - 1 {
            let object = members[i + 1];
            let fresh_subject = std::mem::take(&mut borrowed);
            if fresh_subject {
                self.record_operands = record;
                subject_id = self.translate_ce(members[i]);
                if let Some((_, again)) = self.chain_stated.get_mut(&(axiom, i - 1)) {
                    *again = subject_id;
                }
            }
            let subject = self.ce_node(members[i], subject_id);
            self.record_operands = record;
            let mut id = None;
            if !matches!(object, CE::Class(_)) {
                let sig = ce_sig(object);
                let twin = format!("{P_EQUIV}\u{1}{}\u{1}{sig}", subject_key(members[i]));
                id = match self.eq_sigs.get(&twin) {
                    Some(&id) => {
                        borrowed = true;
                        self.chain_stated.insert((axiom, i), (id.unwrap_or(0), None));
                        id
                    }
                    None => {
                        let reuse = self.carried_shared.contains(&crate::io::anon_sig_hash(&sig))
                            || self.source_shares(object);
                        let id = self.translate_ce_maybe_reuse(object, reuse);
                        self.eq_sigs.insert(twin, id);
                        id
                    }
                };
                if let Some(id) = id {
                    self.intern.entry(sig.clone()).or_insert(id);
                    self.record_chain_member(owner, format!("NARY\u{1}{sig}"), id);
                }
            }
            subject_id = id;
            let object_node = self.ce_node(object, id);
            self.state(&subject, P_EQUIV, &object_node);
            if anns.is_empty() {
                continue;
            }
            let rid = self.fresh();
            self.state_reification(rid, &subject, P_EQUIV, &object_node);
            self.chain_reif.entry((axiom, i)).or_insert(rid);
            self.translate_pair_annotations(&mut first, rid, anns);
            // The host's own pair is found as a binary equivalence's target is.
            if i == 0 && !first_anon {
                if let Some(id) = id {
                    self.record_shared(owner, object, id);
                }
            }
        }
    }

    /// An equivalence of three or more object properties, as `chain_ce`: an
    /// inverse member is a node of its own, recorded under `NARY⊕INV⊕iri`,
    /// but for the object of a pair an equal axiom stated before, which names
    /// that axiom's node, and is a node of its own again as the next subject.
    fn chain_ope(&mut self, owner: &str, members: &[&OPE<RcStr>], ac: &AnnotatedComponent<RcStr>) {
        let (anns, axiom) = (&ac.ann, axiom_identity(ac));
        let node = |g: &mut Self, ope: &OPE<RcStr>, twin: Option<String>| match ope {
            OPE::InverseObjectProperty(p) => {
                let stated = twin.as_ref().and_then(|t| g.twins.get(t).copied().flatten());
                let id = stated.unwrap_or_else(|| g.fresh());
                if let Some(t) = twin {
                    g.twins.insert(t, Some(id));
                }
                g.record_chain_member(owner, format!("NARY\u{1}INV\u{1}{}", p.0.as_ref()), id);
                Some(id)
            }
            OPE::ObjectProperty(_) => None,
        };
        let mut subject_id = node(self, members[0], None);
        let mut first = None;
        let mut borrowed = false;
        for i in 0..members.len() - 1 {
            let object = members[i + 1];
            let fresh_subject = std::mem::take(&mut borrowed);
            if fresh_subject {
                subject_id = Some(self.fresh());
                if let Some((_, again)) = self.chain_stated.get_mut(&(axiom, i - 1)) {
                    *again = subject_id;
                }
            }
            let subject = self.ope_node(members[i], subject_id.unwrap_or(0));
            let twin = format!("{P_EQUIV_PROPERTY}\u{1}{}\u{1}{}", ope_key(members[i]), ope_key(object));
            borrowed = self.twins.contains_key(&twin) && matches!(object, OPE::InverseObjectProperty(_));
            let id = node(self, object, Some(twin));
            if borrowed {
                self.chain_stated.insert((axiom, i), (id.unwrap_or(0), None));
            }
            subject_id = id;
            let object_node = self.ope_node(object, id.unwrap_or(0));
            self.state(&subject, P_EQUIV_PROPERTY, &object_node);
            if anns.is_empty() {
                continue;
            }
            let rid = self.fresh();
            self.state_reification(rid, &subject, P_EQUIV_PROPERTY, &object_node);
            self.chain_reif.entry((axiom, i)).or_insert(rid);
            self.translate_pair_annotations(&mut first, rid, anns);
        }
    }

    fn record_chain_member(&mut self, owner: &str, sig: String, id: u64) {
        self.shared_seq.entry(owner.to_string()).or_default().push((sig, id));
    }

    /// Pairwise expansion over class expressions: sort, then for each i<j pair emit
    /// a single-triple axiom (subject = ops[i], object = ops[j]).
    fn pairwise_ce(
        &mut self,
        owner: &str,
        ops: &[CE<RcStr>],
        anns: &std::collections::BTreeSet<Annotation<RcStr>>,
        pred: &'static str,
    ) {
        let mut sorted: Vec<&CE<RcStr>> = ops.iter().collect();
        sorted.sort_by(|a, b| cmp_ce(a, b));
        // Every member of the equivalence is relaxed, so every member's conjuncts
        // are reuse targets. Translating one consumes the flag, so re-arm it.
        let record = self.record_operands;
        for i in 0..sorted.len() {
            for j in (i + 1)..sorted.len() {
                self.record_operands = record;
                let subj = if matches!(sorted[i], CE::Class(_)) {
                    None
                } else {
                    Some(sorted[i])
                };
                // Same rule as SubClassOf supers: two axioms of one predicate over a
                // structurally-equal object are ONE blank node and ONE triple, so
                // the second must reuse rather than burn a counter value. MONDO
                // carries duplicate `EquivalentClasses` axioms — MONDO_0000009's
                // genus-differentia block twice over — which the writer emits once.
                let objsig = ce_sig(sorted[j]);
                let twin = format!("{pred}\u{1}{}\u{1}{objsig}", subject_key(sorted[i]));
                let id = match self.eq_sigs.get(&twin) {
                    Some(&id) => {
                        let subject = subj.and_then(|s| self.translate_ce(s));
                        let subject = self.ce_node(sorted[i], subject);
                        let object = self.ce_node(sorted[j], id);
                        self.state(&subject, pred, &object);
                        self.reify_ce_statement(&subject, pred, sorted[j], id, anns, Some(pred));
                        id
                    }
                    None => {
                        let reuse = self.carried_shared.contains(&crate::io::anon_sig_hash(&objsig))
                            || self.source_shares(sorted[j]);
                        self.arm_cross_group(owner, sorted[j], !anns.is_empty());
                        let subject = subj.and_then(|s| self.translate_ce(s));
                        let subject = self.ce_node(sorted[i], subject);
                        let id = self.single_triple_ce_reif(&subject, pred, sorted[j], anns, reuse, Some(pred));
                        if !matches!(sorted[j], CE::Class(_)) {
                            self.eq_sigs.insert(twin, id);
                        }
                        id
                    }
                };
                if let Some(id) = id {
                    if !matches!(sorted[j], CE::Class(_)) {
                        self.note_stated_with(owner, pred, sorted[j], id);
                        // As for a super, sharing on identity is recorded for the
                        // writer.
                        if self.source_shares(sorted[j]) {
                            self.reused.entry(owner.to_string()).or_default().insert(objsig.clone());
                        }
                        self.intern.entry(objsig).or_insert(id);
                    }
                    if !anns.is_empty() {
                        self.record_shared(owner, sorted[j], id);
                    }
                }
            }
        }
    }

    /// Make `ce`, which an axiom of `owner` is about to state, take the node
    /// the source shares between classes, where it is one
    /// ([`crate::model::Model::cross_shared`]).
    ///
    /// One node however many classes carry it. An ANNOTATED member must also be
    /// LABELLED, because a reification has to point at a named node; a bare one
    /// renders its own inline copy — each entity references it once — and only
    /// the numbering is shared, which is what `span_pending` does. EFO's
    /// `uberon_import.owl` turns on this: the source gives UBERON_0000011 and
    /// UBERON_0000013 one `part_of some UBERON_0002410` between them, and taking
    /// two ids there moves every later blank node along by one.
    fn arm_cross_group(&mut self, owner: &str, ce: &CE<RcStr>, annotated: bool) {
        if self.cross_shared.is_empty() || self.copied_whole {
            return;
        }
        let Some(k) = shared_key::of(ce) else { return };
        let of_owner = self.cross_shared.get(&format!("{owner}\u{1}{k}")).copied();
        // The nodes of an entity with several of one key are told by its axioms. Those of
        // general axioms are found as each is numbered.
        let of_axiom = || self.group_of_the_axiom(ce).filter(|_| owner != "__general__");
        let group = of_owner.or_else(of_axiom);
        if annotated {
            self.cross_pending = group.map(|group| (group, of_owner.is_some()));
        } else {
            self.span_pending = group;
        }
    }

    /// Tell the writer that `owner` states `ce` with `pred` by the node `id`, where it is
    /// the axiom that says which node it is ([`Self::stated_with`]).
    fn note_stated_with(&mut self, owner: &str, pred: &'static str, ce: &CE<RcStr>, id: u64) {
        if self.group_of_the_axiom(ce).is_some() {
            self.stated_with.insert((owner.to_string(), pred, ce_sig(ce)), id);
        }
    }

    /// Whether the source document names `ce`'s one node from two places in
    /// this class ([`crate::model::Model::owl_shared_owners`]).
    fn source_shares(&self, ce: &CE<RcStr>) -> bool {
        !self.owner_shared_in_source.is_empty()
            && !self.copied_whole
            && shared_key::of(ce).is_some_and(|k| self.owner_shared_in_source.contains(&k))
    }

    fn record_shared(&mut self, owner: &str, ce: &CE<RcStr>, id: u64) {
        let sig = ce_sig(ce);
        // Also make it reusable: a shared node is one the writer emits as
        // `rdf:nodeID`, so a later axiom over the same structure renders nothing and
        // must resolve to this id rather than allocate. `intern` is where
        // `translate_ce_maybe_reuse` looks.
        self.intern.entry(sig.clone()).or_insert(id);
        // A node this owner's body shares with itself: publish its id under an
        // OWNER-QUALIFIED key, so the reuse above resolves within this class and
        // cannot reach across to another one (see the note there).
        if let Some(k) = shared_key::of(ce) {
            if self.owner_shared_in_source.contains(&k) {
                self.doc_shared_intern
                    .entry(format!("{}\u{1}{k}", self.cur_owner))
                    .or_insert(id);
            }
        }
        self.shared_seq.entry(owner.to_string()).or_default().push((sig.clone(), id));
        self.shared.entry(owner.to_string()).or_default().insert(sig, id);
    }
}

/// Annotations in the order they are numbered and stated: by property IRI, ties
/// broken on the value.
fn ordered_annotations(anns: &std::collections::BTreeSet<Annotation<RcStr>>) -> Vec<&Annotation<RcStr>> {
    let mut sorted = crate::io::stated_order::annotations(anns);
    sorted.sort_by(|a, b| {
        a.ap.0
            .as_ref()
            .cmp(b.ap.0.as_ref())
            .then_with(|| crate::io::owlfunc::cmp_annotation_value(&a.av, &b.av))
    });
    sorted
}

/// The variables an atom's arguments name, in order.
fn atom_variables(atom: &horned_owl::model::Atom<RcStr>) -> Vec<Node> {
    use horned_owl::model::{Atom, DArgument, IArgument, Variable};
    let node = |v: &Variable<RcStr>| Node::Iri(v.0.underlying());
    let i = |a: &IArgument<RcStr>| match a {
        IArgument::Variable(v) => Some(node(v)),
        IArgument::Individual(_) => None,
    };
    let d = |a: &DArgument<RcStr>| match a {
        DArgument::Variable(v) => Some(node(v)),
        DArgument::Literal(_) => None,
    };
    match atom {
        Atom::ClassAtom { arg, .. } => i(arg).into_iter().collect(),
        Atom::DataRangeAtom { arg, .. } => d(arg).into_iter().collect(),
        Atom::ObjectPropertyAtom { args, .. } => [i(&args.0), i(&args.1)].into_iter().flatten().collect(),
        Atom::DataPropertyAtom { args, .. } => [i(&args.0), d(&args.1)].into_iter().flatten().collect(),
        Atom::BuiltInAtom { args, .. } => args.iter().filter_map(d).collect(),
        Atom::SameIndividualAtom(a, b) | Atom::DifferentIndividualsAtom(a, b) => {
            [i(a), i(b)].into_iter().flatten().collect()
        }
    }
}

/// The members of an n-ary class axiom in order, each once.
pub(crate) fn ordered_ces(members: &[CE<RcStr>]) -> Vec<&CE<RcStr>> {
    let mut v: Vec<&CE<RcStr>> = members.iter().collect();
    v.sort_by(|a, b| cmp_ce(a, b));
    v.dedup();
    v
}

/// The members of a set of individuals in order, each once.
fn ordered_individuals(members: &[Individual<RcStr>]) -> Vec<&Individual<RcStr>> {
    let mut v: Vec<&Individual<RcStr>> = members.iter().collect();
    v.sort_by(|a, b| cmp_individual(a, b));
    v.dedup();
    v
}

/// The members of an n-ary object property axiom in order, each once.
pub(crate) fn ordered_opes(members: &[OPE<RcStr>]) -> Vec<&OPE<RcStr>> {
    let mut v: Vec<&OPE<RcStr>> = members.iter().collect();
    v.sort_by(|a, b| crate::io::owlfunc::cmp_ope(a, b));
    v.dedup();
    v
}

/// Owning entity IRI for an axiom: the entity whose block it renders inside.
pub(crate) fn owner_iri(c: &Component<RcStr>) -> Option<String> {
    match c {
        Component::SubClassOf(ax) => match &ax.sub {
            CE::Class(s) => Some(s.0.as_ref().to_string()),
            _ => None,
        },
        Component::EquivalentClasses(ax) => first_named_min(&ax.0),
        Component::DisjointClasses(ax) => {
            if ax.0.len() > 2 {
                None
            } else {
                first_named_min(&ax.0)
            }
        }
        Component::DisjointUnion(ax) => Some(ax.0 .0.as_ref().to_string()),
        // A declaration is its entity's `rdf:type` triple, and reifies there when
        // annotated.
        Component::DeclareClass(d) => Some(d.0 .0.as_ref().to_string()),
        Component::DeclareObjectProperty(d) => Some(d.0 .0.as_ref().to_string()),
        Component::DeclareDataProperty(d) => Some(d.0 .0.as_ref().to_string()),
        Component::DeclareAnnotationProperty(d) => Some(d.0 .0.as_ref().to_string()),
        Component::DeclareNamedIndividual(d) => Some(d.0 .0.as_ref().to_string()),
        Component::DeclareDatatype(d) => Some(d.0 .0.as_ref().to_string()),
        // An axiom about an inverse property is stated under the property the
        // inverse names, as its own node straight after that property's.
        Component::ObjectPropertyRange(ax) => Some(ope_owner(&ax.ope)),
        Component::ObjectPropertyDomain(ax) => Some(ope_owner(&ax.ope)),
        Component::SubObjectPropertyOf(ax) => match &ax.sub {
            SOPE::ObjectPropertyExpression(sub) => Some(ope_owner(sub)),
            SOPE::ObjectPropertyChain(_) => ope_named(&ax.sup),
        },
        Component::TransitiveObjectProperty(ax) => Some(ope_owner(&ax.0)),
        Component::FunctionalObjectProperty(ax) => Some(ope_owner(&ax.0)),
        Component::InverseFunctionalObjectProperty(ax) => Some(ope_owner(&ax.0)),
        Component::SymmetricObjectProperty(ax) => Some(ope_owner(&ax.0)),
        Component::AsymmetricObjectProperty(ax) => Some(ope_owner(&ax.0)),
        Component::ReflexiveObjectProperty(ax) => Some(ope_owner(&ax.0)),
        Component::IrreflexiveObjectProperty(ax) => Some(ope_owner(&ax.0)),
        Component::InverseObjectProperties(ax) => nary_ope_owner(&[ax.0.clone(), ax.1.clone()]),
        Component::EquivalentObjectProperties(ax) => nary_ope_owner(&ax.0),
        Component::DisjointObjectProperties(ax) if ax.0.len() <= 2 => nary_ope_owner(&ax.0),
        Component::DisjointObjectProperties(ax) => all_disjoint_owner(&ax.0),
        Component::SubAnnotationPropertyOf(ax) => Some(ax.sub.0.as_ref().to_string()),
        Component::AnnotationPropertyDomain(ax) => Some(ax.ap.0.as_ref().to_string()),
        Component::AnnotationPropertyRange(ax) => Some(ax.ap.0.as_ref().to_string()),
        Component::HasKey(ax) => match &ax.ce {
            CE::Class(c) => Some(c.0.as_ref().to_string()),
            _ => None,
        },
        Component::AnnotationAssertion(ax) => match &ax.subject {
            AnnotationSubject::IRI(i) => Some(i.as_ref().to_string()),
            _ => None,
        },
        // DATA properties need arms here too: the writer renders their axioms
        // inside the property's block, but an axiom that falls through to `None`
        // is not a general axiom either, so nothing would walk it. RO's
        // `RO_0002029 rdfs:range` is a five-node datatype restriction that would
        // go uncounted.
        Component::DataPropertyDomain(ax) => Some(ax.dp.0.as_ref().to_string()),
        Component::DataPropertyRange(ax) => Some(ax.dp.0.as_ref().to_string()),
        Component::FunctionalDataProperty(ax) => Some(ax.0 .0.as_ref().to_string()),
        Component::SubDataPropertyOf(ax) => Some(ax.sub.0.as_ref().to_string()),
        Component::EquivalentDataProperties(ax) => {
            ax.0.iter().map(|p| p.0.as_ref().to_string()).min_by(|a, b| iri_order(a, b))
        }
        Component::DisjointDataProperties(ax) if ax.0.len() <= 2 => {
            ax.0.iter().map(|p| p.0.as_ref().to_string()).min_by(|a, b| iri_order(a, b))
        }
        Component::DatatypeDefinition(ax) => Some(ax.kind.0.as_ref().to_string()),
        // A class assertion is rendered inside the individual's own block, so it
        // is numbered there. An ANONYMOUS type is a blank node: CL's brain-atlas
        // components assert 199 of them, and leaving them out of the walk left
        // every later blank node numbered 199 too low.
        Component::ClassAssertion(ax) => match &ax.i {
            Individual::Named(i) => Some(i.0.as_ref().to_string()),
            _ => None,
        },
        // Every other individual axiom is stated of its subject — an assertion on
        // an inverse, of its object — and a sameness or a binary difference of
        // its first member, when that member is named.
        Component::ObjectPropertyAssertion(ax) => named_individual(match &ax.ope {
            OPE::ObjectProperty(_) => &ax.from,
            OPE::InverseObjectProperty(_) => &ax.to,
        }),
        Component::DataPropertyAssertion(ax) => named_individual(&ax.from),
        Component::NegativeObjectPropertyAssertion(ax) => named_individual(&ax.from),
        Component::NegativeDataPropertyAssertion(ax) => named_individual(&ax.from),
        Component::SameIndividual(ax) => first_individual(&ax.0),
        Component::DifferentIndividuals(ax) if ax.0.len() == 2 => first_individual(&ax.0),
        _ => None,
    }
}

/// Whether an axiom is a statement of the entity whose graph it is in ([`owner_iri`]),
/// other than of its type. It is not where it is a node of its own, as a negative
/// assertion and an axiom about an inverse property are.
pub(crate) fn states_an_edge(c: &Component<RcStr>) -> bool {
    let named = |p: &OPE<RcStr>| matches!(p, OPE::ObjectProperty(_));
    let of_first = |members: &[OPE<RcStr>]| ordered_opes(members).first().is_some_and(|p| named(p));
    match c {
        Component::DeclareClass(_)
        | Component::DeclareObjectProperty(_)
        | Component::DeclareDataProperty(_)
        | Component::DeclareAnnotationProperty(_)
        | Component::DeclareNamedIndividual(_)
        | Component::DeclareDatatype(_)
        | Component::NegativeObjectPropertyAssertion(_)
        | Component::NegativeDataPropertyAssertion(_) => false,
        Component::ObjectPropertyRange(ax) => named(&ax.ope),
        Component::ObjectPropertyDomain(ax) => named(&ax.ope),
        Component::SubObjectPropertyOf(ax) => match &ax.sub {
            SOPE::ObjectPropertyExpression(sub) => named(sub),
            SOPE::ObjectPropertyChain(_) => named(&ax.sup),
        },
        Component::TransitiveObjectProperty(ax) => named(&ax.0),
        Component::FunctionalObjectProperty(ax) => named(&ax.0),
        Component::InverseFunctionalObjectProperty(ax) => named(&ax.0),
        Component::SymmetricObjectProperty(ax) => named(&ax.0),
        Component::AsymmetricObjectProperty(ax) => named(&ax.0),
        Component::ReflexiveObjectProperty(ax) => named(&ax.0),
        Component::IrreflexiveObjectProperty(ax) => named(&ax.0),
        Component::InverseObjectProperties(ax) => of_first(&[ax.0.clone(), ax.1.clone()]),
        Component::EquivalentObjectProperties(ax) => of_first(&ax.0),
        Component::DisjointObjectProperties(ax) => ax.0.len() == 2 && of_first(&ax.0),
        Component::DisjointDataProperties(ax) => ax.0.len() == 2,
        _ => true,
    }
}

/// The kind of entity whose graph states an axiom ([`owner_iri`]). None for an
/// annotation assertion, which is about an IRI.
pub(crate) fn owner_kind(c: &Component<RcStr>) -> Option<Kind> {
    Some(match c {
        Component::SubClassOf(_)
        | Component::EquivalentClasses(_)
        | Component::DisjointClasses(_)
        | Component::DisjointUnion(_)
        | Component::HasKey(_)
        | Component::DeclareClass(_) => Kind::Class,
        Component::DeclareObjectProperty(_)
        | Component::ObjectPropertyRange(_)
        | Component::ObjectPropertyDomain(_)
        | Component::SubObjectPropertyOf(_)
        | Component::TransitiveObjectProperty(_)
        | Component::FunctionalObjectProperty(_)
        | Component::InverseFunctionalObjectProperty(_)
        | Component::SymmetricObjectProperty(_)
        | Component::AsymmetricObjectProperty(_)
        | Component::ReflexiveObjectProperty(_)
        | Component::IrreflexiveObjectProperty(_)
        | Component::InverseObjectProperties(_)
        | Component::EquivalentObjectProperties(_)
        | Component::DisjointObjectProperties(_) => Kind::ObjectProperty,
        Component::DeclareDataProperty(_)
        | Component::DataPropertyDomain(_)
        | Component::DataPropertyRange(_)
        | Component::FunctionalDataProperty(_)
        | Component::SubDataPropertyOf(_)
        | Component::EquivalentDataProperties(_)
        | Component::DisjointDataProperties(_) => Kind::DataProperty,
        Component::DeclareAnnotationProperty(_)
        | Component::SubAnnotationPropertyOf(_)
        | Component::AnnotationPropertyDomain(_)
        | Component::AnnotationPropertyRange(_) => Kind::AnnotationProperty,
        Component::DeclareDatatype(_) | Component::DatatypeDefinition(_) => Kind::Datatype,
        Component::DeclareNamedIndividual(_)
        | Component::ClassAssertion(_)
        | Component::ObjectPropertyAssertion(_)
        | Component::DataPropertyAssertion(_)
        | Component::NegativeObjectPropertyAssertion(_)
        | Component::NegativeDataPropertyAssertion(_)
        | Component::SameIndividual(_)
        | Component::DifferentIndividuals(_) => Kind::NamedIndividual,
        _ => return None,
    })
}

/// An individual as a key: its IRI, or `_:` and its node id.
fn individual_key(i: &Individual<RcStr>) -> String {
    match i {
        Individual::Named(n) => n.0.as_ref().to_string(),
        Individual::Anonymous(a) => format!("_:{}", a.0.as_ref()),
    }
}

fn named_individual(i: &Individual<RcStr>) -> Option<String> {
    match i {
        Individual::Named(n) => Some(n.0.as_ref().to_string()),
        Individual::Anonymous(_) => None,
    }
}

/// The label of an anonymous individual.
fn anonymous_id(i: &Individual<RcStr>) -> Option<String> {
    match i {
        Individual::Named(_) => None,
        Individual::Anonymous(a) => Some(a.0.as_ref().to_string()),
    }
}

/// The first of a set of individuals, in order, when it is named.
fn first_individual(members: &[Individual<RcStr>]) -> Option<String> {
    members.iter().min_by(|a, b| cmp_individual(a, b)).and_then(named_individual)
}

/// A class expression as the subject of a statement, as a key: its IRI, or
/// its signature when anonymous (equal subjects compare by structure).
pub(crate) fn subject_key(ce: &CE<RcStr>) -> String {
    match ce {
        CE::Class(c) => c.0.as_ref().to_string(),
        _ => ce_sig(ce),
    }
}

/// A property expression as a key: its IRI, or `~` and its IRI for an inverse.
pub(crate) fn ope_key(ope: &OPE<RcStr>) -> String {
    match ope {
        OPE::ObjectProperty(p) => p.0.as_ref().to_string(),
        OPE::InverseObjectProperty(p) => format!("~{}", p.0.as_ref()),
    }
}

fn ope_named(ope: &OPE<RcStr>) -> Option<String> {
    match ope {
        OPE::ObjectProperty(p) => Some(p.0.as_ref().to_string()),
        _ => None,
    }
}

/// The object property whose block an axiom about `ope` is stated in: the
/// property, or the one an inverse names.
fn ope_owner(ope: &OPE<RcStr>) -> String {
    ope_iri(ope).to_string()
}

/// The IRI of a property expression's named property.
fn ope_iri(ope: &OPE<RcStr>) -> &str {
    match ope {
        OPE::ObjectProperty(p) | OPE::InverseObjectProperty(p) => p.0.as_ref(),
    }
}

/// The first property block that states a binary or n-ary object property
/// axiom: the block of its first member in order, when that member is named, or
/// of the property any inverse member names — whichever is rendered first.
pub(crate) fn nary_ope_owner(members: &[OPE<RcStr>]) -> Option<String> {
    let mut sorted: Vec<&OPE<RcStr>> = members.iter().collect();
    sorted.sort_by(|a, b| crate::io::owlfunc::cmp_ope(a, b));
    let first = match sorted.first() {
        Some(OPE::ObjectProperty(p)) => Some(p.0.as_ref().to_string()),
        _ => None,
    };
    first
        .into_iter()
        .chain(sorted.iter().filter_map(|m| match m {
            OPE::InverseObjectProperty(p) => Some(p.0.as_ref().to_string()),
            OPE::ObjectProperty(_) => None,
        }))
        .min_by(|a, b| iri_order(a, b))
}

/// The property whose frame states a disjointness its `owl:propertyDisjointWith`
/// edge cannot. A disjointness of one property is stated in that property's
/// frame, or in the frame of the property its inverse names. One of three or
/// more is stated in the frame of the first, in frame order, of the properties
/// its inverse members name: a property's frame holds every axiom of its
/// inverse, and none of the disjointness its named members are in. With no
/// inverse member it is a general axiom.
pub(crate) fn all_disjoint_owner(members: &[OPE<RcStr>]) -> Option<String> {
    if let [OPE::ObjectProperty(p) | OPE::InverseObjectProperty(p)] = members {
        return Some(p.0.as_ref().to_string());
    }
    members
        .iter()
        .filter_map(|m| match m {
            OPE::InverseObjectProperty(p) => Some(p.0.as_ref().to_string()),
            OPE::ObjectProperty(_) => None,
        })
        .min_by(|a, b| iri_order(a, b))
}

/// The order entity blocks are rendered in: by namespace, then local name.
fn iri_order(a: &str, b: &str) -> Ordering {
    crate::io::owlrdf::iri_key(a).cmp(&crate::io::owlrdf::iri_key(b))
}

/// The object of an object property axiom's triple: another property
/// expression, or the class a characteristic types its subject with.
#[derive(Clone, Copy)]
enum EdgeObject<'a> {
    Property(&'a OPE<RcStr>),
    Type(&'static str),
}

/// The triple a characteristic or a binary object property axiom is stated
/// as: its subject, predicate and object. The subject of an equivalence,
/// inverse or disjointness is its first member in order. A sub-property
/// axiom is numbered in its own arm.
fn property_triple(c: &Component<RcStr>) -> Option<(&OPE<RcStr>, &'static str, EdgeObject<'_>)> {
    // Named properties come first, each kind in IRI order.
    fn key(o: &OPE<RcStr>) -> (bool, (&str, &str)) {
        (matches!(o, OPE::InverseObjectProperty(_)), crate::io::owlrdf::iri_key(ope_iri(o)))
    }
    fn ordered<'a>(a: &'a OPE<RcStr>, b: &'a OPE<RcStr>) -> (&'a OPE<RcStr>, &'a OPE<RcStr>) {
        if key(a) > key(b) { (b, a) } else { (a, b) }
    }
    fn typed<'a>(ope: &'a OPE<RcStr>, class: &'static str) -> Option<(&'a OPE<RcStr>, &'static str, EdgeObject<'a>)> {
        Some((ope, P_TYPE, EdgeObject::Type(class)))
    }
    fn edge<'a>(
        (s, o): (&'a OPE<RcStr>, &'a OPE<RcStr>),
        pred: &'static str,
    ) -> Option<(&'a OPE<RcStr>, &'static str, EdgeObject<'a>)> {
        Some((s, pred, EdgeObject::Property(o)))
    }
    match c {
        Component::FunctionalObjectProperty(ax) => typed(&ax.0, "http://www.w3.org/2002/07/owl#FunctionalProperty"),
        Component::InverseFunctionalObjectProperty(ax) => {
            typed(&ax.0, "http://www.w3.org/2002/07/owl#InverseFunctionalProperty")
        }
        Component::TransitiveObjectProperty(ax) => typed(&ax.0, "http://www.w3.org/2002/07/owl#TransitiveProperty"),
        Component::SymmetricObjectProperty(ax) => typed(&ax.0, "http://www.w3.org/2002/07/owl#SymmetricProperty"),
        Component::AsymmetricObjectProperty(ax) => typed(&ax.0, "http://www.w3.org/2002/07/owl#AsymmetricProperty"),
        Component::ReflexiveObjectProperty(ax) => typed(&ax.0, "http://www.w3.org/2002/07/owl#ReflexiveProperty"),
        Component::IrreflexiveObjectProperty(ax) => typed(&ax.0, "http://www.w3.org/2002/07/owl#IrreflexiveProperty"),
        Component::InverseObjectProperties(ax) => edge(ordered(&ax.0, &ax.1), P_INVERSE_OF),
        Component::EquivalentObjectProperties(ax) if ax.0.len() == 2 => {
            edge(ordered(&ax.0[0], &ax.0[1]), P_EQUIV_PROPERTY)
        }
        Component::DisjointObjectProperties(ax) if ax.0.len() == 2 => {
            edge(ordered(&ax.0[0], &ax.0[1]), P_PROPERTY_DISJOINT)
        }
        _ => None,
    }
}

/// The inverse property expressions among a single-triple axiom's terms, in the
/// order its triple is built: subject first.
fn inverse_terms(c: &Component<RcStr>) -> Vec<&OPE<RcStr>> {
    fn sorted(members: &[OPE<RcStr>]) -> Vec<&OPE<RcStr>> {
        let mut v: Vec<&OPE<RcStr>> = members.iter().collect();
        v.sort_by(|a, b| crate::io::owlfunc::cmp_ope(a, b));
        v
    }
    let terms: Vec<&OPE<RcStr>> = match c {
        Component::TransitiveObjectProperty(ax) => vec![&ax.0],
        Component::FunctionalObjectProperty(ax) => vec![&ax.0],
        Component::InverseFunctionalObjectProperty(ax) => vec![&ax.0],
        Component::SymmetricObjectProperty(ax) => vec![&ax.0],
        Component::AsymmetricObjectProperty(ax) => vec![&ax.0],
        Component::ReflexiveObjectProperty(ax) => vec![&ax.0],
        Component::IrreflexiveObjectProperty(ax) => vec![&ax.0],
        Component::InverseObjectProperties(ax) => {
            let mut v = vec![&ax.0, &ax.1];
            v.sort_by(|a, b| crate::io::owlfunc::cmp_ope(a, b));
            v
        }
        Component::EquivalentObjectProperties(ax) => sorted(&ax.0),
        Component::DisjointObjectProperties(ax) => sorted(&ax.0),
        _ => Vec::new(),
    };
    terms.into_iter().filter(|o| matches!(o, OPE::InverseObjectProperty(_))).collect()
}

/// The position of a key property in the key's list: object properties, then
/// inverse object properties, then data properties.
fn key_rank(pe: &horned_owl::model::PropertyExpression<RcStr>) -> (u8, (&str, &str)) {
    use horned_owl::model::PropertyExpression as PE;
    let key = crate::io::owlrdf::iri_key;
    match pe {
        PE::ObjectPropertyExpression(OPE::ObjectProperty(p)) => (0, key(p.0.as_ref())),
        PE::ObjectPropertyExpression(OPE::InverseObjectProperty(p)) => (1, key(p.0.as_ref())),
        PE::DataProperty(d) => (2, key(d.0.as_ref())),
        PE::AnnotationProperty(a) => (3, key(a.0.as_ref())),
    }
}

/// The signature of an annotated single-triple axiom's reification, as the
/// writer reads it back off the block (`owlrdf::reif_signature`): the annotated
/// property, then the target. Only axioms between named terms have one.
fn edge_reif_sig(c: &Component<RcStr>) -> Option<String> {
    const OWL: &str = "http://www.w3.org/2002/07/owl#";
    let edge = |pred: &str, target: &str| {
        Some(format!("{pred}\u{1}R\u{1}{}", crate::io::owlrdf::esc_attr(target)))
    };
    let owl_type = |t: &str| edge(P_TYPE, &format!("{OWL}{t}"));
    let named = |o: &OPE<RcStr>| ope_named(o);
    // The second of two named members, in order.
    let other = |a: &str, b: &str| -> String {
        if iri_order(a, b) == Ordering::Greater { a.to_string() } else { b.to_string() }
    };
    match c {
        Component::DeclareClass(_) => owl_type("Class"),
        Component::DeclareObjectProperty(_) => owl_type("ObjectProperty"),
        Component::DeclareDataProperty(_) => owl_type("DatatypeProperty"),
        Component::DeclareAnnotationProperty(_) => owl_type("AnnotationProperty"),
        Component::DeclareNamedIndividual(_) => owl_type("NamedIndividual"),
        Component::DeclareDatatype(_) => edge(P_TYPE, "http://www.w3.org/2000/01/rdf-schema#Datatype"),
        Component::FunctionalObjectProperty(ax) if named(&ax.0).is_some() => owl_type("FunctionalProperty"),
        Component::InverseFunctionalObjectProperty(ax) if named(&ax.0).is_some() => {
            owl_type("InverseFunctionalProperty")
        }
        Component::TransitiveObjectProperty(ax) if named(&ax.0).is_some() => owl_type("TransitiveProperty"),
        Component::SymmetricObjectProperty(ax) if named(&ax.0).is_some() => owl_type("SymmetricProperty"),
        Component::AsymmetricObjectProperty(ax) if named(&ax.0).is_some() => owl_type("AsymmetricProperty"),
        Component::ReflexiveObjectProperty(ax) if named(&ax.0).is_some() => owl_type("ReflexiveProperty"),
        Component::IrreflexiveObjectProperty(ax) if named(&ax.0).is_some() => owl_type("IrreflexiveProperty"),
        Component::FunctionalDataProperty(_) => owl_type("FunctionalProperty"),
        Component::SubAnnotationPropertyOf(ax) => edge(P_SUB_PROPERTY, ax.sup.0.as_ref()),
        Component::SubDataPropertyOf(ax) => edge(P_SUB_PROPERTY, ax.sup.0.as_ref()),
        Component::SubObjectPropertyOf(ax) => match (&ax.sub, named(&ax.sup)) {
            (SOPE::ObjectPropertyExpression(OPE::ObjectProperty(_)), Some(sup)) => edge(P_SUB_PROPERTY, &sup),
            _ => None,
        },
        Component::InverseObjectProperties(ax) => match (named(&ax.0), named(&ax.1)) {
            (Some(a), Some(b)) => edge(P_INVERSE_OF, &other(&a, &b)),
            _ => None,
        },
        Component::EquivalentObjectProperties(ax) if ax.0.len() == 2 => match (named(&ax.0[0]), named(&ax.0[1])) {
            (Some(a), Some(b)) => edge(P_EQUIV_PROPERTY, &other(&a, &b)),
            _ => None,
        },
        Component::DisjointObjectProperties(ax) if ax.0.len() == 2 => match (named(&ax.0[0]), named(&ax.0[1])) {
            (Some(a), Some(b)) => edge(P_PROPERTY_DISJOINT, &other(&a, &b)),
            _ => None,
        },
        Component::EquivalentDataProperties(ax) if ax.0.len() == 2 => {
            edge(P_EQUIV_PROPERTY, &other(ax.0[0].0.as_ref(), ax.0[1].0.as_ref()))
        }
        Component::DisjointDataProperties(ax) if ax.0.len() == 2 => {
            edge(P_PROPERTY_DISJOINT, &other(ax.0[0].0.as_ref(), ax.0[1].0.as_ref()))
        }
        Component::AnnotationPropertyDomain(ax) => edge(P_DOMAIN, ax.iri.as_ref()),
        Component::AnnotationPropertyRange(ax) => edge(P_RANGE, ax.iri.as_ref()),
        _ => None,
    }
}

fn first_named_min(ops: &[CE<RcStr>]) -> Option<String> {
    ops.iter()
        .filter_map(|ce| match ce {
            CE::Class(c) => Some(c.0.as_ref()),
            _ => None,
        })
        .min_by(|a, b| crate::owlapi_hash::iri_cmp(a, b))
        .map(str::to_string)
}

/// A structural signature for a class expression, stable across the pre-pass and
/// the writer, used to look up a shared node's genid.
pub fn ce_sig(ce: &CE<RcStr>) -> String {
    format!("{ce:?}")
}

/// [`ce_sig`] for a data range.
pub fn dr_sig(dr: &horned_owl::model::DataRange<RcStr>) -> String {
    format!("{dr:?}")
}

/// Does `c` name an anonymous individual, anywhere but in its annotations?
pub(crate) fn names_anonymous(c: &Component<RcStr>) -> bool {
    let mut found = Vec::new();
    component_anonymous(c, &mut found);
    !found.is_empty()
}

/// The anonymous individuals `ac` names, its annotations included, each once.
pub(crate) fn referenced_anonymous(ac: &AnnotatedComponent<RcStr>) -> Vec<String> {
    fn anns(a: &std::collections::BTreeSet<Annotation<RcStr>>, out: &mut Vec<String>) {
        for x in a {
            if let AnnotationValue::AnonymousIndividual(i) = &x.av {
                out.push(i.0.as_ref().to_string());
            }
            anns(&x.ann, out);
        }
    }
    let mut out = Vec::new();
    component_anonymous(&ac.component, &mut out);
    if let Component::OntologyAnnotation(oa) = &ac.component {
        anns(&oa.0.ann, &mut out);
    }
    anns(&ac.ann, &mut out);
    if out.len() > 1 {
        let mut seen = std::collections::HashSet::new();
        out.retain(|x| seen.insert(x.clone()));
    }
    out
}

/// The anonymous individuals in `c`'s terms and class expressions.
fn component_anonymous(c: &Component<RcStr>, out: &mut Vec<String>) {
    use horned_owl::model::{Atom, IArgument};
    fn ind(i: &Individual<RcStr>, out: &mut Vec<String>) {
        if let Individual::Anonymous(a) = i {
            out.push(a.0.as_ref().to_string());
        }
    }
    fn ce(c: &CE<RcStr>, out: &mut Vec<String>) {
        match c {
            CE::ObjectHasValue { i, .. } => ind(i, out),
            CE::ObjectOneOf(v) => v.iter().for_each(|i| ind(i, out)),
            _ => sub_expressions(c).into_iter().for_each(|s| ce(s, out)),
        }
    }
    fn iarg(a: &IArgument<RcStr>, out: &mut Vec<String>) {
        if let IArgument::Individual(i) = a {
            ind(i, out);
        }
    }
    match c {
        Component::ClassAssertion(ax) => {
            ind(&ax.i, out);
            ce(&ax.ce, out);
        }
        Component::ObjectPropertyAssertion(ax) => {
            ind(&ax.from, out);
            ind(&ax.to, out);
        }
        Component::NegativeObjectPropertyAssertion(ax) => {
            ind(&ax.from, out);
            ind(&ax.to, out);
        }
        Component::DataPropertyAssertion(ax) => ind(&ax.from, out),
        Component::NegativeDataPropertyAssertion(ax) => ind(&ax.from, out),
        Component::SameIndividual(ax) => ax.0.iter().for_each(|i| ind(i, out)),
        Component::DifferentIndividuals(ax) => ax.0.iter().for_each(|i| ind(i, out)),
        Component::AnnotationAssertion(ax) => {
            if let AnnotationSubject::AnonymousIndividual(a) = &ax.subject {
                out.push(a.0.as_ref().to_string());
            }
            if let AnnotationValue::AnonymousIndividual(a) = &ax.ann.av {
                out.push(a.0.as_ref().to_string());
            }
        }
        Component::OntologyAnnotation(oa) => {
            if let AnnotationValue::AnonymousIndividual(a) = &oa.0.av {
                out.push(a.0.as_ref().to_string());
            }
        }
        Component::Rule(r) => {
            for atom in r.body.iter().chain(r.head.iter()) {
                match atom {
                    Atom::ClassAtom { pred, arg } => {
                        ce(pred, out);
                        iarg(arg, out);
                    }
                    Atom::ObjectPropertyAtom { args, .. } => {
                        iarg(&args.0, out);
                        iarg(&args.1, out);
                    }
                    Atom::SameIndividualAtom(a, b) | Atom::DifferentIndividualsAtom(a, b) => {
                        iarg(a, out);
                        iarg(b, out);
                    }
                    _ => {}
                }
            }
        }
        other => component_class_expressions(other).into_iter().for_each(|x| ce(x, out)),
    }
}

/// The anonymous individual an individual axiom is about, when it is one: a
/// class assertion's individual, an assertion's subject, an annotation
/// assertion's subject, and the first member of a sameness or difference.
/// The individual an object property assertion is about: its subject, or, on
/// an inverse property with a named subject and an anonymous object, that
/// object, the subject of the statement the assertion makes, which no named
/// individual's graph states.
fn assertion_about(ax: &horned_owl::model::ObjectPropertyAssertion<RcStr>) -> &Individual<RcStr> {
    match (&ax.ope, &ax.from, &ax.to) {
        (OPE::InverseObjectProperty(_), Individual::Named(_), to @ Individual::Anonymous(_)) => to,
        _ => &ax.from,
    }
}

fn axiom_subject(c: &Component<RcStr>) -> Option<String> {
    let anon = |i: &Individual<RcStr>| match i {
        Individual::Anonymous(a) => Some(a.0.as_ref().to_string()),
        Individual::Named(_) => None,
    };
    match c {
        Component::ClassAssertion(ax) => anon(&ax.i),
        Component::ObjectPropertyAssertion(ax) => anon(assertion_about(ax)),
        Component::DataPropertyAssertion(ax) => anon(&ax.from),
        Component::NegativeObjectPropertyAssertion(ax) => anon(&ax.from),
        Component::NegativeDataPropertyAssertion(ax) => anon(&ax.from),
        Component::SameIndividual(ax) => ax.0.iter().min_by(|a, b| cmp_individual(a, b)).and_then(anon),
        Component::DifferentIndividuals(ax) => ax.0.iter().min_by(|a, b| cmp_individual(a, b)).and_then(anon),
        Component::AnnotationAssertion(ax) => match &ax.subject {
            AnnotationSubject::AnonymousIndividual(a) => Some(a.0.as_ref().to_string()),
            AnnotationSubject::IRI(_) => None,
        },
        _ => None,
    }
}

/// The anonymous individuals an axiom reaches once its own statements are
/// made, in the order it reaches them: a class assertion's individual; an
/// object property assertion's object, then its subject, as it is stated of
/// the named property; a negative assertion's subject, then an object
/// assertion's object; an annotation assertion's value; and every member of a
/// sameness, or of a difference of other than two.
pub(crate) fn reached_individuals(c: &Component<RcStr>) -> Vec<String> {
    let anon = |i: &Individual<RcStr>| match i {
        Individual::Anonymous(a) => Some(a.0.as_ref().to_string()),
        Individual::Named(_) => None,
    };
    let sorted = |v: &[Individual<RcStr>]| -> Vec<String> {
        let mut m: Vec<&Individual<RcStr>> = v.iter().collect();
        m.sort_by(|a, b| cmp_individual(a, b));
        m.dedup();
        m.into_iter().filter_map(anon).collect()
    };
    match c {
        Component::ClassAssertion(ax) => anon(&ax.i).into_iter().collect(),
        Component::ObjectPropertyAssertion(ax) => {
            let (s, o) = match ax.ope {
                OPE::ObjectProperty(_) => (&ax.from, &ax.to),
                OPE::InverseObjectProperty(_) => (&ax.to, &ax.from),
            };
            [o, s].into_iter().filter_map(anon).collect()
        }
        Component::NegativeObjectPropertyAssertion(ax) => [&ax.from, &ax.to].into_iter().filter_map(anon).collect(),
        Component::NegativeDataPropertyAssertion(ax) => anon(&ax.from).into_iter().collect(),
        Component::AnnotationAssertion(ax) => match &ax.ann.av {
            AnnotationValue::AnonymousIndividual(a) => vec![a.0.as_ref().to_string()],
            _ => Vec::new(),
        },
        Component::SameIndividual(ax) => sorted(&ax.0),
        Component::DifferentIndividuals(ax) if ax.0.len() != 2 => sorted(&ax.0),
        _ => Vec::new(),
    }
}

/// The statements a sameness (`consecutive`) or a difference of `members` is
/// written as: the consecutive pairs of its members in order, or, for a
/// difference, its two members; a sameness of three or more takes its pairs in
/// the order of a hash set of them, each pair an axiom of the document whose
/// natural order is `order`.
pub(crate) fn individual_pair_list<'a>(
    members: &'a [Individual<RcStr>],
    anns: &std::collections::BTreeSet<Annotation<RcStr>>,
    consecutive: bool,
    order: crate::io::natural_order::NaturalOrder,
) -> Vec<(&'a Individual<RcStr>, &'a Individual<RcStr>)> {
    let mut sorted: Vec<&Individual<RcStr>> = members.iter().collect();
    sorted.sort_by(|a, b| cmp_individual(a, b));
    crate::io::lone_members::each_once(&mut sorted);
    let mut pairs: Vec<(&Individual<RcStr>, &Individual<RcStr>)> = if consecutive || sorted.len() == 2 {
        sorted.windows(2).map(|w| (w[0], w[1])).collect()
    } else {
        Vec::new()
    };
    if pairs.len() > 1 {
        let hashes: Vec<i32> = pairs
            .iter()
            .map(|(a, b)| {
                let pair = Component::SameIndividual(horned_owl::model::SameIndividual(vec![(*a).clone(), (*b).clone()]));
                crate::owlapi_hash::axiom_hash(&pair, anns, order).unwrap_or(0)
            })
            .collect();
        let order = crate::owlapi_hash::hashset_order(&hashes);
        pairs = order.into_iter().map(|i| pairs[i]).collect();
    }
    pairs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(ofn: &str) -> Model {
        let text = format!(
            "Prefix(:=<http://x/>)\nPrefix(owl:=<http://www.w3.org/2002/07/owl#>)\n\
             Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\n\
             Prefix(xsd:=<http://www.w3.org/2001/XMLSchema#>)\n\
             Prefix(oio:=<http://www.geneontology.org/formats/oboInOwl#>)\n\
             Ontology(<http://x/o>\n{ofn}\n)\n"
        );
        crate::io::load_from(std::io::Cursor::new(text.into_bytes()), crate::io::Format::Functional)
            .unwrap()
    }

    /// One minted `∃R.D` asserted bare for A and, with an annotation, for B is
    /// one node: B's reification points at the node A's inline copy took, and
    /// no second id is spent for it.
    #[test]
    fn an_annotated_group_member_takes_the_node_a_bare_member_minted() {
        let ofn = "Declaration(Class(:A))\nDeclaration(Class(:B))\nDeclaration(Class(:D))\n\
                   Declaration(ObjectProperty(:r))\n\
                   SubClassOf(:A ObjectSomeValuesFrom(:r :D))\n\
                   SubClassOf(Annotation(oio:source \"x\") :B ObjectSomeValuesFrom(:r :D))";
        let plain = compute(&model(ofn), &Default::default(), 0, 0);
        let mut grouped = model(ofn);
        let b = horned_owl::model::Build::new();
        let sup = CE::ObjectSomeValuesFrom {
            ope: OPE::ObjectProperty(b.object_property("http://x/r")),
            bce: Box::new(CE::Class(b.class("http://x/D"))),
        };
        grouped.span_shared.insert(format!("http://x/A\u{1}{}", ce_sig(&sup)), 7);
        grouped.cross_shared.insert("http://x/B\u{1}http://x/r\u{1}http://x/D".to_string(), 7);
        let shared = compute(&grouped, &Default::default(), 0, 0);
        assert_eq!(shared.counter, plain.counter - 1);
        let a_node = shared.entity_start["http://x/A"];
        assert_eq!(shared.shared["http://x/B"][&ce_sig(&sup)], a_node);
    }

    /// Two classes defined over the substituted expressions of merged classes:
    /// `Ci ≡ (Ai ⊓ ∃t.T) ⊓ ∃r.(E ⊓ ∃t.T)`, where `Ai ⊓ ∃t.T` is Ai's defining
    /// object and `E ⊓ ∃t.T` is E's, one object for both classes. Each
    /// equivalence repeats `∃t.T`, so it is numbered as a copy; what relax
    /// derives from it holds the objects themselves. `C2 ⊑ ∃r.(E ⊓ ∃t.T)`
    /// reaches E's object and its `∃t.T` again, two nodes C1 already numbered;
    /// `C2 ⊑ ∃t.T` is the `∃t.T` inside A2's object, which nothing else holds.
    #[test]
    fn a_relaxed_conjunct_shares_the_object_it_was_flattened_from() {
        let ofn = "Declaration(Class(:C1))\nDeclaration(Class(:C2))\nDeclaration(Class(:A1))\n\
                   Declaration(Class(:A2))\nDeclaration(Class(:E))\nDeclaration(Class(:T))\n\
                   Declaration(ObjectProperty(:r))\nDeclaration(ObjectProperty(:t))\n\
                   EquivalentClasses(:C1 ObjectIntersectionOf(ObjectIntersectionOf(:A1 ObjectSomeValuesFrom(:t :T)) \
                   ObjectSomeValuesFrom(:r ObjectIntersectionOf(:E ObjectSomeValuesFrom(:t :T)))))\n\
                   EquivalentClasses(:C2 ObjectIntersectionOf(ObjectIntersectionOf(:A2 ObjectSomeValuesFrom(:t :T)) \
                   ObjectSomeValuesFrom(:r ObjectIntersectionOf(:E ObjectSomeValuesFrom(:t :T)))))";
        let numbered = |recorded: bool| {
            let mut m = model(ofn);
            if recorded {
                let defining = |c: &str| -> CE<RcStr> {
                    let b = horned_owl::model::Build::new();
                    CE::ObjectIntersectionOf(vec![
                        CE::Class(b.class(format!("http://x/{c}"))),
                        CE::ObjectSomeValuesFrom {
                            ope: OPE::ObjectProperty(b.object_property("http://x/t")),
                            bce: Box::new(CE::Class(b.class("http://x/T"))),
                        },
                    ])
                };
                let root = |c: &str| crate::model::SharedNode {
                    sig: crate::io::anon_sig_hash(&ce_sig(&defining(c))),
                    group: crate::io::anon_sig_hash(&format!("http://x/{c}")),
                    inside: false,
                };
                let eqs: Vec<AnnotatedComponent<RcStr>> = m
                    .ont
                    .iter()
                    .filter(|ac| matches!(ac.component, Component::EquivalentClasses(_)))
                    .cloned()
                    .collect();
                for ac in eqs {
                    let a = if format!("{:?}", ac.component).contains("http://x/A1") { "A1" } else { "A2" };
                    m.shared_occurrences.insert(axiom_identity(&ac), vec![root(a), root("E")]);
                }
            }
            let m = crate::cmd::relax::relax(m);
            compute(&m, &Default::default(), 0, 0)
        };
        let plain = numbered(false);
        let shared = numbered(true);
        assert_eq!(shared.counter, plain.counter - 2);
        assert_eq!(shared.entity_start["http://x/C2"], plain.entity_start["http://x/C2"]);
    }
}

#[cfg(test)]
mod render_order_tests {
    use crate::io::owlrdf::iri_key;

    /// A section is in the order of its IRIs' keys, namespace before the rest, and
    /// holds each of them once.
    #[test]
    fn a_section_is_in_the_order_of_its_keys() {
        let given = [
            "http://example.org/B_10",
            "http://example.org/a#x",
            "http://example.org/B_9",
            "http://example.org/a",
            "http://example.org/123",
            "http://example.org/B_10",
            "http://example.org/é",
            "http://example.org/",
            "_:genid2",
            "http://example.org/a-b",
            "http://example.org/a#",
            "http://example.org/a#x",
        ];
        let mut section: Vec<String> = given.iter().map(|iri| iri.to_string()).collect();
        super::in_render_order(&mut section);
        let mut by_key = given.to_vec();
        by_key.sort_by(|a, b| iri_key(a).cmp(&iri_key(b)));
        by_key.dedup();
        assert_eq!(section, by_key);
        // The bytes alone put a longer namespace among the names of a shorter one.
        let mut by_byte = by_key.clone();
        by_byte.sort();
        assert_ne!(by_key, by_byte);
    }
}

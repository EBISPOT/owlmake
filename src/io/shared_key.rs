//! The key an anonymous class expression is recorded under where a source
//! document names it more than once.
//!
//! A document states that two axioms hold one expression by naming its blank
//! node from both. [`sharing`] finds those nodes in the document's statements, and
//! the numbering pass (`io::genid`) meets the expressions again as structures with
//! no node on them, so what joins the two is a key both sides derive: the one from
//! the statements that define the node ([`Definitions::node`]), the pass from the
//! expression ([`of`]).
//!
//! A key is a list of tokens joined by `\u{1}`. `P some C`, with both named, is
//! the pair `P C`, the form a step that shares a node of its own making writes
//! it in. Any other keyed expression is written out in prefix form:
//!
//! ```text
//! expression  = IRI
//!             | "some" property expression | "all" property expression
//!             | "min" n property [expression] | "max" n property [expression]
//!             | "exactly" n property [expression]
//!             | "value" property IRI       | "self" property
//!             | "not" expression           | "one" IRI… ")"
//!             | "and" expression… ")"      | "or" expression… ")"
//! property    = IRI | "inverse" IRI
//! ```
//!
//! with the operands of an `and`, an `or` or a `one`, which are a set, in the
//! order of their own tokens and each once. A cardinality of anything at all has
//! no expression. Every IRI is a token of its own, so what a key
//! names can be read off it. An expression of any other form has no key.

use std::collections::{BTreeSet, HashMap, HashSet};

use horned_owl::model::{
    Atom, ClassExpression as CE, Component, DataRange, Individual, ObjectPropertyExpression as OPE, PropertyExpression,
    RcStr,
};
use rustc_hash::{FxHashMap, FxHashSet};

use crate::io::rdfxml::order::Term;
use crate::io::rdfxml::{Object, OfExpressions, Read, Triples};

const SEP: &str = "\u{1}";

const THING: &str = "http://www.w3.org/2002/07/owl#Thing";
const LITERAL: &str = "http://www.w3.org/2000/01/rdf-schema#Literal";

/// How deep a node's definition is followed. A document can define a node in
/// terms of itself; no expression nests this far.
const MAX_DEPTH: usize = 200;

/// The key of an expression whose tokens are `tokens`: a `some` between two
/// names is the pair of them.
fn key(tokens: Vec<String>) -> String {
    match tokens.as_slice() {
        [some, p, c] if some == "some" => [p.as_str(), c.as_str()].join(SEP),
        _ => tokens.join(SEP),
    }
}

/// The tokens of an `and` or an `or` of `operands`.
fn operand_set(tag: &str, mut operands: Vec<Vec<String>>) -> Vec<String> {
    operands.sort();
    operands.dedup();
    let mut out = vec![tag.to_string()];
    out.extend(operands.into_iter().flatten());
    out.push(")".to_string());
    out
}

/// The key of an anonymous class expression, where its form has one.
pub(crate) fn of(ce: &CE<RcStr>) -> Option<String> {
    match ce {
        CE::Class(_) => None,
        _ => tokens_of(ce).map(key),
    }
}

fn tokens_of(ce: &CE<RcStr>) -> Option<Vec<String>> {
    let restriction = |tag: &str, ope: &OPE<RcStr>, filler: Vec<String>| {
        let mut out = vec![tag.to_string()];
        match ope {
            OPE::ObjectProperty(p) => out.push(p.0.as_ref().to_string()),
            OPE::InverseObjectProperty(p) => out.extend(["inverse".to_string(), p.0.as_ref().to_string()]),
        }
        out.extend(filler);
        out
    };
    let number = |tag: &str, n: u32, ope: &OPE<RcStr>, bce: &CE<RcStr>| {
        let filler = match bce {
            CE::Class(c) if c.0.as_ref() == THING => Vec::new(),
            filler => tokens_of(filler)?,
        };
        let mut out = restriction(tag, ope, filler);
        out.insert(1, n.to_string());
        Some(out)
    };
    let data_number = |tag: &str, n: u32, dp: &horned_owl::model::DataProperty<RcStr>, dr: &DataRange<RcStr>| {
        let DataRange::Datatype(d) = dr else { return None };
        let mut out = vec![tag.to_string(), n.to_string(), dp.0.as_ref().to_string()];
        out.extend(Some(d.0.as_ref().to_string()).filter(|d| d != LITERAL));
        Some(out)
    };
    let all = |ops: &[CE<RcStr>]| ops.iter().map(tokens_of).collect::<Option<Vec<_>>>();
    Some(match ce {
        CE::Class(c) => vec![c.0.as_ref().to_string()],
        CE::ObjectSomeValuesFrom { ope, bce } => restriction("some", ope, tokens_of(bce)?),
        CE::ObjectAllValuesFrom { ope, bce } => restriction("all", ope, tokens_of(bce)?),
        CE::DataSomeValuesFrom { dp, dr: DataRange::Datatype(d) } => {
            vec!["some".to_string(), dp.0.as_ref().to_string(), d.0.as_ref().to_string()]
        }
        CE::DataAllValuesFrom { dp, dr: DataRange::Datatype(d) } => {
            vec!["all".to_string(), dp.0.as_ref().to_string(), d.0.as_ref().to_string()]
        }
        CE::ObjectComplementOf(c) => {
            let mut out = vec!["not".to_string()];
            out.extend(tokens_of(c)?);
            out
        }
        CE::ObjectIntersectionOf(ops) => operand_set("and", all(ops)?),
        CE::ObjectUnionOf(ops) => operand_set("or", all(ops)?),
        CE::ObjectOneOf(members) => {
            let names = members.iter().map(|i| match i {
                Individual::Named(i) => Some(vec![i.0.as_ref().to_string()]),
                Individual::Anonymous(_) => None,
            });
            operand_set("one", names.collect::<Option<Vec<_>>>()?)
        }
        CE::ObjectHasValue { ope, i: Individual::Named(i) } => restriction("value", ope, vec![i.0.as_ref().to_string()]),
        CE::ObjectHasSelf(ope) => restriction("self", ope, Vec::new()),
        CE::ObjectMinCardinality { n, ope, bce } => number("min", *n, ope, bce)?,
        CE::ObjectMaxCardinality { n, ope, bce } => number("max", *n, ope, bce)?,
        CE::ObjectExactCardinality { n, ope, bce } => number("exactly", *n, ope, bce)?,
        CE::DataMinCardinality { n, dp, dr } => data_number("min", *n, dp, dr)?,
        CE::DataMaxCardinality { n, dp, dr } => data_number("max", *n, dp, dr)?,
        CE::DataExactCardinality { n, dp, dr } => data_number("exactly", *n, dp, dr)?,
        _ => return None,
    })
}

/// What the holder in an entry of [`Sharing::across`] begins with where it is an axiom
/// and not an entity.
const AXIOM: char = '\u{3}';

/// What stands between the sides of an axiom that is the holder in an entry, and between
/// the tokens of a side.
const SIDE: &str = "\u{4}";
const TOKEN: &str = "\u{5}";

/// An axiom as the holder of a node, by its kind and what its sides are. The sides after
/// the first `ordered` are a set.
fn holder(kind: &str, sides: Vec<Vec<String>>, ordered: usize) -> String {
    let mut sides: Vec<String> = sides.into_iter().map(|side| side.join(TOKEN)).collect();
    let mut set = sides.split_off(ordered);
    set.sort();
    set.dedup();
    let sides: Vec<String> = sides.into_iter().chain(set).collect();
    format!("{AXIOM}{kind}{SIDE}{}", sides.join(SIDE))
}

/// The axiom `c` as the holder of the nodes of its expressions, or `None` for one whose
/// expressions have no keys, or that has none.
///
/// It says all that the axiom does, its annotations aside. So an axiom that a command
/// leaves as it is holds what it held, and one that it rewrites is another holder, of
/// nodes of its own.
pub(crate) fn axiom(c: &Component<RcStr>) -> Option<String> {
    let all = |ces: &[CE<RcStr>]| ces.iter().map(tokens_of).collect::<Option<Vec<_>>>();
    let named = |ope: &OPE<RcStr>| match ope {
        OPE::ObjectProperty(p) => Some(vec![p.0.to_string()]),
        OPE::InverseObjectProperty(_) => None,
    };
    let about = |kind: &str, name: Vec<String>, ce: &CE<RcStr>| Some(holder(kind, vec![name, tokens_of(ce)?], 2));
    match c {
        Component::SubClassOf(ax) => Some(holder("sub", vec![tokens_of(&ax.sub)?, tokens_of(&ax.sup)?], 2)),
        Component::EquivalentClasses(ax) => Some(holder("same", all(&ax.0)?, 0)),
        Component::DisjointClasses(ax) => Some(holder("disjoint", all(&ax.0)?, 0)),
        Component::DisjointUnion(ax) => {
            let sides = [vec![vec![ax.0 .0.to_string()]], all(&ax.1)?].concat();
            Some(holder("union", sides, 1))
        }
        Component::ObjectPropertyDomain(ax) => about("domain", named(&ax.ope)?, &ax.ce),
        Component::ObjectPropertyRange(ax) => about("range", named(&ax.ope)?, &ax.ce),
        Component::DataPropertyDomain(ax) => about("domain", vec![ax.dp.0.to_string()], &ax.ce),
        Component::ClassAssertion(ax) => match &ax.i {
            Individual::Named(i) => about("type", vec![i.0.to_string()], &ax.ce),
            Individual::Anonymous(_) => None,
        },
        Component::HasKey(ax) => {
            let properties = ax.vpe.iter().map(|p| match p {
                PropertyExpression::ObjectPropertyExpression(ope) => named(ope),
                PropertyExpression::DataProperty(dp) => Some(vec![dp.0.to_string()]),
                PropertyExpression::AnnotationProperty(_) => None,
            });
            let sides = [vec![tokens_of(&ax.ce)?], properties.collect::<Option<Vec<_>>>()?].concat();
            Some(holder("key", sides, 1))
        }
        // The order of its atoms is part of what a rule says here: an ontology holds one
        // as it is stated.
        Component::Rule(rule) => Some(format!("{AXIOM}rule{SIDE}{rule:?}")),
        _ => None,
    }
}

/// The entry of [`Sharing::across`] for a node an axiom ([`axiom`]) holds, which is the
/// expression or the atom of `key`.
pub(crate) fn held_by(axiom: &str, key: &str) -> String {
    [axiom, key].join(SEP)
}

/// Whether an entry of [`Sharing::across`] is of a node an axiom holds.
pub(crate) fn is_held_by_an_axiom(entry: &str) -> bool {
    entry.starts_with(AXIOM)
}

/// The key of an atom of a rule.
pub(crate) fn of_atom(atom: &Atom<RcStr>) -> String {
    format!("{atom:?}")
}

/// The nodes a document names from more than one place, by the entities whose
/// axioms hold them.
#[derive(Default)]
pub(crate) struct Sharing {
    /// For each entity, the keys of the shared expressions its axioms hold, and `*`
    /// for one of a form that has none ([`crate::model::Model::owl_shared_owners`]).
    pub(crate) owners: HashMap<String, HashSet<String>>,
    /// `owner\u{1}key -> group` for each node the axioms of several entities hold, or
    /// that one holds inside another expression ([`crate::model::Model::cross_shared`]).
    /// Where an entity holds it so, the entry is [`inside`]'s. A node that a general axiom
    /// holds, which is about no entity, has an entry for each axiom that holds it, about an
    /// entity or not ([`held_by`]).
    pub(crate) across: HashMap<String, u64>,
    /// The statements that say, over other nodes and with no annotation, an axiom that is
    /// annotated. The axiom is the annotated one alone.
    pub(crate) bare_again: HashSet<(Term, Term, Term)>,
    /// Whether there is any.
    pub(crate) twice: bool,
}

/// The sharing a document states.
///
/// A node is shared where two statements have it as their object, whatever the
/// syntax names it by, one that states an equivalence or a disjointness of it among them. The one an annotated axiom repeats of the axiom it
/// annotates is not a place of its own.
///
/// Of several nodes that a document states one axiom over, the axiom is over one, which
/// `stated` tells ([`Definitions::said_again`]), and it is no place of the others.
pub(crate) fn sharing(statements: &Triples, stated: &[OfExpressions]) -> Sharing {
    let mut definitions = Definitions::new(statements, annotated_alone(statements), HashSet::new());
    let SaidAgain { again, bare: bare_again, twice } = definitions.said_again(stated);
    if !again.is_empty() {
        definitions = Definitions::new(statements, definitions.alone, again);
    }
    definitions.leave_each_member_once();
    let mut shared = definitions.held_twice();
    // Two nodes one entity shares with others can have one key, and the first
    // takes it.
    shared.sort_by(|a, b| statements.name(*a).cmp(statements.name(*b)));
    let mut out = Sharing { bare_again, twice, ..Sharing::default() };
    let mut group = GROUPS;
    let mut groups: FxHashMap<Term, u64> = FxHashMap::default();
    let nodes: Vec<(Term, Held, Option<String>)> = shared
        .into_iter()
        .map(|node| {
            let mut held = Held::default();
            definitions.held(node, false, &mut HashSet::new(), &mut held);
            (node, held, definitions.node(node, 0).map(key))
        })
        .collect();
    let several = definitions.several_of_one_key(&nodes);
    for (node, held, key) in &nodes {
        let owners: BTreeSet<&str> = held.itself.union(&held.inside).copied().collect();
        let of_one_axiom = |owner: &str| key.as_ref().is_some_and(|key| several.contains(&(owner, key.as_str())));
        for owner in owners.iter().filter(|owner| !of_one_axiom(owner)) {
            out.owners.entry(owner.to_string()).or_default().insert(key.clone().unwrap_or_else(|| "*".to_string()));
        }
        let by_axiom: Vec<&str> = owners.iter().copied().filter(|owner| of_one_axiom(owner)).collect();
        let Some(key) = key else { continue };
        if owners.len() == 1 && held.inside.is_empty() && by_axiom.is_empty() {
            continue;
        }
        group += 1;
        for owner in held.itself.iter().filter(|owner| !by_axiom.contains(owner)) {
            out.across.entry([owner, key.as_str()].join(SEP)).or_insert(group);
        }
        for owner in held.inside.iter().filter(|owner| !by_axiom.contains(owner)) {
            out.across.entry(inside(owner, key)).or_insert(group);
        }
        if !by_axiom.is_empty() {
            for (owner, axiom) in definitions.axioms_of_entities(*node) {
                if by_axiom.contains(&owner) {
                    out.across.entry(held_by(&axiom, key)).or_insert(group);
                }
            }
        }
        groups.insert(*node, group);
    }
    for (node, holders) in definitions.of_general_axioms() {
        let Some(key) = definitions.node(node, 0).map(key) else { continue };
        let group = *groups.entry(node).or_insert_with(|| {
            group += 1;
            group
        });
        for holder in holders {
            out.across.entry(held_by(&holder, &key)).or_insert(group);
        }
    }
    out
}

/// The entities whose axioms hold a node, itself or inside another expression.
#[derive(Default)]
struct Held<'a> {
    itself: BTreeSet<&'a str>,
    inside: BTreeSet<&'a str>,
}

/// What marks the key of an expression that stands inside another.
const INSIDE: char = '\u{2}';

/// The entry of [`Sharing::across`] for the node of `key` where an axiom of `owner`
/// holds it inside another expression.
pub(crate) fn inside(owner: &str, key: &str) -> String {
    format!("{owner}{SEP}{INSIDE}{key}")
}

/// The key an entry of [`Sharing::across`] is of, wherever its owner holds the node.
pub(crate) fn of_entry(entry: &str) -> &str {
    entry.strip_prefix(INSIDE).unwrap_or(entry)
}

/// The predicates that make a blank node an expression, each a form of its own.
const FORMS: [&str; 16] = [
    "http://www.w3.org/2002/07/owl#intersectionOf",
    "http://www.w3.org/2002/07/owl#unionOf",
    "http://www.w3.org/2002/07/owl#complementOf",
    "http://www.w3.org/2002/07/owl#datatypeComplementOf",
    "http://www.w3.org/2002/07/owl#oneOf",
    "http://www.w3.org/2002/07/owl#onDatatype",
    "http://www.w3.org/2002/07/owl#someValuesFrom",
    "http://www.w3.org/2002/07/owl#allValuesFrom",
    "http://www.w3.org/2002/07/owl#hasValue",
    "http://www.w3.org/2002/07/owl#hasSelf",
    "http://www.w3.org/2002/07/owl#minCardinality",
    "http://www.w3.org/2002/07/owl#minQualifiedCardinality",
    "http://www.w3.org/2002/07/owl#maxCardinality",
    "http://www.w3.org/2002/07/owl#maxQualifiedCardinality",
    "http://www.w3.org/2002/07/owl#cardinality",
    "http://www.w3.org/2002/07/owl#qualifiedCardinality",
];

/// The predicates that state the rest of a form.
const PARTS: [&str; 4] = [
    "http://www.w3.org/2002/07/owl#onProperty",
    "http://www.w3.org/2002/07/owl#onClass",
    "http://www.w3.org/2002/07/owl#onDataRange",
    "http://www.w3.org/2002/07/owl#withRestrictions",
];

/// Leave an expression one definition, where the document gives it several: the one
/// it is read by (`read`), as a node with an `owl:intersectionOf` and an `owl:unionOf`
/// is by the intersection. What only the others hold goes with them. The statements
/// that go and hold a literal are returned, by subject, predicate and literal: those
/// that hold a node are already among the statements nothing is read from.
///
/// A cardinality that annotates its node (`annotated`) is one of the definitions the
/// document gives, though it is no longer among the statements.
///
/// The graph of an ontology gives a node that several axioms share a list for each.
pub(crate) fn define_once(document: &mut Read) -> Vec<(String, String, String)> {
    let Read { statements, definitions: read, annotated_by_cardinality: annotated, .. } = &*document;
    let terms = |names: &[&str]| -> HashSet<Term> { names.iter().filter_map(|name| statements.term(name)).collect() };
    let (forms, parts) = (terms(&FORMS), terms(&PARTS));
    // The nodes of several forms, or with one part stated twice.
    let mut seen: FxHashSet<(Term, Option<Term>)> = FxHashSet::default();
    let mut several: HashSet<Term> = annotated.iter().copied().collect();
    for (s, p, _) in statements.stated() {
        let part = parts.contains(&p).then_some(p);
        if (part.is_some() || forms.contains(&p)) && !seen.insert((s, part)) && statements.is_blank(s) {
            several.insert(s);
        }
    }
    if several.is_empty() {
        return Vec::new();
    }
    let mut by: FxHashMap<Term, HashSet<(Term, Result<Term, u32>)>> = FxHashMap::default();
    for (node, p, o) in read.iter().filter(|(node, _, _)| several.contains(node)) {
        by.entry(*node).or_default().insert((*p, *o));
    }
    let kind = statements.term("http://www.w3.org/1999/02/22-rdf-syntax-ns#type");
    let restriction = statements.term("http://www.w3.org/2002/07/owl#Restriction");
    let on_property = statements.term("http://www.w3.org/2002/07/owl#onProperty");
    let mut about: FxHashMap<Term, Vec<usize>> = FxHashMap::default();
    let mut uses: FxHashMap<Term, usize> = FxHashMap::default();
    let mut gone: Vec<usize> = Vec::new();
    let stated: Vec<(Term, Term, Object)> = statements.stated().collect();
    for (at, (s, p, o)) in stated.iter().enumerate() {
        if statements.is_blank(*s) {
            about.entry(*s).or_default().push(at);
        }
        if let Object::Node(node) = o {
            *uses.entry(*node).or_default() += 1;
        }
        let object = match o {
            Object::Node(node) => Ok(*node),
            Object::Literal(l, _) => Err(*l),
        };
        let Some(by) = by.get(s) else { continue };
        let goes = if Some(*p) == kind {
            // What is read by no property is no restriction.
            object.ok() == restriction && !by.iter().any(|(p, _)| Some(*p) == on_property)
        } else {
            (forms.contains(p) || parts.contains(p)) && !by.contains(&(*p, object))
        };
        if goes {
            gone.push(at);
        }
    }
    let mut out: HashSet<usize> = HashSet::new();
    while let Some(at) = gone.pop() {
        if !out.insert(at) {
            continue;
        }
        let Object::Node(node) = stated[at].2 else { continue };
        let Some(left) = uses.get_mut(&node) else { continue };
        *left = left.saturating_sub(1);
        // An expression only a definition that goes names goes with it.
        if *left == 0 && !statements.is_individual(node) {
            gone.extend(about.get(&node).into_iter().flatten());
        }
    }
    let mut at: Vec<usize> = out.into_iter().collect();
    at.sort_unstable();
    let literals = at
        .iter()
        .filter_map(|&at| {
            let (s, p, o) = stated[at];
            Some((statements.name(s).to_string(), statements.name(p).to_string(), statements.text(o)?.to_string()))
        })
        .collect();
    document.leave_out(&at);
    literals
}

/// The groups of a document's own shared nodes are numbered after this, apart from
/// those of the nodes a command shares ([`crate::model::Model::span_shared`]).
pub(crate) const GROUPS: u64 = 1_000_000;

/// What a document states of its blank nodes that defines a class expression.
struct Definitions<'a> {
    statements: &'a Triples,
    /// [`annotated_alone`].
    alone: Vec<(Term, Term, Term)>,
    /// The statements left out: the axiom each states is over other nodes than it names.
    again: HashSet<(Term, Term, Term)>,
    of: FxHashMap<Term, Vec<(Defines, Object)>>,
    /// For each blank node, the statements that have it as their object, by their
    /// subject and predicate, and whether each defines its subject with the node.
    uses: FxHashMap<Term, Vec<(Term, Term, bool)>>,
    /// For each blank node, the entities it is stated equivalent to or disjoint with, where
    /// no statement of the entity says the same: `_:e owl:disjointWith :A` is an axiom of
    /// `:A` as `:A owl:disjointWith _:e` is. Each with the predicate.
    stated_of: FxHashMap<Term, Vec<(Term, Term)>>,
}

/// The predicates that define a class expression, a data range or the inverse of a property.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Defines {
    OnProperty,
    SomeValuesFrom,
    AllValuesFrom,
    HasValue,
    HasSelf,
    Min,
    Max,
    Exactly,
    OnClass,
    IntersectionOf,
    UnionOf,
    ComplementOf,
    OneOf,
    InverseOf,
    First,
    Rest,
    /// What defines a data range alone, by its place in [`OF_DATA`].
    OfData(u8),
}

/// The place of `owl:withRestrictions` in [`OF_DATA`].
const WITH_RESTRICTIONS: u8 = 1;

/// The predicates that define a data range and nothing else.
const OF_DATA: [&str; 14] = [
    "http://www.w3.org/2002/07/owl#onDatatype",
    "http://www.w3.org/2002/07/owl#withRestrictions",
    "http://www.w3.org/2002/07/owl#datatypeComplementOf",
    "http://www.w3.org/2001/XMLSchema#length",
    "http://www.w3.org/2001/XMLSchema#minLength",
    "http://www.w3.org/2001/XMLSchema#maxLength",
    "http://www.w3.org/2001/XMLSchema#pattern",
    "http://www.w3.org/2001/XMLSchema#minInclusive",
    "http://www.w3.org/2001/XMLSchema#maxInclusive",
    "http://www.w3.org/2001/XMLSchema#minExclusive",
    "http://www.w3.org/2001/XMLSchema#maxExclusive",
    "http://www.w3.org/2001/XMLSchema#totalDigits",
    "http://www.w3.org/2001/XMLSchema#fractionDigits",
    "http://www.w3.org/1999/02/22-rdf-syntax-ns#langRange",
];

const DEFINES: [(&str, Defines); 20] = [
    ("http://www.w3.org/2002/07/owl#onProperty", Defines::OnProperty),
    ("http://www.w3.org/2002/07/owl#someValuesFrom", Defines::SomeValuesFrom),
    ("http://www.w3.org/2002/07/owl#allValuesFrom", Defines::AllValuesFrom),
    ("http://www.w3.org/2002/07/owl#hasValue", Defines::HasValue),
    ("http://www.w3.org/2002/07/owl#hasSelf", Defines::HasSelf),
    ("http://www.w3.org/2002/07/owl#minCardinality", Defines::Min),
    ("http://www.w3.org/2002/07/owl#minQualifiedCardinality", Defines::Min),
    ("http://www.w3.org/2002/07/owl#maxCardinality", Defines::Max),
    ("http://www.w3.org/2002/07/owl#maxQualifiedCardinality", Defines::Max),
    ("http://www.w3.org/2002/07/owl#cardinality", Defines::Exactly),
    ("http://www.w3.org/2002/07/owl#qualifiedCardinality", Defines::Exactly),
    ("http://www.w3.org/2002/07/owl#onClass", Defines::OnClass),
    ("http://www.w3.org/2002/07/owl#onDataRange", Defines::OnClass),
    ("http://www.w3.org/2002/07/owl#intersectionOf", Defines::IntersectionOf),
    ("http://www.w3.org/2002/07/owl#unionOf", Defines::UnionOf),
    ("http://www.w3.org/2002/07/owl#complementOf", Defines::ComplementOf),
    ("http://www.w3.org/2002/07/owl#oneOf", Defines::OneOf),
    ("http://www.w3.org/2002/07/owl#inverseOf", Defines::InverseOf),
    ("http://www.w3.org/1999/02/22-rdf-syntax-ns#first", Defines::First),
    ("http://www.w3.org/1999/02/22-rdf-syntax-ns#rest", Defines::Rest),
];

/// The predicates an annotated axiom repeats the axiom it annotates with.
const REPEATS: [&str; 2] =
    ["http://www.w3.org/2002/07/owl#annotatedSource", "http://www.w3.org/2002/07/owl#annotatedTarget"];

/// The predicates of the axioms that say the same with their two sides exchanged.
const EITHER_WAY: [&str; 2] =
    ["http://www.w3.org/2002/07/owl#equivalentClass", "http://www.w3.org/2002/07/owl#disjointWith"];

/// The predicates of the statements that state an axiom about class expressions, each with
/// the kind of axiom ([`holder`]).
struct StatesAnAxiom(Vec<(Term, &'static str)>);

impl StatesAnAxiom {
    fn of(statements: &Triples) -> StatesAnAxiom {
        const PREDICATES: [(&str, &str); 9] = [
            ("http://www.w3.org/2000/01/rdf-schema#subClassOf", "sub"),
            ("http://www.w3.org/2002/07/owl#equivalentClass", "same"),
            ("http://www.w3.org/2002/07/owl#disjointWith", "disjoint"),
            ("http://www.w3.org/2002/07/owl#members", "members"),
            ("http://www.w3.org/2002/07/owl#disjointUnionOf", "union"),
            ("http://www.w3.org/2002/07/owl#hasKey", "key"),
            ("http://www.w3.org/2000/01/rdf-schema#domain", "domain"),
            ("http://www.w3.org/2000/01/rdf-schema#range", "range"),
            ("http://www.w3.org/1999/02/22-rdf-syntax-ns#type", "type"),
        ];
        StatesAnAxiom(PREDICATES.iter().filter_map(|(p, kind)| Some((statements.term(p)?, *kind))).collect())
    }

    fn kind(&self, p: Term) -> Option<&'static str> {
        self.0.iter().find(|(stated, _)| *stated == p).map(|(_, kind)| *kind)
    }

    /// Whether a statement of an expression under `p` states a general axiom.
    fn general(&self, p: Term) -> bool {
        matches!(self.kind(p), Some("sub" | "same" | "disjoint" | "members" | "key"))
    }
}

/// The statements that axiom nodes annotate and that the document does not make, where one is
/// about a blank node that is no individual. Each states its axiom all the same.
fn annotated_alone(statements: &Triples) -> Vec<(Term, Term, Term)> {
    const PROPERTY: &str = "http://www.w3.org/2002/07/owl#annotatedProperty";
    let [source, target] = REPEATS.map(|name| statements.term(name));
    let (Some(source), Some(target), Some(property)) = (source, target, statements.term(PROPERTY)) else {
        return Vec::new();
    };
    // Each axiom node with its source, its property and its target.
    let mut nodes: FxHashMap<Term, [Option<Term>; 3]> = FxHashMap::default();
    for (node, p, o) in statements.stated().filter(|(_, p, _)| *p == source || *p == target) {
        if let Object::Node(of) = o {
            if statements.is_blank(of) && !statements.is_individual(of) {
                nodes.entry(node).or_default();
            }
        }
    }
    if nodes.is_empty() {
        return Vec::new();
    }
    for (node, p, o) in statements.stated() {
        let Some(at) = [source, property, target].iter().position(|part| *part == p) else { continue };
        if let (Some(parts), Object::Node(o)) = (nodes.get_mut(&node), o) {
            parts[at] = Some(o);
        }
    }
    let said = nodes.values().filter_map(|[s, p, o]| Some(((*s)?, (*p)?, (*o)?)));
    let mut said: FxHashSet<(Term, Term, Term)> = said.collect();
    for (s, p, o) in statements.stated() {
        if let Object::Node(o) = o {
            said.remove(&(s, p, o));
        }
    }
    let mut said: Vec<(Term, Term, Term)> = said.into_iter().collect();
    said.sort_unstable();
    said
}

/// The statements of a document, and those of `alone`, but those of `again`.
fn left<'a>(
    statements: &'a Triples,
    alone: &'a [(Term, Term, Term)],
    again: &'a HashSet<(Term, Term, Term)>,
) -> impl Iterator<Item = (Term, Term, Object)> + 'a {
    let alone = alone.iter().map(|(s, p, o)| (*s, *p, Object::Node(*o)));
    statements.stated().chain(alone).filter(|(s, p, o)| match o {
        Object::Node(o) => again.is_empty() || !again.contains(&(*s, *p, *o)),
        Object::Literal(..) => true,
    })
}

/// The statements that say an axiom again ([`Definitions::said_again`]).
#[derive(Default)]
struct SaidAgain {
    /// Those over other nodes than the axiom is over.
    again: HashSet<(Term, Term, Term)>,
    /// [`Sharing::bare_again`].
    bare: HashSet<(Term, Term, Term)>,
    /// [`Sharing::twice`].
    twice: bool,
}

impl<'a> Definitions<'a> {
    fn new(
        statements: &'a Triples,
        alone: Vec<(Term, Term, Term)>,
        again: HashSet<(Term, Term, Term)>,
    ) -> Definitions<'a> {
        let of_data = (0u8..).zip(OF_DATA).filter_map(|(at, name)| Some((statements.term(name)?, Defines::OfData(at))));
        let defines: Vec<(Term, Defines)> =
            DEFINES.iter().filter_map(|(name, d)| Some((statements.term(name)?, *d))).chain(of_data).collect();
        let repeats: Vec<Term> = REPEATS.iter().filter_map(|name| statements.term(name)).collect();
        let mut of: FxHashMap<Term, Vec<(Defines, Object)>> = FxHashMap::default();
        let mut uses: FxHashMap<Term, Vec<(Term, Term, bool)>> = FxHashMap::default();
        for (s, p, o) in left(statements, &alone, &again) {
            let defined = defines.iter().find(|(t, _)| *t == p).filter(|_| statements.is_blank(s));
            if let Some((_, d)) = defined {
                of.entry(s).or_default().push((*d, o));
            }
            if let Object::Node(node) = o {
                if statements.is_blank(node) && !statements.is_individual(node) && !repeats.contains(&p) {
                    let uses = uses.entry(node).or_default();
                    if !uses.iter().any(|(subject, predicate, _)| (*subject, *predicate) == (s, p)) {
                        uses.push((s, p, defined.is_some_and(|(_, d)| !matches!(d, Defines::OfData(_)))));
                    }
                }
            }
        }
        let either_way: Vec<Term> = EITHER_WAY.iter().filter_map(|name| statements.term(name)).collect();
        let mut stated_of: FxHashMap<Term, Vec<(Term, Term)>> = FxHashMap::default();
        let stated = left(statements, &alone, &again);
        for (s, p, o) in stated.filter(|(s, p, _)| either_way.contains(p) && statements.is_blank(*s)) {
            let Object::Node(entity) = o else { continue };
            let said = uses.get(&s).is_some_and(|uses| uses.iter().any(|(e, q, _)| (*e, *q) == (entity, p)));
            if !statements.is_blank(entity) && !said {
                stated_of.entry(s).or_default().push((entity, p));
            }
        }
        Definitions { statements, alone, again, of, uses, stated_of }
    }

    /// The statements that say an axiom again, over other nodes than those it is over, and
    /// those that say one with no annotation that is annotated ([`Sharing::bare_again`]).
    ///
    /// Of the axioms of `stated` that say the same, a bare one is no axiom where one is
    /// annotated, and of those with the same annotations the first read is the axiom. The
    /// ones that are left make one statement, over the nodes of the least by its
    /// annotations.
    fn said_again(&self, stated: &[OfExpressions]) -> SaidAgain {
        const CHAIN: &str = "http://www.w3.org/2002/07/owl#propertyChainAxiom";
        let mut said = SaidAgain::default();
        // What an axiom may say again is about the same name, by the same predicate.
        let mut beside: FxHashMap<(Option<Term>, Term), Vec<&OfExpressions>> = FxHashMap::default();
        for axiom in stated {
            let (s, p, o) = axiom.0;
            let name = [s, o].into_iter().find(|t| !self.statements.is_blank(*t));
            beside.entry((name, p)).or_default().push(axiom);
        }
        let kinds = StatesAnAxiom::of(self.statements);
        let mut shares: FxHashMap<Term, bool> = FxHashMap::default();
        for axioms in beside.into_values().filter(|axioms| axioms.len() > 1) {
            // Where a name has each node in one place, which is which makes no difference.
            let annotated = axioms.iter().filter(|(_, annotations)| !annotations.is_empty()).count();
            let some_annotated = 0 < annotated && annotated < axioms.len();
            let shared =
                |(s, _, o): &(Term, Term, Term), shares: &mut _| self.statements.is_blank(*s) || self.has_shared(*o, shares);
            if !some_annotated && !axioms.iter().any(|(statement, _)| shared(statement, &mut shares)) {
                continue;
            }
            let mut same: HashMap<String, Vec<&OfExpressions>> = HashMap::new();
            for axiom in axioms {
                let (s, p, o) = axiom.0;
                if let Some(says) = self.axiom(&kinds, s, p, Object::Node(o)).or_else(|| self.says(s, p, o)) {
                    same.entry(says).or_default().push(axiom);
                }
            }
            for axioms in same.into_values().filter(|axioms| axioms.len() > 1) {
                let annotated: Vec<&OfExpressions> =
                    axioms.iter().filter(|(_, annotations)| !annotations.is_empty()).copied().collect();
                let axioms_left = if annotated.is_empty() { &axioms } else { &annotated };
                let axiom = axioms_left.iter().min_by(|a, b| crate::io::genid::cmp_annotations(&a.1, &b.1));
                let Some(((s, _, o), _)) = axiom else { continue };
                let over = |t: &(Term, Term, Term)| [(t.0, t.2), (t.2, t.0)].contains(&(*s, *o));
                said.again.extend(axioms.iter().map(|(statement, _)| *statement).filter(|statement| !over(statement)));
                let kind = kinds.kind(axioms[0].0 .1);
                // A list that says which classes are disjoint is no statement of theirs, and an
                // axiom with a list is read from the statement of its subject, whichever node
                // the list of the annotated one is.
                if !annotated.is_empty() && kind != Some("members") {
                    said.twice |= annotated.len() < axioms.len();
                    let of_a_list =
                        matches!(kind, Some("union" | "key")) || self.statements.name(axioms[0].0 .1) == CHAIN;
                    let read = |a: &(Term, Term, Term), b: &(Term, Term, Term)| a == b || of_a_list && a.0 == b.0;
                    let bare = axioms.iter().map(|(statement, _)| *statement);
                    said.bare.extend(bare.filter(|bare| !annotated.iter().any(|(statement, _)| read(statement, bare))));
                }
            }
        }
        said
    }

    /// What the statement `s p o` says, whatever its nodes are defined by: two that say the
    /// same state one axiom.
    fn says(&self, s: Term, p: Term, o: Term) -> Option<String> {
        const EITHER_WAY: [&str; 5] = [
            "http://www.w3.org/2002/07/owl#equivalentClass",
            "http://www.w3.org/2002/07/owl#disjointWith",
            "http://www.w3.org/2002/07/owl#equivalentProperty",
            "http://www.w3.org/2002/07/owl#propertyDisjointWith",
            "http://www.w3.org/2002/07/owl#inverseOf",
        ];
        const SETS: [&str; 2] =
            ["http://www.w3.org/2002/07/owl#disjointUnionOf", "http://www.w3.org/2002/07/owl#hasKey"];
        let p = self.statements.name(p);
        let object = Object::Node(o);
        let object = if SETS.contains(&p) { self.whole_set(object, 0)? } else { self.whole(object, 0)? };
        let mut sides = [self.whole(Object::Node(s), 0)?, object];
        if EITHER_WAY.contains(&p) {
            sides.sort();
        }
        Some([p, sides[0].as_str(), sides[1].as_str()].join(SIDE))
    }

    /// What `o` is, by all that defines it: a node that nothing does is itself. The members
    /// of a list are in their order.
    fn whole(&self, o: Object, depth: usize) -> Option<String> {
        if depth > MAX_DEPTH {
            return None;
        }
        let node = match o {
            Object::Literal(l, _) => return Some(format!("\"{l}")),
            Object::Node(node) => node,
        };
        let Some(of) = self.of.get(&node) else { return Some(self.statements.name(node).to_string()) };
        let part = |(d, o): &(Defines, Object)| {
            let list = matches!(
                d,
                Defines::IntersectionOf | Defines::UnionOf | Defines::OneOf | Defines::OfData(WITH_RESTRICTIONS)
            );
            let object = if list { self.whole_set(*o, depth + 1)? } else { self.whole(*o, depth + 1)? };
            Some(format!("{d:?}{TOKEN}{object}"))
        };
        let mut parts = of.iter().map(part).collect::<Option<Vec<String>>>()?;
        parts.sort();
        parts.dedup();
        Some(format!("({})", parts.join(TOKEN)))
    }

    /// [`Self::whole`], of the members of the list `list`, which are a set.
    fn whole_set(&self, list: Object, depth: usize) -> Option<String> {
        let mut members = BTreeSet::new();
        let mut seen = HashSet::new();
        let mut cell = list;
        while let Some(node) = self.blank(cell) {
            if !seen.insert(node) {
                return None;
            }
            members.insert(self.whole(self.object(node, Defines::First)?, depth)?);
            cell = self.object(node, Defines::Rest)?;
        }
        Some(format!("{{{}}}", members.into_iter().collect::<Vec<_>>().join(TOKEN)))
    }

    /// Whether `node` is a blank node the document names from more than one place, or has
    /// one in what defines it. `shares` keeps what is known.
    fn has_shared(&self, node: Term, shares: &mut FxHashMap<Term, bool>) -> bool {
        if !self.statements.is_blank(node) {
            return false;
        }
        if let Some(known) = shares.get(&node) {
            return *known;
        }
        let times = self.uses.get(&node).map_or(0, Vec::len) + self.stated_of.get(&node).map_or(0, Vec::len);
        // What is defined by itself has nothing more to say.
        shares.insert(node, times > 1);
        let parts = self.of.get(&node).into_iter().flatten();
        let shared = times > 1 || parts.filter_map(|(_, o)| self.blank(*o)).any(|part| self.has_shared(part, shares));
        shares.insert(node, shared);
        shared
    }

    /// The statements of the document but those left out.
    fn stated(&self) -> impl Iterator<Item = (Term, Term, Object)> + '_ {
        left(self.statements, &self.alone, &self.again)
    }

    /// Leave the operands of an intersection or a union that are one expression the first of
    /// their nodes: the operands are a set, which holds that one. Asked of the nodes that are
    /// named from another place too.
    fn leave_each_member_once(&mut self) {
        let term = |name: &str| self.statements.term(&format!("http://www.w3.org/1999/02/22-rdf-syntax-ns#{name}"));
        let (Some(first), Some(rest)) = (term("first"), term("rest")) else { return };
        let mut gone: Vec<(Term, Term)> = Vec::new();
        let elsewhere = |node: &Term, uses: &Vec<_>| uses.len() > 1 || self.stated_of.contains_key(node);
        for (node, uses) in self.uses.iter().filter(|(node, uses)| elsewhere(node, uses)) {
            let mut known = None;
            for (cell, _, _) in uses.iter().filter(|(_, p, _)| *p == first) {
                let mut seen = HashSet::from([*cell]);
                let mut at = *cell;
                // Back from the cell to the first of its list.
                let mut before = |at: &Term| {
                    let mut uses = self.uses.get(at)?.iter();
                    uses.find(|(before, p, _)| *p == rest && seen.insert(*before)).map(|(before, ..)| *before)
                };
                while let Some(cell_before) = before(&at) {
                    at = cell_before;
                    let member = self.object(at, Defines::First).and_then(|member| self.blank(member));
                    let Some(member) = member else { continue };
                    let known = known.get_or_insert_with(|| self.node(*node, 0));
                    if known.is_some() && self.node(member, 0) == *known {
                        gone.push((*node, *cell));
                        break;
                    }
                }
            }
        }
        for (node, cell) in gone {
            if let Some(uses) = self.uses.get_mut(&node) {
                uses.retain(|(subject, p, _)| (*subject, *p) != (cell, first));
            }
        }
    }

    /// The expressions the axioms of entities hold in more than one place.
    fn held_twice(&self) -> Vec<Term> {
        let times = |node: &Term| self.uses.get(node).map_or(0, Vec::len) + self.stated_of.get(node).map_or(0, Vec::len);
        let nodes = self.uses.keys().chain(self.stated_of.keys().filter(|node| !self.uses.contains_key(node)));
        nodes.filter(|node| times(node) > 1 && self.expression(**node)).copied().collect()
    }

    /// Whether `node` is defined as an expression, and not as a cell of a list or a
    /// property.
    fn expression(&self, node: Term) -> bool {
        let of_no_expression = |d: &Defines| matches!(d, Defines::First | Defines::Rest | Defines::InverseOf);
        let of = self.of.get(&node).into_iter().flatten().map(|(d, _)| d);
        let mut of = of.filter(|d| !matches!(d, Defines::OfData(_)));
        of.next().is_some_and(|d| !of_no_expression(d) && !of.any(of_no_expression))
    }

    /// Add to `held` the entities whose axioms hold `node`; `inner` says whether that
    /// is inside another expression.
    fn held(&self, node: Term, inner: bool, seen: &mut HashSet<Term>, held: &mut Held<'a>) {
        if !seen.insert(node) {
            return;
        }
        for (subject, _, defines) in self.uses.get(&node).into_iter().flatten() {
            if *defines {
                self.held(*subject, true, seen, held);
            } else if !self.statements.is_blank(*subject) {
                let owners = if inner { &mut held.inside } else { &mut held.itself };
                owners.insert(self.statements.name(*subject));
            }
        }
        for (entity, _) in self.stated_of.get(&node).into_iter().flatten() {
            let owners = if inner { &mut held.inside } else { &mut held.itself };
            owners.insert(self.statements.name(*entity));
        }
    }

    /// The entities that hold several expressions of one key, one of `nodes` among them,
    /// each with the key. What such an entity holds is told by the axiom that holds it.
    fn several_of_one_key<'k>(
        &self,
        nodes: &'k [(Term, Held<'a>, Option<String>)],
    ) -> HashSet<(&'a str, &'k str)> {
        let mut keys: FxHashMap<&'a str, FxHashMap<&'k str, FxHashSet<Term>>> = FxHashMap::default();
        for (node, held, key) in nodes {
            let Some(key) = key else { continue };
            for owner in held.itself.union(&held.inside) {
                keys.entry(owner).or_default().entry(key).or_default().insert(*node);
            }
        }
        // The nodes each of those entities states something of, or that state something
        // of it.
        let either_way: Vec<Term> = EITHER_WAY.iter().filter_map(|name| self.statements.term(name)).collect();
        let mut reached: Vec<(&'a str, Term)> = Vec::new();
        for (s, p, o) in self.stated() {
            let Object::Node(o) = o else { continue };
            let (entity, node) = match (self.statements.is_blank(s), self.statements.is_blank(o)) {
                (false, true) => (s, o),
                (true, false) if either_way.contains(&p) => (o, s),
                _ => continue,
            };
            let entity = self.statements.name(entity);
            if keys.contains_key(entity) {
                reached.push((entity, node));
            }
        }
        let mut seen: HashSet<(&str, Term)> = HashSet::new();
        while let Some((entity, node)) = reached.pop() {
            if !seen.insert((entity, node)) {
                continue;
            }
            let parts = self.of.get(&node).into_iter().flatten();
            reached.extend(parts.filter_map(|(_, o)| Some((entity, self.blank(*o)?))));
            if !self.expression(node) {
                continue;
            }
            let of_entity = keys.get_mut(entity);
            if let (Some(of_entity), Some(key)) = (of_entity, self.node(node, 0).map(key)) {
                if let Some(nodes) = of_entity.get_mut(key.as_str()) {
                    nodes.insert(node);
                }
            }
        }
        let each = keys.into_iter().flat_map(|(owner, keys)| keys.into_iter().map(move |(key, nodes)| (owner, key, nodes)));
        each.filter(|(_, _, nodes)| nodes.len() > 1).map(|(owner, key, _)| (owner, key)).collect()
    }

    /// The axioms of entities that hold `node`, itself or inside another expression, each
    /// with its entity.
    fn axioms_of_entities(&self, node: Term) -> Vec<(&'a str, String)> {
        let stated = StatesAnAxiom::of(self.statements);
        let either_way: Vec<Term> = EITHER_WAY.iter().filter_map(|name| self.statements.term(name)).collect();
        let mut out = Vec::new();
        let mut seen: FxHashSet<Term> = FxHashSet::default();
        let mut up = vec![node];
        while let Some(node) = up.pop() {
            if !seen.insert(node) {
                continue;
            }
            for (subject, p, defines) in self.uses.get(&node).into_iter().flatten() {
                match defines {
                    true => up.push(*subject),
                    false if self.statements.is_blank(*subject) => {}
                    false => {
                        let axiom = self.axiom(&stated, *subject, *p, Object::Node(node));
                        out.extend(axiom.map(|axiom| (self.statements.name(*subject), axiom)));
                    }
                }
            }
            for (entity, p) in self.stated_of.get(&node).into_iter().flatten() {
                let axiom = self.axiom(&stated, node, *p, Object::Node(*entity));
                out.extend(axiom.map(|axiom| (self.statements.name(*entity), axiom)));
            }
        }
        out
    }

    /// The expressions of the general axioms that the document names from more than one
    /// place, each with the axioms that hold it ([`axiom`]).
    fn of_general_axioms(&self) -> Vec<(Term, BTreeSet<String>)> {
        let stated = StatesAnAxiom::of(self.statements);
        // The axioms each expression is the subject of, and the nodes a general axiom has,
        // its own or its other side's.
        let mut about: FxHashMap<Term, Vec<(Term, Object)>> = FxHashMap::default();
        let mut reached: Vec<Term> = Vec::new();
        for (s, p, o) in self.stated() {
            if self.statements.is_blank(s) && stated.general(p) {
                about.entry(s).or_default().push((p, o));
                reached.extend([Some(s), self.blank(o)].into_iter().flatten());
            }
        }
        let mut seen: FxHashSet<Term> = FxHashSet::default();
        while let Some(node) = reached.pop() {
            if seen.insert(node) {
                let parts = self.of.get(&node).into_iter().flatten();
                reached.extend(parts.filter_map(|(_, o)| self.blank(*o)));
            }
        }
        let times = |node: &Term| self.uses.get(node).map_or(0, Vec::len) + about.get(node).map_or(0, Vec::len);
        let mut shared: Vec<Term> =
            seen.into_iter().filter(|node| times(node) > 1 && self.expression(*node)).collect();
        shared.sort_by(|a, b| self.statements.name(*a).cmp(self.statements.name(*b)));
        let mut out = Vec::new();
        for node in shared {
            // Up from the node to each statement of an axiom that has it.
            let mut holders = BTreeSet::new();
            let mut seen: FxHashSet<Term> = FxHashSet::default();
            let mut up = vec![node];
            while let Some(node) = up.pop() {
                if !seen.insert(node) {
                    continue;
                }
                for (p, o) in about.get(&node).into_iter().flatten() {
                    holders.extend(self.axiom(&stated, node, *p, *o));
                }
                for (subject, p, defines) in self.uses.get(&node).into_iter().flatten() {
                    match defines {
                        true => up.push(*subject),
                        false => holders.extend(self.axiom(&stated, *subject, *p, Object::Node(node))),
                    }
                }
            }
            if !holders.is_empty() {
                out.push((node, holders));
            }
        }
        out
    }

    /// The axiom a statement states, as [`axiom`] has it.
    fn axiom(&self, stated: &StatesAnAxiom, s: Term, p: Term, o: Object) -> Option<String> {
        let subject = || self.term(Object::Node(s), 0);
        let kind = stated.kind(p)?;
        Some(match kind {
            "sub" | "domain" | "range" => holder(kind, vec![subject()?, self.term(o, 0)?], 2),
            "type" => holder(kind, vec![subject()?, self.term(o, 0)?], 2),
            "same" | "disjoint" => holder(kind, vec![subject()?, self.term(o, 0)?], 0),
            "members" => holder("disjoint", self.members(o, 0)?, 0),
            _ => holder(kind, [vec![subject()?], self.members(o, 0)?].concat(), 1),
        })
    }

    /// The one object of `node`'s statements under `p`.
    fn object(&self, node: Term, p: Defines) -> Option<Object> {
        let mut found = self.of.get(&node)?.iter().filter(|(q, _)| *q == p);
        match (found.next(), found.next()) {
            (Some((_, o)), None) => Some(*o),
            _ => None,
        }
    }

    /// The IRI `o` is, where it is one.
    fn iri(&self, o: Object) -> Option<String> {
        match o {
            Object::Node(t) if !self.statements.is_blank(t) => Some(self.statements.name(t).to_string()),
            _ => None,
        }
    }

    /// The blank node `o` is, where it is one.
    fn blank(&self, o: Object) -> Option<Term> {
        match o {
            Object::Node(t) if self.statements.is_blank(t) => Some(t),
            _ => None,
        }
    }

    fn term(&self, o: Object, depth: usize) -> Option<Vec<String>> {
        match self.blank(o) {
            Some(node) => self.node(node, depth),
            None => self.iri(o).map(|iri| vec![iri]),
        }
    }

    fn node(&self, node: Term, depth: usize) -> Option<Vec<String>> {
        if depth > MAX_DEPTH {
            return None;
        }
        if let Some(property) = self.object(node, Defines::OnProperty) {
            const FORMS: [(Defines, &str); 7] = [
                (Defines::SomeValuesFrom, "some"),
                (Defines::AllValuesFrom, "all"),
                (Defines::HasValue, "value"),
                (Defines::HasSelf, "self"),
                (Defines::Min, "min"),
                (Defines::Max, "max"),
                (Defines::Exactly, "exactly"),
            ];
            let (form, tag, of) =
                FORMS.iter().find_map(|(form, tag)| Some((*form, *tag, self.object(node, *form)?)))?;
            let mut out = vec![tag.to_string()];
            let filler = match form {
                Defines::HasSelf => None,
                Defines::HasValue => Some(vec![self.iri(of)?]),
                Defines::Min | Defines::Max | Defines::Exactly => {
                    out.push(self.statements.text(of)?.parse::<u32>().ok()?.to_string());
                    match self.object(node, Defines::OnClass) {
                        Some(class) => Some(self.term(class, depth + 1)?).filter(|of| *of != [THING] && *of != [LITERAL]),
                        None => None,
                    }
                }
                _ => Some(self.term(of, depth + 1)?),
            };
            match self.blank(property) {
                Some(inverse) => {
                    out.extend(["inverse".to_string(), self.iri(self.object(inverse, Defines::InverseOf)?)?]);
                }
                None => out.push(self.iri(property)?),
            }
            out.extend(filler.into_iter().flatten());
            return Some(out);
        }
        if let Some(c) = self.object(node, Defines::ComplementOf) {
            let mut out = vec!["not".to_string()];
            out.extend(self.term(c, depth + 1)?);
            return Some(out);
        }
        let (tag, list) = [(Defines::IntersectionOf, "and"), (Defines::UnionOf, "or"), (Defines::OneOf, "one")]
            .into_iter()
            .find_map(|(form, tag)| Some((tag, self.object(node, form)?)))?;
        Some(operand_set(tag, self.members(list, depth)?))
    }

    /// The members of the list whose first cell is `cell`.
    fn members(&self, cell: Object, depth: usize) -> Option<Vec<Vec<String>>> {
        let mut out = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let mut cell = cell;
        while let Some(b) = self.blank(cell) {
            if !seen.insert(b) {
                return None;
            }
            out.push(self.term(self.object(b, Defines::First)?, depth + 1)?);
            cell = self.object(b, Defines::Rest)?;
        }
        Some(out)
    }
}

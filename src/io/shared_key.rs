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

use horned_owl::model::{ClassExpression as CE, DataRange, Individual, ObjectPropertyExpression as OPE, RcStr};
use rustc_hash::{FxHashMap, FxHashSet};

use crate::io::rdfxml::order::Term;
use crate::io::rdfxml::{Object, Read, Triples};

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

/// The nodes a document names from more than one place, by the entities whose
/// axioms hold them.
#[derive(Default)]
pub(crate) struct Sharing {
    /// For each entity, the keys of the shared expressions its axioms hold, and `*`
    /// for one of a form that has none ([`crate::model::Model::owl_shared_owners`]).
    pub(crate) owners: HashMap<String, HashSet<String>>,
    /// `owner\u{1}key -> group` for each node the axioms of several entities hold, or
    /// that one holds inside another expression ([`crate::model::Model::cross_shared`]).
    /// Where an entity holds it so, the entry is [`inside`]'s.
    pub(crate) across: HashMap<String, u64>,
}

/// The sharing a document states.
///
/// A node is shared where two statements have it as their object, whatever the
/// syntax names it by. The one an annotated axiom repeats of the axiom it
/// annotates is not a place of its own.
pub(crate) fn sharing(statements: &Triples) -> Sharing {
    let definitions = Definitions::new(statements);
    let mut shared: Vec<Term> =
        definitions.uses.iter().filter(|(node, uses)| uses.len() > 1 && definitions.expression(**node)).map(|(&n, _)| n).collect();
    // Two nodes one entity shares with others can have one key, and the first
    // takes it.
    shared.sort_by(|a, b| statements.name(*a).cmp(statements.name(*b)));
    let mut out = Sharing::default();
    let mut group = GROUPS;
    for node in shared {
        let mut held = Held::default();
        definitions.held(node, false, &mut HashSet::new(), &mut held);
        let owners: BTreeSet<&str> = held.itself.union(&held.inside).copied().collect();
        let key = definitions.node(node, 0).map(key);
        for owner in &owners {
            out.owners.entry(owner.to_string()).or_default().insert(key.clone().unwrap_or_else(|| "*".to_string()));
        }
        if let Some(key) = key.filter(|_| owners.len() > 1 || !held.inside.is_empty()) {
            group += 1;
            for owner in held.itself {
                out.across.entry([owner, key.as_str()].join(SEP)).or_insert(group);
            }
            for owner in held.inside {
                out.across.entry(inside(owner, &key)).or_insert(group);
            }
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
const GROUPS: u64 = 1_000_000;

/// What a document states of its blank nodes that defines a class expression.
pub(crate) struct Definitions<'a> {
    statements: &'a Triples,
    of: FxHashMap<Term, Vec<(Defines, Object)>>,
    /// For each blank node, the statements that have it as their object, by their
    /// subject and predicate, and whether each defines its subject with the node.
    uses: FxHashMap<Term, Vec<(Term, Term, bool)>>,
}

/// The predicates that define a class expression.
#[derive(Clone, Copy, PartialEq, Eq)]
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
}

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

impl<'a> Definitions<'a> {
    pub(crate) fn new(statements: &'a Triples) -> Definitions<'a> {
        let defines: Vec<(Term, Defines)> =
            DEFINES.iter().filter_map(|(name, d)| Some((statements.term(name)?, *d))).collect();
        let repeats: Vec<Term> = REPEATS.iter().filter_map(|name| statements.term(name)).collect();
        let mut of: FxHashMap<Term, Vec<(Defines, Object)>> = FxHashMap::default();
        let mut uses: FxHashMap<Term, Vec<(Term, Term, bool)>> = FxHashMap::default();
        for (s, p, o) in statements.stated() {
            let defined = defines.iter().find(|(t, _)| *t == p).filter(|_| statements.is_blank(s));
            if let Some((_, d)) = defined {
                of.entry(s).or_default().push((*d, o));
            }
            if let Object::Node(node) = o {
                if statements.is_blank(node) && !statements.is_individual(node) && !repeats.contains(&p) {
                    let uses = uses.entry(node).or_default();
                    if !uses.iter().any(|(subject, predicate, _)| (*subject, *predicate) == (s, p)) {
                        uses.push((s, p, defined.is_some()));
                    }
                }
            }
        }
        Definitions { statements, of, uses }
    }

    /// Whether `node` is defined as an expression, and not as a cell of a list or a
    /// property.
    fn expression(&self, node: Term) -> bool {
        self.of
            .get(&node)
            .is_some_and(|of| !of.iter().any(|(d, _)| matches!(d, Defines::First | Defines::Rest | Defines::InverseOf)))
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

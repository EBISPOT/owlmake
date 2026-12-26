//! The key an anonymous class expression is recorded under where a source
//! document names it more than once.
//!
//! A document states that two axioms hold one expression by naming its blank
//! node, by `rdf:nodeID`, from both. The scans of `io` find those nodes, and the
//! numbering pass (`io::genid`) meets the expressions again as structures with
//! no node on them, so what joins the two is a key both sides derive: the scan
//! from the statements that define the node ([`Definitions::key`]), the pass
//! from the expression ([`of`]).
//!
//! A key is a list of tokens joined by `\u{1}`. `P some C`, with both named, is
//! the pair `P C`, the form a step that shares a node of its own making writes
//! it in. Any other keyed expression is written out in prefix form:
//!
//! ```text
//! expression  = IRI
//!             | "some" property expression | "all" property expression
//!             | "not" expression
//!             | "and" expression… ")"      | "or" expression… ")"
//! property    = IRI | "inverse" IRI
//! ```
//!
//! with the operands of an `and` or an `or`, which are a set, in the order of
//! their own tokens and each once. Every IRI is a token of its own, so what a key
//! names can be read off it. An expression of any other form has no key.

use horned_owl::model::{ClassExpression as CE, DataRange, ObjectPropertyExpression as OPE, RcStr};
use rustc_hash::FxHashMap;

use crate::io::rdfxml::order::Term;
use crate::io::rdfxml::{Object, Triples};

const SEP: &str = "\u{1}";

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
        _ => return None,
    })
}

/// What a document states of its blank nodes that defines a class expression.
pub(crate) struct Definitions<'a> {
    statements: &'a Triples,
    of: FxHashMap<Term, Vec<(Defines, Object)>>,
    /// The defined nodes `rdf:nodeID` can name, by name. An anonymous
    /// individual's node goes by the individual's name instead.
    named: FxHashMap<&'a str, Term>,
}

/// The predicates that define a class expression.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Defines {
    OnProperty,
    SomeValuesFrom,
    AllValuesFrom,
    IntersectionOf,
    UnionOf,
    ComplementOf,
    InverseOf,
    First,
    Rest,
}

const DEFINES: [(&str, Defines); 9] = [
    ("http://www.w3.org/2002/07/owl#onProperty", Defines::OnProperty),
    ("http://www.w3.org/2002/07/owl#someValuesFrom", Defines::SomeValuesFrom),
    ("http://www.w3.org/2002/07/owl#allValuesFrom", Defines::AllValuesFrom),
    ("http://www.w3.org/2002/07/owl#intersectionOf", Defines::IntersectionOf),
    ("http://www.w3.org/2002/07/owl#unionOf", Defines::UnionOf),
    ("http://www.w3.org/2002/07/owl#complementOf", Defines::ComplementOf),
    ("http://www.w3.org/2002/07/owl#inverseOf", Defines::InverseOf),
    ("http://www.w3.org/1999/02/22-rdf-syntax-ns#first", Defines::First),
    ("http://www.w3.org/1999/02/22-rdf-syntax-ns#rest", Defines::Rest),
];

impl<'a> Definitions<'a> {
    pub(crate) fn new(statements: &'a Triples) -> Definitions<'a> {
        let defines: Vec<(Term, Defines)> =
            DEFINES.iter().filter_map(|(name, d)| Some((statements.term(name)?, *d))).collect();
        let mut of: FxHashMap<Term, Vec<(Defines, Object)>> = FxHashMap::default();
        for (s, p, o) in statements.stated() {
            if let Some((_, d)) = defines.iter().find(|(t, _)| *t == p) {
                if statements.is_blank(s) {
                    of.entry(s).or_default().push((*d, o));
                }
            }
        }
        let named =
            of.keys().filter(|t| !statements.is_individual(**t)).map(|&t| (statements.name(t), t)).collect();
        Definitions { statements, of, named }
    }

    /// The key of the expression `rdf:nodeID="id"` names, where its form has one.
    pub(crate) fn key(&self, id: &str) -> Option<String> {
        let node = crate::io::rdfxml::parse::node_id(id);
        self.node(*self.named.get(node.as_str())?, 0).map(key)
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
            let (tag, filler) = self
                .object(node, Defines::SomeValuesFrom)
                .map(|f| ("some", f))
                .or_else(|| self.object(node, Defines::AllValuesFrom).map(|f| ("all", f)))?;
            let mut out = vec![tag.to_string()];
            match self.blank(property) {
                Some(inverse) => {
                    out.extend(["inverse".to_string(), self.iri(self.object(inverse, Defines::InverseOf)?)?]);
                }
                None => out.push(self.iri(property)?),
            }
            out.extend(self.term(filler, depth + 1)?);
            return Some(out);
        }
        if let Some(c) = self.object(node, Defines::ComplementOf) {
            let mut out = vec!["not".to_string()];
            out.extend(self.term(c, depth + 1)?);
            return Some(out);
        }
        let (tag, list) = self
            .object(node, Defines::IntersectionOf)
            .map(|l| ("and", l))
            .or_else(|| self.object(node, Defines::UnionOf).map(|l| ("or", l)))?;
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

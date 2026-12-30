//! The graph `om arq` answers a query from: the files it is given, and the order its tables
//! have their statements in.
//!
//! The graph is held in three tables, which open with the subject, the predicate and the
//! object. A pattern is answered from the one that opens with its bound nodes: by subject,
//! predicate and object, by predicate, object and subject, or by object, subject and
//! predicate. A level of a table is a trie over the hashes of its nodes, five bits at a time
//! from the lowest, so where a statement stands in one is told by its nodes alone
//! ([`table_place`]). The order of two blank nodes is the one their numbers here give them:
//! `arq` gives a blank node a new name each time it reads a file.

use anyhow::{anyhow, Result};
use oxigraph::model::{Quad, Term};
use oxigraph::store::Store;

use super::dataset::Numbers;
use super::{Bound, OrderObject, Queryable, StatementOrder, BLANK};
use crate::model::Str;
use crate::owlapi_hash::java_string_hash;

/// What tells a graph of tables from the others.
pub(super) struct Tables {
    /// How a language tag is spelled.
    pub(super) spell: fn(&str) -> String,
}

/// Where a node stands among the others of its level of a table.
pub(super) fn table_place(node: &Term) -> u32 {
    let mut hash = node_hash(node);
    hash = hash.wrapping_add(!(hash << 9));
    hash ^= ((hash as u32) >> 14) as i32;
    hash = hash.wrapping_add(hash << 4);
    let hash = hash as u32 ^ ((hash as u32) >> 10);
    (0..6).fold(hash >> 30, |place, level| place | (hash >> (5 * level) & 31) << (27 - 5 * level))
}

/// The hash of a node in a table.
pub(super) fn node_hash(node: &Term) -> i32 {
    let joined = |parts: &[&str]| {
        parts.iter().fold(1i32, |hash, part| hash.wrapping_mul(31).wrapping_add(java_string_hash(part)))
    };
    match node {
        Term::NamedNode(iri) => java_string_hash(iri.as_str()).wrapping_add(30),
        Term::BlankNode(label) => joined(&[label.as_str()]).wrapping_add(25),
        Term::Literal(l) => joined(&[l.value(), l.language().unwrap_or_default(), l.datatype().as_str()]),
        #[allow(unreachable_patterns)]
        _ => 0,
    }
}

/// The places of the nodes of a statement that tell where it stands among those a pattern
/// finds that is looked up by the node `by`.
pub(super) fn statement_place(by: Option<Bound>, [s, p, o]: [u32; 3]) -> impl Iterator<Item = u32> {
    let place = match by {
        Some(Bound::Subject) => [Some(p), Some(o), None],
        Some(Bound::Predicate) => [Some(o), Some(s), None],
        Some(Bound::Object) => [Some(s), Some(p), None],
        None => [Some(s), Some(p), Some(o)],
    };
    place.into_iter().flatten()
}

impl Queryable {
    /// The graph of `store` for the query `sparql`, which the prefixes `prefixes` were read
    /// with. A language tag is spelled as `spell` spells it.
    pub(crate) fn of_tables(
        store: Store,
        sparql: &str,
        prefixes: Vec<(String, String)>,
        spell: fn(&str) -> String,
    ) -> Result<Queryable> {
        let mut order = StatementOrder::default();
        let (iris, follows) = super::named_in(sparql, spell);
        for iri in iris {
            order.intern(&Str::from(iri.as_str()));
        }
        if follows {
            let mut numbers = Numbers::default();
            for quad in store.quads_for_pattern(None, None, None, Some(oxigraph::model::GraphNameRef::DefaultGraph)) {
                let Quad { subject, predicate, object, .. } = quad.map_err(|e| anyhow!("reading the graph: {e}"))?;
                let mut node = |term: Term| -> OrderObject {
                    let id = match &term {
                        Term::NamedNode(iri) => OrderObject::Node(order.intern(&Str::from(iri.as_str()))),
                        Term::BlankNode(b) => {
                            let number = b.as_str().strip_prefix("genid").and_then(|n| n.parse::<u32>().ok());
                            OrderObject::Node(BLANK | number.unwrap_or_default())
                        }
                        Term::Literal(l) => OrderObject::literal(l),
                        #[allow(unreachable_patterns)]
                        _ => OrderObject::Node(BLANK),
                    };
                    numbers.give(id, Some(u64::from(table_place(&term))));
                    order.hashes.insert(id, node_hash(&term));
                    id
                };
                let ids = [node(subject.into()), node(predicate.into()), node(object)];
                if let [OrderObject::Node(s), OrderObject::Node(p), o] = ids {
                    order.statements.push((s, p, o));
                }
            }
            order.numbers = Some(numbers);
        }
        Ok(Queryable {
            store: crate::Behind::new(store),
            order,
            name: String::new(),
            union_of: Vec::new(),
            by_name: Default::default(),
            prefixes,
            tables: Some(Tables { spell }),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxigraph::model::{Literal, NamedNode};

    /// The hashes are those Jena 6.2.0 gives these nodes, and the places put them in the
    /// order its tables have them in.
    #[test]
    fn a_node_stands_where_its_hash_puts_it() {
        const XSD: &str = "http://www.w3.org/2001/XMLSchema#";
        let iri = |name: &str| Term::from(NamedNode::new_unchecked(format!("http://ex/{name}")));
        let typed = |text: &str, of: &str| {
            Term::from(Literal::new_typed_literal(text, NamedNode::new_unchecked(format!("{XSD}{of}"))))
        };
        assert_eq!(node_hash(&iri("a")), 517_538_613);
        assert_eq!(node_hash(&Literal::from("abc").into()), -395_041_959);
        let tagged = Literal::new_language_tagged_literal_unchecked("abc", "en");
        assert_eq!(node_hash(&tagged.into()), -1_635_153_545);
        assert_eq!(node_hash(&typed("1", "integer")), 1_607_083_879);
        assert_eq!(node_hash(&typed("1", "decimal")), 1_191_295_354);
        let mut subjects = ["a", "b", "c", "d", "e", "f", "g"];
        subjects.sort_by_key(|name| table_place(&iri(name)));
        assert_eq!(subjects, ["e", "f", "d", "a", "b", "g", "c"]);
        let mut values =
            [typed("1", "integer"), typed("2.5", "decimal"), typed("1e3", "double"), typed("true", "boolean")];
        values.sort_by_key(table_place);
        assert_eq!(values.map(|v| v.to_string().split('"').nth(1).unwrap().to_string()), ["2.5", "1e3", "1", "true"]);
    }
}

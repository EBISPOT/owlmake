//! SPARQL querying over an ontology, backed by the pure-Rust oxigraph engine.
//!
//! The ontology's RDF graph ([`crate::io::statements`]) is loaded into an
//! in-memory store, then queries are evaluated against it. This powers `query`,
//! `verify` and `report`.

use std::borrow::Cow;
use std::sync::Arc;

use anyhow::{anyhow, bail, Result};
use oxigraph::model::{GraphName, Term, Variable};
use oxigraph::sparql::{PreparedSparqlQuery, QueryResults, SparqlEvaluator};
use oxigraph::store::Store;
use spareval::{Dialect, Faults, Rules};
use spargebra::algebra::{Expression, GraphPattern};
use spargebra::{GraphUpdateOperation, Query, SparqlParser};

use crate::emulation::Behaviour;
use crate::model::{Model, Str};

mod groups;
mod order;
mod patterns;
mod scope;
mod dataset;
mod solutions;
mod sorted;
mod tables;
pub(crate) use groups::groups;
pub(crate) use order::{rows as rows_in_order, solutions as solutions_in_order};
use order::by_value;
pub(crate) use solutions::Solutions;
use solutions::UNBOUND;

/// The Jena node hash of a literal: `label.hashCode() * 31`, where the label
/// hashes its PARSED value, not its lexical form.
///
/// A language tag, `xsd:string` and `xsd:anyURI` all keep the lexical string; a
/// boolean is `Boolean.hashCode`; the integer family is an `Integer` where one
/// holds it, a `Long` up to eighteen characters, and a `BigInteger` past them;
/// `xsd:decimal` strips trailing fractional zeros and becomes an integer when
/// nothing is left after the point; `xsd:float` and `xsd:double` hash the bits of
/// the number, and `xsd:date` and `xsd:dateTime` their fields
/// ([`date_time_hash`]). `None` for anything else — a value whose hash cannot be
/// reproduced leaves the cell alone.
pub(crate) fn literal_value_hash(value: &str, datatype: &str, has_lang: bool) -> Option<i32> {
    use crate::sparql::jena_order as jo;
    const XSD: &str = "http://www.w3.org/2001/XMLSchema#";
    if has_lang {
        return Some(jo::node_hash(value));
    }
    let Some(local) = datatype.strip_prefix(XSD) else {
        // A literal of a datatype with no values of its own is told by how it is
        // written and by the datatype.
        use crate::owlapi_hash::java_string_hash;
        return Some((java_string_hash(value) ^ java_string_hash(datatype)).wrapping_mul(31));
    };
    let signed = |text: &str| text.starts_with('-');
    let unsigned = |text: &str| text.strip_prefix(['-', '+']).unwrap_or(text).to_string();
    let int_hash = |digits: &str, negative: bool| -> Option<i32> {
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let digits = digits.trim_start_matches('0');
        if digits.len() + usize::from(negative) >= 19 {
            return big_integer_hash(digits, negative);
        }
        let v: i64 = if digits.is_empty() { 0 } else { digits.parse().ok()? };
        let v = if negative { -v } else { v };
        // `suitableInteger`: an `Integer` when it fits strictly inside the int
        // range.
        Some(if v > i64::from(i32::MIN) && v < i64::from(i32::MAX) { v as i32 } else { (v ^ (v as u64 >> 32) as i64) as i32 })
    };
    let h = match local {
        "string" | "anyURI" | "normalizedString" | "token" | "language" | "Name" | "NCName" => {
            return Some(jo::node_hash(value))
        }
        "boolean" => match value {
            "true" | "1" => 1231i32,
            "false" | "0" => 1237i32,
            _ => return None,
        },
        "integer" | "int" | "long" | "short" | "byte" | "nonNegativeInteger"
        | "nonPositiveInteger" | "negativeInteger" | "positiveInteger" | "unsignedInt"
        | "unsignedLong" | "unsignedShort" | "unsignedByte" => {
            int_hash(&unsigned(value.trim()), signed(value.trim()))?
        }
        "decimal" => {
            let (negative, body) = (signed(value.trim()), unsigned(value.trim()));
            let (int_part, frac_part) = body.split_once('.').unwrap_or((&body, ""));
            let frac = frac_part.trim_end_matches('0');
            if frac.is_empty() {
                int_hash(int_part, negative)?
            } else {
                // `BigDecimal.hashCode` is `31 * unscaledValue.hashCode() + scale`.
                let unscaled = big_integer_hash(&format!("{int_part}{frac}"), negative)?;
                unscaled.wrapping_mul(31).wrapping_add(frac.len() as i32)
            }
        }
        "float" => value.trim().parse::<f32>().ok()?.to_bits() as i32,
        "double" => {
            let bits = value.trim().parse::<f64>().ok()?.to_bits();
            (bits ^ (bits >> 32)) as i32
        }
        "date" | "dateTime" => date_time_hash(value.trim())?,
        _ => return None,
    };
    Some(h.wrapping_mul(31))
}

/// The hash of an integer of any size: over the 32-bit words of its magnitude,
/// highest first, and signed.
fn big_integer_hash(digits: &str, negative: bool) -> Option<i32> {
    let mut words: Vec<u32> = Vec::new();
    for digit in digits.chars() {
        let mut carry = u64::from(digit.to_digit(10)?);
        for word in &mut words {
            carry += u64::from(*word) * 10;
            *word = carry as u32;
            carry >>= 32;
        }
        if carry > 0 {
            words.push(carry as u32);
        }
    }
    let h = words.iter().rev().fold(0i32, |h, w| h.wrapping_mul(31).wrapping_add(*w as i32));
    Some(if negative { h.wrapping_neg() } else { h })
}

/// The hash of an `xsd:date` or an `xsd:dateTime`: over its fields — year, month,
/// day, hour, minute, second, the digits of the fraction, the zone marker and how
/// many digits those are. A zone's offset is carried into the fields, so a zoned
/// time is the time it is in UTC. `None` for a date with a zone and for a text of
/// another shape.
fn date_time_hash(value: &str) -> Option<i32> {
    let (date, time) = value.split_once('T').unwrap_or((value, "00:00:00"));
    let digits = |s: &str| {
        let is_number = (1..10).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit());
        is_number.then(|| s.parse::<i64>().ok())?
    };
    let [year, month, day] = date.split('-').map(digits).collect::<Option<Vec<_>>>()?.try_into().ok()?;
    let (clock, offset) = match time.find(['Z', '+', '-']) {
        None => (time, None),
        Some(at) if &time[at..] == "Z" => (&time[..at], Some(0)),
        Some(at) => {
            let (hours, minutes) = time[at + 1..].split_once(':')?;
            let offset = digits(hours)? * 60 + digits(minutes)?;
            (&time[..at], Some(if time[at..].starts_with('-') { -offset } else { offset }))
        }
    };
    let (clock, fraction) = clock.split_once('.').unwrap_or((clock, ""));
    let [hour, minute, second] = clock.split(':').map(digits).collect::<Option<Vec<_>>>()?.try_into().ok()?;
    let fraction = fraction.trim_end_matches('0');
    let minutes = hour * 60 + minute - offset.unwrap_or(0);
    let (year, month, day) =
        crate::io::obo::civil_from_days(crate::io::obo::days_from_civil(year, month, day) + minutes.div_euclid(24 * 60));
    let minutes = minutes.rem_euclid(24 * 60);
    let fields = [
        year,
        month,
        day,
        minutes / 60,
        minutes % 60,
        second,
        if fraction.is_empty() { 0 } else { digits(fraction)? },
        if offset.is_some() { i64::from(b'Z') } else { 0 },
        fraction.len() as i64,
    ];
    let over_fields = fields.iter().fold(1i32, |h, f| h.wrapping_mul(31).wrapping_add(*f as i32));
    Some(31i32.wrapping_add(over_fields))
}

/// An in-memory RDF store loaded from an ontology.
pub struct Queryable {
    /// The query's default graph: the ontology, or the union of several.
    store: crate::Behind<Store>,
    /// The graph's statements in the order they went in, which decides the order
    /// it answers a pattern in.
    order: StatementOrder,
    /// The name of the ontology's graph.
    name: String,
    /// The graphs the default graph is the union of, in the order the union reads
    /// them ([`Queryable::from_documents`]). Empty where it is the ontology alone.
    union_of: Vec<NamedGraph>,
    /// The default graph and each graph by its name, for a query that names graphs.
    /// Of several graphs, `store` holds this.
    by_name: std::cell::OnceCell<crate::Behind<Store>>,
    /// The prefixes a dataset on disk keeps of its document, and those of the files `om arq`
    /// reads, which a graph made of it has.
    prefixes: Vec<(String, String)>,
    /// The tables `om arq` answers from ([`tables`]).
    tables: Option<tables::Tables>,
}

/// A graph a query can name.
struct NamedGraph {
    name: String,
    order: StatementOrder,
}

/// The statements of a graph in the order they went in, their nodes interned.
///
/// The graph answers a pattern from the statements that share its bound node: all
/// of one subject, one predicate or one object sit in a bunch, and the bunch is
/// read back in an order that follows the order the statements went in
/// ([`jena_order::bunch_order`]). The store answers by value and does not hold
/// that order, so it is recorded here at load.
#[derive(Default)]
struct StatementOrder {
    names: Vec<Str>,
    ids: rustc_hash::FxHashMap<Str, u32>,
    statements: Vec<(u32, u32, OrderObject)>,
    /// The numbers of the nodes, where the graph is a dataset on disk or one of tables: it
    /// reads its statements in the order of those.
    numbers: Option<dataset::Numbers>,
    /// The hashes of the nodes, where the graph is one of tables.
    hashes: rustc_hash::FxHashMap<OrderObject, i32>,
    /// The statements' positions, grouped by subject, by predicate and by object
    /// and in order within each group; each made when it is first asked for.
    by: [std::cell::OnceCell<Vec<u32>>; 3],
}

/// The id of blank node N is this bit and N.
const BLANK: u32 = 1 << 31;

/// The object of a statement: a node, or a literal with its value hash where the
/// datatype models one and a digest of how it is written, which tells `01` from
/// `1`. A number is found by its value, so the two share a bunch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum OrderObject {
    Node(u32),
    Literal(Option<i32>, u32),
    Number(i32, u32),
}

impl OrderObject {
    /// The graph has every language tag as the ontology spells it, and finds a text by
    /// its tag whatever its case.
    fn literal(l: &oxigraph::model::Literal) -> OrderObject {
        use std::hash::{Hash, Hasher};
        let mut written = rustc_hash::FxHasher::default();
        let language = l.language().unwrap_or_default().to_ascii_lowercase();
        (l.value(), language.as_str(), l.datatype().as_str()).hash(&mut written);
        let value = literal_value_hash(l.value(), l.datatype().as_str(), l.language().is_some());
        match value {
            Some(value) if is_number(l.datatype().as_str()) => OrderObject::Number(value, written.finish() as u32),
            _ => OrderObject::Literal(value, written.finish() as u32),
        }
    }

    /// One and the same for every literal of a number's value.
    fn by_value(self) -> OrderObject {
        match self {
            OrderObject::Number(value, _) => OrderObject::Number(value, 0),
            other => other,
        }
    }
}

/// Whether the values of a datatype are numbers.
fn is_number(datatype: &str) -> bool {
    let kind = datatype.strip_prefix("http://www.w3.org/2001/XMLSchema#").unwrap_or_default();
    let integer = kind.strip_prefix("unsigned").unwrap_or(kind).to_ascii_lowercase();
    kind.ends_with("Integer")
        || matches!(kind, "decimal" | "double" | "float")
        || matches!(integer.as_str(), "integer" | "long" | "int" | "short" | "byte")
}

/// Which node of a statement a bunch shares.
#[derive(Clone, Copy, Debug)]
enum Bound {
    Subject,
    Predicate,
    Object,
}

impl StatementOrder {
    fn intern(&mut self, s: &Str) -> u32 {
        if let Some(id) = self.ids.get(s) {
            return *id;
        }
        let id = self.names.len() as u32;
        self.names.push(s.clone());
        self.ids.insert(s.clone(), id);
        id
    }

    /// The id of a node by its name, `_:genidN` for a blank node.
    fn id(&self, name: &str) -> Option<u32> {
        match name.strip_prefix("_:genid") {
            Some(n) => n.parse::<u32>().ok().map(|n| BLANK | n),
            None => self.ids.get(name).copied(),
        }
    }

    fn name(&self, id: u32) -> String {
        if id & BLANK != 0 {
            format!("_:genid{}", id & !BLANK)
        } else {
            self.names[id as usize].to_string()
        }
    }

    /// The hash of a node. A blank node has none: its label in the graph is
    /// minted for each run.
    fn hash(&self, id: u32) -> Option<i32> {
        (id & BLANK == 0).then(|| jena_order::node_hash(&self.names[id as usize]))
    }

    fn object_hash(&self, object: OrderObject) -> Option<i32> {
        if let Some(hash) = self.hashes.get(&object) {
            return Some(*hash);
        }
        match object {
            OrderObject::Node(id) => self.hash(id),
            OrderObject::Literal(value, _) => value,
            OrderObject::Number(value, _) => Some(value),
        }
    }

    /// The statements that share a node, in the order the graph reads them back:
    /// a bunch of fewer than ten the last one in first, a larger one by the slots
    /// of its hash table. A statement with a node of no reproducible hash has its
    /// place in the first kind and no known slot in the second, which leaves it
    /// out.
    fn bunch(&self, bound: Bound, node: OrderObject) -> Vec<(u32, u32, OrderObject)> {
        let number = |object: OrderObject| match object {
            OrderObject::Node(id) => id as u64,
            OrderObject::Literal(_, written) => 1 << 32 | written as u64,
            OrderObject::Number(value, _) => 2 << 32 | u64::from(value as u32),
        };
        let key = |at: u32| {
            let (s, p, o) = self.statements[at as usize];
            match bound {
                Bound::Subject => s as u64,
                Bound::Predicate => p as u64,
                Bound::Object => number(o),
            }
        };
        let index = self.by[bound as usize].get_or_init(|| {
            let mut index: Vec<u32> = (0..self.statements.len() as u32).collect();
            index.sort_by_key(|&at| key(at));
            index
        });
        let shared = number(node);
        let from = index.partition_point(|&at| key(at) < shared);
        // A statement made again is not a second one.
        let mut seen: rustc_hash::FxHashSet<(u32, u32, OrderObject)> = Default::default();
        let mut bunch: Vec<(u32, u32, OrderObject)> = index[from..]
            .iter()
            .take_while(|&&at| key(at) == shared)
            .map(|&at| self.statements[at as usize])
            .filter(|statement| seen.insert(*statement))
            .collect();
        if let Some(numbers) = &self.numbers {
            // It finds a literal by itself alone.
            if let Bound::Object = bound {
                bunch.retain(|(_, _, o)| *o == node);
            }
            return numbers.sorted(bunch, bound);
        }
        let hashes: Vec<Option<i32>> = bunch
            .iter()
            .map(|(s, p, o)| Some(jena_order::triple_hash(self.hash(*s)?, self.hash(*p)?, self.object_hash(*o)?)))
            .collect();
        jena_order::bunch_order(&hashes).into_iter().map(|at| bunch[at]).collect()
    }

    /// Every statement, in the order the graph reads itself back: subject by
    /// subject, by the slots of the table that finds a subject's bunch.
    fn every(&self) -> Vec<(u32, u32, OrderObject)> {
        let mut seen: rustc_hash::FxHashSet<u32> = Default::default();
        let subjects: Vec<u32> = self.statements.iter().map(|(s, _, _)| *s).filter(|s| seen.insert(*s)).collect();
        if let Some(numbers) = &self.numbers {
            let mut subjects: Vec<OrderObject> = subjects.into_iter().map(OrderObject::Node).collect();
            subjects.sort_by_key(|s| numbers.of(*s));
            return subjects.into_iter().flat_map(|s| self.bunch(Bound::Subject, s)).collect();
        }
        let hashes: Vec<Option<i32>> = subjects.iter().map(|s| self.hash(*s)).collect();
        jena_order::bunch_map_order(&hashes)
            .into_iter()
            .flat_map(|at| self.bunch(Bound::Subject, OrderObject::Node(subjects[at])))
            .collect()
    }
}

/// A model's graph in a store, for updates to change, and the order its statements
/// went in.
pub(crate) struct Updated {
    graph: Queryable,
}

impl Updated {
    pub(crate) fn of(model: &mut Model) -> Result<Updated> {
        let store = new_store()?;
        let order = load_graph(&store, model, |_| true, 0, None)?;
        Ok(Updated { graph: Queryable::of(store, order, graph_name(model, 0)) })
    }

    /// Apply the update `sparql`, parsed as [`PreparedQuery`] parses a query.
    pub(crate) fn apply(&self, sparql: &str) -> Result<()> {
        let store = &*self.graph.store;
        let mut update = parser()
            .parse_update(&coerce_having_aliases(sparql))
            .map_err(|e| anyhow!("SPARQL parse error: {e}"))?;
        for operation in &mut update.operations {
            if let GraphUpdateOperation::DeleteInsert { pattern, .. } = operation {
                **pattern = by_value::pattern(&self.graph, sparql, std::mem::take(pattern));
            }
        }
        patterns::route_update(&mut update).map_err(|why| anyhow!("{why}"))?;
        let text = update.to_string();
        let makes_nodes = text.contains("_:") || text.to_ascii_uppercase().contains("BNODE");
        let patterns = Arc::new(patterns::Patterns::default());
        let evaluator = SparqlEvaluator::new().with_rules(rules(Dialect::Query));
        let applied = patterns.register(evaluator).for_update(update).on_store(store).execute();
        patterns.finish()?;
        applied.map_err(|e| anyhow!("{e}"))?;
        if makes_nodes {
            number_made_nodes(store)?;
        }
        Ok(())
    }

    /// The graph as Turtle, as it is written after the updates: the statements
    /// there were go on in the order they went in, ahead of the ones the updates
    /// added.
    pub(crate) fn turtle(self) -> Result<Vec<u8>> {
        use crate::io::jena_ttl::{write_pretty, Dialect, JNode, JenaGraph};
        use oxigraph::model::{GraphNameRef, NamedOrBlankNode};
        let Queryable { store, order, .. } = self.graph;
        let mut at: rustc_hash::FxHashMap<(u32, u32, OrderObject), u32> = Default::default();
        at.reserve(order.statements.len());
        for (i, statement) in order.statements.iter().enumerate() {
            at.entry(*statement).or_insert(i as u32);
        }
        let mut quads = Vec::with_capacity(order.statements.len());
        for quad in store.quads_for_pattern(None, None, None, Some(GraphNameRef::DefaultGraph)) {
            let quad = quad.map_err(|e| anyhow!("reading updated store: {e}"))?;
            let subject = match &quad.subject {
                NamedOrBlankNode::NamedNode(n) => order.id(n.as_str()),
                NamedOrBlankNode::BlankNode(b) => order.id(&format!("_:{}", b.as_str())),
            };
            let object = match &quad.object {
                Term::NamedNode(n) => order.id(n.as_str()).map(OrderObject::Node),
                Term::BlankNode(b) => order.id(&format!("_:{}", b.as_str())).map(OrderObject::Node),
                Term::Literal(l) => Some(OrderObject::literal(l)),
                #[allow(unreachable_patterns)]
                _ => None,
            };
            let place = match (subject, order.id(quad.predicate.as_str()), object) {
                (Some(s), Some(p), Some(o)) => at.get(&(s, p, o)).copied(),
                _ => None,
            };
            // The store gives the ones added last first.
            let added = u32::MAX - quads.len() as u32;
            quads.push((place.unwrap_or(added), quad));
        }
        drop((store, order, at));
        quads.sort_by_key(|(place, _)| *place);
        let mut graph = JenaGraph::default();
        for (_, quad) in quads {
            let subject = match quad.subject {
                NamedOrBlankNode::NamedNode(n) => JNode::Iri(n.into_string().into()),
                NamedOrBlankNode::BlankNode(b) => JNode::Bnode(b.into_string().into()),
            };
            let Some(object) = jena_node(&quad.object) else { continue };
            let predicate = JNode::Iri(quad.predicate.as_str().into());
            let [subject, predicate, object] = [subject, predicate, object].map(|node| graph.number(node));
            // A store holds each statement once.
            graph.add_new(subject, predicate, object);
        }
        Ok(write_pretty(&graph, &[], Dialect::Query))
    }
}

/// A term as a graph holds it. A blank node among solutions in the graph's own
/// order is an IRI whose name starts `_:`.
pub(crate) fn jena_node(term: &Term) -> Option<crate::io::jena_ttl::JNode> {
    use crate::io::jena_ttl::{JLiteral, JNode};
    const XSD_STRING: &str = "http://www.w3.org/2001/XMLSchema#string";
    Some(match term {
        Term::NamedNode(n) => match n.as_str().strip_prefix("_:") {
            Some(label) => JNode::Bnode(label.into()),
            None => JNode::Iri(n.as_str().into()),
        },
        Term::BlankNode(b) => JNode::Bnode(b.as_str().into()),
        Term::Literal(l) => JNode::Lit(Box::new(JLiteral {
            lex: l.value().to_string(),
            lang: l.language().map(|s| s.to_string()),
            dt: (l.language().is_none() && l.datatype().as_str() != XSD_STRING)
                .then(|| l.datatype().as_str().to_string()),
        })),
        #[allow(unreachable_patterns)]
        _ => return None,
    })
}

/// The store a graph goes into. A pattern that asks for `1` is answered with `1` alone, and
/// one that asks for a text finds it under its language tag in any letters.
fn new_store() -> Result<Store> {
    let store = match Behaviour::QueriesFindNumbersByValue.is_reproduced() {
        true => Store::matching_values(),
        false => Store::matching_language_tags(),
    };
    store.map_err(|e| anyhow!("store init: {e}"))
}

/// The statements of a model's graph and their order.
///
/// A blank node is named for its number in the graph, `genid` and the number
/// counted on from `blanks`. `ORDER BY` puts two blank nodes in the order of their
/// names, compared as text, so `genid10` comes before `genid2`.
///
/// The type of an entity `declared` denies is left out.
///
/// The statements go into `store`, in the default graph and, where the graph has a
/// `name`, in the graph of that name too. The model is lent for it
/// ([`crate::io::statements`]), and the store is filled while the graph is still
/// being made.
fn load_graph(
    store: &Store,
    model: &mut Model,
    declared: impl Fn(&str) -> bool,
    blanks: u64,
    name: Option<&str>,
) -> Result<StatementOrder> {
    use crate::io::rdf_graph::{Node, Statement};
    use horned_owl::model::Literal as L;
    use oxigraph::model::{vocab::rdf, BlankNodeRef, Literal, NamedNode, NamedNodeRef};
    use oxigraph::store::{StorageError, StoredTerm};
    const ENTITY_TYPES: [&str; 6] = [
        "http://www.w3.org/2002/07/owl#Class",
        "http://www.w3.org/2002/07/owl#ObjectProperty",
        "http://www.w3.org/2002/07/owl#DatatypeProperty",
        "http://www.w3.org/2002/07/owl#AnnotationProperty",
        "http://www.w3.org/2002/07/owl#NamedIndividual",
        "http://www.w3.org/2000/01/rdf-schema#Datatype",
    ];
    /// What the store is handed as the graph is made. A node goes by its id in the
    /// order of the statements, so an ontology's few names are each made, hashed
    /// and looked up once, and not for each of the many statements they are in.
    enum Handed {
        /// The next name: its id is how many came before it.
        Name(Box<str>),
        Statement(u32, u32, Object),
    }
    enum Object {
        Node(u32),
        Literal(Literal),
    }
    let mut order = StatementOrder::default();
    let mut hand_on = |(s, p, o): Statement, to: &mut dyn FnMut(Handed)| {
        if let (Node::Iri(s), Node::Iri(o)) = (&s, &o) {
            if *p == *rdf::TYPE.as_str() && ENTITY_TYPES.contains(&o.as_ref()) && !declared(s) {
                return;
            }
        }
        let mut name = |iri: &Str| {
            let known = order.names.len();
            let id = order.intern(iri);
            if id as usize == known {
                to(Handed::Name(iri.as_ref().into()));
            }
            id
        };
        let blank = |n: u64| BLANK | (n + blanks) as u32;
        let predicate = name(&p);
        let subject = match &s {
            Node::Iri(iri) => name(iri),
            Node::Blank(n) => blank(*n),
            Node::Literal(_) => unreachable!("a literal is the subject of no statement"),
        };
        let (object_id, object) = match &o {
            Node::Iri(iri) => {
                let id = name(iri);
                (OrderObject::Node(id), Object::Node(id))
            }
            Node::Blank(n) => (OrderObject::Node(blank(*n)), Object::Node(blank(*n))),
            Node::Literal(l) => {
                let l = match l {
                    L::Simple { literal } => Literal::new_simple_literal(literal),
                    L::Language { literal, lang } => Literal::new_language_tagged_literal_unchecked(literal, lang),
                    L::Datatype { literal, datatype_iri } => {
                        Literal::new_typed_literal(literal, NamedNode::new_unchecked(datatype_iri.as_ref()))
                    }
                };
                (OrderObject::literal(&l), Object::Literal(l))
            }
        };
        order.statements.push((subject, predicate, object_id));
        to(Handed::Statement(subject, predicate, object));
    };
    let fill = |handed: &mut dyn Iterator<Item = Handed>| -> std::result::Result<(), StorageError> {
        use std::fmt::Write;
        let mut filling = store.start_filling()?;
        let graph = name.map(|name| filling.term(NamedNodeRef::new_unchecked(name)));
        let mut names: Vec<StoredTerm> = Vec::new();
        let mut label = String::new();
        for handed in handed {
            let (s, p, o) = match handed {
                Handed::Name(name) => {
                    names.push(filling.term(NamedNodeRef::new_unchecked(&name)));
                    continue;
                }
                Handed::Statement(s, p, o) => (s, p, o),
            };
            let mut node = |id: u32| {
                if id & BLANK == 0 {
                    return names[id as usize].clone();
                }
                label.clear();
                let _ = write!(label, "genid{}", id & !BLANK);
                filling.term(BlankNodeRef::new_unchecked(&label))
            };
            let (subject, predicate) = (node(s), node(p));
            let object = match &o {
                Object::Node(id) => node(*id),
                Object::Literal(l) => filling.term(l),
            };
            if graph.is_some() {
                filling.insert(&subject, &predicate, &object, graph.as_ref());
            }
            filling.insert(&subject, &predicate, &object, None);
        }
        filling.commit();
        Ok(())
    };
    let (filled, ()) = crate::handed_over(fill, |to| {
        crate::io::statements(model, &mut |some| some.into_iter().for_each(|statement| hand_on(statement, to)))
    });
    filled.map_err(|e| anyhow!("loading ontology triples: {e}"))?;
    Ok(order)
}

/// The name of the graph of `model`, the `at`th of a query's: its IRI. A model
/// without one has a name of its own that no ontology has.
fn graph_name(model: &Model, at: usize) -> String {
    crate::build::model_ontology_id(model).0.unwrap_or_else(|| format!("urn:uuid:00000000-0000-0000-0000-{at:012}"))
}

impl Queryable {
    /// Build a queryable store from a model's RDF graph (see
    /// [`crate::io::statements`]).
    ///
    /// The graph states the type of an entity the ontology only REFERENCES
    /// (an undeclared property used in a restriction, or named as a
    /// property-chain member) unless an ontology it imports has the entity in
    /// its signature. An ontology that imports is therefore queried with its
    /// imports closure read; while it is unread, no entity the ontology names
    /// without declaring it is typed.
    ///
    /// That difference is not academic. MONDO's `tmp/simple_seed.txt` is built by
    /// `query --query simple-seed.sparql -i reasoned.owl`, whose first clauses are
    /// `?cls a owl:AnnotationProperty` / `owl:ObjectProperty`. `reasoned.owl` keeps
    /// its four imports and mentions `BFO_0000050`/`BFO_0000051` only as
    /// `owl:propertyChainAxiom` members, so a type triple for them would put two
    /// object properties into the seed that the ontology does not declare. A seed
    /// carrying them then keeps axioms `filter` should drop, all the way into
    /// `mondo-simple.owl`.
    pub fn from_model(model: &Model) -> Result<Queryable> {
        Self::from_lent_model(&mut model.clone())
    }

    /// [`Queryable::from_model`] of a model the caller can lend, which spares a
    /// second copy of the ontology. The model holds what it held once this
    /// returns.
    pub fn from_lent_model(model: &mut Model) -> Result<Queryable> {
        let store = new_store()?;
        let order = Queryable::read_into(&store, model, 0, None)?;
        Ok(Queryable::of(store, order, graph_name(model, 0)))
    }

    /// A graph alone, by its name.
    fn of(store: Store, order: StatementOrder, name: String) -> Queryable {
        Queryable {
            store: crate::Behind::new(store),
            order,
            name,
            union_of: Vec::new(),
            by_name: Default::default(),
            prefixes: Vec::new(),
            tables: None,
        }
    }

    /// A graph for each of `documents`, an ontology and what it imports. The query's
    /// default graph is their union.
    ///
    /// The union reads the graphs in the order of the table keyed by graph name,
    /// filled in the order of the set of ontologies (keyed by ontology identity)
    /// they come from.
    pub fn from_documents(mut documents: Vec<Model>) -> Result<Queryable> {
        use crate::owlapi_hash::{java_hashset_capacity, ontology_id_hash};
        if let [alone] = documents.as_mut_slice() {
            return Queryable::from_lent_model(alone);
        }
        let slots = java_hashset_capacity(documents.len());
        let slot = |h: i32| {
            let h = h as u32;
            (h ^ (h >> 16)) as usize & (slots - 1)
        };
        documents.sort_by_key(|model| {
            let (iri, version) = crate::build::model_ontology_id(model);
            slot(ontology_id_hash(iri.as_deref(), version.as_deref()))
        });
        let store = new_store()?;
        let mut order = StatementOrder::default();
        let mut union_of = Vec::new();
        let mut blanks = 0;
        for (at, mut model) in documents.into_iter().enumerate() {
            let name = graph_name(&model, at);
            let own = Queryable::read_into(&store, &mut model, blanks, Some(&name))?;
            for (s, _, o) in &own.statements {
                for node in [Some(*s), if let OrderObject::Node(o) = o { Some(*o) } else { None }] {
                    if let Some(node) = node.filter(|n| n & BLANK != 0) {
                        blanks = blanks.max(u64::from(node & !BLANK));
                    }
                }
            }
            for name in &own.names {
                order.intern(name);
            }
            union_of.push(NamedGraph { name, order: own });
        }
        union_of.sort_by_key(|graph| slot(jena_order::node_hash(&graph.name)));
        let store = crate::Behind::new(store);
        Ok(Queryable {
            store,
            order,
            name: String::new(),
            union_of,
            by_name: Default::default(),
            prefixes: Vec::new(),
            tables: None,
        })
    }

    /// Whether the graph is a dataset on disk ([`dataset`]).
    fn on_disk(&self) -> bool {
        self.order.numbers.is_some() && self.tables.is_none()
    }

    /// How a query's text is read, and by which rules it is evaluated.
    fn reading(&self) -> (SparqlParser, Rules) {
        match &self.tables {
            Some(tables) => {
                let dialect = if tables.early { Dialect::EarlyArq } else { Dialect::Arq };
                (parser().with_language_tags(tables.spell), rules(dialect))
            }
            None => (parser(), rules(Dialect::Query)),
        }
    }

    /// The hash of a node, or of a literal by its value ([`literal_value_hash`]). `None` for
    /// one with no hash of its own from run to run.
    pub(crate) fn hash_of(&self, term: &Term) -> Option<i32> {
        if let Some(tables) = &self.tables {
            return Some(tables.hash(term));
        }
        match term {
            Term::NamedNode(n) => Some(jena_order::node_hash(n.as_str().strip_prefix("_:").unwrap_or(n.as_str()))),
            Term::BlankNode(b) => Some(jena_order::node_hash(b.as_str())),
            Term::Literal(l) => literal_value_hash(l.value(), l.datatype().as_str(), l.language().is_some()),
            #[allow(unreachable_patterns)]
            _ => None,
        }
    }

    /// The hash of a variable.
    fn hash_of_name(&self, name: &str) -> i32 {
        match &self.tables {
            Some(tables) => tables.hash_of_name(name),
            None => jena_order::java_string_hash(name).wrapping_mul(31),
        }
    }

    /// A term of a solution as the graph has it. The early `om arq` leaves the language tag
    /// that `STRLANG` gives as it is written.
    fn as_held<'t>(&self, term: &'t Term) -> Cow<'t, Term> {
        match term {
            Term::Literal(literal) if self.tables.as_ref().is_some_and(|tables| !tables.early) => {
                Cow::Owned(self.literal_as_held(literal).into())
            }
            term => Cow::Borrowed(term),
        }
    }

    /// A literal of a query as the graph has it.
    pub(crate) fn literal_as_held(&self, literal: &oxigraph::model::Literal) -> oxigraph::model::Literal {
        match (&self.tables, literal.language()) {
            (Some(tables), Some(tag)) => {
                oxigraph::model::Literal::new_language_tagged_literal_unchecked(literal.value(), (tables.spell)(tag))
            }
            _ => literal.clone(),
        }
    }

    /// The prefixes a graph that `sparql` makes has: the dataset's, and the query's own.
    pub(crate) fn prefixes(&self, sparql: &str) -> Vec<(String, String)> {
        let mut prefixes = self.prefixes.clone();
        for (name, iri) in query_prefixes(sparql) {
            match prefixes.iter_mut().find(|(known, _)| *known == name) {
                Some(known) => known.1 = iri,
                None => prefixes.push((name, iri)),
            }
        }
        prefixes
    }

    /// The names of the graphs a query can name, in the order they are read.
    fn graph_names(&self) -> impl Iterator<Item = &str> {
        let alone = (self.union_of.is_empty() && !self.on_disk()).then_some(self.name.as_str());
        alone.into_iter().chain(self.union_of.iter().map(|graph| graph.name.as_str()))
    }

    /// The store that answers `query`.
    fn store_for(&self, query: &PreparedQuery) -> Result<&Store> {
        use oxigraph::model::{NamedNode, Quad};
        if !query.names_graphs || !self.union_of.is_empty() || self.on_disk() || self.tables.is_some() {
            return Ok(&self.store);
        }
        if let Some(store) = self.by_name.get() {
            return Ok(store);
        }
        let store = new_store()?;
        let graph = GraphName::NamedNode(NamedNode::new_unchecked(&self.name));
        let quads: Vec<Quad> =
            self.store.iter().collect::<std::result::Result<_, _>>().map_err(|e| anyhow!("reading the graph: {e}"))?;
        let both = quads.into_iter().flat_map(|quad| [Quad { graph_name: graph.clone(), ..quad.clone() }, quad]);
        store.extend(both).map_err(|e| anyhow!("naming the graph: {e}"))?;
        Ok(self.by_name.get_or_init(|| crate::Behind::new(store)))
    }

    /// Read into `store` the graph of `model` as [`from_model`](Self::from_model)
    /// describes it, as [`load_graph`] does.
    fn read_into(store: &Store, model: &mut Model, blanks: u64, name: Option<&str>) -> Result<StatementOrder> {
        use horned_owl::model::Component;
        use std::collections::HashSet;
        let closure_unread = model.imports_closure.is_none()
            && model.ont.iter().any(|ac| matches!(ac.component, Component::Import(_)));
        // Whether an entity is missing a type is a question about the whole import
        // closure, so while that is unread, EVERY entity the model does not declare
        // itself goes untyped, however else it occurs — as the subject of axioms of
        // its own included. Beyond the property-chain pair above that is 14 in
        // MONDO's `reasoned.owl` — `IAO_0000231`, `IAO_0000233`, `IAO_0000589`,
        // `IAO_0000700`, `IAO_0006012`, four `RO_*`, three `dc:*`,
        // `dcterms:license`, `foaf:homepage` — entities used there only as a
        // predicate, with their declarations in the closure. A seed carrying them
        // keeps annotation assertions `filter` must drop.
        let declared: HashSet<Str> = if closure_unread {
            model
                .ont
                .iter()
                .filter_map(|ac| match &ac.component {
                    Component::DeclareClass(d) => Some(d.0 .0.underlying()),
                    Component::DeclareObjectProperty(d) => Some(d.0 .0.underlying()),
                    Component::DeclareDataProperty(d) => Some(d.0 .0.underlying()),
                    Component::DeclareAnnotationProperty(d) => Some(d.0 .0.underlying()),
                    Component::DeclareNamedIndividual(d) => Some(d.0 .0.underlying()),
                    Component::DeclareDatatype(d) => Some(d.0 .0.underlying()),
                    _ => None,
                })
                .collect()
        } else {
            HashSet::new()
        };
        load_graph(store, model, |iri| !closure_unread || declared.contains(iri), blanks, name)
    }

    /// Execute a SPARQL query, returning a tabular rendering. ASK returns one
    /// row with `true`/`false`; SELECT returns the projected bindings; CONSTRUCT
    /// returns the triples as N-Triples.
    pub fn query_table(&self, sparql: &str) -> Result<QueryTable> {
        Ok(match self.answer(sparql, |pattern| pattern)? {
            Answer::Holds(holds) => {
                QueryTable::of_texts(vec!["result".to_string()], vec![vec![holds.to_string()]])
            }
            Answer::Solutions(solutions) => solutions.table(),
            Answer::Graph(triples) => QueryTable::of_texts(
                vec!["subject".into(), "predicate".into(), "object".into()],
                triples
                    .iter()
                    .map(|t| vec![term_to_string(&t.subject.clone().into()), t.predicate.to_string(), term_to_string(&t.object)])
                    .collect(),
            ),
        })
    }

    /// The answer to a query with `rewrite` applied to its pattern. The solutions
    /// of a `SELECT` are in the order its `ORDER BY` puts them ([`sorted`]).
    fn answer(&self, sparql: &str, rewrite: impl FnOnce(GraphPattern) -> GraphPattern) -> Result<Answer> {
        let mut sorting = None;
        let (_, literals) = self.reading();
        let query = PreparedQuery::parse_as(self, sparql, |pattern| {
            let pattern = match sorted::Sorting::read(rewrite(pattern), sparql, literals.dialect) {
                Ok((read, solutions)) => {
                    sorting = Some((read, solutions.clone()));
                    solutions
                }
                Err(pattern) => pattern,
            };
            by_value::pattern(self, sparql, pattern)
        })?;
        let store = self.store_for(&query)?;
        let answer = query.evaluate(store, |results| {
            Ok(match results {
                QueryResults::Boolean(holds) => Answer::Holds(holds),
                QueryResults::Solutions(solutions) => {
                    let columns: Vec<String> = solutions.variables().iter().map(|v| v.as_str().to_string()).collect();
                    let mut found = Solutions::of(columns);
                    for solution in solutions {
                        let solution = solution.map_err(|e| anyhow!("solution error: {e}"))?;
                        let row: Vec<_> =
                            solution.values().iter().map(|term| term.as_ref().map(|t| self.as_held(t))).collect();
                        found.push_terms(row.iter().map(|term| term.as_deref()));
                    }
                    Answer::Solutions(found)
                }
                QueryResults::Graph(triples) => {
                    Answer::Graph(triples.collect::<Result<_, _>>().map_err(|e| anyhow!("triple error: {e}"))?)
                }
            })
        })?;
        Ok(match (answer, sorting) {
            (Answer::Solutions(solutions), Some((sorting, pattern))) => {
                let found = if sorting.needs_order(&solutions) { order::found(self, sparql, pattern) } else { None };
                Answer::Solutions(sorting.apply(found.unwrap_or(solutions)))
            }
            (answer, _) => answer,
        })
    }

    /// Number of solution rows a query returns (for `verify`-style checks).
    pub fn count(&self, sparql: &str) -> Result<usize> {
        Ok(self.query_table(sparql)?.len())
    }

    /// The statements that share a node, in the order the graph reads them back
    /// ([`StatementOrder::bunch`]): graph by graph where the query is asked of a
    /// union of graphs, each statement where it is first found.
    ///
    /// Of one of them alone where the pattern names it by its place, `only`.
    fn bunch(&self, only: Option<usize>, bound: Bound, node: OrderObject) -> Vec<(u32, u32, OrderObject)> {
        self.union(only, |graph| {
            let node = match node {
                OrderObject::Node(id) => OrderObject::Node(graph.id(&self.order.name(id))?),
                literal => literal,
            };
            Some(graph.bunch(bound, node))
        })
        .unwrap_or_else(|| self.order.bunch(bound, node))
    }

    /// The statements about `subject`, in the order the graph reads them back: the
    /// predicate and the object of each. A blank node is named `_:genidN`.
    pub(crate) fn statements_about(&self, subject: &str) -> Result<Vec<(String, Term)>> {
        use oxigraph::model::{BlankNode, NamedNode, NamedOrBlankNode};
        let Some(id) = self.order.id(subject) else { return Ok(Vec::new()) };
        let node = match subject.strip_prefix("_:") {
            Some(label) => NamedOrBlankNode::BlankNode(BlankNode::new_unchecked(label)),
            None => NamedOrBlankNode::NamedNode(NamedNode::new_unchecked(subject)),
        };
        let mut terms: std::collections::HashMap<(String, OrderObject), Term> = Default::default();
        let default_graph = oxigraph::model::GraphNameRef::DefaultGraph;
        for quad in self.store.quads_for_pattern(Some(node.as_ref()), None, None, Some(default_graph)) {
            let quad = quad.map_err(|e| anyhow!("reading the graph: {e}"))?;
            let object = match &quad.object {
                Term::NamedNode(n) => self.order.id(n.as_str()).map(OrderObject::Node),
                Term::BlankNode(b) => self.order.id(&format!("_:{}", b.as_str())).map(OrderObject::Node),
                Term::Literal(l) => Some(OrderObject::literal(l)),
                #[allow(unreachable_patterns)]
                _ => None,
            };
            if let Some(object) = object {
                terms.insert((quad.predicate.as_str().to_string(), object), quad.object);
            }
        }
        let bunch = self.bunch(None, Bound::Subject, OrderObject::Node(id));
        Ok(bunch
            .into_iter()
            .filter_map(|(_, p, o)| terms.remove_entry(&(self.order.name(p), o)).map(|((p, _), term)| (p, term)))
            .collect())
    }

    /// The nodes a `DESCRIBE` describes: what its variables are bound to, in the
    /// order of the solutions, and the IRIs it names, which it describes whether or
    /// not its pattern has a solution.
    pub(crate) fn described(&self, sparql: &str) -> Result<Vec<Term>> {
        let Query::Describe { dataset, pattern, base_iri } =
            parser().parse_query(sparql).map_err(|e| anyhow!("SPARQL syntax error: {e}"))?
        else {
            bail!("DESCRIBE query expected");
        };
        // The parser binds each IRI the query names to a variable of its own, which
        // the text does not mention.
        let mut named = Vec::new();
        let mut inner = &pattern;
        loop {
            inner = match inner {
                GraphPattern::Slice { inner, .. }
                | GraphPattern::Distinct { inner }
                | GraphPattern::Project { inner, .. }
                | GraphPattern::OrderBy { inner, .. } => inner,
                GraphPattern::Extend { inner, variable, expression } => {
                    if let Expression::NamedNode(iri) = expression {
                        if !sparql.contains(variable.as_str()) {
                            named.push(Term::NamedNode(iri.clone()));
                        }
                    }
                    inner
                }
                _ => break,
            };
        }
        let select = Query::Select { dataset, pattern, base_iri }.to_string();
        let solutions = self.raw_solutions(&select)?;
        let mut seen: std::collections::HashSet<Term> = Default::default();
        let found = solutions.rows().flatten().filter_map(|&cell| solutions.terms.get(cell).cloned());
        Ok(found.chain(named).filter(|term| seen.insert(term.clone())).collect())
    }

    /// Every statement, in the order the graph reads itself back; those of one graph
    /// as for [`bunch`](Self::bunch).
    fn every_statement(&self, only: Option<usize>) -> Vec<(u32, u32, OrderObject)> {
        self.union(only, |graph| Some(graph.every())).unwrap_or_else(|| self.order.every())
    }

    /// What `read` gives for each of the graphs a query is asked of the union of,
    /// their nodes named as the union names them. `None` for one graph alone.
    fn union(
        &self,
        only: Option<usize>,
        read: impl Fn(&StatementOrder) -> Option<Vec<(u32, u32, OrderObject)>>,
    ) -> Option<Vec<(u32, u32, OrderObject)>> {
        if self.union_of.is_empty() {
            return None;
        }
        let mut seen: rustc_hash::FxHashSet<(u32, u32, OrderObject)> = Default::default();
        let mut found = Vec::new();
        let graphs = self.union_of.iter().enumerate().filter(|(at, _)| only.is_none_or(|only| *at == only));
        for (_, NamedGraph { order: graph, .. }) in graphs {
            let id = |id: u32| self.order.id(&graph.name(id));
            for (s, p, o) in read(graph).unwrap_or_default() {
                let o = match o {
                    OrderObject::Node(o) => id(o).map(OrderObject::Node),
                    literal => Some(literal),
                };
                if let (Some(s), Some(p), Some(o)) = (id(s), id(p), o) {
                    if seen.insert((s, p, o)) {
                        found.push((s, p, o));
                    }
                }
            }
        }
        Some(found)
    }

    /// Dump the evaluation plan a query compiles to, when `OWLMAKE_EXPLAIN_SPARQL`
    /// is set. The plan decides whether an `OPTIONAL` is evaluated once per left
    /// solution with its variables bound, or once in full with them unbound — a
    /// difference of minutes against seconds on a large ontology, and not visible
    /// from the query text.
    pub fn explain_if_asked(&self, sparql: &str) {
        if std::env::var_os("OWLMAKE_EXPLAIN_SPARQL").is_none() {
            return;
        }
        let Ok(query) = PreparedQuery::parse(sparql) else { return };
        let Ok(store) = self.store_for(&query) else { return };
        let (results, explanation) = query.query.on_store(store).explain();
        // The plan is only finalised once the solutions have been consumed, and a
        // query worth explaining is one too slow to run — so drop them unread and
        // report the plan the optimizer chose.
        drop(results);
        let mut buf = Vec::new();
        if explanation.write_in_json(&mut buf).is_ok() {
            status!("sparql plan: {}", String::from_utf8_lossy(&buf));
        }
    }

    /// The solutions of a SELECT.
    pub(crate) fn raw_solutions(&self, sparql: &str) -> Result<Solutions> {
        match self.answer(sparql, |pattern| pattern)? {
            Answer::Solutions(solutions) => Ok(solutions),
            _ => bail!("SELECT query expected (the query does not produce solutions)"),
        }
    }

    /// Run a SPARQL CONSTRUCT query and serialize the resulting graph as RDF in
    /// `fmt` (Turtle by default). Errors if the query is not a CONSTRUCT/DESCRIBE
    /// (i.e. does not yield a graph).
    pub fn construct(&self, sparql: &str, fmt: oxigraph::io::RdfFormat) -> Result<Vec<u8>> {
        let query = PreparedQuery::parse_as(self, sparql, |pattern| by_value::pattern(self, sparql, pattern))?;
        let store = self.store_for(&query)?;
        query.evaluate(store, |results| match results {
            QueryResults::Graph(triples) => {
                // A constructed graph takes its prefix map from the QUERY, and the
                // serializer writes that map into the file — so the prefixes
                // survive into whatever reads the file back. EFO's `gwas_trait.ru`
                // is where this shows: `components/gwas_import.owl` is that graph
                // re-serialised, and its `Prefix(…)` block is the query's prologue.
                let mut ser = oxigraph::io::RdfSerializer::from_format(fmt);
                for (name, iri) in query_prefixes(sparql) {
                    ser = ser
                        .with_prefix(&name, &iri)
                        .map_err(|e| anyhow!("PREFIX {name}: <{iri}>: {e}"))?;
                }
                let mut serializer = ser.for_writer(Vec::new());
                for t in triples {
                    let t = t.map_err(|e| anyhow!("triple error: {e}"))?;
                    serializer
                        .serialize_triple(&t)
                        .map_err(|e| anyhow!("serialize error: {e}"))?;
                }
                serializer.finish().map_err(|e| anyhow!("serialize finish: {e}"))
            }
            _ => bail!("CONSTRUCT query expected (the query does not produce a graph)"),
        })
    }
}

/// A parser of queries, which reads a relative IRI against the working directory.
fn parser() -> SparqlParser {
    let base = std::env::current_dir().ok().and_then(|folder| folder_iri(folder.to_str()?));
    base.and_then(|base| SparqlParser::new().with_base_iri(base).ok()).unwrap_or_default()
}

/// The IRI of the folder at the absolute path `folder`.
fn folder_iri(folder: &str) -> Option<String> {
    use std::fmt::Write;
    let folder = if std::path::MAIN_SEPARATOR == '\\' { folder.replace('\\', "/") } else { folder.to_string() };
    let mut iri = String::from("file://");
    if !folder.starts_with('/') {
        iri.push('/');
    }
    for c in folder.chars() {
        if c.is_ascii() && !c.is_ascii_alphanumeric() && !"/:_-.~".contains(c) {
            write!(iri, "%{:02X}", c as u32).ok()?;
        } else {
            iri.push(c);
        }
    }
    if !iri.ends_with('/') {
        iri.push('/');
    }
    Some(iri)
}

/// The `PREFIX name: <iri>` declarations of a query's prologue, in order. A name
/// declared again has its last IRI, in its first place.
pub(crate) fn query_prefixes(sparql: &str) -> Vec<(String, String)> {
    let mut prefixes: Vec<(String, String)> = Vec::new();
    for (name, iri) in parser().parse_prologue(sparql).prefixes {
        match prefixes.iter_mut().find(|(known, _)| *known == name) {
            Some(known) => known.1 = iri,
            None => prefixes.push((name, iri)),
        }
    }
    prefixes
}

fn term_to_string(t: &Term) -> String {
    match t {
        Term::NamedNode(n) => n.as_str().to_string(),
        Term::BlankNode(b) => format!("_:{}", b.as_str()),
        Term::Literal(l) => l.value().to_string(),
        #[allow(unreachable_patterns)]
        other => other.to_string(),
    }
}

/// SPARQL-TSV rendering of a term, as `query -f tsv` writes it: an IRI in angle
/// brackets, a blank node as `_:label`, a literal quoted with its language tag or
/// datatype. `-f csv` stays BARE — the CSV form is the lexical value only, which
/// is what MONDO's `tmp/simple_seed.txt` relies on.
///
/// A numeric or boolean literal drops the quotes and the `^^<datatype>` when its
/// lexical form is *already* a legal Turtle abbreviation. That is not cosmetic:
/// EFO's `reports/class-count-by-prefix.tsv` has `"MA"\t2`, not
/// `"MA"\t"2"^^<…#integer>`, and MONDO's
/// `report-reason-paper-ct-xrefs-by-source.tsv` likewise ends `"UMLS"\t16093`.
/// Every `COUNT()` column in the 7 EFO and 10 MONDO committed report TSVs churns
/// on this one rule. `xsd:anyURI` keeps its datatype (MONDO's
/// `report-obsoletioncandidates-withcomment.tsv` shows
/// `"https://…"^^<http://www.w3.org/2001/XMLSchema#anyURI>`), so the abbreviation
/// list is exactly: integer, decimal, double, boolean.
/// The body of a quoted literal in a solution table: a per-character escape, so
/// escaping a concatenation is the concatenation of the escapes.
pub(crate) fn tsv_escape(v: &str) -> String {
    v.chars()
        .map(|c| match c {
            '\\' => "\\\\".to_string(),
            '"' => "\\\"".to_string(),
            '\n' => "\\n".to_string(),
            '\r' => "\\r".to_string(),
            '\t' => "\\t".to_string(),
            '\u{c}' => "\\f".to_string(),
            c => c.to_string(),
        })
        .collect()
}

/// A table of `rows`, a term for each of `columns` a row binds.
pub(crate) fn table_of(columns: Vec<String>, rows: Vec<Vec<Option<Term>>>) -> QueryTable {
    let mut solutions = Solutions::of(columns);
    rows.iter().for_each(|row| solutions.push_terms(row.iter().map(Option::as_ref)));
    solutions.table()
}

/// A term as a SPARQL-TSV cell writes it.
pub(crate) fn term_to_tsv(t: &Term) -> String {
    match t {
        // A blank node among the solutions of a group (see [`order::grouped`]).
        Term::NamedNode(n) if n.as_str().starts_with("_:") => n.as_str().to_string(),
        Term::NamedNode(n) => format!("<{}>", n.as_str()),
        Term::BlankNode(b) => format!("_:{}", b.as_str()),
        Term::Literal(l) => {
            if l.language().is_none() {
                if let Some(bare) = jena_bare_literal(l.value(), l.datatype().as_str()) {
                    return bare.to_string();
                }
            }
            let esc = tsv_escape(l.value());
            match l.language() {
                Some(lang) => format!("\"{esc}\"@{lang}"),
                None => {
                    let dt = l.datatype();
                    if dt.as_str() == "http://www.w3.org/2001/XMLSchema#string" {
                        format!("\"{esc}\"")
                    } else {
                        format!("\"{esc}\"^^<{}>", dt.as_str())
                    }
                }
            }
        }
        #[allow(unreachable_patterns)]
        other => other.to_string(),
    }
}

const XSD: &str = "http://www.w3.org/2001/XMLSchema#";

/// The lexical form, if this typed literal may be written without quotes or a
/// datatype — the four special cases. Each one only applies when the lexical form
/// round-trips as the Turtle abbreviation for its datatype, so a non-canonical
/// `"1e0"^^xsd:integer` keeps its full form.
fn jena_bare_literal<'a>(lex: &'a str, datatype: &str) -> Option<&'a str> {
    let Some(local) = datatype.strip_prefix(XSD) else { return None };
    match local {
        // An optional sign then at least one digit. The datatypes derived from it
        // (int, long, nonNegativeInteger, …) are not abbreviated: a bare number
        // would read back as an `xsd:integer`.
        "integer" => {
            let digits = lex.strip_prefix(['+', '-']).unwrap_or(lex);
            (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())).then_some(lex)
        }
        // `xsd:decimal` abbreviates only with a '.' and a digit after it: bare `2`
        // would read back as an integer, and `2.` ends a sentence.
        "decimal" => {
            let body = lex.strip_prefix(['+', '-']).unwrap_or(lex);
            let Some((int, frac)) = body.split_once('.') else { return None };
            let ok = !frac.is_empty()
                && int.bytes().chain(frac.bytes()).all(|b| b.is_ascii_digit());
            ok.then_some(lex)
        }
        // …and `xsd:double` only WITH an exponent, for the same reason.
        "double" => {
            (lex.contains(['e', 'E']) && lex.parse::<f64>().is_ok()).then_some(lex)
        }
        "boolean" => matches!(lex, "true" | "false").then_some(lex),
        _ => None,
    }
}


/// The order a multi-value report cell emits its values in.
///
/// A `GROUP_CONCAT` cell is ordered neither by document position nor by sort, and
/// oxigraph accumulates the aggregate in an order of its own. The order committed
/// report TSVs carry is the one a hash table holding a subject's triples yields
/// when read out slot by slot, so this module computes that order arithmetically
/// and the `query` command permutes the finished cell into it. Emitting it keeps a
/// report diff to real content changes instead of a reshuffle of every
/// multi-value cell.
///
/// The subject's triple count fixes a capacity, and a value lands in slot
/// `(triple_hash * 127 & 0x7fffffff) % capacity`, where
/// `triple_hash = (s >> 1) ^ p ^ (o << 1)` over `node_hash = label_hash * 31` and
/// `label_hash` is the `h = h * 31 + byte` string hash — arithmetic shifts and
/// i32 wrapping throughout. Capacity starts at `next_size(9 / 0.5)` = 19 with
/// `threshold = capacity / 2` and moves to `next_size(capacity * 2)` each time the
/// size exceeds it — 19, 79, 307, 617 …
///
/// Every constant here — the prime table, the `* 127`, the `* 31`, the i32
/// wrapping — is pinned by the order the released files already have; none of
/// them is a tunable. Under nine triples there is no capacity at all:
/// `capacity_for` returns `None` and the cell keeps the order the aggregate
/// produced.
pub mod jena_order {
    /// The string hash the ordering is built on. The same one an axiom hash uses:
    /// `h = h * 31 + unit`, i32 wrapping, over UTF-16 code units.
    pub use crate::owlapi_hash::java_string_hash;

    /// The hash of a node whose label is `label`: the string hash times 31.
    pub fn node_hash(label: &str) -> i32 {
        java_string_hash(label).wrapping_mul(31)
    }

    /// The hash of a triple, from its three node hashes.
    pub fn triple_hash(s: i32, p: i32, o: i32) -> i32 {
        (s >> 1) ^ p ^ (o.wrapping_shl(1))
    }

    /// The order a map or a set gives its keys back in, from their hashes in the
    /// order they were added.
    pub use crate::hash_table::read_back as map_order;

    /// [`map_order`] of a map that many threads may write to: sixteen buckets, each key in
    /// the one its spread hash selects, and the buckets in ascending order. It doubles once
    /// three quarters full, and a bucket that is divided then has the keys ahead of its last
    /// run of one half put in front of that run one by one, which turns them round.
    pub fn shared_map_order(hashes: &[i32]) -> Vec<usize> {
        let spread = |i: usize| (hashes[i] ^ ((hashes[i] as u32) >> 16) as i32) as usize & 0x7fff_ffff;
        let mut buckets: Vec<Vec<usize>> = vec![Vec::new(); 16];
        for key in 0..hashes.len() {
            let capacity = buckets.len();
            buckets[spread(key) & (capacity - 1)].push(key);
            if key + 1 < capacity * 3 / 4 {
                continue;
            }
            let mut halves = [vec![Vec::new(); capacity], vec![Vec::new(); capacity]];
            for (at, bucket) in buckets.iter().enumerate().filter(|(_, bucket)| !bucket.is_empty()) {
                let half = |key: usize| usize::from(spread(key) & capacity != 0);
                let last = half(bucket[bucket.len() - 1]);
                let run = bucket.iter().rposition(|&key| half(key) != last).map_or(0, |before| before + 1);
                halves[last][at] = bucket[run..].to_vec();
                for &key in &bucket[..run] {
                    halves[half(key)][at].insert(0, key);
                }
            }
            buckets = halves.concat();
        }
        buckets.concat()
    }

    /// The first capacity in the prime table strictly greater than `at_least`.
    pub fn next_size(at_least: i32) -> i32 {
        const PRIMES: &[i32] = &[
            7, 19, 37, 79, 149, 307, 617, 1237, 2477, 4957, 9923, 19_853, 39_709, 79_423,
            158_849, 317_701, 635_413, 1_270_849, 2_541_701, 5_083_423,
        ];
        for p in PRIMES {
            if *p > at_least {
                return *p;
            }
        }
        *PRIMES.last().unwrap()
    }

    /// The capacity `size` triples end up under, replaying the growth schedule.
    ///
    /// `None` at nine or fewer: a bunch that small is a flat ARRAY, never a hash
    /// table — the table is built when a tenth triple arrives, out of the nine
    /// already there — so there is no capacity to place values in and the order is
    /// the array's, which is the reverse of the order the triples were added.
    pub fn capacity_for(size: usize) -> Option<i32> {
        if size < 10 {
            return None;
        }
        let mut cap = next_size((9.0 / 0.5) as i32);
        let mut threshold = (cap as f64 * 0.5) as usize;
        let mut n = 9usize;
        while n < size {
            n += 1;
            if n > threshold {
                cap = next_size(cap.saturating_mul(2));
                threshold = (cap as f64 * 0.5) as usize;
            }
        }
        Some(cap)
    }

    /// The order a subject's (or object's) triples are read back in, given their
    /// hashes in the order they were ADDED.
    ///
    /// Under ten triples the bunch is a flat array, read back last-added-first.
    /// From ten it is a hash table: the array is drained into a table sized for
    /// nine, in that same last-added-first order, the tenth triple then tips it
    /// over its threshold, and each growth REHASHES by walking the old table's
    /// slots in ascending order. Reading is slot by slot, ascending.
    ///
    /// Returned as indices into `hashes`, in iteration order. In a table, a triple
    /// with no hash has no known slot and is left out.
    pub fn bunch_order(hashes: &[Option<i32>]) -> Vec<usize> {
        let n = hashes.len();
        if n < 10 {
            return (0..n).rev().collect();
        }
        let mut cap = next_size((9.0 / 0.5) as i32);
        let mut threshold = (cap as f64 * 0.5) as usize;
        let mut keys: Vec<Option<usize>> = vec![None; cap as usize];
        let mut size = 0usize;

        fn find_slot(keys: &[Option<usize>], cap: i32, h: i32) -> usize {
            let mut i = (h.wrapping_mul(127) & 0x7fff_ffff) % cap;
            while keys[i as usize].is_some() {
                i -= 1;
                if i < 0 {
                    i += cap;
                }
            }
            i as usize
        }

        let mut add = |keys: &mut Vec<Option<usize>>,
                       cap: &mut i32,
                       threshold: &mut usize,
                       size: &mut usize,
                       idx: usize| {
            if let Some(h) = hashes[idx] {
                let slot = find_slot(keys, *cap, h);
                keys[slot] = Some(idx);
            }
            *size += 1;
            if *size > *threshold {
                let old = std::mem::take(keys);
                *cap = next_size(cap.saturating_mul(2));
                *threshold = (*cap as f64 * 0.5) as usize;
                *keys = vec![None; *cap as usize];
                for cell in old.into_iter().flatten() {
                    let Some(h) = hashes[cell] else { continue };
                    let s = find_slot(keys, *cap, h);
                    keys[s] = Some(cell);
                }
            }
        };

        // The flat array is drained last-added-first.
        for i in (0..9).rev() {
            add(&mut keys, &mut cap, &mut threshold, &mut size, i);
        }
        for i in 9..n {
            add(&mut keys, &mut cap, &mut threshold, &mut size, i);
        }
        keys.into_iter().flatten().collect()
    }

    /// The slot a triple occupies in a bunch of the given capacity.
    pub fn slot(s: i32, p: i32, o: i32, capacity: i32) -> i32 {
        slot_of_hash(s, p, o, capacity)
    }

    /// [`slot`] from node hashes that are already computed.
    pub fn slot_of_hash(s: i32, p: i32, o: i32, capacity: i32) -> i32 {
        let h = triple_hash(s, p, o).wrapping_mul(127);
        (h & 0x7fff_ffff) % capacity
    }

    /// The hash of a solution binding over pairs of a variable's hash and a node's — the
    /// key a GROUP BY groups on. Seeded, then XOR-folded, so the order the variables are
    /// visited in does not matter.
    pub fn binding_hash(entries: &[(i32, i32)]) -> i32 {
        entries.iter().fold(0xC0, |hash, (variable, node)| hash ^ variable ^ node)
    }

    /// The order the subjects of a graph are read back in, given their node
    /// hashes in the order each subject FIRST gained a triple.
    ///
    /// The graph keeps one bunch per subject in a slot map that starts with ten
    /// slots and a threshold of five: a new subject takes the first free slot at
    /// or below `hash * 127`, and when the subject count REACHES the threshold
    /// the map regrows to the next prime above twice its capacity, re-placing
    /// the subjects by walking the old slots in ascending order. Reading is slot
    /// by slot, ascending. Returned as indices into `hashes`, a subject with no
    /// hash left out.
    pub fn bunch_map_order(hashes: &[Option<i32>]) -> Vec<usize> {
        let mut cap: i32 = 10;
        let mut threshold = (cap as f64 * 0.5) as usize;
        let mut keys: Vec<Option<usize>> = vec![None; cap as usize];
        let mut size = 0usize;
        let find_slot = |keys: &[Option<usize>], cap: i32, h: i32| -> usize {
            let mut i = (h.wrapping_mul(127) & 0x7fff_ffff) % cap;
            while keys[i as usize].is_some() {
                i -= 1;
                if i < 0 {
                    i += cap;
                }
            }
            i as usize
        };
        for (idx, &h) in hashes.iter().enumerate() {
            if let Some(h) = h {
                let slot = find_slot(&keys, cap, h);
                keys[slot] = Some(idx);
            }
            size += 1;
            if size == threshold {
                let old = std::mem::take(&mut keys);
                cap = next_size(cap.saturating_mul(2));
                threshold = (cap as f64 * 0.5) as usize;
                keys = vec![None; cap as usize];
                for cell in old.into_iter().flatten() {
                    let Some(h) = hashes[cell] else { continue };
                    let s = find_slot(&keys, cap, h);
                    keys[s] = Some(cell);
                }
            }
        }
        keys.into_iter().flatten().collect()
    }

    /// The slot a key of hash `h` occupies in a table of `capacity` slots: the
    /// high half of the hash folded into the low half, masked to the table.
    pub fn group_slot(h: i32, capacity: usize) -> usize {
        let spread = h ^ ((h as u32) >> 16) as i32;
        (spread as usize) & (capacity - 1)
    }
}

/// What a query answers.
enum Answer {
    /// Of an `ASK`: whether there is a solution.
    Holds(bool),
    Solutions(Solutions),
    Graph(Vec<oxigraph::model::Triple>),
}

/// The rules `om query` or `om arq` evaluates a query by: its conventions, and what its tool
/// gets wrong in the release this process writes as.
fn rules(dialect: Dialect) -> Rules {
    let faults = if dialect == Dialect::Query {
        let values = Behaviour::QueryComputesOtherValues.is_reproduced();
        Faults {
            any_iri: Behaviour::QueryMakesAnyIri.is_reproduced(),
            any_language: Behaviour::QueryTakesAnyLanguage.is_reproduced(),
            rounds_to_an_integer: values,
            rounds_infinity: values,
            plain_integers: values,
            unsigned_years: values,
            substring_ends_early: values,
            ..Faults::default()
        }
    } else {
        let (terms, values) =
            (Behaviour::ArqMakesOtherTerms.is_reproduced(), Behaviour::ArqComputesOtherValues.is_reproduced());
        Faults {
            any_language: terms,
            date_time_of_a_part: terms,
            integers_out_of_range: terms,
            nan_is_true: values,
            substring_ends_early: values,
            rounds_to_an_integer: values,
            rounds_infinity: Behaviour::ArqRoundsInfinity.is_reproduced(),
            ..Faults::default()
        }
    };
    Rules { dialect, faults }
}

/// A query parsed the way owlmake evaluates every query: its text through
/// [`coerce_having_aliases`], and each `REGEX` and `REPLACE` in it evaluated by
/// owlmake ([`patterns`]).
/// [`Updated::apply`] parses an update the same way. No other path hands a query or an
/// update to the engine (`tests/architecture.rs`), so no command reads one
/// differently from another.
pub(crate) struct PreparedQuery {
    query: PreparedSparqlQuery,
    patterns: Arc<patterns::Patterns>,
    /// Whether the query names a graph: a `GRAPH` pattern, `FROM` or `FROM NAMED`.
    names_graphs: bool,
}

impl PreparedQuery {
    pub(crate) fn parse(sparql: &str) -> Result<PreparedQuery> {
        PreparedQuery::parse_by((parser(), rules(Dialect::Query)), sparql, |pattern| pattern)
    }

    /// The pattern of a `SELECT`. `None` for a query of another form.
    fn select_pattern(q: &Queryable, sparql: &str) -> Result<Option<GraphPattern>> {
        let query = q
            .reading()
            .0
            .parse_query(&coerce_having_aliases(sparql))
            .map_err(|e| anyhow!("SPARQL parse error: {e}"))?;
        Ok(match query {
            Query::Select { pattern, .. } => Some(pattern),
            _ => None,
        })
    }

    /// The query as `q` answers it, with `rewrite` applied to its pattern.
    fn parse_as(
        q: &Queryable,
        sparql: &str,
        rewrite: impl FnOnce(GraphPattern) -> GraphPattern,
    ) -> Result<PreparedQuery> {
        PreparedQuery::parse_by(q.reading(), sparql, rewrite)
    }

    fn parse_by(
        (parser, rules): (SparqlParser, Rules),
        sparql: &str,
        rewrite: impl FnOnce(GraphPattern) -> GraphPattern,
    ) -> Result<PreparedQuery> {
        let mut query = parser
            .parse_query(&coerce_having_aliases(sparql))
            .map_err(|e| anyhow!("SPARQL parse error: {e}"))?;
        let (Query::Select { pattern, dataset, .. }
        | Query::Construct { pattern, dataset, .. }
        | Query::Describe { pattern, dataset, .. }
        | Query::Ask { pattern, dataset, .. }) = &mut query;
        *pattern = rewrite(std::mem::take(pattern));
        let names_graphs = dataset.is_some() || has_graph_pattern(sparql);
        patterns::route_query(&mut query, rules).map_err(|why| anyhow!("{why}"))?;
        let patterns = Arc::new(patterns::Patterns::new(rules.dialect));
        let evaluator = SparqlEvaluator::new().with_rules(rules);
        Ok(PreparedQuery { query: patterns.register(evaluator).for_query(query), patterns, names_graphs })
    }

    /// Read the query's default graph from `graphs`, or from the union of
    /// every named graph when there are none to name.
    pub(crate) fn with_default_graph(mut self, graphs: Option<Vec<GraphName>>) -> PreparedQuery {
        match graphs {
            None => self.query.dataset_mut().set_default_graph_as_union(),
            Some(graphs) => self.query.dataset_mut().set_default_graph(graphs),
        }
        self
    }

    /// Evaluate the query against `store` and hand its results to `consume`.
    /// A malformed `REPLACE` replacement met on the way is the error, whatever
    /// `consume` made of the results.
    pub(crate) fn evaluate<T>(self, store: &Store, consume: impl FnOnce(QueryResults<'_>) -> Result<T>) -> Result<T> {
        let consumed = match self.query.on_store(store).execute() {
            Ok(results) => consume(results),
            Err(e) => Err(anyhow!("SPARQL error: {e}")),
        };
        self.patterns.finish()?;
        consumed
    }
}

/// Name each blank node an update made as the graph's own are named, `genid` and
/// a number ([`load_graph`]): the numbers after the graph's, in the order the
/// store reads the nodes back. An evaluation gives a node a random name, and
/// whatever puts nodes in the order of their names would answer differently each
/// time.
fn number_made_nodes(store: &Store) -> Result<()> {
    use oxigraph::model::{BlankNode, NamedOrBlankNode, Quad};
    let number = |b: &BlankNode| b.as_str().strip_prefix("genid").and_then(|n| n.parse::<u64>().ok());
    let mut last = 0;
    let mut stated_of_made: Vec<Quad> = Vec::new();
    for quad in store.iter() {
        let quad = quad.map_err(|e| anyhow!("reading the updated graph: {e}"))?;
        let nodes = [
            if let NamedOrBlankNode::BlankNode(b) = &quad.subject { Some(b) } else { None },
            if let Term::BlankNode(b) = &quad.object { Some(b) } else { None },
        ];
        let mut made = false;
        for node in nodes.into_iter().flatten() {
            match number(node) {
                Some(n) => last = last.max(n),
                None => made = true,
            }
        }
        if made {
            stated_of_made.push(quad);
        }
    }
    let mut names: std::collections::HashMap<BlankNode, BlankNode> = Default::default();
    let mut named = |b: BlankNode| {
        if number(&b).is_some() {
            return b;
        }
        let next = last + 1 + names.len() as u64;
        names.entry(b).or_insert_with(|| BlankNode::new_unchecked(format!("genid{next}"))).clone()
    };
    for quad in &stated_of_made {
        store.remove(quad).map_err(|e| anyhow!("naming the nodes an update made: {e}"))?;
    }
    let renamed: Vec<Quad> = stated_of_made
        .into_iter()
        .map(|quad| {
            let subject = match quad.subject {
                NamedOrBlankNode::BlankNode(b) => NamedOrBlankNode::BlankNode(named(b)),
                named => named,
            };
            let object = match quad.object {
                Term::BlankNode(b) => Term::BlankNode(named(b)),
                other => other,
            };
            Quad::new(subject, quad.predicate, object, quad.graph_name)
        })
        .collect();
    store.extend(renamed).map_err(|e| anyhow!("naming the nodes an update made: {e}"))
}

// ---------------------------------------------------------------------------
// Lexical scaffolding for reading a query as text
// ---------------------------------------------------------------------------

/// Whether `sparql` has a `GRAPH` pattern.
fn has_graph_pattern(sparql: &str) -> bool {
    let code = code_mask(sparql);
    let lower = sparql.to_ascii_lowercase();
    (0..lower.len()).any(|at| keyword_at(&lower, &code, at, "graph"))
}

/// Which byte positions of `sparql` are *code* — i.e. outside a string literal,
/// an `<IRI>` and a `#` comment.
///
/// Every rewrite below consults this, so a keyword or variable that happens to
/// appear inside a literal is never touched. IRIs are recognised BEFORE comments
/// on purpose: `<http://www.w3.org/2000/01/rdf-schema#label>` contains a `#`, and
/// treating that as a comment start would blank the rest of the line.
fn code_mask(sparql: &str) -> Vec<bool> {
    lexical_classes(sparql).into_iter().map(|c| c == Lexical::Code).collect()
}

/// What a byte of query text belongs to.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Lexical {
    Code,
    Iri,
    Comment,
    String,
}

/// The [`Lexical`] class of every byte of `sparql`.
fn lexical_classes(sparql: &str) -> Vec<Lexical> {
    let b = sparql.as_bytes();
    let mut mask = vec![Lexical::Code; b.len()];
    let mut i = 0usize;
    while i < b.len() {
        match b[i] {
            b'<' => {
                // IRIREF: `<` … `>` containing none of the excluded characters.
                // Anything else is the `<` comparison operator, left as code.
                let mut j = i + 1;
                let mut closed = false;
                while j < b.len() {
                    match b[j] {
                        b'>' => {
                            closed = true;
                            break;
                        }
                        b'<' | b'"' | b'{' | b'}' | b'|' | b'^' | b'`' | b'\\' => break,
                        c if c.is_ascii_whitespace() => break,
                        _ => j += 1,
                    }
                }
                if closed {
                    mask[i..=j].fill(Lexical::Iri);
                    i = j + 1;
                } else {
                    i += 1;
                }
            }
            b'#' => {
                while i < b.len() && b[i] != b'\n' {
                    mask[i] = Lexical::Comment;
                    i += 1;
                }
            }
            q @ (b'"' | b'\'') => {
                let long = i + 2 < b.len() && b[i + 1] == q && b[i + 2] == q;
                let mut j = i + if long { 3 } else { 1 };
                while j < b.len() {
                    if b[j] == b'\\' {
                        j += 2;
                        continue;
                    }
                    if b[j] == q {
                        if !long {
                            j += 1;
                            break;
                        }
                        if j + 2 < b.len() && b[j + 1] == q && b[j + 2] == q {
                            j += 3;
                            break;
                        }
                    }
                    if !long && b[j] == b'\n' {
                        break; // unterminated short string; stop at the line end
                    }
                    j += 1;
                }
                let end = j.min(b.len());
                mask[i..end].fill(Lexical::String);
                i = end;
            }
            _ => i += 1,
        }
    }
    mask
}

/// `sparql` with every `#` comment blanked to spaces, so each remaining byte
/// keeps its offset. What reads a query's text for its patterns reads this: a
/// comment is not part of the query, whatever words it holds.
pub(crate) fn without_comments(sparql: &str) -> String {
    let mut out = sparql.as_bytes().to_vec();
    for (byte, class) in out.iter_mut().zip(lexical_classes(sparql)) {
        // A continuation byte is blanked with its lead byte, so the text stays
        // valid UTF-8.
        if class == Lexical::Comment {
            *byte = b' ';
        }
    }
    String::from_utf8(out).expect("blanking whole comments keeps the text UTF-8")
}

/// Characters that can be part of a SPARQL name, for keyword word-boundary
/// tests. `:` and `?`/`$` are included so `ex:having` and `?order` are not
/// mistaken for the keywords.
fn is_ident_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b':' | b'?' | b'$')
}

/// Is the lowercased keyword `kw` present at code position `i`, as a whole token?
///
/// Callers walk BYTES, so `i` can land inside a multi-byte character (a non-ASCII
/// prefixed name, say); `is_char_boundary` keeps the slice below from panicking.
fn keyword_at(lower: &str, mask: &[bool], i: usize, kw: &str) -> bool {
    if !mask.get(i).copied().unwrap_or(false)
        || !lower.is_char_boundary(i)
        || !lower[i..].starts_with(kw)
    {
        return false;
    }
    let b = lower.as_bytes();
    let prev_ok = i == 0 || !is_ident_char(b[i - 1]);
    let after = i + kw.len();
    let next_ok = after >= b.len() || !is_ident_char(b[after]);
    prev_ok && next_ok
}

/// The index of the delimiter closing the one at `open` (`{`/`}` or `(`/`)`),
/// counting only code positions.
fn matching(b: &[u8], mask: &[bool], open: usize, close_ch: u8) -> Option<usize> {
    let open_ch = b[open];
    let mut depth = 0i32;
    for (i, &c) in b.iter().enumerate().skip(open) {
        if !mask[i] {
            continue;
        }
        if c == open_ch {
            depth += 1;
        } else if c == close_ch {
            depth -= 1;
            if depth == 0 {
                return Some(i);
            }
        }
    }
    None
}

/// Apply non-overlapping `(start, end, replacement)` edits to `s`.
fn apply_edits(s: &str, mut edits: Vec<(usize, usize, String)>) -> String {
    if edits.is_empty() {
        return s.to_string();
    }
    edits.sort_by_key(|(a, _, _)| *a);
    let mut out = String::with_capacity(s.len() + 32);
    let mut cursor = 0usize;
    for (a, b, rep) in edits {
        if a < cursor {
            continue; // overlapping edit; keep the earlier one
        }
        out.push_str(&s[cursor..a]);
        out.push_str(&rep);
        cursor = b;
    }
    out.push_str(&s[cursor..]);
    out
}

// ---------------------------------------------------------------------------
// HAVING over a SELECT-expression alias
// ---------------------------------------------------------------------------

/// Inline a SELECT-expression alias where the same query level's `HAVING` refers
/// to it: `(COUNT(?x) AS ?n) … HAVING (?n > 1)` becomes
/// `… HAVING ((COUNT(?x)) > 1)`.
///
/// SPARQL 1.1 evaluates HAVING before the projection's `Extend`, so strictly
/// `?n` is unbound there and oxigraph treats it that way: the comparison raises
/// an expression error, SPARQL turns "error" into "the group is filtered out",
/// and the query returns ZERO ROWS — a QC check that passes by doing nothing.
/// Curated queries are written to the lenient reading, where the alias resolves
/// against the SELECT clause.
///
/// This is exactly the shape of CL's and UBERON's
/// `label-synonym-polysemy-violation.sparql` (a live SPARQL validation check in
/// both) and of EFO's `multiple-label-violation.sparql`. An `ORDER BY` is evaluated
/// after the projection's `Extend` and sees the alias itself.
///
/// Aliases are resolved PER QUERY LEVEL: a subquery's aliases are only inlined
/// into that subquery's own modifiers, never into the enclosing query's.
pub fn coerce_having_aliases(sparql: &str) -> String {
    let bytes = sparql.as_bytes();
    let lower = sparql.to_ascii_lowercase();
    let mask = code_mask(sparql);
    let mut edits: Vec<(usize, usize, String)> = Vec::new();

    let mut i = 0usize;
    while i < bytes.len() {
        if !keyword_at(&lower, &mask, i, "select") {
            i += 1;
            continue;
        }
        let after = i + "select".len();
        i = after;

        // The projection runs from here to the dataset/WHERE clause.
        let Some(proj_end) = (after..bytes.len()).find(|&k| {
            mask[k]
                && (bytes[k] == b'{'
                    || keyword_at(&lower, &mask, k, "where")
                    || keyword_at(&lower, &mask, k, "from"))
        }) else {
            continue;
        };
        let aliases = select_aliases(sparql, &lower, &mask, after, proj_end);
        if aliases.is_empty() {
            continue;
        }

        // The group after the projection is this level's WHERE clause; the
        // solution modifiers run from its closing brace to the end of the level.
        let Some(open) = (proj_end..bytes.len()).find(|&k| mask[k] && bytes[k] == b'{') else {
            continue;
        };
        let Some(close) = matching(bytes, &mask, open, b'}') else { continue };
        // A level ends at the brace that closes the group enclosing it (a
        // subquery), or at the end of the string (the outermost query). Inline
        // data (`… VALUES ?x { … }`) also ends the modifier region.
        let end = (close + 1..bytes.len())
            .find(|&k| mask[k] && (bytes[k] == b'}' || bytes[k] == b'{'))
            .unwrap_or(bytes.len());
        // The HAVING alone: the GROUP BY before it and the ORDER BY after it keep
        // their own variables.
        let Some(start) = (close + 1..end).find(|&k| keyword_at(&lower, &mask, k, "having")) else {
            continue;
        };
        let end = (start..end).find(|&k| keyword_at(&lower, &mask, k, "order")).unwrap_or(end);
        collect_alias_edits(bytes, &mask, start, end, &aliases, &mut edits);
    }
    apply_edits(sparql, edits)
}

/// A byte of a variable's name.
fn is_name_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// The `(<expr> AS ?alias)` bindings of one SELECT clause, as `(alias, expr)`.
fn select_aliases(
    sparql: &str,
    lower: &str,
    mask: &[bool],
    start: usize,
    end: usize,
) -> Vec<(String, String)> {
    let b = sparql.as_bytes();
    let mut out = Vec::new();
    let mut i = start;
    while i < end {
        if !mask[i] || b[i] != b'(' {
            i += 1;
            continue;
        }
        let Some(close) = matching(b, mask, i, b')') else { break };
        if close >= end {
            break;
        }
        // The LAST top-level `AS` in the group separates expression from alias.
        let mut depth = 0i32;
        let mut as_at = None;
        for k in i + 1..close {
            if !mask[k] {
                continue;
            }
            match b[k] {
                b'(' => depth += 1,
                b')' => depth -= 1,
                _ if depth == 0 && keyword_at(lower, mask, k, "as") => as_at = Some(k),
                _ => {}
            }
        }
        if let Some(as_at) = as_at {
            let expr = sparql[i + 1..as_at].trim();
            let rest = &sparql[as_at + 2..close];
            let name = rest.trim();
            if !expr.is_empty()
                && (name.starts_with('?') || name.starts_with('$'))
                && name[1..].bytes().all(is_name_char)
                && name.len() > 1
            {
                out.push((name[1..].to_string(), expr.to_string()));
            }
        }
        i = close + 1;
    }
    out
}

/// Record a substitution for every `?alias`/`$alias` occurrence in `[start, end)`.
fn collect_alias_edits(
    b: &[u8],
    mask: &[bool],
    start: usize,
    end: usize,
    aliases: &[(String, String)],
    edits: &mut Vec<(usize, usize, String)>,
) {
    let mut i = start;
    while i < end {
        if !mask[i] || (b[i] != b'?' && b[i] != b'$') {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        while j < end && is_name_char(b[j]) {
            j += 1;
        }
        let name = std::str::from_utf8(&b[i + 1..j]).unwrap_or("");
        if let Some((_, expr)) = aliases.iter().find(|(a, _)| a == name) {
            edits.push((i, j, format!("({expr})")));
        }
        i = j.max(i + 1);
    }
}

// ---------------------------------------------------------------------------
// Solution modifiers
// ---------------------------------------------------------------------------

/// What a query says about grouping and ordering its solutions, read from the
/// parsed query — so a keyword in a comment, a string literal or an IRI is never
/// taken for a clause.
#[derive(Default)]
pub(crate) struct SolutionModifiers {
    /// Whether the query has an `ORDER BY` of its own. A subquery's is not.
    pub sorts: bool,
    /// Whether the query or any subquery of it has an `ORDER BY`.
    pub sorts_anywhere: bool,
    /// Whether a subquery keeps some of its rows and no others, which the order they
    /// come in decides.
    pub cut_inside: bool,
    /// Whether the query groups its solutions: it has a `GROUP BY` of its own, or
    /// an aggregate, which without one is of a single implicit group.
    pub groups: bool,
    /// Whether a `HAVING`, or a `VALUES` after the query, may leave groups out.
    pub filters_groups: bool,
    /// Whether the order of a group's solutions shows in what they come to: in a
    /// `GROUP_CONCAT` or a `SAMPLE`, and in a `MIN` or a `MAX` of values that compare in a
    /// circle.
    pub accumulates: bool,
    /// Whether the query is a `SELECT DISTINCT`.
    pub distinct: bool,
    /// Whether the query is a `SELECT REDUCED`.
    pub reduced: bool,
    /// How many rows its `OFFSET` passes over.
    pub offset: usize,
    /// How many rows its `LIMIT` keeps.
    pub limit: Option<usize>,
}

/// A query's own `GROUP BY`.
struct OwnGroup<'a> {
    /// The solutions it groups.
    solutions: &'a GraphPattern,
    /// The variables it groups them on.
    keys: &'a [Variable],
    /// What it works out of each group.
    aggregates: &'a [(Variable, spargebra::algebra::AggregateExpression)],
    /// Whether a `HAVING`, or a `VALUES` after the query, may leave groups out.
    filtered: bool,
}

/// The query's own `GROUP BY`, from what its projection reads: the SELECT
/// bindings, the trailing VALUES join and the HAVING filter wrap the group. A
/// projection among them belongs to a subquery.
fn own_group(mut read: &GraphPattern) -> Option<OwnGroup<'_>> {
    let mut filtered = false;
    loop {
        read = match read {
            GraphPattern::Extend { inner, .. } => inner,
            GraphPattern::Filter { inner, .. } => {
                filtered = true;
                inner
            }
            GraphPattern::Join { left, right } if matches!(**right, GraphPattern::Values { .. }) => {
                filtered = true;
                left
            }
            GraphPattern::Group { inner, variables, aggregates } => {
                return Some(OwnGroup { solutions: inner, keys: variables, aggregates, filtered })
            }
            _ => return None,
        };
    }
}

/// A query's pattern without its `DISTINCT`, `OFFSET` and `LIMIT`.
fn every_row(mut pattern: GraphPattern) -> GraphPattern {
    while let GraphPattern::Slice { inner, .. } | GraphPattern::Distinct { inner } | GraphPattern::Reduced { inner } =
        pattern
    {
        pattern = *inner;
    }
    pattern
}

/// The template of a `CONSTRUCT`, its patterns in the order the query writes them.
pub(crate) fn construct_template(sparql: &str) -> Option<Vec<spargebra::term::TriplePattern>> {
    match parser().parse_query(sparql).ok()? {
        Query::Construct { template, .. } => Some(order::in_order_written(template)),
        _ => None,
    }
}

/// The [`SolutionModifiers`] of `sparql`. A text that is not a query has none.
pub(crate) fn solution_modifiers(sparql: &str) -> SolutionModifiers {
    // Parsed as it stands, without the rewrite that inlines a SELECT alias into
    // `ORDER BY`: the condition is wanted as the query wrote it.
    let Ok(query) = parser().parse_query(sparql) else {
        return SolutionModifiers::default();
    };
    let (Query::Select { pattern, .. }
    | Query::Construct { pattern, .. }
    | Query::Describe { pattern, .. }
    | Query::Ask { pattern, .. }) = &query;
    modifiers_of(pattern)
}

/// Whether `is` holds of `pattern` or of a part of it, a subquery's among them.
fn any_part(pattern: &GraphPattern, is: &impl Fn(&GraphPattern) -> bool) -> bool {
    is(pattern)
        || match pattern {
            GraphPattern::Join { left, right }
            | GraphPattern::LeftJoin { left, right, .. }
            | GraphPattern::Lateral { left, right }
            | GraphPattern::Union { left, right }
            | GraphPattern::Minus { left, right } => any_part(left, is) || any_part(right, is),
            GraphPattern::Filter { inner, .. }
            | GraphPattern::Graph { inner, .. }
            | GraphPattern::Extend { inner, .. }
            | GraphPattern::OrderBy { inner, .. }
            | GraphPattern::Project { inner, .. }
            | GraphPattern::Distinct { inner }
            | GraphPattern::Reduced { inner }
            | GraphPattern::Slice { inner, .. }
            | GraphPattern::Group { inner, .. }
            | GraphPattern::Service { inner, .. } => any_part(inner, is),
            GraphPattern::Bgp { .. } | GraphPattern::Path { .. } | GraphPattern::Values { .. } => false,
        }
}

/// The IRIs a query names, and whether it follows the statements of the graph itself: by a
/// property path, or to describe a node.
fn named_in(sparql: &str, spell: fn(&str) -> String) -> (Vec<String>, bool) {
    let parser = parser().with_language_tags(spell);
    // What is wrong with one that does not parse is told where it is answered.
    let Ok(query) = parser.parse_query(&coerce_having_aliases(sparql)) else { return Default::default() };
    let (Query::Select { pattern, .. }
    | Query::Construct { pattern, .. }
    | Query::Describe { pattern, .. }
    | Query::Ask { pattern, .. }) = &query;
    let follows = matches!(query, Query::Describe { .. })
        || any_part(pattern, &|part| matches!(part, GraphPattern::Path { .. }));
    let written = query.to_string();
    let iris = written.split('<').skip(1).filter_map(|rest| Some(rest.split_once('>')?.0.to_string()));
    (iris.collect(), follows)
}

/// The [`SolutionModifiers`] of a query's pattern, or a subquery's.
fn modifiers_of(pattern: &GraphPattern) -> SolutionModifiers {
    let sorts_anywhere = any_part(pattern, &|p| matches!(p, GraphPattern::OrderBy { .. }));
    let mut out = SolutionModifiers { sorts_anywhere, ..Default::default() };
    // The query's own modifiers wrap its WHERE clause in a fixed nesting,
    // outermost first: slice, distinct, the projection, the order, then the
    // group ([`own_group`]).
    let mut p = pattern;
    if let GraphPattern::Slice { inner, start, length } = p {
        (out.offset, out.limit) = (*start, *length);
        p = inner;
    }
    if let GraphPattern::Distinct { inner } | GraphPattern::Reduced { inner } = p {
        out.distinct = matches!(p, GraphPattern::Distinct { .. });
        out.reduced = !out.distinct;
        p = inner;
    }
    out.cut_inside = any_part(p, &|p| matches!(p, GraphPattern::Slice { .. } | GraphPattern::Reduced { .. }));
    let GraphPattern::Project { inner, .. } = p else { return out };
    p = inner;
    if let GraphPattern::OrderBy { inner, .. } = p {
        out.sorts = true;
        p = inner;
    }
    if let Some(group) = own_group(p) {
        out.groups = true;
        out.filters_groups = group.filtered;
        out.accumulates = group.aggregates.iter().any(|(_, a)| {
            use spargebra::algebra::{AggregateExpression as A, AggregateFunction as F};
            matches!(a, A::FunctionCall { name: F::GroupConcat { .. } | F::Sample | F::Min | F::Max, .. })
        });
    }
    out
}

// ---------------------------------------------------------------------------
// Query form
// ---------------------------------------------------------------------------

/// The four SPARQL query forms, which settle the default output format when
/// neither `--format` nor the output path's extension does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum QueryForm {
    Select,
    Ask,
    Construct,
    Describe,
}

/// The form of `sparql`: the word after its prologue. A text that has none of the
/// four there is no query, and is told so by whatever reads it as a `SELECT`.
pub fn query_form(sparql: &str) -> QueryForm {
    let form = &sparql[SparqlParser::new().parse_prologue(sparql).end..];
    let form = &form[..form.bytes().take_while(u8::is_ascii_alphabetic).count()];
    match form.to_ascii_lowercase().as_str() {
        "ask" => QueryForm::Ask,
        "construct" => QueryForm::Construct,
        "describe" => QueryForm::Describe,
        _ => QueryForm::Select,
    }
}

/// A `CONSTRUCT` rewritten to `SELECT` the solutions its template is filled in from.
/// `None` for a query of another form.
pub(crate) fn construct_as_select(sparql: &str) -> Option<String> {
    if query_form(sparql) != QueryForm::Construct {
        return None;
    }
    let at = SparqlParser::new().parse_prologue(sparql).end;
    let after = at + "construct".len();
    let mask = code_mask(sparql);
    let bytes = sparql.as_bytes();
    let next = (after..bytes.len()).find(|&i| mask[i] && !bytes[i].is_ascii_whitespace())?;
    // `CONSTRUCT WHERE { … }` has its pattern for a template.
    let pattern = if bytes[next] == b'{' { matching(bytes, &mask, next, b'}')? + 1 } else { after };
    Some(format!("{}SELECT * {}", &sparql[..at], &sparql[pattern..]))
}

/// Whether the query's own `SELECT` shows every variable: `SELECT *`.
fn selects_all(sparql: &str) -> bool {
    shows_all(sparql).first().copied().unwrap_or(false)
}

/// Whether each subquery is a `SELECT *`. `None` where some are and others are not.
fn subqueries_select_all(sparql: &str) -> Option<bool> {
    let subqueries: Vec<bool> = shows_all(sparql).into_iter().skip(1).collect();
    let all = subqueries.iter().all(|all| *all);
    (all || !subqueries.contains(&true)).then_some(all)
}

/// Whether each `SELECT` of a query shows every variable, in the order of the text.
fn shows_all(sparql: &str) -> Vec<bool> {
    let lower = sparql.to_ascii_lowercase();
    let mask = code_mask(sparql);
    let selects = (0..sparql.len()).filter(|&i| keyword_at(&lower, &mask, i, "select"));
    selects
        .map(|select| {
            let shows = lower[select + "select".len()..].trim_start();
            let shows = shows.strip_prefix("distinct").or_else(|| shows.strip_prefix("reduced")).unwrap_or(shows);
            shows.trim_start().starts_with('*')
        })
        .collect()
}

/// The answer to a query as a table of texts, each distinct one held once.
pub struct QueryTable {
    pub columns: Vec<String>,
    /// What the cells hold: each text as it is, and in SPARQL-TSV form (see
    /// [`term_to_tsv`]), which is empty where the answer is not that of a SELECT.
    texts: Vec<(String, String)>,
    /// Row by row, the text of each column by its place in `texts`; [`UNBOUND`] for none.
    cells: Vec<u32>,
    len: usize,
    /// Whether the result is a SELECT solution sequence. A SELECT that matched nothing
    /// still gets the SPARQL-TSV header (`?var`), which the answer of an ASK never does.
    pub select: bool,
}

impl QueryTable {
    /// The table of a SELECT.
    fn of(columns: Vec<String>, texts: Vec<(String, String)>, cells: Vec<u32>, len: usize) -> QueryTable {
        QueryTable { columns, texts, cells, len, select: true }
    }

    /// The table of a query of another form.
    fn of_texts(columns: Vec<String>, rows: Vec<Vec<String>>) -> QueryTable {
        let len = rows.len();
        let texts: Vec<_> = rows.into_iter().flatten().map(|text| (text, String::new())).collect();
        QueryTable { columns, cells: (0..texts.len() as u32).collect(), texts, len, select: false }
    }

    /// How many rows there are.
    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// The cells of a row, each as it is and in SPARQL-TSV form. Both are empty for a
    /// variable the row leaves unbound.
    pub fn row(&self, at: usize) -> impl Iterator<Item = (&str, &str)> {
        let width = self.columns.len();
        self.cells[at * width..(at + 1) * width].iter().map(|&cell| {
            self.texts.get(cell as usize).map_or(("", ""), |(plain, tsv)| (plain.as_str(), tsv.as_str()))
        })
    }

    /// The rows, each cell as it is.
    pub fn rows(&self) -> Vec<Vec<&str>> {
        (0..self.len).map(|at| self.row(at).map(|(plain, _)| plain).collect()).collect()
    }

    /// The rows of a SELECT, each cell in SPARQL-TSV form. None for a query of another form.
    pub fn tsv_rows(&self) -> Vec<Vec<&str>> {
        let rows = if self.select { self.len } else { 0 };
        (0..rows).map(|at| self.row(at).map(|(_, tsv)| tsv).collect()).collect()
    }

    /// The rows as `{column: value}` maps — the record form the language
    /// bindings turn into DataFrames. Empty cells are omitted from a row's map.
    pub fn records(&self) -> Vec<std::collections::BTreeMap<String, String>> {
        (0..self.len)
            .map(|at| {
                let cells = self.columns.iter().zip(self.row(at)).filter(|(_, (v, _))| !v.is_empty());
                cells.map(|(c, (v, _))| (c.clone(), v.to_string())).collect()
            })
            .collect()
    }

    /// Name every blank node for the position it first appears at.
    ///
    /// A blank node has no name of its own — the one the store holds is an artefact of
    /// how the document was read. What reaches the file is the order the rows mention
    /// it in, so a result that returns a blank node says the same thing every time it
    /// is run, whatever the store called it.
    pub(crate) fn renumber_blank_nodes(&mut self) {
        // A cell's solution-table form tells a node from a text that reads as one.
        let mut unnamed: Vec<bool> = self.texts.iter().map(|(_, tsv)| tsv.starts_with("_:")).collect();
        let mut named = 0;
        for &cell in &self.cells {
            let Some(unnamed) = unnamed.get_mut(cell as usize) else { continue };
            if std::mem::take(unnamed) {
                let name = format!("_:b{named}");
                self.texts[cell as usize] = (name.clone(), name);
                named += 1;
            }
        }
    }

    /// Render as TSV (default) or CSV.
    pub fn render(&self, csv: bool) -> String {
        let sep = if csv { "," } else { "\t" };
        // CSV output terminates every line with CRLF (RFC 4180); TSV output uses a
        // bare LF. So OBA's `tmp/simple_seed.txt` and `tmp/ontologyterms.txt` —
        // both built by `query -f csv` and then `cat | sort | uniq` — are CRLF
        // files, while every `-f tsv` report is not.
        let nl = if csv { "\r\n" } else { "\n" };
        let mut out = String::new();
        if csv || !self.select {
            out.push_str(&self.columns.join(sep));
        } else {
            // The SPARQL-TSV header names each variable with its `?`. MONDO's
            // report recipes strip it again with `sed -i 's/[?]//g'`, which only
            // makes sense because it is there.
            let hdr: Vec<String> = self.columns.iter().map(|c| format!("?{c}")).collect();
            out.push_str(&hdr.join(sep));
        }
        out.push_str(nl);
        for at in 0..self.len {
            for (column, (plain, tsv)) in self.row(at).enumerate() {
                if column > 0 {
                    out.push_str(sep);
                }
                match csv {
                    // An empty text is written as one, where an unbound variable leaves
                    // its cell empty.
                    true if plain.is_empty() && !tsv.is_empty() => out.push_str("\"\""),
                    true => out.push_str(&escape_csv(plain)),
                    false => out.push_str(if self.select { tsv } else { plain }),
                }
            }
            out.push_str(nl);
        }
        out
    }
}

fn escape_csv(s: &str) -> Cow<'_, str> {
    // CSV quoting: quote on `"`, `,`, CR or LF, doubling any `"`.
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\"")).into()
    } else {
        s.into()
    }
}

/// Validate that the SPARQL string is parseable (so callers can fail fast).
pub fn check_query(sparql: &str) -> Result<()> {
    PreparedQuery::parse(sparql).map(|_| ())
}

#[cfg(test)]
mod having_alias_tests {
    use super::*;

    /// The exact shape of CL's / UBERON's `label-synonym-polysemy-violation.sparql`
    /// (a live SPARQL validation check in both): the alias is bound in a SUBQUERY's
    /// projection and referenced by that subquery's HAVING.
    #[test]
    fn inlines_a_subquery_having_alias() {
        let q = r#"PREFIX owl: <http://www.w3.org/2002/07/owl#>
SELECT ?entity ?property ?value WHERE {
  { SELECT DISTINCT ?iname (COUNT(DISTINCT ?entity) AS ?cnt) WHERE {
      ?entity ?property ?name .
      BIND(UCASE((?name)) AS ?iname)
    } GROUP BY ?iname HAVING (?cnt > 1)
  }
  ?entity ?property ?value .
} ORDER BY ?entity"#;
        let out = coerce_having_aliases(q);
        assert!(
            out.contains("HAVING ((COUNT(DISTINCT ?entity)) > 1)"),
            "alias not inlined: {out}"
        );
        // The OUTER query has no aliases, so its ORDER BY is untouched.
        assert!(out.ends_with("ORDER BY ?entity"));
        // The projection itself keeps the alias — only the modifiers are rewritten.
        assert!(out.contains("(COUNT(DISTINCT ?entity) AS ?cnt)"));
        // And the rewrite is still a legal query.
        assert!(SparqlEvaluator::new().parse_query(&out).is_ok(), "{out}");
    }

    /// EFO's `multiple-label-violation.sparql`: top-level query, lowercase `as`,
    /// a space between the aggregate name and its bracket.
    #[test]
    fn inlines_a_top_level_having_alias() {
        let q = "SELECT ?cls (COUNT (DISTINCT ?label) as ?label_count)\nWHERE\n{\n  ?cls \
                 <http://www.w3.org/2000/01/rdf-schema#label> ?label .\n}\nGROUP BY ?cls \
                 ?label\nHAVING (?label_count > 1)";
        let out = coerce_having_aliases(q);
        assert!(out.ends_with("HAVING ((COUNT (DISTINCT ?label)) > 1)"), "{out}");
        // GROUP BY sits before HAVING and must keep its own variables.
        assert!(out.contains("GROUP BY ?cls ?label"));
        assert!(SparqlEvaluator::new().parse_query(&out).is_ok(), "{out}");
    }

    /// An `ORDER BY` sees the alias itself.
    #[test]
    fn an_order_by_keeps_its_alias() {
        let q = "SELECT ?s (COUNT(?o) AS ?n) WHERE { ?s ?p ?o } GROUP BY ?s HAVING (?n > 1) ORDER BY DESC(?n)";
        let out = coerce_having_aliases(q);
        assert!(out.ends_with("HAVING ((COUNT(?o)) > 1) ORDER BY DESC(?n)"), "{out}");
    }

    /// A subquery alias must not leak into the ENCLOSING level's modifiers.
    #[test]
    fn keeps_levels_apart() {
        let q = "SELECT ?s WHERE { { SELECT ?s (COUNT(?o) AS ?n) WHERE { ?s ?p ?o } \
                 GROUP BY ?s HAVING (?n > 1) } } ORDER BY ?n";
        let out = coerce_having_aliases(q);
        assert!(out.contains("HAVING ((COUNT(?o)) > 1)"), "{out}");
        assert!(out.ends_with("ORDER BY ?n"), "{out}");
    }

    /// The scanners walk bytes, so a multi-byte character anywhere in the query
    /// must not put a slice mid-character.
    #[test]
    fn survives_non_ascii_text() {
        let q = "SELECT ?s (COUNT(?o) AS ?n) WHERE { ?s ?p \"β-catenin — αβ\" . ?s ?p ?o } \
                 GROUP BY ?s HAVING (?n > 1)";
        let out = coerce_having_aliases(q);
        assert!(out.contains("HAVING ((COUNT(?o)) > 1)"), "{out}");
        assert_eq!(query_form(q), QueryForm::Select);
    }

    #[test]
    fn leaves_a_plain_query_alone() {
        for q in [
            "SELECT ?s WHERE { ?s ?p ?o } ORDER BY ?s",
            "SELECT * WHERE { ?s ?p ?o }",
            // `HAVING` inside a literal, and a `#` inside an IRI, must not confuse
            // the scanner.
            "SELECT ?s WHERE { ?s <http://x.org/a#b> \"HAVING (?n > 1)\" }",
        ] {
            assert_eq!(coerce_having_aliases(q), q);
        }
    }

    /// Evaluated end to end: without the rewrite this returns no rows at all.
    #[test]
    fn having_alias_actually_yields_rows() {
        let store = Store::new().unwrap();
        store
            .load_from_slice(
                oxigraph::io::RdfParser::from_format(oxigraph::io::RdfFormat::NTriples),
                b"<http://x/1> <http://x/p> \"a\" .\n\
                  <http://x/1> <http://x/p> \"b\" .\n\
                  <http://x/2> <http://x/p> \"c\" .\n" as &[u8],
            )
            .unwrap();
        let q = Queryable {
            store: crate::Behind::new(store),
            order: Default::default(),
            name: String::new(),
            union_of: Vec::new(),
            by_name: Default::default(),
            prefixes: Vec::new(),
            tables: None,
        };
        let sparql = "SELECT ?s (COUNT(?o) AS ?n) WHERE { ?s <http://x/p> ?o } \
                      GROUP BY ?s HAVING (?n > 1)";
        assert_eq!(q.count(sparql).unwrap(), 1);
    }
}

#[cfg(test)]
mod tsv_literal_tests {
    use super::*;

    fn tsv(value: &str, dt: &str) -> String {
        let lit = oxigraph::model::Literal::new_typed_literal(
            value,
            oxigraph::model::NamedNode::new(dt).unwrap(),
        );
        term_to_tsv(&Term::Literal(lit))
    }

    /// EFO `reports/class-count-by-prefix.tsv` and MONDO
    /// `report-reason-paper-ct-xrefs-by-source.tsv` both end their rows with a
    /// BARE count.
    #[test]
    fn numeric_and_boolean_literals_lose_their_datatype() {
        assert_eq!(tsv("2", "http://www.w3.org/2001/XMLSchema#integer"), "2");
        assert_eq!(tsv("-17", "http://www.w3.org/2001/XMLSchema#integer"), "-17");
        assert_eq!(tsv("1.5", "http://www.w3.org/2001/XMLSchema#decimal"), "1.5");
        assert_eq!(tsv("1e3", "http://www.w3.org/2001/XMLSchema#double"), "1e3");
        assert_eq!(tsv("true", "http://www.w3.org/2001/XMLSchema#boolean"), "true");
    }

    /// …but only when the lexical form is a legal Turtle abbreviation, and never
    /// for a datatype that has no short form at all. MONDO's
    /// `report-obsoletioncandidates-withcomment.tsv` keeps `^^<…#anyURI>`.
    #[test]
    fn everything_else_keeps_its_form() {
        assert_eq!(tsv("a\u{c}\t\u{8}", "http://www.w3.org/2001/XMLSchema#string"), "\"a\\f\\t\u{8}\"");
        assert_eq!(
            tsv("https://x/1", "http://www.w3.org/2001/XMLSchema#anyURI"),
            "\"https://x/1\"^^<http://www.w3.org/2001/XMLSchema#anyURI>"
        );
        // decimal without a '.' and double without an exponent are not abbreviated
        // (they would read back as an integer).
        assert_eq!(
            tsv("2", "http://www.w3.org/2001/XMLSchema#decimal"),
            "\"2\"^^<http://www.w3.org/2001/XMLSchema#decimal>"
        );
        assert_eq!(
            tsv("1.5", "http://www.w3.org/2001/XMLSchema#double"),
            "\"1.5\"^^<http://www.w3.org/2001/XMLSchema#double>"
        );
        assert_eq!(
            tsv("TRUE", "http://www.w3.org/2001/XMLSchema#boolean"),
            "\"TRUE\"^^<http://www.w3.org/2001/XMLSchema#boolean>"
        );
        // Neither is a datatype derived from xsd:integer.
        assert_eq!(
            tsv("16093", "http://www.w3.org/2001/XMLSchema#int"),
            "\"16093\"^^<http://www.w3.org/2001/XMLSchema#int>"
        );
        // xsd:string stays quoted but drops the datatype (EFO basic-report.tsv).
        assert_eq!(tsv("a b", "http://www.w3.org/2001/XMLSchema#string"), "\"a b\"");
    }

    /// A SELECT that matched nothing still gets the `?var` TSV header — the
    /// header is a property of the query form, not of the row count.
    #[test]
    fn zero_row_select_keeps_the_sparql_tsv_header() {
        let empty = Solutions::of(vec!["cls".into(), "n".into()]).table();
        assert_eq!(empty.render(false), "?cls\t?n\n");
        assert_eq!(empty.render(true), "cls,n\r\n");
    }
}

#[cfg(test)]
mod solution_modifier_tests {
    use super::{literal_value_hash, selects_all, solution_modifiers, without_comments};

    #[test]
    fn a_number_of_any_size_has_a_hash() {
        let hash = |value: &str, datatype: &str| {
            literal_value_hash(value, &format!("http://www.w3.org/2001/XMLSchema#{datatype}"), false)
        };
        let node = |h: i32| Some(h.wrapping_mul(31));
        assert_eq!(hash("5", "integer"), node(5));
        assert_eq!(hash("-5000000000", "integer"), node(-705032704 ^ -2));
        assert_eq!(hash("4294967296", "decimal"), node(1));
        assert_eq!(hash("18446744073709551616", "integer"), node(31 * 31));
        assert_eq!(hash("-18446744073709551616", "integer"), node(-31 * 31));
        assert_eq!(hash("340282366920938463463374607431768211456", "integer"), node(31 * 31 * 31 * 31));
        assert_eq!(hash("1844674407370955161.60", "decimal"), node(31 * 31 * 31 + 1));
        assert_eq!(hash("", "integer"), None);
        assert_eq!(hash("1x", "decimal"), None);
    }

    #[test]
    fn a_select_of_everything_is_told_by_its_star() {
        assert!(selects_all("PREFIX : <http://x/select>\nSELECT DISTINCT * WHERE { ?s ?p ?o }"));
        assert!(selects_all("select*{ ?s ?p ?o }"));
        assert!(!selects_all("SELECT ?s { { SELECT * { ?s ?p ?o } } }"));
        assert!(!selects_all("SELECT (COUNT(*) AS ?n) { ?s ?p ?o }"));
    }

    #[test]
    fn the_order_is_the_querys_own_clause() {
        let sorts = |sparql: &str| solution_modifiers(sparql).sorts;
        assert!(sorts("SELECT ?s WHERE { ?s ?p ?o } ORDER BY ?s DESC(?o) LIMIT 3"));
        assert!(sorts("# it's\nSELECT ?s WHERE { ?s ?p \"Crohn's\" } ORDER BY ?s"));
        assert!(sorts("SELECT DISTINCT ?s WHERE { ?s ?p ?o } ORDER BY UCASE(STR(?s)) ?o"));
        assert!(sorts("CONSTRUCT { ?s ?p ?o } WHERE { ?s ?p ?o } ORDER BY ?s"));
        assert!(!sorts("SELECT ?s WHERE { ?s ?p ?o }\n# ORDER BY ?s"));
        assert!(!sorts("SELECT ?s WHERE { ?s ?p \"} ORDER BY ?s\" }"));
        assert!(!sorts("SELECT ?s WHERE { ?s <http://x/ORDER%20BY> ?o }"));
    }

    #[test]
    fn a_subquerys_clauses_are_not_the_querys_own() {
        let sub = "SELECT ?s WHERE { { SELECT ?s (COUNT(?o) AS ?n) WHERE { ?s ?p ?o } GROUP BY ?s ORDER BY ?n } }";
        let m = solution_modifiers(sub);
        assert!(!m.sorts);
        assert!(m.sorts_anywhere);
        assert!(!m.groups && !m.cut_inside);
        let filtered = "SELECT ?s WHERE { { SELECT ?s WHERE { ?s ?p ?o } GROUP BY ?s } FILTER(isIRI(?s)) }";
        assert!(!solution_modifiers(filtered).groups);
        assert!(!solution_modifiers(filtered).sorts_anywhere);
    }

    #[test]
    fn a_query_groups_by_a_clause_or_an_aggregate_of_its_own() {
        let groups = |q: &str| solution_modifiers(q).groups;
        assert!(groups("SELECT ?b (COUNT(?o) AS ?n) WHERE { ?a ?b ?o } GROUP BY ?b HAVING (COUNT(?o) > 1) ORDER BY ?n LIMIT 5"));
        assert!(groups("SELECT ?s (COUNT(?o) AS ?n) WHERE { ?s ?p ?o } GROUP BY ?s VALUES ?s { <http://x/a> }"));
        assert!(groups("SELECT (COUNT(?o) AS ?n) WHERE { ?s ?p ?o }"));
        assert!(!groups("# group by ?s\nSELECT ?s WHERE { ?s ?p \"GROUP BY ?s\" }"));
    }

    #[test]
    fn what_leaves_groups_and_rows_out() {
        const GROUPED: &str = "(COUNT(?o) AS ?n) WHERE { ?s ?p ?o } GROUP BY ?s";
        let m = solution_modifiers(&format!("SELECT DISTINCT ?s {GROUPED} HAVING (COUNT(?o) > 1) LIMIT 5 OFFSET 2"));
        assert!(m.filters_groups && m.distinct && !m.reduced);
        assert_eq!((m.offset, m.limit), (2, Some(5)));
        let m = solution_modifiers(&format!("SELECT REDUCED ?s {GROUPED}"));
        assert!(m.reduced && !m.distinct && !m.filters_groups);
        assert_eq!((m.offset, m.limit), (0, None));
        // A subquery's are not the query's own.
        let m = solution_modifiers(&format!("SELECT ?s WHERE {{ {{ SELECT DISTINCT ?s {GROUPED} LIMIT 5 }} }}"));
        assert!(!m.distinct && m.limit.is_none() && m.cut_inside);
    }

    #[test]
    fn comments_are_blanked_in_place() {
        let q = "# it's a “note”\nSELECT ?s WHERE { ?s <http://x/a#b> \"a # b\" } # tail";
        let out = without_comments(q);
        assert_eq!(out.len(), q.len());
        assert_eq!(out.trim_start(), "SELECT ?s WHERE { ?s <http://x/a#b> \"a # b\" }       ");
    }
}

#[cfg(test)]
mod query_form_tests {
    use super::{query_form, QueryForm};

    #[test]
    fn skips_the_prologue_comments_and_literals() {
        assert_eq!(
            query_form("# a SELECT comment\nPREFIX x: <http://x/>\nASK { ?s ?p ?o }"),
            QueryForm::Ask
        );
        assert_eq!(
            query_form("PREFIX select: <http://x.org/ask#>\nCONSTRUCT { ?s ?p ?o } WHERE {}"),
            QueryForm::Construct
        );
        assert_eq!(query_form("SELECT ?s WHERE { ?s ?p ?o }"), QueryForm::Select);
        assert_eq!(query_form("DESCRIBE <http://x/1>"), QueryForm::Describe);
    }
}

#[cfg(test)]
mod jena_order_tests {
    use super::jena_order::*;

    #[test]
    fn java_string_hash_matches_the_jvm() {
        // The hashes of "", "a" and "abc" under `h = h * 31 + unit`.
        assert_eq!(java_string_hash(""), 0);
        assert_eq!(java_string_hash("a"), 97);
        assert_eq!(java_string_hash("abc"), 96354);
        // A code unit, not a byte: an en dash counts once, not three times, and
        // a character above the Basic Multilingual Plane counts as its two
        // surrogates.
        assert_eq!(java_string_hash("\u{2013}"), 8211);
        assert_eq!(java_string_hash("a\u{2013}b"), 347856);
        assert_eq!(java_string_hash("\u{1d49c}"), 1772295);
    }

    #[test]
    fn capacity_follows_jena_growth() {
        assert_eq!(capacity_for(8), None); // still a flat array
        assert_eq!(capacity_for(9), None); // nine still fits the array
        // The tenth triple builds the table out of the nine already there, and
        // arriving into a table sized for nine grows it at once.
        assert_eq!(capacity_for(10), Some(79));
        assert_eq!(capacity_for(39), Some(79));
        assert_eq!(capacity_for(40), Some(307));
        assert_eq!(capacity_for(153), Some(307));
        assert_eq!(capacity_for(154), Some(617));
    }

    /// The case a committed report exercises: MONDO_0008002's three
    /// `IAO:0000233` values come out 9764, 5219, 9285 — neither document order
    /// nor sorted, but ascending by slot at capacity 79.
    #[test]
    fn reproduces_jenas_group_concat_order() {
        let s = node_hash("http://purl.obolibrary.org/obo/MONDO_0008002");
        let p = node_hash("http://purl.obolibrary.org/obo/IAO_0000233");
        let base = "https://github.com/monarch-initiative/mondo/issues/";
        let mut v: Vec<(&str, i32)> = ["5219", "9285", "9764"]
            .iter()
            .map(|n| (*n, slot(s, p, node_hash(&format!("{base}{n}")), 79)))
            .collect();
        v.sort_by_key(|(_, k)| *k);
        assert_eq!(v.iter().map(|(n, _)| *n).collect::<Vec<_>>(), vec!["9764", "5219", "9285"]);
    }
}

#[cfg(test)]
mod filling_tests {
    use super::*;
    use oxigraph::model::{BlankNode, Literal, NamedNode, NamedOrBlankNode, Quad};

    fn iri(s: &str) -> NamedNode {
        NamedNode::new_unchecked(format!("http://example.org/a-name-of-some-length#{s}"))
    }

    /// Statements that share every kind of term, one of them twice, in the default
    /// graph and in a named one.
    fn quads() -> Vec<Quad> {
        let integer = |s: &str| Literal::new_typed_literal(s, NamedNode::new_unchecked("http://www.w3.org/2001/XMLSchema#integer"));
        let subjects: [NamedOrBlankNode; 3] =
            [iri("a").into(), BlankNode::new_unchecked("genid7").into(), BlankNode::new_unchecked("genid1234567890123").into()];
        let objects: [Term; 7] = [
            iri("a").into(),
            BlankNode::new_unchecked("genid7").into(),
            integer("1").into(),
            integer("01").into(),
            Literal::new_simple_literal("short").into(),
            Literal::new_simple_literal("a text of more than sixteen bytes").into(),
            Literal::new_language_tagged_literal_unchecked("a text of more than sixteen bytes", "en").into(),
        ];
        let mut quads = Vec::new();
        for subject in &subjects {
            for object in objects.iter().chain(&objects[..2]) {
                for graph_name in [GraphName::NamedNode(iri("graph")), GraphName::DefaultGraph] {
                    quads.push(Quad::new(subject.clone(), iri("p"), object.clone(), graph_name));
                }
            }
        }
        quads
    }

    fn filled(quads: &[Quad], commit: bool) -> Store {
        let store = new_store().unwrap();
        let mut filling = store.start_filling().unwrap();
        for quad in quads {
            let graph = match &quad.graph_name {
                GraphName::NamedNode(name) => Some(filling.term(name)),
                _ => None,
            };
            let (s, p, o) = (filling.term(&quad.subject), filling.term(&quad.predicate), filling.term(&quad.object));
            filling.insert(&s, &p, &o, graph.as_ref());
        }
        if commit {
            filling.commit();
        } else {
            drop(filling);
        }
        store
    }

    /// A store filled from terms it holds answers every pattern as one that is given
    /// the quads whole does, in the same order.
    #[test]
    fn a_filled_store_answers_as_one_given_quads() {
        let quads = quads();
        let given = new_store().unwrap();
        given.extend(quads.iter().cloned()).unwrap();
        let filled = filled(&quads, true);
        filled.validate().unwrap();
        given.validate().unwrap();
        let read = |store: &Store, quad: &Quad, by: u8| -> Vec<Quad> {
            store
                .quads_for_pattern(
                    (by & 1 != 0).then_some(quad.subject.as_ref()),
                    (by & 2 != 0).then_some(quad.predicate.as_ref()),
                    (by & 4 != 0).then_some(quad.object.as_ref()),
                    (by & 8 != 0).then_some(quad.graph_name.as_ref()),
                )
                .collect::<std::result::Result<_, _>>()
                .unwrap()
        };
        for quad in &quads {
            for by in 0..16 {
                let found = read(&filled, quad, by);
                assert!(found.contains(quad), "{quad} by {by}");
                assert_eq!(found, read(&given, quad, by), "{quad} by {by}");
            }
        }
        // Three subjects by seven objects, in two graphs.
        assert_eq!(filled.len().unwrap(), 42);
        assert_eq!(filled.named_graphs().count(), 1);
    }

    /// What a filling adds is in the store once it is committed, and not before.
    #[test]
    fn a_filling_not_committed_adds_nothing() {
        let store = filled(&quads(), false);
        assert!(store.is_empty().unwrap());
        assert_eq!(store.named_graphs().count(), 0);
    }
}

//! The graph of a document as a dataset on disk holds it, for `query --tdb`.
//!
//! The dataset is made of the document's statements as they stand, and not of what the
//! ontology in it says: an undeclared property has no type, and a literal that is no
//! value of its datatype is as it is written.
//!
//! Its nodes are numbered. An IRI, a blank node or a text has the next number where the
//! document first states something of it, by subject, predicate and object. A number, a
//! boolean or a date is its own number ([`inline`]), above all of those, and is held by
//! its value alone: `01` is the integer `1`. The statements lie in three indexes, each
//! sorted by the numbers of its nodes, and a pattern is answered from the one that opens
//! with what the pattern has ([`StatementOrder::bunch`]).

use anyhow::{anyhow, bail, Result};
use oxigraph::io::{RdfFormat, RdfParser};
use oxigraph::model::vocab::xsd;
use oxigraph::model::{BlankNode, BlankNodeRef, Literal, NamedNode, NamedNodeRef, NamedOrBlankNode, Term};
use oxigraph::store::{Store, StoredTerm};
use rustc_hash::FxHashMap;

use super::order::Statement;
use super::{Bound, OrderObject, Queryable, StatementOrder, BLANK};
use crate::io::rdfxml::parse as rdfxml;
use crate::model::Str;

const RDF_FIRST: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#first";
const RDF_REST: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#rest";

/// The numbers of a dataset's nodes.
#[derive(Default)]
pub(super) struct Numbers {
    of: FxHashMap<OrderObject, u64>,
    next: u64,
}

impl Numbers {
    /// The number of a node, which is `own` where the node says it itself, and otherwise
    /// the next one where the node is new.
    pub(super) fn give(&mut self, node: OrderObject, own: Option<u64>) {
        let next = &mut self.next;
        self.of.entry(node).or_insert_with(|| {
            own.unwrap_or_else(|| {
                *next += 1;
                *next
            })
        });
    }

    /// The number of a node, `u64::MAX` for one the dataset does not have.
    pub(super) fn of(&self, node: OrderObject) -> u64 {
        self.of.get(&node).copied().unwrap_or(u64::MAX)
    }

    /// The statements that share the node `bound` names, as the index that opens with
    /// it has them: the ones of a subject by predicate and object, of a predicate by
    /// object and subject, and of an object by subject and predicate.
    pub(super) fn sorted(&self, mut statements: Vec<Statement>, bound: Bound) -> Vec<Statement> {
        statements.sort_by_cached_key(|(s, p, o)| {
            let [s, p, o] = [OrderObject::Node(*s), OrderObject::Node(*p), *o].map(|node| self.of(node));
            match bound {
                Bound::Subject => (p, o),
                Bound::Predicate => (o, s),
                Bound::Object => (s, p),
            }
        });
        statements
    }
}

/// A statement as a document states it, a blank node by its number.
enum Object {
    Node(Name),
    Literal(Literal),
}

enum Name {
    Iri(String),
    Blank(u32),
}

impl Queryable {
    /// The dataset of a document, in RDF/XML or in Turtle.
    pub(crate) fn from_document(bytes: &[u8], format: crate::io::Format) -> Result<Queryable> {
        // A pattern that asks for `1` finds the integer, and neither `1.0` nor "1".
        let store = Store::new().map_err(|e| anyhow!("store init: {e}"))?;
        let mut order = StatementOrder::default();
        let mut numbers = Numbers::default();
        let mut terms: Vec<StoredTerm> = Vec::new();
        let mut filling = store.start_filling().map_err(|e| anyhow!("loading the document: {e}"))?;
        let mut state = |s: Name, p: String, o: Object| {
            let mut node = |name: Name, numbers: &mut Numbers| -> (u32, StoredTerm) {
                match name {
                    Name::Iri(iri) => {
                        let known = order.names.len();
                        let id = order.intern(&Str::from(iri.as_str()));
                        if id as usize == known {
                            terms.push(filling.term(NamedNodeRef::new_unchecked(&iri)));
                        }
                        numbers.give(OrderObject::Node(id), None);
                        (id, terms[id as usize].clone())
                    }
                    Name::Blank(n) => {
                        numbers.give(OrderObject::Node(BLANK | n), None);
                        (BLANK | n, filling.term(BlankNodeRef::new_unchecked(&format!("genid{n}"))))
                    }
                }
            };
            let (s_id, s) = node(s, &mut numbers);
            let (p_id, p) = node(Name::Iri(p), &mut numbers);
            let (o_id, o) = match o {
                Object::Node(name) => {
                    let (id, term) = node(name, &mut numbers);
                    (OrderObject::Node(id), term)
                }
                Object::Literal(literal) => {
                    let (literal, number) = match inline(&literal) {
                        Some((held, number)) => (held, Some(number)),
                        None => (literal, None),
                    };
                    let id = OrderObject::literal(&literal);
                    numbers.give(id, number);
                    (id, filling.term(&literal))
                }
            };
            order.statements.push((s_id, p_id, o_id));
            filling.insert(&s, &p, &o, None);
        };
        let prefixes = match format {
            crate::io::Format::RdfXml => read_rdfxml(bytes, &mut state)?,
            crate::io::Format::Turtle => read_turtle(bytes, &mut state)?,
            _ => bail!("a dataset is made of a document in RDF/XML or in Turtle"),
        };
        filling.commit();
        order.numbers = Some(numbers);
        Ok(Queryable {
            store: crate::Behind::new(store),
            order,
            name: String::new(),
            union_of: Vec::new(),
            by_name: Default::default(),
            prefixes,
            tables: None,
        })
    }
}

/// A document's prefixes, each with what it stands for last.
type Prefixes = Vec<(String, String)>;

/// Hand on the statements of an RDF/XML document, each where the document states it.
fn read_rdfxml(bytes: &[u8], state: &mut dyn FnMut(Name, String, Object)) -> Result<Prefixes> {
    struct Stated<'a> {
        state: &'a mut dyn FnMut(Name, String, Object),
        made: u64,
        blanks: FxHashMap<String, u32>,
        prefixes: Prefixes,
    }
    impl Stated<'_> {
        fn name(&mut self, node: &str) -> Name {
            if !rdfxml::is_blank(node) {
                return Name::Iri(node.to_string());
            }
            let next = self.blanks.len() as u32 + 1;
            Name::Blank(*self.blanks.entry(node.to_string()).or_insert(next))
        }
    }
    impl rdfxml::Sink for Stated<'_> {
        const AS_STATED: bool = true;

        fn next_id(&mut self) -> u64 {
            self.made += 1;
            self.made
        }

        fn resource(&mut self, s: &str, p: &str, o: &str) -> Result<()> {
            let (s, o) = (self.name(s), self.name(o));
            (self.state)(s, p.to_string(), Object::Node(o));
            Ok(())
        }

        fn literal(&mut self, s: &str, p: &str, value: &str, lang: Option<&str>, datatype: Option<&str>) -> Result<()> {
            let literal = match (lang, datatype) {
                (_, Some(datatype)) => Literal::new_typed_literal(value, NamedNode::new_unchecked(datatype)),
                (Some(lang), None) if !lang.is_empty() => {
                    Literal::new_language_tagged_literal_unchecked(value, lang)
                }
                _ => Literal::new_simple_literal(value),
            };
            let s = self.name(s);
            (self.state)(s, p.to_string(), Object::Literal(literal));
            Ok(())
        }

        fn prefix(&mut self, name: &str, namespace: &str) {
            self.prefixes.retain(|(known, _)| known != name);
            // `xml` is every document's own.
            if name != "xml" {
                self.prefixes.push((name.to_string(), namespace.to_string()));
            }
        }
    }
    let mut stated = Stated { state, made: 0, blanks: FxHashMap::default(), prefixes: Vec::new() };
    rdfxml::parse(bytes, &mut stated, None)?;
    Ok(stated.prefixes)
}

/// The same of a Turtle document. The cell of a list is linked to the one before it once
/// its member is read, with what that member's brackets state.
fn read_turtle(bytes: &[u8], state: &mut dyn FnMut(Name, String, Object)) -> Result<Prefixes> {
    let mut blanks: FxHashMap<BlankNode, u32> = FxHashMap::default();
    let mut linked: Vec<(BlankNode, Name, Name)> = Vec::new();
    let mut parser = RdfParser::from_format(RdfFormat::Turtle).lenient().for_slice(bytes);
    for quad in parser.by_ref() {
        let quad = quad.map_err(|e| anyhow!("reading the document: {e}"))?;
        let mut blank = |node: &BlankNode| {
            let next = blanks.len() as u32 + 1;
            Name::Blank(*blanks.entry(node.clone()).or_insert(next))
        };
        let cell = match &quad.subject {
            NamedOrBlankNode::BlankNode(b) => Some(b.clone()),
            NamedOrBlankNode::NamedNode(_) => None,
        };
        let subject = match quad.subject {
            NamedOrBlankNode::NamedNode(n) => Name::Iri(n.into_string()),
            NamedOrBlankNode::BlankNode(b) => blank(&b),
        };
        if let (RDF_REST, Term::BlankNode(next)) = (quad.predicate.as_str(), &quad.object) {
            linked.push((next.clone(), subject, blank(next)));
            continue;
        }
        if quad.predicate.as_str() == RDF_FIRST && linked.last().map(|(next, ..)| next) == cell.as_ref() {
            if let Some((_, before, next)) = linked.pop() {
                state(before, RDF_REST.to_string(), Object::Node(next));
            }
        }
        let object = match quad.object {
            Term::NamedNode(n) => Object::Node(Name::Iri(n.into_string())),
            Term::BlankNode(b) => Object::Node(blank(&b)),
            Term::Literal(l) => Object::Literal(l),
            #[allow(unreachable_patterns)]
            other => bail!("{other} is no node of a dataset"),
        };
        state(subject, quad.predicate.into_string(), object);
    }
    linked.into_iter().for_each(|(_, before, next)| state(before, RDF_REST.to_string(), Object::Node(next)));
    Ok(parser.prefixes().map(|(name, iri)| (name.to_string(), iri.to_string())).collect())
}

/// The number a literal is held by, and the literal that is written for it: an integer
/// of up to 56 bits, a decimal of up to 48 and its scale, a date of the years 1 to 7999
/// with or without a time to the millisecond, and a boolean. The kinds come in that
/// order, and in each a number below zero is after the others.
fn inline(literal: &Literal) -> Option<(Literal, u64)> {
    let datatype = literal.datatype();
    let kind = datatype.as_str().strip_prefix("http://www.w3.org/2001/XMLSchema#")?;
    let text = literal.value().trim_matches([' ', '\n', '\r', '\t']);
    let held = |kind: u64, bits: u64, value: String, datatype: NamedNodeRef| {
        Some((Literal::new_typed_literal(value, datatype), kind << 56 | bits))
    };
    match kind {
        "decimal" => {
            let (whole, part) = text.split_once('.').unwrap_or((text, ""));
            let digits = whole.trim_start_matches(['+', '-']);
            if digits.len() + part.len() == 0 || part.len() > 127 {
                return None;
            }
            let value: i64 = format!("{whole}{part}").parse().ok()?;
            if !(-(1i64 << 47)..1 << 47).contains(&value) {
                return None;
            }
            let bits = (part.len() as u64) << 48 | value as u64 & ((1 << 48) - 1);
            let digits = format!("{:0>width$}", value.unsigned_abs(), width = part.len() + 1);
            let (whole, part) = digits.split_at(digits.len() - part.len());
            let (sign, point) = (if value < 0 { "-" } else { "" }, if part.is_empty() { "" } else { "." });
            held(2, bits, format!("{sign}{whole}{point}{part}"), xsd::DECIMAL)
        }
        "date" => {
            let (date, zone) = zoned(text)?;
            let (bits, zone) = (day_number(date)? | zone_number(zone)?, if zone == "-00:00" { "+00:00" } else { zone });
            held(3, bits, format!("{date}{zone}"), xsd::DATE)
        }
        "dateTime" | "dateTimeStamp" => {
            let (day, time) = text.split_once('T')?;
            let (time, zone) = zoned(time)?;
            let (clock, part) = time.split_once('.').unwrap_or((time, "0"));
            if clock.len() != 8 || !clock.is_ascii() || clock.as_bytes()[2] != b':' || clock.as_bytes()[5] != b':' || part.is_empty() {
                return None;
            }
            let part = part.trim_end_matches('0');
            let [hour, minute, second] = [0, 3, 6].map(|at| number(&clock[at..at + 2]));
            let (hour, minute, second, thousandths) = (hour?, minute?, second?, number(&format!("0{part:0<3}"))?);
            let fits = hour < 24 && minute < 60 && second < 60 && part.len() < 4;
            if !fits && (hour, minute, second, thousandths) != (24, 0, 0, 0) {
                return None;
            }
            let bits = day_number(day)? | zone_number(zone)? | hour << 22 | minute << 16 | second * 1000 + thousandths;
            let (point, zone) = (if part.is_empty() { "" } else { "." }, if zone == "-00:00" { "+00:00" } else { zone });
            held(4, bits, format!("{day}T{clock}{point}{part}{zone}"), xsd::DATE_TIME)
        }
        "boolean" => {
            let value = match text {
                "true" | "1" => true,
                "false" | "0" => false,
                _ => return None,
            };
            held(5, u64::from(value), value.to_string(), xsd::BOOLEAN)
        }
        _ => {
            const LARGEST: i64 = 1 << 55;
            let range = match kind {
                "integer" | "long" | "unsignedLong" | "nonNegativeInteger" => -LARGEST..LARGEST,
                "int" => i32::MIN.into()..i64::from(i32::MAX) + 1,
                "short" => i16::MIN.into()..i64::from(i16::MAX) + 1,
                "byte" => i8::MIN.into()..i64::from(i8::MAX) + 1,
                "unsignedInt" => 0..1 << 32,
                "unsignedShort" => 0..1 << 16,
                "unsignedByte" => 0..1 << 8,
                "positiveInteger" => 1..LARGEST,
                "nonPositiveInteger" => -LARGEST..1,
                "negativeInteger" => -LARGEST..0,
                _ => return None,
            };
            let least = if matches!(kind, "unsignedLong" | "nonNegativeInteger") { 0 } else { range.start };
            let value: i64 = (literal.value().len() < 20).then(|| text.parse().ok())??;
            if value < least || value >= range.end {
                return None;
            }
            held(1, value as u64 & ((1 << 56) - 1), value.to_string(), xsd::INTEGER)
        }
    }
}

/// The number that `digits`, which are nothing else, write.
fn number(digits: &str) -> Option<u64> {
    digits.bytes().all(|b| b.is_ascii_digit()).then(|| digits.parse().ok())?
}

/// A date or a time, and the time zone it ends with.
fn zoned(text: &str) -> Option<(&str, &str)> {
    if let Some(before) = text.strip_suffix('Z') {
        return Some((before, "Z"));
    }
    let at = text.len().checked_sub(6)?;
    let zone = text.get(at..)?;
    let is_zone = zone.is_ascii() && zone.starts_with(['+', '-']) && zone.as_bytes()[3] == b':';
    Some(if is_zone { text.split_at(at) } else { (text, "") })
}

/// The bits of a time zone: the quarters of an hour it is off by, and a value for `Z` and
/// for none.
fn zone_number(zone: &str) -> Option<u64> {
    let bits = match zone {
        "" => 0x7e,
        "Z" => 0x7f,
        _ => {
            let (hours, minutes) = (number(&zone[1..3])?, number(&zone[4..6])?);
            let minutes = hours * 60 + minutes;
            if minutes % 15 != 0 || minutes > 14 * 60 {
                return None;
            }
            let quarters = (minutes / 15) as i64;
            (if zone.starts_with('-') { -quarters } else { quarters }) as u64 & 0x7f
        }
    };
    Some(bits << 49)
}

/// The bits of a day that there is, of the years 1 to 7999.
fn day_number(date: &str) -> Option<u64> {
    let b = date.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let (year, month, day) = (number(date.get(..4)?)?, number(date.get(5..7)?)?, number(date.get(8..)?)?);
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        1..=12 => 31,
        _ => return None,
    };
    let there_is = (1..8000).contains(&year) && (1..=days).contains(&day);
    there_is.then_some(year << 36 | month << 32 | day << 27)
}

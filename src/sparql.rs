//! SPARQL querying over an ontology, backed by the pure-Rust oxigraph engine.
//!
//! The ontology is serialized to RDF/XML and loaded into an in-memory store,
//! then queries are evaluated against it. This powers `query`, `verify` and
//! `report`.

use std::sync::Arc;

use anyhow::{anyhow, bail, Result};
use oxigraph::io::RdfParser;
use oxigraph::model::{GraphName, Term, Variable};
use oxigraph::sparql::{PreparedSparqlQuery, QueryResults, SparqlEvaluator};
use oxigraph::store::Store;
use spargebra::algebra::{Expression, GraphPattern, OrderExpression};
use spargebra::{Query, SparqlParser};

use crate::io::natural_order::{self, NaturalOrder};
use crate::io::Format;
use crate::model::Model;

mod patterns;

/// An in-memory RDF store loaded from an ontology.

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
    let local = datatype.strip_prefix(XSD)?;
    let int_hash = |v: i128| -> Option<i32> {
        // `suitableInteger`: an `Integer` when it fits strictly inside the int
        // range.
        if v > i32::MIN as i128 && v < i32::MAX as i128 {
            Some(v as i32)
        } else if v.to_string().len() < 19 {
            Some((v ^ ((v as u64) >> 32) as i128) as i32)
        } else {
            // A `BigInteger` hashes the 32-bit words of its magnitude, highest first.
            let magnitude = v.unsigned_abs();
            let words = (0..4).rev().map(|i| (magnitude >> (32 * i)) as u32).skip_while(|w| *w == 0);
            let h = words.fold(0i32, |h, w| h.wrapping_mul(31).wrapping_add(w as i32));
            Some(if v < 0 { h.wrapping_neg() } else { h })
        }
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
            int_hash(value.trim().parse::<i128>().ok()?)?
        }
        "decimal" => {
            let t = value.trim();
            let (neg, body) = match t.strip_prefix('-') {
                Some(b) => (true, b),
                None => (false, t.strip_prefix('+').unwrap_or(t)),
            };
            let (int_part, frac_part) = body.split_once('.').unwrap_or((body, ""));
            let frac = frac_part.trim_end_matches('0');
            if frac.is_empty() {
                let v: i128 = format!("{int_part}").parse().ok()?;
                int_hash(if neg { -v } else { v })?
            } else {
                let unscaled: i128 = format!("{int_part}{frac}").parse().ok()?;
                let unscaled = if neg { -unscaled } else { unscaled };
                let scale = frac.len() as i32;
                // `BigDecimal.hashCode` is `31 * unscaledValue.hashCode() + scale`,
                // and a `BigInteger` that fits one magnitude word hashes as that
                // word, signed.
                let mag = unscaled.unsigned_abs();
                if mag > u32::MAX as u128 {
                    return None;
                }
                let mut ih = (mag as u32) as i32;
                if unscaled < 0 {
                    ih = ih.wrapping_neg();
                }
                ih.wrapping_mul(31).wrapping_add(scale)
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

/// The subjects an RDF/XML document types with each `rdf:type` object, in
/// document order.
///
/// A typed node element (`<owl:Class rdf:about="…">`) states the type triple at
/// its own position; an anonymous one (`<owl:Class>` nested in a restriction)
/// states it too, and is recorded as `None` because its label is not
/// reproducible. Node elements sit at even nesting depth and property elements at
/// odd, which the writer's four-space indentation makes readable directly.
/// The value of `key="…"` on a start tag, with XML entities resolved.
fn tag_attr(tag: &str, key: &str) -> Option<String> {
    let mut from = 0usize;
    while let Some(rel) = tag[from..].find(key) {
        let at = from + rel;
        from = at + key.len();
        // The name must stand alone: `rdf:about` must not match `rdf:aboutEach`,
        // and it must start an attribute rather than end another one.
        let before_ok = at == 0 || tag[..at].ends_with([' ', '\t', '\n', '\r']);
        let rest = &tag[at + key.len()..];
        let rest = rest.trim_start();
        if !before_ok || !rest.starts_with('=') {
            continue;
        }
        let rest = rest[1..].trim_start();
        let quote = rest.chars().next()?;
        if quote != '"' && quote != '\'' {
            continue;
        }
        let val = &rest[1..];
        let end = val.find(quote)?;
        return Some(unescape_xml(&val[..end]));
    }
    None
}

/// The five XML entities, which is all an IRI or a prefix declaration can carry.
fn unescape_xml(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// Every triple with a named object, in document order, grouped by object.
///
/// Striping again: node elements sit at odd depth and property elements at even,
/// so a property element's subject is the node element one level above it. That
/// enclosing node is tracked per level — a restriction nested inside a class
/// introduces its own blank subject, and the class's own properties resume under
/// the class once it closes.
fn scan_object_order(rdf: &[u8]) -> ObjectOrder {
    const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
    const XSD_STRING: &str = "http://www.w3.org/2001/XMLSchema#string";
    enum Frame {
        Node(u32),
        /// An open property element. Until a child node element or an
        /// `rdf:resource`/`rdf:parseType`/`rdf:nodeID` claims its object
        /// (`done`), the element is a literal in waiting: `text_start` marks
        /// where its lexical form begins, and the datatype and language tag
        /// were read off the open tag.
        Prop { pred: u32, text_start: usize, dt: Option<String>, has_lang: bool, done: bool },
    }
    let text = String::from_utf8_lossy(rdf);
    let mut out = ObjectOrder::default();
    let type_id = out.intern(RDF_TYPE);
    let mut ns: std::collections::HashMap<String, String> = Default::default();
    let mut stack: Vec<Frame> = Vec::new();
    // The default `xmlns` in scope, one entry per open element; an unprefixed
    // element name resolves against the innermost one.
    let mut defaults: Vec<Option<String>> = Vec::new();
    let expand = |ns: &std::collections::HashMap<String, String>,
                  default: &Option<String>,
                  qname: &str|
     -> Option<String> {
        match qname.split_once(':') {
            Some((pre, local)) => ns.get(pre).map(|base| format!("{base}{local}")),
            None => default.as_ref().map(|base| format!("{base}{qname}")),
        }
    };
    let mut i = 0usize;
    while let Some(rel) = text[i..].find('<') {
        let open = i + rel;
        let Some(rel_end) = text[open..].find('>') else { break };
        let close = open + rel_end;
        let tag = &text[open + 1..close];
        i = close + 1;
        if tag.starts_with('?') || tag.starts_with('!') {
            continue;
        }
        if tag.starts_with('/') {
            // A property element closing with its object still unclaimed held a
            // literal: everything between its open tag and here is the lexical
            // form. The predicate index records it under the enclosing subject.
            if let Some(Frame::Prop { pred, text_start, dt, has_lang, done: false }) = stack.pop()
            {
                if let Some(Frame::Node(s)) = stack.last() {
                    let lex = unescape_xml(&text[text_start..open]);
                    let dt = dt.as_deref().unwrap_or(XSD_STRING);
                    out.push_unkeyed(pred, *s, PObj::literal(&lex, dt, has_lang));
                }
            }
            defaults.pop();
            continue;
        }
        let empty = tag.ends_with('/');
        let name = tag.split([' ', '\t', '\n', '\r', '/']).next().unwrap_or("");
        for part in tag.split_whitespace() {
            if let Some(rest) = part.strip_prefix("xmlns:") {
                if let Some((pre, val)) = rest.split_once("=\"") {
                    if let Some(val) = val.split('"').next() {
                        ns.insert(pre.to_string(), unescape_xml(val));
                    }
                }
            }
        }
        let default = match tag_attr(tag, "xmlns") {
            Some(d) => Some(d),
            None => defaults.last().cloned().flatten(),
        };
        let element_depth = stack.len();
        if element_depth == 0 {
            if !empty {
                // A placeholder, so the document's own children sit at odd depth.
                stack.push(Frame::Prop {
                    pred: type_id,
                    text_start: i,
                    dt: None,
                    has_lang: false,
                    done: true,
                });
                defaults.push(default);
            }
            continue;
        }
        if element_depth % 2 == 1 {
            // A node element. Its `rdf:about` is its subject; without one it is a
            // blank node, which names no subject but still fills a slot.
            let subject = match tag_attr(tag, "rdf:about") {
                Some(iri) => out.intern(&iri),
                None => NO_SUBJECT,
            };
            // The element's own name types it, unless it is `rdf:Description`.
            if name != "rdf:Description" {
                if let Some(t) = expand(&ns, &default, name) {
                    let o = out.intern(&t);
                    out.push(o, subject, type_id);
                }
            }
            // Nested inside a property element, it is that property's object.
            if stack.len() >= 2 {
                let at = stack.len() - 1;
                let (below, top) = stack.split_at_mut(at);
                if let (Frame::Node(s), Frame::Prop { pred, done, .. }) =
                    (&below[at - 1], &mut top[0])
                {
                    if subject != NO_SUBJECT {
                        out.push(subject, *s, *pred);
                    } else if !*done {
                        // A blank object holds a slot in the predicate index even
                        // though its label reproduces no hash.
                        out.push_unkeyed(*pred, *s, PObj::Anon);
                    }
                    *done = true;
                }
            }
            if !empty {
                stack.push(Frame::Node(subject));
                defaults.push(default);
            }
        } else {
            // A property element. `rdf:resource` is the whole triple;
            // `rdf:parseType` and `rdf:nodeID` give it a blank object; anything
            // else is a literal or a nested node.
            let pred = match expand(&ns, &default, name) {
                Some(p) => out.intern(&p),
                None => out.intern(name),
            };
            let mut done = false;
            if let Some(r) = tag_attr(tag, "rdf:resource") {
                if let Some(Frame::Node(s)) = stack.last() {
                    let o = out.intern(&r);
                    out.push(o, *s, pred);
                }
                done = true;
            } else if tag_attr(tag, "rdf:parseType").is_some()
                || tag_attr(tag, "rdf:nodeID").is_some()
            {
                if let Some(Frame::Node(s)) = stack.last() {
                    out.push_unkeyed(pred, *s, PObj::Anon);
                }
                done = true;
            }
            let dt = tag_attr(tag, "rdf:datatype");
            let has_lang = tag_attr(tag, "xml:lang").is_some();
            if empty && !done {
                // A self-closing property element with no object attribute is an
                // empty literal.
                if let Some(Frame::Node(s)) = stack.last() {
                    let dt = dt.as_deref().unwrap_or(XSD_STRING);
                    out.push_unkeyed(pred, *s, PObj::literal("", dt, has_lang));
                }
            }
            if !empty {
                stack.push(Frame::Prop { pred, text_start: i, dt, has_lang, done });
                defaults.push(default);
            }
        }
    }
    out
}

fn scan_type_order(rdf: &[u8]) -> std::collections::HashMap<String, Vec<Option<String>>> {
    let text = String::from_utf8_lossy(rdf);
    let mut out: std::collections::HashMap<String, Vec<Option<String>>> =
        std::collections::HashMap::new();
    let mut ns: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    // Striping: the document element is depth 0, node elements sit at odd depth and
    // property elements at even, so a start tag's own depth says which it is.
    let mut depth = 0usize;
    let mut subject: Option<String> = None;
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while let Some(rel) = text[i..].find('<') {
        let open = i + rel;
        let Some(rel_end) = text[open..].find('>') else { break };
        let close = open + rel_end;
        let tag = &text[open + 1..close];
        i = close + 1;
        if tag.starts_with('?') || tag.starts_with('!') {
            continue;
        }
        if let Some(name) = tag.strip_prefix('/') {
            let _ = name;
            depth = depth.saturating_sub(1);
            continue;
        }
        let empty = tag.ends_with('/');
        let name = tag.split([' ', '\t', '\n', '\r', '/']).next().unwrap_or("");
        let element_depth = depth;
        if !empty {
            depth += 1;
        }
        if element_depth == 0 {
            for part in tag.split_whitespace() {
                if let Some(rest) = part.strip_prefix("xmlns:") {
                    if let Some((pre, val)) = rest.split_once("=\"") {
                        if let Some(val) = val.split('"').next() {
                            ns.insert(pre.to_string(), val.to_string());
                        }
                    }
                }
            }
            continue;
        }
        if element_depth % 2 == 1 {
            // A node element. Its own name is its type, unless it is the untyped
            // `rdf:Description`.
            subject = attr_value(tag, "rdf:about=\"");
            if name == "rdf:Description" {
                continue;
            }
            let Some((pre, local)) = name.split_once(':') else { continue };
            let Some(base) = ns.get(pre) else { continue };
            out.entry(format!("{base}{local}")).or_default().push(subject.clone());
        } else if name == "rdf:type" {
            if let Some(t) = attr_value(tag, "rdf:resource=\"") {
                out.entry(t).or_default().push(subject.clone());
            }
        }
    }
    let _ = bytes;
    out
}

/// The value of an attribute in a start tag, with XML entities resolved.
fn attr_value(tag: &str, attr: &str) -> Option<String> {
    let at = tag.find(attr)? + attr.len();
    let end = tag[at..].find('"')?;
    Some(
        tag[at..at + end]
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&quot;", "\"")
            .replace("&apos;", "'")
            .replace("&amp;", "&"),
    )
}

pub struct Queryable {
    store: Store,
    /// Per `rdf:type` object IRI, the subjects the source document typed with it,
    /// in the order the document states them — `None` for a blank node, whose
    /// label is not reproducible but which still fills a slot.
    ///
    /// A query whose driving pattern is `?x a <T>` reads that type's triples out of
    /// the store in one bunch, and the bunch's layout follows the order they went
    /// in. Nothing else recovers that order: the store answers by value, not by
    /// position.
    type_order: std::collections::HashMap<String, Vec<Option<String>>>,
    /// Every triple with a NAMED object, grouped by that object, in the order the
    /// document states them — what a pattern with a bound object is answered from.
    object_order: ObjectOrder,
    /// The order the document writes an entity's annotations in.
    natural_order: NaturalOrder,
    /// The documents queried as named graphs under `--use-graphs`, whose union
    /// the query's default graph is: built from `graph_docs` when first needed.
    named_graphs: std::cell::OnceCell<Vec<Queryable>>,
    graph_docs: Vec<GraphDoc>,
}

/// A document queried as a named graph of its own.
pub enum GraphDoc {
    /// The root ontology's own content.
    Root(crate::model::Model),
    /// An import, read again from where the closure was read from.
    Import(crate::model::ImportSource),
}

/// The subject id standing for a blank node.
const NO_SUBJECT: u32 = u32::MAX;

/// The document's triples that have a NAMED object, grouped by that object and
/// kept in the order the document states them.
///
/// The graph answers `(?, p, o)` from the object index: every triple with `o` as
/// its object sits in one bunch, and the bunch is read back in slot order, which
/// follows the order the triples went in. The store answers by value and cannot
/// recover that order, so it is recorded here at load.
///
/// Nodes are interned. A blank-node subject is `NO_SUBJECT`: its label is minted
/// fresh by the parser and is not reproducible, but the triple still fills a slot.
#[derive(Default)]
struct ObjectOrder {
    names: Vec<String>,
    ids: std::collections::HashMap<String, u32>,
    /// object id -> (subject id, predicate id), in document order
    bunches: std::collections::HashMap<u32, Vec<(u32, u32)>>,
    /// predicate id -> (subject id, object), in document order — EVERY triple
    /// under the predicate, including those whose subject or object is a blank
    /// node or a literal. A pattern with only its predicate bound is answered
    /// from this index, so the whole bunch matters: a triple with no
    /// reproducible hash still fills a slot and drives the table's growth.
    pred_bunches: std::collections::HashMap<u32, Vec<(u32, PObj)>>,
}

/// The object of a triple as the predicate index sees it: a named node, a
/// blank node (no reproducible hash), or a literal with its value hash where
/// the datatype models one, and a digest of how it is written, which tells `01`
/// from `1`.
#[derive(Clone, Copy)]
enum PObj {
    Named(u32),
    Anon,
    Lit(Option<i32>, u32),
}

impl PObj {
    fn literal(value: &str, datatype: &str, has_lang: bool) -> PObj {
        use std::hash::{Hash, Hasher};
        let mut written = rustc_hash::FxHasher::default();
        (value, if has_lang { "" } else { datatype }).hash(&mut written);
        PObj::Lit(literal_value_hash(value, datatype, has_lang), written.finish() as u32)
    }
}

impl ObjectOrder {
    fn intern(&mut self, s: &str) -> u32 {
        if let Some(id) = self.ids.get(s) {
            return *id;
        }
        let id = self.names.len() as u32;
        self.names.push(s.to_string());
        self.ids.insert(s.to_string(), id);
        id
    }

    fn name(&self, id: u32) -> &str {
        &self.names[id as usize]
    }

    fn push(&mut self, object: u32, subject: u32, predicate: u32) {
        self.bunches.entry(object).or_default().push((subject, predicate));
        self.pred_bunches.entry(predicate).or_default().push((subject, PObj::Named(object)));
    }

    /// Record a triple whose object names nothing the object index can key on —
    /// a blank node or a literal. Only the predicate index holds it.
    fn push_unkeyed(&mut self, predicate: u32, subject: u32, object: PObj) {
        self.pred_bunches.entry(predicate).or_default().push((subject, object));
    }

    fn bunch(&self, object: &str) -> Option<&[(u32, u32)]> {
        let id = self.ids.get(object)?;
        self.bunches.get(id).map(|v| v.as_slice())
    }

    fn pred_bunch(&self, predicate: &str) -> Option<&[(u32, PObj)]> {
        let id = self.ids.get(predicate)?;
        self.pred_bunches.get(id).map(|v| v.as_slice())
    }
}

#[cfg(not(target_arch = "wasm32"))]
use threaded::{render_and_load, side_by_side};
#[cfg(target_arch = "wasm32")]
use unthreaded::{render_and_load, side_by_side};

/// A model's rendering and the store read from it, on a platform with threads:
/// the renderer writes the document front to back (see `io::rendering_to`), so
/// the graph is read from it as it is written, on a thread of its own. Rendering
/// and reading overlap and cost the longer of the two, the rendering by some
/// way, not their sum. The document is kept whole as well, for the scans that
/// read it side by side once it is complete.
#[cfg(not(target_arch = "wasm32"))]
mod threaded {
    use super::*;

    /// How the renderer's bytes reach the reader on the other thread: a
    /// megabyte at a time, this many megabytes ahead at most.
    const CHUNK: usize = 1 << 20;
    const CHUNKS_AHEAD: usize = 16;

    /// A writer that keeps the whole document and hands it, chunk by chunk, to
    /// a reader on another thread. Once the reader is gone, writing fails, so a
    /// renderer whose reader failed stops instead of rendering for nobody.
    struct Tee {
        out: Vec<u8>,
        chunk: Vec<u8>,
        tx: Option<std::sync::mpsc::SyncSender<Vec<u8>>>,
        reader_gone: bool,
    }

    impl Tee {
        fn new(tx: std::sync::mpsc::SyncSender<Vec<u8>>) -> Tee {
            Tee { out: Vec::new(), chunk: Vec::with_capacity(CHUNK), tx: Some(tx), reader_gone: false }
        }

        fn send(&mut self) {
            if self.chunk.is_empty() {
                return;
            }
            let chunk = std::mem::replace(&mut self.chunk, Vec::with_capacity(CHUNK));
            if let Some(tx) = &self.tx {
                if tx.send(chunk).is_err() {
                    self.reader_gone = true;
                    self.tx = None;
                }
            }
        }

        /// The rest of the document goes to the reader, which then sees its end.
        fn finish(&mut self) {
            self.send();
            self.tx = None;
        }
    }

    impl std::io::Write for Tee {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            if self.reader_gone {
                return Err(std::io::Error::other("the reader of the rendering stopped"));
            }
            self.out.extend_from_slice(bytes);
            if self.tx.is_some() {
                self.chunk.extend_from_slice(bytes);
                if self.chunk.len() >= CHUNK {
                    self.send();
                }
            }
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// The reader's end of a [`Tee`].
    struct Chunks {
        rx: std::sync::mpsc::Receiver<Vec<u8>>,
        chunk: Vec<u8>,
        at: usize,
    }

    impl std::io::Read for Chunks {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            while self.at >= self.chunk.len() {
                match self.rx.recv() {
                    Ok(chunk) => {
                        self.chunk = chunk;
                        self.at = 0;
                    }
                    Err(_) => return Ok(0),
                }
            }
            let n = buf.len().min(self.chunk.len() - self.at);
            buf[..n].copy_from_slice(&self.chunk[self.at..self.at + n]);
            self.at += n;
            Ok(n)
        }
    }

    /// The rendering of `model`, and its store, read as the renderer writes it.
    pub(super) fn render_and_load(model: &Model) -> Result<(Vec<u8>, Store)> {
        let (tx, rx) = std::sync::mpsc::sync_channel::<Vec<u8>>(CHUNKS_AHEAD);
        std::thread::scope(|scope| -> Result<(Vec<u8>, Store)> {
            let loading = scope.spawn(move || load_rendering(Chunks { rx, chunk: Vec::new(), at: 0 }));
            let mut tee = Tee::new(tx);
            let rendered = crate::io::rendering_to(model, &mut tee);
            tee.finish();
            let loaded = loading.join().map_err(|_| anyhow!("loading ontology triples: the reader panicked"))?;
            // A reader that failed stops the renderer as well: its error is the cause.
            match (rendered, loaded) {
                (Err(e), _) if !tee.reader_gone => Err(e),
                (_, Err(e)) => Err(e),
                (Err(e), Ok(_)) => Err(e),
                (Ok(()), Ok(store)) => Ok((tee.out, store)),
            }
        })
    }

    /// `a` and `b`, run on two threads.
    pub(super) fn side_by_side<A: Send, B>(a: impl FnOnce() -> A + Send, b: impl FnOnce() -> B) -> (A, B) {
        std::thread::scope(|scope| {
            let a = scope.spawn(a);
            let b = b();
            (a.join().expect("scanning the rendering"), b)
        })
    }
}

/// The same on a platform without threads (wasm32): the document is rendered
/// whole and read afterwards, and the scans run one after the other.
#[cfg(target_arch = "wasm32")]
mod unthreaded {
    use super::*;

    /// The rendering of `model`, and its store, read once it is rendered.
    pub(super) fn render_and_load(model: &Model) -> Result<(Vec<u8>, Store)> {
        let rdf = crate::io::rendering(model)?;
        let store = load_rendering(rdf.as_slice())?;
        Ok((rdf, store))
    }

    /// `a` and `b`, run one after the other.
    pub(super) fn side_by_side<A, B>(a: impl FnOnce() -> A, b: impl FnOnce() -> B) -> (A, B) {
        (a(), b())
    }
}

/// The store of a rendering, read as the renderer writes it.
///
/// The parser names an unlabelled blank node for itself, and those names are
/// drawn fresh every run — so a query that returns one would answer differently
/// each time it ran. Number them by the order the document introduces them
/// instead: the same document always gets the same names.
///
/// An ontology's graph finds a literal by its value: a pattern that asks for `1`
/// is answered with `01` too. (`arq` reads its data into a graph of terms, where
/// `1` finds `1` alone.)
fn load_rendering(rendering: impl std::io::Read) -> Result<Store> {
    use oxigraph::model::{BlankNode, Quad};
    let store = Store::matching_values().map_err(|e| anyhow!("store init: {e}"))?;
    let mut names: std::collections::HashMap<String, BlankNode> = Default::default();
    let mut next = 0usize;
    let mut rename = |b: &BlankNode| -> BlankNode {
        if let Some(n) = names.get(b.as_str()) {
            return n.clone();
        }
        let n = BlankNode::new_unchecked(format!("b{next}"));
        next += 1;
        names.insert(b.as_str().to_string(), n.clone());
        n
    };
    let parser = RdfParser::from_format(oxigraph::io::RdfFormat::RdfXml).for_reader(std::io::BufReader::new(rendering));
    for quad in parser {
        let q = quad.map_err(|e| anyhow!("loading ontology triples: {e}"))?;
        let subject = match q.subject {
            oxigraph::model::NamedOrBlankNode::BlankNode(b) => rename(&b).into(),
            s => s,
        };
        let object = match q.object {
            Term::BlankNode(b) => Term::BlankNode(rename(&b)),
            o => o,
        };
        store
            .insert(&Quad::new(subject, q.predicate, object, q.graph_name))
            .map_err(|e| anyhow!("loading ontology triples: {e}"))?;
    }
    Ok(store)
}

/// Type as an `rdf:List` every list cell the document leaves untyped. The
/// RDF/XML layout writes a list as a collection, whose cells it states no type
/// of, while the graph it renders types each one.
pub(crate) fn type_list_cells(store: &Store) -> Result<()> {
    use oxigraph::model::{vocab::rdf, GraphName, Quad};
    let mut untyped = Vec::new();
    for q in store.quads_for_pattern(None, Some(rdf::FIRST), None, None) {
        let q = q.map_err(|e| anyhow!("scanning list cells: {e}"))?;
        if store.quads_for_pattern(Some(q.subject.as_ref()), Some(rdf::TYPE), None, None).next().is_none() {
            untyped.push(q.subject);
        }
    }
    for cell in untyped {
        store
            .insert(&Quad::new(cell, rdf::TYPE, rdf::LIST, GraphName::DefaultGraph))
            .map_err(|e| anyhow!("typing a list cell: {e}"))?;
    }
    Ok(())
}

impl Queryable {
    /// Build a queryable store from a model's RDF rendering (see
    /// [`crate::io::rendering`]).
    ///
    /// The rendering states the type of an entity the ontology only REFERENCES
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
        // The graph is read from the rendering (see `render_and_load`), which
        // is then kept whole for the two scans.
        let (rdf, store) = render_and_load(model)?;
        type_list_cells(&store)?;
        let (type_order, object_order) = side_by_side(|| scan_type_order(&rdf), || scan_object_order(&rdf));
        let q = Queryable {
            store,
            type_order,
            object_order,
            natural_order: model.natural_order(),
            named_graphs: Default::default(),
            graph_docs: Vec::new(),
        };
        q.drop_synthesised_types(model)?;
        Ok(q)
    }

    /// Remove the rendering's `rdf:type` triples for entities the model does not
    /// itself declare, when the ontology has imports and its closure is unread —
    /// see `from_model`.
    fn drop_synthesised_types(&self, model: &Model) -> Result<()> {
        use horned_owl::model::Component;
        use std::collections::HashSet;
        if model.imports_closure.is_some()
            || !model.ont.iter().any(|ac| matches!(ac.component, Component::Import(_)))
        {
            return Ok(());
        }
        // EVERY entity the model does not declare itself, not just the ones whose
        // sole appearance is a property chain. Whether an entity is missing a type
        // is a question about the whole IMPORT CLOSURE — so for an ontology with
        // imports nothing referenced from the closure gets a type triple, however
        // it is referenced.
        //
        // The criterion is DECLAREDNESS, not where the entity appears: the subject
        // of a synthesised type triple that the model carries no `Declare*` for is
        // dropped however else it occurs, including as the subject of axioms of
        // its own. Beyond the property-chain pair that catches 14 in MONDO's
        // `reasoned.owl` — `IAO_0000231`, `IAO_0000233`, `IAO_0000589`,
        // `IAO_0000700`, `IAO_0006012`, four `RO_*`, three `dc:*`,
        // `dcterms:license`, `foaf:homepage` — entities used there only as a
        // predicate, with their declarations in the closure. A seed carrying them
        // keeps annotation assertions `filter` must drop, and `mondo-simple.owl`
        // differs by exactly those.
        let mut declared: HashSet<String> = HashSet::new();
        for ac in model.ont.iter() {
            let iri = match &ac.component {
                Component::DeclareClass(d) => d.0 .0.as_ref().to_string(),
                Component::DeclareObjectProperty(d) => d.0 .0.as_ref().to_string(),
                Component::DeclareDataProperty(d) => d.0 .0.as_ref().to_string(),
                Component::DeclareAnnotationProperty(d) => d.0 .0.as_ref().to_string(),
                Component::DeclareNamedIndividual(d) => d.0 .0.as_ref().to_string(),
                Component::DeclareDatatype(d) => d.0 .0.as_ref().to_string(),
                _ => continue,
            };
            declared.insert(iri);
        }
        const TYPES: [&str; 6] = [
            "http://www.w3.org/2002/07/owl#Class",
            "http://www.w3.org/2002/07/owl#ObjectProperty",
            "http://www.w3.org/2002/07/owl#DatatypeProperty",
            "http://www.w3.org/2002/07/owl#AnnotationProperty",
            "http://www.w3.org/2002/07/owl#NamedIndividual",
            "http://www.w3.org/2000/01/rdf-schema#Datatype",
        ];
        let mut doomed = Vec::new();
        for t in TYPES {
            let obj = oxigraph::model::NamedNode::new(t)
                .map_err(|e| anyhow!("bad type IRI {t}: {e}"))?;
            for q in self.store.quads_for_pattern(
                None,
                Some(oxigraph::model::vocab::rdf::TYPE),
                Some((&obj).into()),
                None,
            ) {
                let q = q.map_err(|e| anyhow!("scanning type triples: {e}"))?;
                if let oxigraph::model::Subject::NamedNode(n) = &q.subject {
                    if !declared.contains(n.as_str()) {
                        doomed.push(q);
                    }
                }
            }
        }
        for q in doomed {
            self.store.remove(&q).map_err(|e| anyhow!("removing type triple: {e}"))?;
        }
        Ok(())
    }

    /// Execute a SPARQL query, returning a tabular rendering. ASK returns one
    /// row with `true`/`false`; SELECT returns the projected bindings; CONSTRUCT
    /// returns the triples as N-Triples.
    pub fn query_table(&self, sparql: &str) -> Result<QueryTable> {
        self.table(PreparedQuery::parse(sparql)?)
    }

    /// The rows of a `GROUP BY` query before its `DISTINCT`, `OFFSET` and
    /// `LIMIT` leave any out, with a column after the query's own for each
    /// variable it groups on and does not project.
    pub(crate) fn grouped_rows(&self, sparql: &str) -> Result<QueryTable> {
        self.table(PreparedQuery::parse_as(sparql, |pattern| {
            let mut rows = every_row(pattern);
            if let GraphPattern::Project { inner, variables } = &mut rows {
                for key in own_group(inner).map_or(&[][..], |group| group.keys) {
                    if !variables.contains(key) {
                        variables.push(key.clone());
                    }
                }
            }
            rows
        })?)
    }

    /// How many groups a `GROUP BY` query forms, those its `HAVING` leaves out
    /// among them.
    pub(crate) fn group_count(&self, sparql: &str) -> Result<usize> {
        let groups = PreparedQuery::parse_as(sparql, |pattern| {
            let rows = every_row(pattern);
            let GraphPattern::Project { inner, .. } = &rows else { return rows };
            let Some(group) = own_group(inner) else { return rows };
            let (solutions, keys) = (Box::new(group.solutions.clone()), group.keys.to_vec());
            GraphPattern::Project {
                inner: Box::new(GraphPattern::Group { inner: solutions, variables: keys.clone(), aggregates: Vec::new() }),
                variables: keys,
            }
        })?;
        Ok(self.table(groups)?.rows.len())
    }

    fn table(&self, query: PreparedQuery) -> Result<QueryTable> {
        query.evaluate(&self.store, |results| match results {
            QueryResults::Boolean(b) => Ok(QueryTable {
                columns: vec!["result".to_string()],
                rows: vec![vec![b.to_string()]],
                tsv_rows: Vec::new(),
                select: false,
            }),
            QueryResults::Solutions(solutions) => {
                let columns: Vec<String> = solutions
                    .variables()
                    .iter()
                    .map(|v| v.as_str().to_string())
                    .collect();
                let mut rows = Vec::new();
                let mut tsv_rows = Vec::new();
                for sol in solutions {
                    let sol = sol.map_err(|e| anyhow!("solution error: {e}"))?;
                    let row = columns
                        .iter()
                        .map(|c| {
                            sol.get(c.as_str())
                                .map(term_to_string)
                                .unwrap_or_default()
                        })
                        .collect();
                    let tsv = columns
                        .iter()
                        .map(|c| sol.get(c.as_str()).map(term_to_tsv).unwrap_or_default())
                        .collect();
                    rows.push(row);
                    tsv_rows.push(tsv);
                }
                Ok(QueryTable { columns, rows, tsv_rows, select: true })
            }
            QueryResults::Graph(triples) => {
                let mut rows = Vec::new();
                for t in triples {
                    let t = t.map_err(|e| anyhow!("triple error: {e}"))?;
                    rows.push(vec![
                        term_to_string(&t.subject.into()),
                        t.predicate.to_string(),
                        term_to_string(&t.object),
                    ]);
                }
                Ok(QueryTable {
                    columns: vec!["subject".into(), "predicate".into(), "object".into()],
                    rows,
                    tsv_rows: Vec::new(),
                    select: false,
                })
            }
        })
    }

    /// Number of solution rows a query returns (for `verify`-style checks).
    pub fn count(&self, sparql: &str) -> Result<usize> {
        Ok(self.query_table(sparql)?.rows.len())
    }

    /// How many quads in the store have `object` as their object — the count that
    /// fixes the capacity of the bunch a `?v <p> <o>` pattern scans, and so the
    /// order it hands its subjects back in.
    pub fn object_triple_count(&self, object: &str) -> usize {
        let Ok(n) = oxigraph::model::NamedNodeRef::new(object) else { return 0 };
        self.store
            .quads_for_pattern(None, None, Some(n.into()), None)
            .filter(|q| q.is_ok())
            .count()
    }

    /// The graphs a pattern is answered from, in the order it is answered: the
    /// named graphs whose union the default graph is, or else this one alone.
    fn graphs(&self) -> Vec<&Queryable> {
        match self.named_graphs() {
            [] => vec![self],
            named => named.iter().collect(),
        }
    }

    /// What `read` finds in each graph, one graph after another. A triple that
    /// two graphs hold is answered where it is first found. `None` where no
    /// graph has an answer.
    fn graph_by_graph<T: Clone + Eq + std::hash::Hash>(
        &self,
        read: impl Fn(&Queryable) -> Option<Vec<T>>,
    ) -> Option<Vec<T>> {
        let mut graphs = self.graphs().into_iter().filter_map(read);
        let mut out = graphs.next()?;
        let mut seen: std::collections::HashSet<T> = Default::default();
        for found in graphs {
            if seen.is_empty() {
                seen.extend(out.iter().cloned());
            }
            out.extend(found.into_iter().filter(|x| seen.insert(x.clone())));
        }
        Some(out)
    }

    /// The subjects of `(?, a, type_iri)`, in the order the graph answers that
    /// pattern: the type's bunch, filled in document order (see
    /// [`Queryable::type_order`]).
    pub fn typed_subjects(&self, type_iri: &str) -> Option<Vec<String>> {
        use crate::sparql::jena_order as jo;
        let (p, o) = (jo::node_hash("http://www.w3.org/1999/02/22-rdf-syntax-ns#type"), jo::node_hash(type_iri));
        self.graph_by_graph(|g| {
            let typed = g.type_order.get(type_iri)?;
            let hashes: Vec<Option<i32>> =
                typed.iter().map(|s| s.as_ref().map(|s| jo::triple_hash(jo::node_hash(s), p, o))).collect();
            Some(jo::bunch_order(&hashes).into_iter().filter_map(|i| typed[i].clone()).collect())
        })
    }

    /// The nodes a `<start> <predicate>* ?x` path reaches, in the order the
    /// graph enumerates them: the start node first (the zero-length path), then
    /// a depth-first walk that takes each node's outgoing `predicate` edges in
    /// that node's bunch slot order. A node is emitted once, at its first
    /// visit; an edge to a blank node has no reproducible hash and is not
    /// walked.
    pub fn forward_path_order(&self, start: &str, predicate: &str) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let mut seen: std::collections::HashSet<String> = Default::default();
        // Depth-first with an explicit stack: a node's children are pushed
        // reversed, so its first-slot child is visited (and emitted) first.
        let mut stack: Vec<String> = vec![start.to_string()];
        while let Some(x) = stack.pop() {
            if !seen.insert(x.clone()) {
                continue;
            }
            out.push(x.clone());
            let mut children = self.subject_triples(&x).unwrap_or_default();
            children.retain(|(pred, node)| pred == predicate && !seen.contains(node));
            stack.extend(children.into_iter().rev().map(|(_, node)| node));
        }
        out
    }

    /// The subjects of `(?, predicate, object)`, in the order the graph answers
    /// that pattern. A triple whose subject is a blank node has no reproducible
    /// hash: it holds its place in the bunch but names no subject.
    pub fn object_subjects(&self, object: &str, predicate: &str) -> Option<Vec<String>> {
        self.graph_by_graph(|g| g.object_subjects_here(object, predicate))
    }

    /// [`Queryable::object_subjects`] of this graph alone.
    fn object_subjects_here(&self, object: &str, predicate: &str) -> Option<Vec<String>> {
        use crate::sparql::jena_order as jo;
        let bunch = self.object_order.bunch(object)?;
        let oh = jo::node_hash(object);
        let hashes: Vec<Option<i32>> = bunch
            .iter()
            .map(|(s, p)| {
                (*s != NO_SUBJECT).then(|| {
                    jo::triple_hash(
                        jo::node_hash(self.object_order.name(*s)),
                        jo::node_hash(self.object_order.name(*p)),
                        oh,
                    )
                })
            })
            .collect();
        Some(
            jo::bunch_order(&hashes)
                .into_iter()
                .filter(|&i| self.object_order.name(bunch[i].1) == predicate)
                .map(|i| self.object_order.name(bunch[i].0).to_string())
                .collect(),
        )
    }

    /// The (subject, object) pairs of `(?, predicate, ?)`, in the order the
    /// graph answers a pattern with only its predicate bound. The predicate's
    /// whole bunch is replayed: a triple with a blank node at either end, or a
    /// literal whose datatype models no value hash, fills its slot and drives
    /// the table's growth but names no pair in the result.
    pub fn predicate_pairs(&self, predicate: &str) -> Option<Vec<(String, String)>> {
        self.graph_by_graph(|g| g.predicate_pairs_here(predicate))
    }

    /// [`Queryable::predicate_pairs`] of this graph alone.
    fn predicate_pairs_here(&self, predicate: &str) -> Option<Vec<(String, String)>> {
        use crate::sparql::jena_order as jo;
        let bunch = self.object_order.pred_bunch(predicate)?;
        let ph = jo::node_hash(predicate);
        let hashes: Vec<Option<i32>> = bunch
            .iter()
            .map(|(s, o)| {
                if *s == NO_SUBJECT {
                    return None;
                }
                let oh = match o {
                    PObj::Named(id) => Some(jo::node_hash(self.object_order.name(*id))),
                    PObj::Lit(h, _) => *h,
                    PObj::Anon => None,
                }?;
                Some(jo::triple_hash(jo::node_hash(self.object_order.name(*s)), ph, oh))
            })
            .collect();
        Some(
            jo::bunch_order(&hashes)
                .into_iter()
                .filter_map(|i| {
                    let (s, o) = &bunch[i];
                    let PObj::Named(oid) = o else { return None };
                    Some((
                        self.object_order.name(*s).to_string(),
                        self.object_order.name(*oid).to_string(),
                    ))
                })
                .collect(),
        )
    }

    /// [`Queryable::predicate_pairs`] with each object in its solution-table
    /// form (see [`term_to_tsv`]), and literal objects included: a literal is
    /// read back from the store among its subject's values under the predicate,
    /// by how it is written. A literal whose value hash is not modelled fills its
    /// slot but names no pair.
    pub fn predicate_terms(&self, predicate: &str) -> Option<Vec<(String, String)>> {
        self.graph_by_graph(|g| g.predicate_terms_here(predicate))
    }

    /// [`Queryable::predicate_terms`] of this graph alone.
    fn predicate_terms_here(&self, predicate: &str) -> Option<Vec<(String, String)>> {
        use crate::sparql::jena_order as jo;
        let bunch = self.object_order.pred_bunch(predicate)?;
        let p = oxigraph::model::NamedNodeRef::new(predicate).ok()?;
        let ph = jo::node_hash(predicate);
        let hashes: Vec<Option<i32>> = bunch
            .iter()
            .map(|(s, o)| {
                if *s == NO_SUBJECT {
                    return None;
                }
                let oh = match o {
                    PObj::Named(id) => Some(jo::node_hash(self.object_order.name(*id))),
                    PObj::Lit(h, _) => *h,
                    PObj::Anon => None,
                }?;
                Some(jo::triple_hash(jo::node_hash(self.object_order.name(*s)), ph, oh))
            })
            .collect();
        // Each subject's literals under the predicate, each with its cell, handed
        // out as the bunch reaches them.
        let mut held: std::collections::HashMap<u32, Vec<(PObj, String)>> = Default::default();
        let mut out = Vec::new();
        for i in jo::bunch_order(&hashes) {
            let (s, o) = &bunch[i];
            let subject = self.object_order.name(*s);
            match o {
                PObj::Named(oid) => {
                    out.push((subject.to_string(), format!("<{}>", self.object_order.name(*oid))))
                }
                PObj::Lit(Some(h), written) => {
                    let values = held.entry(*s).or_insert_with(|| {
                        let Ok(sn) = oxigraph::model::NamedNodeRef::new(subject) else {
                            return Vec::new();
                        };
                        self.store
                            .quads_for_pattern(Some(sn.into()), Some(p), None, None)
                            .filter_map(|q| q.ok())
                            .filter_map(|q| match &q.object {
                                Term::Literal(l) => Some((
                                    PObj::literal(l.value(), l.datatype().as_str(), l.language().is_some()),
                                    term_to_tsv(&q.object),
                                )),
                                _ => None,
                            })
                            .collect()
                    });
                    let is = |l: &(PObj, String)| matches!(l.0, PObj::Lit(Some(vh), w) if vh == *h && w == *written);
                    if let Some(at) = values.iter().position(is) {
                        out.push((subject.to_string(), values.remove(at).1));
                    }
                }
                PObj::Lit(None, _) | PObj::Anon => {}
            }
        }
        Some(out)
    }

    /// Query `docs` as named graphs: the default graph becomes their union.
    pub fn set_graph_docs(&mut self, docs: Vec<GraphDoc>) {
        self.graph_docs = docs;
    }

    /// The named graphs, in the order the union reads them: the order of the
    /// table keyed by graph name, filled in the order of the set of ontologies
    /// (keyed by ontology identity) they were added from. Empty without
    /// `--use-graphs`, and when a graph cannot be built.
    pub fn named_graphs(&self) -> &[Queryable] {
        self.named_graphs.get_or_init(|| {
            use crate::owlapi_hash::{java_hashset_capacity, ontology_id_hash};
            use crate::sparql::jena_order as jo;
            let mut built: Vec<(String, i32, Queryable)> = Vec::new();
            for doc in &self.graph_docs {
                let model = match doc {
                    GraphDoc::Root(m) => Ok(m.clone()),
                    GraphDoc::Import(src) => match &src.path {
                        Some(p) => crate::io::load(p),
                        None => crate::io::load_iri(&src.iri, None),
                    },
                };
                let Ok(model) = model else { return Vec::new() };
                let (iri, version) = crate::build::model_ontology_id(&model);
                let name = match (&iri, doc) {
                    (Some(i), _) => i.clone(),
                    (None, GraphDoc::Import(src)) => src.iri.clone(),
                    (None, GraphDoc::Root(_)) => String::new(),
                };
                let id = ontology_id_hash(iri.as_deref(), version.as_deref());
                let Ok(q) = Queryable::from_model(&model) else { return Vec::new() };
                built.push((name, id, q));
            }
            let spread = |h: i32| {
                let h = h as u32;
                (h ^ (h >> 16)) as usize
            };
            let cap = java_hashset_capacity(built.len());
            let mut order: Vec<usize> = (0..built.len()).collect();
            // The set of ontologies, then the name-keyed table filled from it.
            order.sort_by_key(|&i| spread(built[i].1) & (cap - 1));
            let rank: std::collections::HashMap<usize, usize> = order.iter().enumerate().map(|(r, &i)| (i, r)).collect();
            order.sort_by_key(|&i| (spread(jo::node_hash(&built[i].0)) & (cap - 1), rank[&i]));
            let mut slots: Vec<Option<Queryable>> = built.into_iter().map(|(_, _, q)| Some(q)).collect();
            order.into_iter().filter_map(|i| slots[i].take()).collect()
        })
    }

    /// The nodes an arbitrary-length path `?v <pred>* <root>` binds, in the order
    /// it binds them.
    ///
    /// The path is walked backwards from `root`: a node is emitted when it is
    /// first reached, and each of its own reachers is then walked in turn, depth
    /// first — so a node always precedes everything that only it reaches.
    pub fn path_order(&self, root: &str, predicate: &str) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let mut seen: std::collections::HashSet<String> = Default::default();
        let mut stack = vec![root.to_string()];
        while let Some(node) = stack.pop() {
            if !seen.insert(node.clone()) {
                continue;
            }
            out.push(node.clone());
            if let Some(reachers) = self.object_subjects(&node, predicate) {
                for r in reachers.into_iter().rev() {
                    stack.push(r);
                }
            }
        }
        out
    }

    /// The triples of `subject`, each as its predicate and its object's lexical
    /// form, in the order the graph answers them. A triple whose object has no
    /// reproducible hash holds its place in the subject's bunch and is not among
    /// them. `None` where `subject` is no IRI.
    pub fn subject_triples(&self, subject: &str) -> Option<Vec<(String, String)>> {
        let found = self.graph_by_graph(|g| g.subject_triples_here(subject))?;
        Some(found.into_iter().map(|(predicate, lexical, _)| (predicate, lexical)).collect())
    }

    /// [`Queryable::subject_triples`] of this graph alone, each with its object's
    /// solution-table form (see [`term_to_tsv`]), which tells two literals of one
    /// text apart.
    ///
    /// The subject's whole bunch is replayed, filled in the entity's own render
    /// order: its type triple, then its class axioms, then its annotations by
    /// property and value.
    fn subject_triples_here(&self, subject: &str) -> Option<Vec<(String, String, String)>> {
        use crate::sparql::jena_order as jo;
        const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
        const SUBCLASS: &str = "http://www.w3.org/2000/01/rdf-schema#subClassOf";
        const SUBPROP: &str = "http://www.w3.org/2000/01/rdf-schema#subPropertyOf";
        const EQUIV: &str = "http://www.w3.org/2002/07/owl#equivalentClass";
        const DISJOINT: &str = "http://www.w3.org/2002/07/owl#disjointWith";
        let n = oxigraph::model::NamedNodeRef::new(subject).ok()?;
        let mut bunch: Vec<(u8, String, Term)> = Vec::new();
        for q in self.store.quads_for_pattern(Some(n.into()), None, None, None) {
            let q = q.ok()?;
            let pred = q.predicate.as_str().to_string();
            // The entity's axioms are written in their own order — its declaration,
            // then its class axioms, then everything else — and only within the last
            // group does the property decide.
            let rank = match pred.as_str() {
                RDF_TYPE => 0u8,
                EQUIV => 1,
                SUBCLASS | SUBPROP => 2,
                DISJOINT => 3,
                _ => 4,
            };
            bunch.push((rank, pred, q.object));
        }
        bunch.sort_by(|(rank, pred, object), (other_rank, other_pred, other)| {
            (rank.cmp(other_rank))
                .then_with(|| natural_order::iri_cmp(pred, other_pred))
                .then_with(|| self.natural_order.annotation_value(&owl_value(object), &owl_value(other)))
        });
        // An object whose hash cannot be reproduced — an anonymous class
        // expression, a literal of a datatype whose value is not modelled — still
        // holds its place. It fills a slot, so it decides when the bunch stops
        // being a flat array and when the table grows, even though which slot it
        // takes is unknown.
        let object_hash = |object: &Term| match object {
            Term::NamedNode(o) => Some(jo::node_hash(o.as_str())),
            Term::Literal(l) => literal_value_hash(l.value(), l.datatype().as_str(), l.language().is_some()),
            _ => None,
        };
        let s = jo::node_hash(subject);
        let hashes: Vec<Option<i32>> = bunch
            .iter()
            .map(|(_, pred, object)| Some(jo::triple_hash(s, jo::node_hash(pred), object_hash(object)?)))
            .collect();
        let placed = jo::bunch_order(&hashes).into_iter().map(|i| &bunch[i]);
        Some(placed.map(|(_, pred, o)| (pred.clone(), term_to_string(o), term_to_tsv(o))).collect())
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
        let (results, explanation) = query.query.on_store(&self.store).explain();
        // The plan is only finalised once the solutions have been consumed, and a
        // query worth explaining is one too slow to run — so drop them unread and
        // report the plan the optimizer chose.
        drop(results);
        let mut buf = Vec::new();
        if explanation.write_in_json(&mut buf).is_ok() {
            status!("sparql plan: {}", String::from_utf8_lossy(&buf));
        }
    }

    /// Run a query of ANY form and return either a solution table or a serialized
    /// graph. `query --query <FILE> <OUT>` accepts every query form and writes
    /// whatever the form produces — a CONSTRUCT there yields RDF in `--format`, not
    /// a three-column table. MONDO's `mirror-hgnc` is
    /// `merge -i hgnc_gene.nt query --format ttl --query construct-hgnc.sparql
    /// mirror/hgnc.owl`; rendering that as a table would write a TSV with a
    /// `subject predicate object` header where the next step reads Turtle.
    pub fn run_query(
        &self,
        sparql: &str,
        rdf_fmt: oxigraph::io::RdfFormat,
    ) -> Result<QueryOutput> {
        self.explain_if_asked(sparql);
        let graph = PreparedQuery::parse(sparql)?.evaluate(&self.store, |results| {
            let QueryResults::Graph(triples) = results else { return Ok(None) };
            // A constructed graph takes its prefix map from the QUERY, and the
            // serializer writes that map into the file, so the prefixes survive
            // into whatever reads it back. uPheno's `components/upheno-bridge.owl`
            // is one of these graphs re-serialised, and `semapv:` reaches its
            // `Prefix(…)` block only because the construct's prologue declared it.
            let mut ser = oxigraph::io::RdfSerializer::from_format(rdf_fmt);
            for (name, iri) in query_prefixes(sparql) {
                ser = ser
                    .with_prefix(&name, &iri)
                    .map_err(|e| anyhow!("PREFIX {name}: <{iri}>: {e}"))?;
            }
            let mut serializer = ser.for_writer(Vec::new());
            for t in triples {
                let t = t.map_err(|e| anyhow!("triple error: {e}"))?;
                serializer.serialize_triple(&t).map_err(|e| anyhow!("serializing: {e}"))?;
            }
            Ok(Some(serializer.finish().map_err(|e| anyhow!("finishing: {e}"))?))
        })?;
        match graph {
            Some(rdf) => Ok(QueryOutput::Graph(rdf)),
            // Not a graph query — re-run through the table path (cheap: the store
            // is in memory and the query has already been validated).
            None => Ok(QueryOutput::Table(self.query_table(sparql)?)),
        }
    }

    /// Run a SELECT and return the raw solutions: the variable names in
    /// projection order, and one `Option<Term>` per variable per row (`None`
    /// where a row leaves a variable unbound).
    pub fn raw_solutions(
        &self,
        sparql: &str,
    ) -> Result<(Vec<String>, Vec<Vec<Option<Term>>>)> {
        PreparedQuery::parse(sparql)?.evaluate(&self.store, |results| {
            let QueryResults::Solutions(solutions) = results else {
                bail!("SELECT query expected (the query does not produce solutions)");
            };
            let vars: Vec<String> =
                solutions.variables().iter().map(|v| v.as_str().to_string()).collect();
            let mut rows = Vec::new();
            for sol in solutions {
                let sol = sol.map_err(|e| anyhow!("solution error: {e}"))?;
                rows.push((0..vars.len()).map(|i| sol.get(i).cloned()).collect());
            }
            Ok((vars, rows))
        })
    }

    /// Run a SPARQL CONSTRUCT query and serialize the resulting graph as RDF in
    /// `fmt` (Turtle by default). Errors if the query is not a CONSTRUCT/DESCRIBE
    /// (i.e. does not yield a graph).
    pub fn construct(&self, sparql: &str, fmt: oxigraph::io::RdfFormat) -> Result<Vec<u8>> {
        PreparedQuery::parse(sparql)?.evaluate(&self.store, |results| match results {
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

/// The `PREFIX name: <iri>` declarations of a query's prologue, in order.
///
/// Only the prologue — everything up to the first query form — so a `PREFIX`
/// inside a string literal in the WHERE clause cannot be mistaken for one.
pub(crate) fn query_prefixes(sparql: &str) -> Vec<(String, String)> {
    let head = {
        let upper = sparql.to_ascii_uppercase();
        ["CONSTRUCT", "SELECT", "ASK", "DESCRIBE", "INSERT", "DELETE"]
            .iter()
            .filter_map(|k| upper.find(k))
            .min()
            .map_or(sparql, |i| &sparql[..i])
    };
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| {
        regex::Regex::new(r"(?i)\bPREFIX\s+([A-Za-z_][A-Za-z0-9_.\-]*)?\s*:\s*<([^>]*)>").unwrap()
    });
    re.captures_iter(head)
        .map(|c| {
            (
                c.get(1).map_or(String::new(), |m| m.as_str().to_string()),
                c[2].to_string(),
            )
        })
        .collect()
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

/// The annotation value a term of the graph states.
fn owl_value(t: &Term) -> horned_owl::model::AnnotationValue<crate::model::Str> {
    use horned_owl::model::{AnnotationValue, AnonymousIndividual, Build, Literal};
    let build = Build::new();
    match t {
        Term::NamedNode(n) => AnnotationValue::IRI(build.iri(n.as_str())),
        Term::Literal(l) => AnnotationValue::Literal(match (l.language(), l.datatype().as_str()) {
            (Some(lang), _) => Literal::Language { literal: l.value().to_string(), lang: lang.to_string() },
            (None, "http://www.w3.org/2001/XMLSchema#string") => Literal::Simple { literal: l.value().to_string() },
            (None, datatype) => {
                Literal::Datatype { literal: l.value().to_string(), datatype_iri: build.iri(datatype) }
            }
        }),
        other => AnnotationValue::AnonymousIndividual(AnonymousIndividual(other.to_string().into())),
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
            c => c.to_string(),
        })
        .collect()
}

/// A term as a SPARQL-TSV cell writes it.
pub(crate) fn term_to_tsv(t: &Term) -> String {
    match t {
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
        // `xsd:decimal` abbreviates only WITH a '.' — bare `2` would read back as
        // an integer, so the dot has to be there before the datatype is dropped.
        "decimal" => {
            let body = lex.strip_prefix(['+', '-']).unwrap_or(lex);
            let Some((int, frac)) = body.split_once('.') else { return None };
            let ok = !(int.is_empty() && frac.is_empty())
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
    /// Returned as indices into `hashes`, in iteration order.
    pub fn bunch_order(hashes: &[Option<i32>]) -> Vec<usize> {
        let n = hashes.len();
        if n < 10 {
            return (0..n).rev().filter(|i| hashes[*i].is_some()).collect();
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

    /// The hash of a solution binding over `(variable name, node hash)` pairs —
    /// the key a GROUP BY groups on. Seeded, then XOR-folded, so the order the
    /// variables are visited in does not matter.
    pub fn binding_hash(entries: &[(&str, i32)]) -> i32 {
        let mut h: i32 = 0xC0;
        for (var, node) in entries {
            h ^= java_string_hash(var).wrapping_mul(31);
            h ^= *node;
        }
        h
    }

    /// The order the subjects of a graph are read back in, given their node
    /// hashes in the order each subject FIRST gained a triple.
    ///
    /// The graph keeps one bunch per subject in a slot map that starts with ten
    /// slots and a threshold of five: a new subject takes the first free slot at
    /// or below `hash * 127`, and when the subject count REACHES the threshold
    /// the map regrows to the next prime above twice its capacity, re-placing
    /// the subjects by walking the old slots in ascending order. Reading is slot
    /// by slot, ascending. Returned as indices into `hashes`.
    pub fn bunch_map_order(hashes: &[i32]) -> Vec<usize> {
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
            let slot = find_slot(&keys, cap, h);
            keys[slot] = Some(idx);
            size += 1;
            if size == threshold {
                let old = std::mem::take(&mut keys);
                cap = next_size(cap.saturating_mul(2));
                threshold = (cap as f64 * 0.5) as usize;
                keys = vec![None; cap as usize];
                for cell in old.into_iter().flatten() {
                    let s = find_slot(&keys, cap, hashes[cell]);
                    keys[s] = Some(cell);
                }
            }
        }
        keys.into_iter().flatten().collect()
    }

    /// The table `n` distinct keys end up in, for a map that starts out sized for
    /// eight and doubles whenever three quarters of its slots are spoken for.
    pub fn group_table_capacity(n: usize) -> usize {
        let mut cap = 16usize;
        while n > cap * 3 / 4 {
            cap *= 2;
        }
        cap
    }

    /// The slot a key of hash `h` occupies in a table of `capacity` slots: the
    /// high half of the hash folded into the low half, masked to the table.
    pub fn group_slot(h: i32, capacity: usize) -> usize {
        let spread = h ^ ((h as u32) >> 16) as i32;
        (spread as usize) & (capacity - 1)
    }
}

/// What a query of arbitrary form produced.
pub enum QueryOutput {
    /// A SELECT/ASK solution table.
    Table(QueryTable),
    /// A CONSTRUCT/DESCRIBE graph, already serialized.
    Graph(Vec<u8>),
}

/// A query parsed the way owlmake evaluates every query: its text through
/// [`coerce_having_aliases`], and each `REGEX` and `REPLACE` in it evaluated by
/// owlmake ([`patterns`]).
/// [`update`] parses an update the same way. No other path hands a query or an
/// update to the engine (`tests/architecture.rs`), so no command reads one
/// differently from another.
pub(crate) struct PreparedQuery {
    query: PreparedSparqlQuery,
    patterns: Arc<patterns::Patterns>,
}

impl PreparedQuery {
    pub(crate) fn parse(sparql: &str) -> Result<PreparedQuery> {
        PreparedQuery::parse_as(sparql, |pattern| pattern)
    }

    /// The query with `rewrite` applied to its pattern.
    fn parse_as(sparql: &str, rewrite: impl FnOnce(GraphPattern) -> GraphPattern) -> Result<PreparedQuery> {
        let mut query = SparqlParser::new()
            .parse_query(&coerce_having_aliases(sparql))
            .map_err(|e| anyhow!("SPARQL parse error: {e}"))?;
        let (Query::Select { pattern, .. }
        | Query::Construct { pattern, .. }
        | Query::Describe { pattern, .. }
        | Query::Ask { pattern, .. }) = &mut query;
        *pattern = rewrite(std::mem::take(pattern));
        patterns::route_query(&mut query).map_err(|why| anyhow!("{why}"))?;
        let patterns = Arc::new(patterns::Patterns::default());
        Ok(PreparedQuery { query: patterns.register(SparqlEvaluator::new()).for_query(query), patterns })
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

/// Apply the update `sparql` to `store`, parsed as [`PreparedQuery`] parses a
/// query.
pub(crate) fn update(store: &Store, sparql: &str) -> Result<()> {
    let mut update = SparqlParser::new()
        .parse_update(&coerce_having_aliases(sparql))
        .map_err(|e| anyhow!("SPARQL parse error: {e}"))?;
    patterns::route_update(&mut update).map_err(|why| anyhow!("{why}"))?;
    let patterns = Arc::new(patterns::Patterns::default());
    let applied = patterns.register(SparqlEvaluator::new()).for_update(update).on_store(store).execute();
    patterns.finish()?;
    applied.map_err(|e| anyhow!("{e}"))
}

// ---------------------------------------------------------------------------
// Lexical scaffolding for reading a query as text
// ---------------------------------------------------------------------------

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
// HAVING / ORDER BY over a SELECT-expression alias
// ---------------------------------------------------------------------------

/// Inline a SELECT-expression alias where the same query level's `HAVING` (or
/// `ORDER BY`) refers to it: `(COUNT(?x) AS ?n) … HAVING (?n > 1)` becomes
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
/// both) and of EFO's `multiple-label-violation.sparql`. ORDER BY gets the same
/// treatment, for the same reason.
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
        // Only from the first HAVING/ORDER onward: GROUP BY sits before them and
        // must keep its own variables. LIMIT/OFFSET take integers, so including
        // them costs nothing.
        let Some(start) = (close + 1..end).find(|&k| {
            keyword_at(&lower, &mask, k, "having") || keyword_at(&lower, &mask, k, "order")
        }) else {
            continue;
        };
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

/// One `ORDER BY` condition.
pub(crate) struct SortKey {
    /// The variable sorted on; `None` when the condition is an expression.
    pub variable: Option<String>,
    pub descending: bool,
}

/// What a query says about grouping and ordering its solutions, read from the
/// parsed query — so a keyword in a comment, a string literal or an IRI is never
/// taken for a clause.
#[derive(Default)]
pub(crate) struct SolutionModifiers {
    /// The query's own `ORDER BY` conditions, in order; `None` when it has none.
    /// A subquery's `ORDER BY` is not the query's own.
    pub order_by: Option<Vec<SortKey>>,
    /// Whether the query or any subquery of it has an `ORDER BY`.
    pub sorts_anywhere: bool,
    /// The variables the query's own `GROUP BY` groups on, in the order it names
    /// them. Empty when it has none: an aggregate without one is a single
    /// implicit group. A key that is an unnamed expression carries a name no
    /// projection can show.
    pub group_by: Vec<String>,
    /// Whether a `HAVING`, or a `VALUES` after the query, may leave groups out.
    pub filters_groups: bool,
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
            GraphPattern::Group { inner, variables, .. } => {
                return Some(OwnGroup { solutions: inner, keys: variables, filtered })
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

/// The [`SolutionModifiers`] of `sparql`. A text that is not a query has none.
pub(crate) fn solution_modifiers(sparql: &str) -> SolutionModifiers {
    fn sorts(p: &GraphPattern) -> bool {
        match p {
            GraphPattern::OrderBy { .. } => true,
            GraphPattern::Join { left, right }
            | GraphPattern::LeftJoin { left, right, .. }
            | GraphPattern::Lateral { left, right }
            | GraphPattern::Union { left, right }
            | GraphPattern::Minus { left, right } => sorts(left) || sorts(right),
            GraphPattern::Filter { inner, .. }
            | GraphPattern::Graph { inner, .. }
            | GraphPattern::Extend { inner, .. }
            | GraphPattern::Project { inner, .. }
            | GraphPattern::Distinct { inner }
            | GraphPattern::Reduced { inner }
            | GraphPattern::Slice { inner, .. }
            | GraphPattern::Group { inner, .. }
            | GraphPattern::Service { inner, .. } => sorts(inner),
            GraphPattern::Bgp { .. } | GraphPattern::Path { .. } | GraphPattern::Values { .. } => false,
        }
    }

    // Parsed as it stands, without the rewrite that inlines a SELECT alias into
    // `ORDER BY`: the condition is wanted as the query wrote it.
    let Ok(query) = SparqlParser::new().parse_query(sparql) else {
        return SolutionModifiers::default();
    };
    let (Query::Select { pattern, .. }
    | Query::Construct { pattern, .. }
    | Query::Describe { pattern, .. }
    | Query::Ask { pattern, .. }) = &query;

    let mut out = SolutionModifiers { sorts_anywhere: sorts(pattern), ..Default::default() };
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
    let GraphPattern::Project { inner, .. } = p else { return out };
    p = inner;
    if let GraphPattern::OrderBy { inner, expression } = p {
        let key = |key: &OrderExpression| {
            let (e, descending) = match key {
                OrderExpression::Asc(e) => (e, false),
                OrderExpression::Desc(e) => (e, true),
            };
            let variable = match e {
                Expression::Variable(v) => Some(v.as_str().to_string()),
                _ => None,
            };
            SortKey { variable, descending }
        };
        out.order_by = Some(expression.iter().map(key).collect());
        p = inner;
    }
    if let Some(group) = own_group(p) {
        out.group_by = group.keys.iter().map(|v| v.as_str().to_string()).collect();
        out.filters_groups = group.filtered;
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

/// The form of `sparql`, found by skipping the prologue. Detected textually so a
/// query that fails to parse still gets a sensible output extension, and via
/// [`code_mask`] so a `SELECT` inside a comment or literal is ignored.
pub fn query_form(sparql: &str) -> QueryForm {
    let lower = sparql.to_ascii_lowercase();
    let mask = code_mask(sparql);
    for i in 0..sparql.len() {
        if keyword_at(&lower, &mask, i, "select") {
            return QueryForm::Select;
        }
        if keyword_at(&lower, &mask, i, "ask") {
            return QueryForm::Ask;
        }
        if keyword_at(&lower, &mask, i, "construct") {
            return QueryForm::Construct;
        }
        if keyword_at(&lower, &mask, i, "describe") {
            return QueryForm::Describe;
        }
    }
    QueryForm::Select
}

/// A simple tabular query result.
pub struct QueryTable {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
    /// The same cells in SPARQL-TSV form (see [`term_to_tsv`]). Empty when the
    /// result did not come from a SELECT — and also when a SELECT matched
    /// nothing, which is why [`QueryTable::select`] exists separately.
    pub tsv_rows: Vec<Vec<String>>,
    /// Whether the result is a SELECT solution sequence. `render` needs this
    /// independently of `tsv_rows`: a SELECT that matched NOTHING still gets the
    /// SPARQL-TSV header (`?var`), whereas an ASK/CONSTRUCT table never does.
    /// Keying off `tsv_rows.is_empty()` alone would silently degrade every
    /// zero-row report to the CSV-style header.
    pub select: bool,
}

impl QueryTable {
    /// The rows as `{column: value}` maps — the record form the language
    /// bindings turn into DataFrames. Empty cells are omitted from a row's map.
    pub fn records(&self) -> Vec<std::collections::BTreeMap<String, String>> {
        self.rows
            .iter()
            .map(|row| {
                self.columns
                    .iter()
                    .zip(row)
                    .filter(|(_, v)| !v.is_empty())
                    .map(|(c, v)| (c.clone(), v.clone()))
                    .collect()
            })
            .collect()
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
        let rows = if csv || !self.select { &self.rows } else { &self.tsv_rows };
        for row in rows {
            let cells: Vec<String> = if csv {
                row.iter().map(|c| escape_csv(c)).collect()
            } else {
                row.clone()
            };
            out.push_str(&cells.join(sep));
            out.push_str(nl);
        }
        out
    }
}

fn escape_csv(s: &str) -> String {
    // CSV quoting: quote on `"`, `,`, CR or LF, doubling any `"`.
    if s.contains(',') || s.contains('"') || s.contains('\n') || s.contains('\r') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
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

    #[test]
    fn inlines_into_order_by_too() {
        let q = "SELECT ?s (COUNT(?o) AS ?n) WHERE { ?s ?p ?o } GROUP BY ?s ORDER BY DESC(?n)";
        let out = coerce_having_aliases(q);
        assert!(out.contains("DESC((COUNT(?o)))"), "{out}");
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
                RdfParser::from_format(oxigraph::io::RdfFormat::NTriples),
                b"<http://x/1> <http://x/p> \"a\" .\n\
                  <http://x/1> <http://x/p> \"b\" .\n\
                  <http://x/2> <http://x/p> \"c\" .\n" as &[u8],
            )
            .unwrap();
        let q = Queryable {
            store,
            type_order: Default::default(),
            object_order: Default::default(),
            natural_order: Default::default(),
            named_graphs: Default::default(),
            graph_docs: Vec::new(),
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
        let empty = QueryTable {
            columns: vec!["cls".into(), "n".into()],
            rows: Vec::new(),
            tsv_rows: Vec::new(),
            select: true,
        };
        assert_eq!(empty.render(false), "?cls\t?n\n");
        assert_eq!(empty.render(true), "cls,n\r\n");
    }
}

#[cfg(test)]
mod solution_modifier_tests {
    use super::{solution_modifiers, without_comments};

    fn order(sparql: &str) -> Option<Vec<(Option<String>, bool)>> {
        solution_modifiers(sparql).order_by.map(|keys| keys.into_iter().map(|k| (k.variable, k.descending)).collect())
    }

    #[test]
    fn the_order_is_the_querys_own_clause() {
        let v = |name: &str, descending: bool| (Some(name.to_string()), descending);
        assert_eq!(order("SELECT ?s WHERE { ?s ?p ?o } ORDER BY ?s DESC(?o) LIMIT 3"), Some(vec![v("s", false), v("o", true)]));
        assert_eq!(order("# it's\nSELECT ?s WHERE { ?s ?p \"Crohn's\" } ORDER BY ?s"), Some(vec![v("s", false)]));
        assert_eq!(order("SELECT DISTINCT ?s WHERE { ?s ?p ?o } ORDER BY UCASE(STR(?s)) ?o"), Some(vec![(None, false), v("o", false)]));
        // A SELECT alias sorted on is the variable the query names.
        assert_eq!(
            order("SELECT ?s (COUNT(?o) AS ?n) WHERE { ?s ?p ?o } GROUP BY ?s HAVING (?n > 1) ORDER BY DESC(?n)"),
            Some(vec![v("n", true)])
        );
        assert_eq!(order("CONSTRUCT { ?s ?p ?o } WHERE { ?s ?p ?o } ORDER BY ?s"), Some(vec![v("s", false)]));
        assert_eq!(order("SELECT ?s WHERE { ?s ?p ?o }\n# ORDER BY ?s"), None);
        assert_eq!(order("SELECT ?s WHERE { ?s ?p \"} ORDER BY ?s\" }"), None);
        assert_eq!(order("SELECT ?s WHERE { ?s <http://x/ORDER%20BY> ?o }"), None);
    }

    #[test]
    fn a_subquerys_clauses_are_not_the_querys_own() {
        let sub = "SELECT ?s WHERE { { SELECT ?s (COUNT(?o) AS ?n) WHERE { ?s ?p ?o } GROUP BY ?s ORDER BY ?n } }";
        let m = solution_modifiers(sub);
        assert!(m.order_by.is_none());
        assert!(m.sorts_anywhere);
        assert!(m.group_by.is_empty());
        let filtered = "SELECT ?s WHERE { { SELECT ?s WHERE { ?s ?p ?o } GROUP BY ?s } FILTER(isIRI(?s)) }";
        assert!(solution_modifiers(filtered).group_by.is_empty());
        assert!(!solution_modifiers(filtered).sorts_anywhere);
    }

    #[test]
    fn the_group_is_the_variables_in_the_order_named() {
        let group = |q: &str| solution_modifiers(q).group_by;
        assert_eq!(
            group("SELECT ?b ?a (COUNT(?o) AS ?n) WHERE { ?a ?b ?o } GROUP BY ?b ?a HAVING (COUNT(?o) > 1) ORDER BY ?n LIMIT 5"),
            ["b", "a"]
        );
        assert_eq!(group("SELECT ?k (COUNT(?o) AS ?n) WHERE { ?s ?p ?o } GROUP BY (STR(?s) AS ?k)"), ["k"]);
        assert_eq!(group("SELECT ?s (COUNT(?o) AS ?n) WHERE { ?s ?p ?o } GROUP BY ?s VALUES ?s { <http://x/a> }"), ["s"]);
        // An implicit group has no key, and neither has a clause in a comment.
        assert!(group("SELECT (COUNT(?o) AS ?n) WHERE { ?s ?p ?o }").is_empty());
        assert!(group("# group by ?s\nSELECT ?s WHERE { ?s ?p \"GROUP BY ?s\" }").is_empty());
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
        assert!(!m.distinct && m.limit.is_none());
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
            query_form("PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#>\nCONSTRUCT { ?s ?p ?o } WHERE {}"),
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

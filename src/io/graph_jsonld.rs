//! A constructed graph as JSON-LD: `om query --format jsonld`.
//!
//! The document is compact. Its context has a term for each property, called by
//! the property's local name and typed by the first value the graph has for it,
//! and then the query's prefixes. A value the term's type fits is written under
//! the term, as its bare text or IRI; any other is written under the property's
//! IRI, shortened by a prefix where one fits, with its language or its type beside
//! it. A number or a boolean JSON has the same way is a JSON one, and a list is a
//! `@list`.

use crate::io::jena_ttl::{prefix_map_order, JNode, JenaGraph};
use crate::java_number::{double_to_string, parse_double};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const RDF_FIRST: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#first";
const RDF_REST: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#rest";
const RDF_NIL: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#nil";
const RDF_LIST: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#List";
const XSD_BOOLEAN: &str = "http://www.w3.org/2001/XMLSchema#boolean";
const XSD_INTEGER: &str = "http://www.w3.org/2001/XMLSchema#integer";
const XSD_DOUBLE: &str = "http://www.w3.org/2001/XMLSchema#double";

/// The graph as JSON-LD, with the query's prefixes.
pub(crate) fn write(graph: &JenaGraph, prefixes: &[(String, String)]) -> Vec<u8> {
    let context = Context::of(graph, prefixes);
    let mut nodes: Vec<Json> = nodes(graph).iter().map(|node| context.node(node)).collect();
    let mut document = Json::Object(match (nodes.len(), nodes.pop()) {
        (1, Some(Json::Object(node))) => node,
        (_, last) => vec![("@graph".to_string(), Json::Array(nodes.into_iter().chain(last).collect()))],
    });
    document.set("@context", context.written);
    let mut out = String::new();
    document.print(0, &mut out);
    out.push('\n');
    out.into_bytes()
}

/// A JSON value, an object's members in the order they are written.
#[derive(Clone, Debug, PartialEq)]
enum Json {
    Text(String),
    /// A number or a boolean, as it is written.
    Bare(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

impl Json {
    fn text(text: &str) -> Json {
        Json::Text(text.to_string())
    }

    /// Give an object's member a value. One it has keeps its place.
    fn set(&mut self, name: &str, value: Json) {
        let Json::Object(members) = self else { return };
        match members.iter_mut().find(|(n, _)| n == name) {
            Some((_, held)) => *held = value,
            None => members.push((name.to_string(), value)),
        }
    }

    /// Give an object's member one more value: the second makes it an array.
    fn add(&mut self, name: &str, value: Json) {
        let Json::Object(members) = self else { return };
        match members.iter_mut().find(|(n, _)| n == name) {
            Some((_, Json::Array(held))) => held.push(value),
            Some((_, held)) => {
                let first = std::mem::replace(held, Json::Array(Vec::new()));
                *held = Json::Array(vec![first, value]);
            }
            None => members.push((name.to_string(), value)),
        }
    }

    fn print(&self, depth: usize, out: &mut String) {
        match self {
            Json::Text(text) => quote(text, out),
            Json::Bare(text) => out.push_str(text),
            Json::Array(values) => {
                out.push_str("[ ");
                for (i, value) in values.iter().enumerate() {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    value.print(depth, out);
                }
                out.push_str(if values.is_empty() { "]" } else { " ]" });
            }
            Json::Object(members) if members.is_empty() => out.push_str("{ }"),
            Json::Object(members) => {
                for (i, (name, value)) in members.iter().enumerate() {
                    out.push_str(if i == 0 { "{\n" } else { ",\n" });
                    out.push_str(&"  ".repeat(depth + 1));
                    quote(name, out);
                    out.push_str(" : ");
                    value.print(depth + 1, out);
                }
                out.push('\n');
                out.push_str(&"  ".repeat(depth));
                out.push('}');
            }
        }
    }
}

fn quote(text: &str, out: &mut String) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\0'..='\u{1f}' => out.push_str(&format!("\\u{:04X}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// A node with what the graph says of it.
struct Node {
    id: String,
    types: Vec<String>,
    /// Each property with its values, in the order the graph first has it.
    properties: Vec<(String, Vec<Value>)>,
}

#[derive(Clone, Debug, PartialEq)]
enum Value {
    Node(String),
    Literal { value: Json, language: Option<String>, datatype: Option<String> },
    List(Vec<Value>),
}

/// The nodes a document holds, in the order of their names: every one the graph
/// has a triple about, less the cells of the lists that are written as such.
fn nodes(graph: &JenaGraph) -> Vec<Node> {
    let mut labels: HashMap<u32, usize> = HashMap::new();
    let mut name = |node: u32| match graph.node(node) {
        // A blank node is numbered where the graph first has it.
        JNode::Bnode(_) | JNode::Made(..) => {
            let next = labels.len();
            format!("_:b{}", labels.entry(node).or_insert(next))
        }
        JNode::Iri(iri) => iri.to_string(),
        JNode::Lit(literal) => literal.lex.clone(),
    };
    let mut nodes: Vec<Node> = Vec::new();
    for (subject, triples) in graph.read_back() {
        let mut node = Node { id: name(subject), types: Vec::new(), properties: Vec::new() };
        for (p, o) in triples {
            let p = graph.predicate(p);
            let value = match graph.node(o) {
                JNode::Lit(held) => literal(&held.lex, held.lang.as_deref(), held.dt.as_deref()),
                _ => Value::Node(name(o)),
            };
            match value {
                Value::Node(kind) if p == RDF_TYPE && graph.about(o).is_empty() => node.types.push(kind),
                value => match node.properties.iter_mut().find(|(property, _)| property == p) {
                    Some((_, values)) => values.push(value),
                    None => node.properties.push((p.to_string(), vec![value])),
                },
            }
        }
        nodes.push(node);
    }
    gather_lists(&mut nodes);
    nodes.sort_by(|a, b| compare(&a.id, &b.id));
    nodes
}

/// A literal, with the JSON number or boolean it is where it is written as one.
/// An `xsd:integer` that JSON's is not is text with no type, as is an `xsd:double`
/// past the largest there is.
fn literal(lex: &str, lang: Option<&str>, dt: Option<&str>) -> Value {
    let plain = |value| Value::Literal { value, language: None, datatype: None };
    if let Some(lang) = lang {
        return Value::Literal { value: Json::text(lex), language: Some(lang.to_lowercase()), datatype: None };
    }
    let digits = lex.strip_prefix(['-', '+']).unwrap_or(lex);
    match dt {
        None => plain(Json::text(lex)),
        Some(XSD_BOOLEAN) if matches!(lex, "true" | "false") => plain(Json::Bare(lex.to_string())),
        Some(XSD_INTEGER) if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) => {
            match lex.parse::<i32>() {
                Ok(n) if n.to_string() == lex => plain(Json::Bare(lex.to_string())),
                _ => plain(Json::text(lex)),
            }
        }
        Some(XSD_DOUBLE) if digits.starts_with(|c: char| c == '.' || c.is_ascii_digit()) && !lex.ends_with(['d', 'D', 'f', 'F']) => {
            match parse_double(lex) {
                Some(n) if n.is_finite() => plain(Json::Bare(double_to_string(n))),
                Some(_) => plain(Json::text(lex)),
                None => Value::Literal { value: Json::text(lex), language: None, datatype: dt.map(str::to_string) },
            }
        }
        Some(dt) => Value::Literal { value: Json::text(lex), language: None, datatype: Some(dt.to_string()) },
    }
}

/// Write each list as one: read up from `rdf:nil`, a cell that one triple names
/// and that holds a member and a rest alone goes into the list its `rdf:rest` is
/// part of. The first cell of a list that is itself a member of one stays a node,
/// with the rest of its members as a list.
fn gather_lists(nodes: &mut Vec<Node>) {
    // The place of each value that names a node: its subject, its property and
    // where it stands among that property's values.
    type Place = (usize, usize, usize);
    let mut named: HashMap<String, Vec<Place>> = HashMap::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for (n, node) in nodes.iter().enumerate() {
        index.insert(node.id.clone(), n);
        for (p, (_, values)) in node.properties.iter().enumerate() {
            for (v, value) in values.iter().enumerate() {
                if let Value::Node(id) = value {
                    named.entry(id.clone()).or_default().push((n, p, v));
                }
            }
        }
    }
    let mut gathered: HashSet<usize> = HashSet::new();
    for mut head in named.get(RDF_NIL).cloned().unwrap_or_default() {
        let mut members = Vec::new();
        let mut cells = Vec::new();
        while nodes[head.0].properties[head.1].0 == RDF_REST {
            let Some(member) = member(&nodes[head.0]) else { break };
            let Some([place]) = named.get(&nodes[head.0].id).map(Vec::as_slice) else { break };
            members.push(member);
            cells.push(head.0);
            head = *place;
            if !nodes[head.0].id.starts_with("_:") {
                break;
            }
        }
        if nodes[head.0].properties[head.1].0 == RDF_FIRST {
            let Some(first) = cells.pop() else { continue };
            members.pop();
            let Some(rest) = nodes[first].properties.iter().position(|(p, _)| p == RDF_REST) else { continue };
            head = (first, rest, 0);
        }
        members.reverse();
        nodes[head.0].properties[head.1].1[head.2] = Value::List(members);
        gathered.extend(cells);
    }
    let mut n = 0;
    nodes.retain(|_| {
        n += 1;
        !gathered.contains(&(n - 1))
    });
}

/// The member a list's cell holds, where the cell holds one and a rest alone.
fn member(cell: &Node) -> Option<Value> {
    let of = |property: &str| match cell.properties.iter().find(|(p, _)| p == property)?.1.as_slice() {
        [value] => Some(value.clone()),
        _ => None,
    };
    let bare = cell.properties.len() == 2 && (cell.types.is_empty() || cell.types == [RDF_LIST]);
    of(RDF_REST).filter(|_| bare)?;
    of(RDF_FIRST)
}

/// What a name in the document stands for.
struct Term {
    iri: String,
    /// The type of the values written under it: `@id` for a node, `None` for text.
    kind: Option<String>,
}

struct Context {
    terms: Vec<(String, Term)>,
    /// The term for an IRI and the type of its values. The shortest comes first.
    by_iri: HashMap<String, Vec<(Option<String>, String)>>,
    /// The namespace of the names that have no prefix.
    vocab: Option<String>,
    written: Json,
}

impl Context {
    fn of(graph: &JenaGraph, prefixes: &[(String, String)]) -> Context {
        let mut written = Json::Object(Vec::new());
        let mut terms: Vec<(String, Term)> = Vec::new();
        for (p, o) in graph.read_back().flat_map(|(_, triples)| triples) {
            let p = graph.predicate(p);
            let name = local_name(p);
            if p == RDF_TYPE || terms.iter().any(|(n, _)| n == name) {
                continue;
            }
            let kind = match graph.node(o) {
                JNode::Lit(literal) if literal.lang.is_some() => None,
                JNode::Lit(literal) => literal.dt.clone(),
                _ => Some("@id".to_string()),
            };
            let mut term = Json::Object(vec![("@id".to_string(), Json::text(p))]);
            if let Some(kind) = &kind {
                term.set("@type", Json::text(kind));
            }
            written.set(name, term);
            terms.push((name.to_string(), Term { iri: p.to_string(), kind }));
        }
        let mut vocab = None;
        for (prefix, namespace) in prefix_map_order(prefixes) {
            if prefix.is_empty() {
                written.set("@vocab", Json::text(&namespace));
                vocab = Some(namespace);
                continue;
            }
            written.set(&prefix, Json::text(&namespace));
            terms.retain(|(n, _)| *n != prefix);
            terms.push((prefix, Term { iri: namespace, kind: None }));
        }
        terms.sort_by(|(a, _), (b, _)| shortest(a, b));
        let mut by_iri: HashMap<String, Vec<(Option<String>, String)>> = HashMap::new();
        for (name, term) in &terms {
            by_iri.entry(term.iri.clone()).or_default().push((term.kind.clone(), name.clone()));
        }
        Context { terms, by_iri, vocab, written }
    }

    /// A property or a type by the name the document gives it: the term for values
    /// of `kind`, else what follows the vocabulary's namespace, else a prefixed
    /// name, else its IRI.
    fn name(&self, iri: &str, kind: Option<&str>) -> String {
        if let Some(terms) = self.by_iri.get(iri) {
            let of = |kind: Option<&str>| terms.iter().find(|(k, _)| k.as_deref() == kind);
            if let Some((_, term)) = of(kind).or_else(|| of(None)) {
                return term.clone();
            }
        }
        if let Some(rest) = self.vocab.as_deref().and_then(|v| iri.strip_prefix(v)) {
            if !rest.is_empty() && self.term(rest).is_none() {
                return rest.to_string();
            }
        }
        self.shortened(iri)
    }

    fn term(&self, name: &str) -> Option<&Term> {
        self.terms.iter().find(|(n, _)| n == name).map(|(_, term)| term)
    }

    /// An IRI by the shortest prefixed name there is for it, or in full.
    fn shortened(&self, iri: &str) -> String {
        self.terms
            .iter()
            .filter(|(name, _)| !name.contains(':'))
            .filter_map(|(name, term)| {
                let rest = iri.strip_prefix(term.iri.as_str()).filter(|rest| !rest.is_empty())?;
                Some(format!("{name}:{rest}"))
            })
            .filter(|name| self.term(name).is_none())
            .min_by(|a, b| shortest(a, b))
            .unwrap_or_else(|| iri.to_string())
    }

    fn node(&self, node: &Node) -> Json {
        let mut out = Json::Object(vec![("@id".to_string(), Json::Text(self.shortened(&node.id)))]);
        for kind in &node.types {
            out.add("@type", Json::Text(self.name(kind, Some("@id"))));
        }
        let mut properties: Vec<&(String, Vec<Value>)> = node.properties.iter().collect();
        properties.sort_by(|(a, _), (b, _)| compare(a, b));
        for (property, values) in properties {
            for value in values {
                let name = self.name(property, self.kind(value).as_deref());
                let written = self.value(&name, value);
                out.add(&name, written);
            }
        }
        out
    }

    /// The type of the term a value is written under: a list's is the one all its
    /// members have.
    fn kind(&self, value: &Value) -> Option<String> {
        match value {
            Value::Node(_) => Some("@id".to_string()),
            Value::Literal { datatype, .. } => datatype.clone(),
            Value::List(members) => {
                let mut kinds = members.iter().map(|member| self.kind(member));
                let first = kinds.next()??;
                kinds.all(|kind| kind.as_deref() == Some(&first)).then_some(first)
            }
        }
    }

    /// A value as it stands under the name `under`.
    fn value(&self, under: &str, value: &Value) -> Json {
        let expected = self.term(under).and_then(|term| term.kind.as_deref());
        match value {
            Value::Node(id) => {
                let id = Json::Text(self.shortened(id));
                if expected == Some("@id") {
                    return id;
                }
                Json::Object(vec![("@id".to_string(), id)])
            }
            Value::Literal { value, language: Some(language), .. } => Json::Object(vec![
                ("@language".to_string(), Json::text(language)),
                ("@value".to_string(), value.clone()),
            ]),
            Value::Literal { value, datatype: Some(datatype), .. } if expected != Some(datatype) => {
                Json::Object(vec![
                    ("@type".to_string(), Json::Text(self.name(datatype, Some("@id")))),
                    ("@value".to_string(), value.clone()),
                ])
            }
            Value::Literal { value, .. } => value.clone(),
            Value::List(members) => {
                let members = members.iter().map(|member| self.value(under, member)).collect();
                Json::Object(vec![("@list".to_string(), Json::Array(members))])
            }
        }
    }
}

/// Text in the order of its UTF-16 units.
fn compare(a: &str, b: &str) -> Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

fn shortest(a: &str, b: &str) -> Ordering {
    let units = |s: &str| s.encode_utf16().count();
    units(a).cmp(&units(b)).then_with(|| compare(a, b))
}

/// What a property is called in the context: what follows the last `#`, or the
/// last `/` where there is none, or for a URN the last `:`, less the `.` and `-` it
/// starts with.
fn local_name(iri: &str) -> &str {
    let start = |c: char| iri.rfind(c).map(|i| i + 1);
    let last = start('#').or_else(|| if iri.starts_with("urn:") { start(':') } else { start('/') });
    let from = last.max(iri.find(':').map(|i| i + 1)).unwrap_or(0);
    // A character that no local name has ends the search for a longer one.
    let is_local = |c: char| {
        crate::owlapi_hash::is_ncname_start(c) || c.is_ascii_digit() || "\\~.-!$&'()*+,;=/?#@%:".contains(c)
    };
    let from = iri[from..].char_indices().rfind(|(_, c)| !is_local(*c)).map_or(from, |(i, c)| from + i + c.len_utf8());
    iri[from..].trim_start_matches(['.', '-'])
}

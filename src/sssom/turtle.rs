//! A mapping set in Turtle: as the graph its schema gives it, or as an ontology whose
//! axioms are the mappings.
//!
//! The text is that of the graph and of nothing else. A subject is written once, with its
//! type first and its other properties by their IRIs, the values of each in order. A node
//! with no IRI stands where its one reader names it. The subjects with an IRI are in the
//! order of how often another names them and then of their IRIs, and those with none come
//! after. A name has a prefix where the set, the schema or Turtle's usual list has one for
//! its namespace, and the prefixes the document declares are the ones its names have.
//!
//! What a slot's value is follows the schema of the release the build writes as
//! ([`Release`]). A set of ODK 1.6 has no IRI: its identifier is a property of it, and an
//! address is a literal. In the later releases the identifier is the set's IRI, and an
//! address is one.
//!
//! The mappings, which have no IRI, are in the order the set has them in.

use std::collections::{BTreeMap, HashMap};

use anyhow::{Context, Result};

use super::release::Release;
use super::schema::{entity_type, slot_of, Of, Range, OWL, SCHEMA_PREFIXES, SSSOM, XSD};
use super::table::Table;
use super::{flatten_value, split_multivalued, Mapping, MappingSet};

const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const RDFS_LABEL: &str = "http://www.w3.org/2000/01/rdf-schema#label";

/// A node of the graph. The order is that of the values of a property: a node with no IRI,
/// an IRI, a literal.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Node {
    Blank(usize),
    Iri(String),
    /// A text, with the local name of its datatype in [`XSD`] where it has one.
    Literal(String, Option<&'static str>),
}

/// The prefixes a document may use without the set or the schema having them.
const USUAL_PREFIXES: &[(&str, &str)] = &[
    ("brick", "https://brickschema.org/schema/Brick#"),
    ("csvw", "http://www.w3.org/ns/csvw#"),
    ("dc", "http://purl.org/dc/elements/1.1/"),
    ("dcat", "http://www.w3.org/ns/dcat#"),
    ("dcmitype", "http://purl.org/dc/dcmitype/"),
    ("dcterms", "http://purl.org/dc/terms/"),
    ("dcam", "http://purl.org/dc/dcam/"),
    ("doap", "http://usefulinc.com/ns/doap#"),
    ("foaf", "http://xmlns.com/foaf/0.1/"),
    ("geo", "http://www.opengis.net/ont/geosparql#"),
    ("odrl", "http://www.w3.org/ns/odrl/2/"),
    ("org", "http://www.w3.org/ns/org#"),
    ("prof", "http://www.w3.org/ns/dx/prof/"),
    ("prov", "http://www.w3.org/ns/prov#"),
    ("qb", "http://purl.org/linked-data/cube#"),
    ("schema", "https://schema.org/"),
    ("sh", "http://www.w3.org/ns/shacl#"),
    ("skos", "http://www.w3.org/2004/02/skos/core#"),
    ("sosa", "http://www.w3.org/ns/sosa/"),
    ("ssn", "http://www.w3.org/ns/ssn/"),
    ("time", "http://www.w3.org/2006/time#"),
    ("vann", "http://purl.org/vocab/vann/"),
    ("void", "http://rdfs.org/ns/void#"),
    ("wgs", "https://www.w3.org/2003/01/geo/wgs84_pos#"),
    ("owl", OWL),
    ("rdf", "http://www.w3.org/1999/02/22-rdf-syntax-ns#"),
    ("rdfs", "http://www.w3.org/2000/01/rdf-schema#"),
    ("xsd", XSD),
    ("xml", "http://www.w3.org/XML/1998/namespace"),
];

/// The mapping set in Turtle. As an ontology (`owl`) each mapping is an axiom that annotates
/// the statement it makes, the set is the ontology's own annotations, and each property a
/// mapping has is declared.
pub fn to_turtle(set: &MappingSet, owl: bool) -> Result<String> {
    let release = Release::current();
    let turned = if owl { turned(set, release) } else { set.clone() };
    let set = &turned;
    let mut graph = Graph::default();
    let held = Blanks::default();
    let about = add_set(&mut graph, set, release, &held);
    if owl {
        add_ontology(&mut graph, set, release, &about, &held)?;
    } else {
        for mapping in &set.mappings {
            let node = add_mapping(&mut graph, set, mapping, release, &held);
            graph.add(&about, format!("{SSSOM}mappings"), node);
        }
        graph.add(&about, RDF_TYPE.into(), Node::Iri(format!("{SSSOM}MappingSet")));
    }
    Ok(graph.write(Names::of(set, release)))
}

/// The nodes with no IRI, numbered as they are made.
#[derive(Default)]
struct Blanks(std::cell::Cell<usize>);

impl Blanks {
    fn next(&self) -> Node {
        self.0.set(self.0.get() + 1);
        Node::Blank(self.0.get())
    }
}

/// Add what the set states of itself, and give the node it is.
fn add_set(graph: &mut Graph, set: &MappingSet, release: Release, blanks: &Blanks) -> Node {
    let id = set.metadata.get("mapping_set_id").map(super::value_to_cell);
    let about = match id.filter(|_| release > Release::V1_6_0) {
        Some(id) => Node::Iri(id),
        None => blanks.next(),
    };
    for (slot, stated) in &set.metadata {
        if slot == "extension_definitions" {
            add_extensions(graph, set, stated, &about, blanks);
            continue;
        }
        if slot == "mapping_set_id" && release > Release::V1_6_0 {
            continue;
        }
        let Some((iri, range)) = slot_of(slot, Of::Set, release) else { continue };
        // A text that stands in the header as a number is one.
        if let (Range::Text, serde_yaml::Value::Number(n)) = (range, stated) {
            let datatype = if n.is_f64() { "double" } else { "integer" };
            graph.add(&about, iri, Node::Literal(n.to_string(), Some(datatype)));
            continue;
        }
        let texts: Vec<String> = match stated {
            serde_yaml::Value::String(text) if super::is_multivalued(slot) => split_multivalued(text),
            stated => flatten_value(stated),
        };
        for text in texts {
            graph.add_value(set, &about, &iri, range, &text, release);
        }
    }
    about
}

/// The definitions of a set's extensions, each a node of its own.
fn add_extensions(graph: &mut Graph, set: &MappingSet, stated: &serde_yaml::Value, about: &Node, blanks: &Blanks) {
    for definition in stated.as_sequence().into_iter().flatten() {
        let node = blanks.next();
        graph.add(about, format!("{SSSOM}extension_definitions"), node.clone());
        graph.add(&node, RDF_TYPE.into(), Node::Iri(format!("{SSSOM}ExtensionDefinition")));
        for (slot, is_an_entity) in [("slot_name", false), ("property", true), ("type_hint", true)] {
            let Some(text) = definition.get(slot).and_then(serde_yaml::Value::as_str) else { continue };
            let value =
                if is_an_entity { Node::Iri(set.expand(text)) } else { Node::Literal(text.to_string(), None) };
            graph.add(&node, format!("{SSSOM}{slot}"), value);
        }
    }
}

/// Add what `mapping` states, and give the node it is: its record's where it names one.
fn add_mapping(graph: &mut Graph, set: &MappingSet, mapping: &Mapping, release: Release, blanks: &Blanks) -> Node {
    let record = mapping.get("record_id").filter(|id| !id.is_empty() && release > Release::V1_6_0);
    let node = record.map_or_else(|| blanks.next(), |id| Node::Iri(set.expand(id)));
    graph.add(&node, RDF_TYPE.into(), Node::Iri(format!("{OWL}Axiom")));
    for (slot, cell) in mapping {
        let Some((iri, range)) = slot_of(slot, Of::Mapping, release) else { continue };
        let texts = if super::is_multivalued(slot) { split_multivalued(cell) } else { vec![cell.clone()] };
        for text in texts {
            graph.add_value(set, &node, &iri, range, &text, release);
        }
    }
    // ODK 1.6.1 says of a mapping with no confidence, in a set where another has one, that
    // it is no number.
    if release == Release::V1_6_1 {
        for slot in ["confidence", "similarity_score"] {
            let has = |mapping: &Mapping| mapping.get(slot).is_some_and(|cell| !cell.is_empty());
            if !has(mapping) && set.mappings.iter().any(has) {
                graph.add(&node, format!("{SSSOM}{slot}"), Node::Literal("NaN".into(), Some("double")));
            }
        }
    }
    node
}

/// Add the mappings as the axioms of the ontology the set `about` is.
fn add_ontology(graph: &mut Graph, set: &MappingSet, release: Release, about: &Node, blanks: &Blanks) -> Result<()> {
    graph.add(about, RDF_TYPE.into(), Node::Iri(format!("{OWL}Ontology")));
    for mapping in &set.mappings {
        let node = add_mapping(graph, set, mapping, release, blanks);
        for property in graph.properties_of(&node) {
            if property != RDF_TYPE && !property.starts_with(&format!("{OWL}annotated")) {
                graph.add(&Node::Iri(property), RDF_TYPE.into(), Node::Iri(format!("{OWL}AnnotationProperty")));
            }
        }
        let entity = |slot: &str| {
            let cell = mapping.get(slot).filter(|cell| !cell.is_empty());
            cell.map(|cell| iri_of(set, cell, release)).with_context(|| format!("a mapping has no `{slot}`"))
        };
        let (subject, predicate, object) = (entity("subject_id")?, entity("predicate_id")?, entity("object_id")?);
        let kind = match predicate.strip_prefix(OWL) {
            Some("equivalentClass") => Some("Class"),
            Some("equivalentProperty") => Some("ObjectProperty"),
            _ => None,
        };
        let (subject, object) = (Node::Iri(subject), Node::Iri(object));
        for (kind, entity) in kind.into_iter().flat_map(|kind| [(kind, &subject), (kind, &object)]) {
            graph.add(entity, RDF_TYPE.into(), Node::Iri(format!("{OWL}{kind}")));
        }
        graph.add(&subject, predicate, object);
    }
    Ok(())
}

/// The IRI `text` is: a CURIE by the prefixes of the set, and in ODK 1.6 by those of the
/// schema where the set has none for it.
fn iri_of(set: &MappingSet, text: &str, release: Release) -> String {
    let of_the_schema = || {
        let (prefix, local) = text.split_once(':').filter(|_| release == Release::V1_6_0)?;
        let (_, namespace) = SCHEMA_PREFIXES.iter().find(|(p, _)| *p == prefix)?;
        Some(format!("{namespace}{local}"))
    };
    let iri = set.expand(text);
    if iri == text { of_the_schema().unwrap_or(iri) } else { iri }
}

/// The set with the mappings turned round that an ontology of `release` has so: every one
/// `sssom invert` turns, and in the releases before the last those of
/// `sssom:superClassOf`, which then say `rdfs:subClassOf`.
fn turned(set: &MappingSet, release: Release) -> MappingSet {
    let inverse = if release >= Release::V1_7 {
        super::cli::inverse_predicates()
    } else {
        BTreeMap::from([("sssom:superClassOf".to_string(), "rdfs:subClassOf".to_string())])
    };
    let mut turned = set.clone();
    Table::of(&set.columns, &set.mappings).inverted(None, &inverse, false, false).into_set(&mut turned);
    turned
}

/// What is stated of each subject, in the order the subjects were first named.
#[derive(Default)]
struct Graph {
    subjects: Vec<(Node, BTreeMap<String, Vec<Node>>)>,
    at: HashMap<Node, usize>,
}

impl Graph {
    fn add(&mut self, subject: &Node, property: String, value: Node) {
        let at = *self.at.entry(subject.clone()).or_insert_with(|| {
            self.subjects.push((subject.clone(), BTreeMap::new()));
            self.subjects.len() - 1
        });
        let values = self.subjects[at].1.entry(property).or_default();
        if !values.contains(&value) {
            values.push(value);
        }
    }

    /// Add the value `text` is of a slot that holds `range`: none where it is empty.
    fn add_value(&mut self, set: &MappingSet, subject: &Node, iri: &str, range: Range, text: &str, release: Release) {
        if text.is_empty() {
            return;
        }
        let plain = || Node::Literal(text.to_string(), None);
        let value = match range {
            Range::Entity => Node::Iri(iri_of(set, text, release)),
            Range::Address if release == Release::V1_6_0 => Node::Literal(text.to_string(), Some("anyURI")),
            Range::Address => Node::Iri(set.expand(text)),
            Range::Text => plain(),
            Range::Number if text.trim().parse::<f64>().is_ok() => Node::Literal(text.trim().into(), Some("double")),
            Range::Number => plain(),
            Range::Date => Node::Literal(text.to_string(), Some("date")),
            Range::EntityType => entity_type(text).map_or_else(plain, Node::Iri),
            Range::Modifier if release == Release::V1_6_0 || text != "Not" => plain(),
            Range::Modifier => Node::Iri(format!("{SSSOM}NegatedPredicate")),
            Range::Version => Node::Iri(format!("{SSSOM}version{text}")),
        };
        self.add(subject, iri.to_string(), value);
    }

    fn properties_of(&self, subject: &Node) -> Vec<String> {
        self.at.get(subject).map(|at| self.subjects[*at].1.keys().cloned().collect()).unwrap_or_default()
    }

    /// The document, its names as `names` has them.
    fn write(mut self, mut names: Names) -> String {
        let mut named: HashMap<Node, usize> = HashMap::new();
        for (subject, properties) in &mut self.subjects {
            names.meet(subject, false);
            for (property, values) in properties {
                if property != RDF_TYPE {
                    names.meet(&Node::Iri(property.clone()), true);
                }
                values.sort_unstable();
                for value in values {
                    names.meet(value, false);
                    *named.entry(value.clone()).or_default() += 1;
                }
            }
        }
        let is_blank = |node: &Node| matches!(node, Node::Blank(_));
        let mut order: Vec<(bool, usize, &Node)> = self
            .subjects
            .iter()
            .map(|(subject, _)| (is_blank(subject), named.get(subject).copied().unwrap_or(0), subject))
            .collect();
        order.sort_unstable();
        let mut text = names.declarations();
        for (is_blank, times, subject) in order {
            if is_blank && times > 0 {
                continue;
            }
            text.push('\n');
            text += &if is_blank { "[]".to_string() } else { names.write(subject) };
            self.write_properties(subject, 0, &mut names, &mut text);
            text += " .\n";
        }
        text + "\n\n"
    }

    /// Write the properties of `subject` at `depth`, each behind the one before it.
    fn write_properties(&self, subject: &Node, depth: usize, names: &mut Names, text: &mut String) {
        let indent = |depth: usize| "    ".repeat(depth);
        let Some(at) = self.at.get(subject) else { return };
        let mut properties: Vec<(&String, &Vec<Node>)> = self.subjects[*at].1.iter().collect();
        properties.sort_by_key(|(property, _)| (*property != RDF_TYPE, *property != RDFS_LABEL, *property));
        for (n, (property, values)) in properties.into_iter().enumerate() {
            if n > 0 {
                *text += &format!(" ;\n{}", indent(depth + 1));
            } else {
                text.push(' ');
            }
            *text += &if property == RDF_TYPE { "a".to_string() } else { names.write(&Node::Iri(property.clone())) };
            for (n, value) in values.iter().enumerate() {
                if n > 0 {
                    *text += &format!(",\n{}", indent(depth + 2));
                } else {
                    text.push(' ');
                }
                if matches!(value, Node::Blank(_)) {
                    text.push('[');
                    self.write_properties(value, depth + 2, names, text);
                    *text += " ]";
                } else {
                    *text += &names.write(value);
                }
            }
        }
    }
}

/// The prefixes the names of a document may have, and those they do.
#[derive(Default)]
struct Names {
    /// Each prefix with its namespace, one of each.
    bound: Vec<(String, String)>,
    used: BTreeMap<String, String>,
}

impl Names {
    fn of(set: &MappingSet, release: Release) -> Names {
        let mut names = Names::default();
        for (prefix, namespace) in USUAL_PREFIXES {
            names.bind(prefix, namespace);
        }
        let schema = SCHEMA_PREFIXES.iter().filter(|_| release == Release::V1_6_0);
        let built_in = super::converter::SSSOM_BUILT_IN.iter();
        let stated = set.curie_map.iter().map(|(prefix, namespace)| (prefix.as_str(), namespace.as_str()));
        for (prefix, namespace) in schema.chain(built_in).copied().chain(stated) {
            names.bind(prefix, namespace);
        }
        names
    }

    fn namespace(&self, prefix: &str) -> Option<&str> {
        self.bound.iter().find(|(p, _)| p == prefix).map(|(_, namespace)| namespace.as_str())
    }

    fn prefix(&self, namespace: &str) -> Option<&str> {
        self.bound.iter().find(|(_, n)| n == namespace).map(|(prefix, _)| prefix.as_str())
    }

    /// Give `namespace` the prefix `prefix`, in place of any it has. A prefix another
    /// namespace has is given a number.
    fn bind(&mut self, prefix: &str, namespace: &str) {
        let free = |names: &Names, prefix: &str| names.namespace(prefix).is_none_or(|bound| bound == namespace);
        let mut taken = prefix.to_string();
        if !free(self, prefix) {
            let stem = if prefix.is_empty() { "default" } else { prefix };
            let mut numbers = 1..;
            taken = loop {
                let numbered = format!("{stem}{}", numbers.next().expect("a number"));
                if free(self, &numbered) {
                    break numbered;
                }
            };
        }
        self.bound.retain(|(_, n)| n != namespace);
        self.bound.push((taken, namespace.to_string()));
    }

    /// Take in the names `node` is written with. A property (`always`) has a prefix even
    /// where nothing gives its namespace one.
    fn meet(&mut self, node: &Node, always: bool) {
        match node {
            Node::Blank(_) => {}
            Node::Iri(iri) => {
                self.shortened(iri, always);
            }
            Node::Literal(_, datatype) => {
                if let Some(datatype) = datatype {
                    self.shortened(&format!("{XSD}{datatype}"), false);
                }
            }
        }
    }

    /// `iri` with a prefix, where it has one.
    fn shortened(&mut self, iri: &str, always: bool) -> Option<String> {
        let (namespace, local) = match split(iri) {
            Some((namespace, _)) => {
                // A longer namespace a prefix has: `…/obo/HP_` in `…/obo/`.
                let longer = self.bound.iter().map(|(_, bound)| bound);
                let longer = longer.filter(|bound| bound.starts_with(namespace) && iri.starts_with(*bound));
                let namespace = longer.max_by_key(|bound| bound.len()).map_or(namespace, String::as_str).to_string();
                let local = iri[namespace.len()..].to_string();
                (namespace, local)
            }
            // The IRI of a namespace itself.
            None => (iri.to_string(), String::new()),
        };
        if self.prefix(&namespace).is_none() {
            if !always || local.is_empty() {
                return None;
            }
            let free = (1..).map(|n| format!("ns{n}")).find(|prefix| self.namespace(prefix).is_none());
            self.bind(&free.expect("a number"), &namespace);
        }
        if local.ends_with('.') {
            return None;
        }
        let prefix = self.prefix(&namespace)?;
        // No prefix of Turtle's begins with an underscore.
        let prefix = if prefix.starts_with('_') { format!("p{prefix}") } else { prefix.to_string() };
        let name = format!("{prefix}:{}", local.replace('(', "\\(").replace(')', "\\)"));
        self.used.insert(prefix, namespace);
        Some(name)
    }

    fn write(&mut self, node: &Node) -> String {
        match node {
            Node::Blank(n) => format!("_:b{n}"),
            Node::Iri(iri) => self.shortened(iri, false).unwrap_or_else(|| format!("<{iri}>")),
            Node::Literal(text, None) => quoted(text),
            Node::Literal(text, Some("integer")) => text.clone(),
            Node::Literal(text, Some(datatype)) => {
                let number = text.parse::<f64>().ok().filter(|_| *datatype == "double");
                if let Some(number) = number.filter(|number| number.is_finite()) {
                    return exponential(number);
                }
                let iri = format!("{XSD}{datatype}");
                let datatype = self.shortened(&iri, false).unwrap_or_else(|| format!("<{iri}>"));
                format!("{}^^{datatype}", quoted(text))
            }
        }
    }

    fn declarations(&self) -> String {
        self.used.iter().map(|(prefix, namespace)| format!("@prefix {prefix}: <{namespace}> .\n")).collect()
    }
}

/// The namespace of `iri` and its name there: the name is the end of it that is made of
/// letters, digits and `.-_%()`, from the first letter, digit or underscore on.
fn split(iri: &str) -> Option<(&str, &str)> {
    let in_a_name = |c: char| c.is_alphanumeric() || matches!(c, '\u{b7}' | '\u{387}' | '-' | '.' | '_' | '%' | '(' | ')');
    let behind = iri.char_indices().rev().find(|(_, c)| !in_a_name(*c)).map(|(at, c)| at + c.len_utf8())?;
    let starts = |c: char| c.is_alphanumeric() || c == '_';
    let at = behind + iri[behind..].find(starts)?;
    Some(iri.split_at(at))
}

/// `number` as its digits and an exponent: seven digits at the most, and no nought at the
/// end of them.
fn exponential(number: f64) -> String {
    let text = format!("{number:.6e}");
    let (digits, exponent) = text.split_once('e').expect("an exponent");
    let digits = digits.trim_end_matches('0').trim_end_matches('.');
    let (sign, exponent) = exponent.strip_prefix('-').map_or(('+', exponent), |exponent| ('-', exponent));
    format!("{digits}e{sign}{exponent:0>2}")
}

/// `text` between quotation marks, three of them where it has more than one line.
fn quoted(text: &str) -> String {
    let escaped = text.replace('\\', "\\\\").replace('\r', "\\r");
    if !text.contains('\n') {
        return format!("\"{}\"", escaped.replace('"', "\\\""));
    }
    let mut escaped = escaped.replace("\"\"\"", "\\\"\\\"\\\"");
    if escaped.ends_with('"') && !escaped.ends_with("\\\"") {
        escaped.truncate(escaped.len() - 1);
        escaped += "\\\"";
    }
    format!("\"\"\"{escaped}\"\"\"")
}

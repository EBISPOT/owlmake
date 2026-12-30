//! A graph in Turtle, as the set commands and `babelon convert` write one.
//!
//! The text is that of the graph and of nothing else. A subject is written once, with its
//! type first and its other properties by their IRIs, the values of each in order. A node
//! with no IRI stands where its one reader names it. The subjects with an IRI are in the
//! order of how often another names them and then of their IRIs, and those with none come
//! after, in the order they were made. A name has a prefix where one is bound to its
//! namespace, and the prefixes the document declares are the ones its names have.

use std::collections::{BTreeMap, HashMap};

pub(crate) const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const RDFS_LABEL: &str = "http://www.w3.org/2000/01/rdf-schema#label";
const OWL: &str = "http://www.w3.org/2002/07/owl#";
const XSD: &str = "http://www.w3.org/2001/XMLSchema#";

/// A node of the graph. The order is that of the values of a property: a node with no IRI,
/// an IRI, a literal, those of a language after the others.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Node {
    Blank(usize),
    Iri(String),
    /// A text, with the local name of its datatype in [`XSD`] where it has one.
    Literal(String, Option<&'static str>),
    /// A language, and a text in it.
    Tagged(String, String),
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

/// The nodes with no IRI, numbered as they are made.
#[derive(Default)]
pub(crate) struct Blanks(std::cell::Cell<usize>);

impl Blanks {
    pub(crate) fn next(&self) -> Node {
        self.0.set(self.0.get() + 1);
        Node::Blank(self.0.get())
    }
}

/// What is stated of each subject, in the order the subjects were first named.
#[derive(Default)]
pub(crate) struct Graph {
    subjects: Vec<(Node, BTreeMap<String, Vec<Node>>)>,
    at: HashMap<Node, usize>,
}

impl Graph {
    pub(crate) fn add(&mut self, subject: &Node, property: String, value: Node) {
        let at = *self.at.entry(subject.clone()).or_insert_with(|| {
            self.subjects.push((subject.clone(), BTreeMap::new()));
            self.subjects.len() - 1
        });
        let values = self.subjects[at].1.entry(property).or_default();
        if !values.contains(&value) {
            values.push(value);
        }
    }

    pub(crate) fn properties_of(&self, subject: &Node) -> Vec<String> {
        self.at.get(subject).map(|at| self.subjects[*at].1.keys().cloned().collect()).unwrap_or_default()
    }

    /// The document, its names as `names` has them.
    pub(crate) fn write(mut self, mut names: Names) -> String {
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
pub(crate) struct Names {
    /// Each prefix with its namespace, one of each.
    bound: Vec<(String, String)>,
    used: BTreeMap<String, String>,
    /// What each IRI met so far is written as with a prefix, or that it is not.
    known: HashMap<String, Option<String>>,
}

impl Names {
    /// Those that Turtle's usual list gives.
    pub(crate) fn usual() -> Names {
        let mut names = Names::default();
        for (prefix, namespace) in USUAL_PREFIXES {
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
    pub(crate) fn bind(&mut self, prefix: &str, namespace: &str) {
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
        self.known.clear();
        self.bound.retain(|(_, n)| n != namespace);
        self.bound.push((taken, namespace.to_string()));
    }

    /// Take in the names `node` is written with. A property (`always`) has a prefix even
    /// where nothing gives its namespace one.
    fn meet(&mut self, node: &Node, always: bool) {
        match node {
            Node::Blank(_) | Node::Tagged(..) => {}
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
        if let Some(known) = self.known.get(iri).filter(|name| name.is_some() || !always) {
            return known.clone();
        }
        let name = self.shorten(iri, always);
        self.known.insert(iri.to_string(), name.clone());
        name
    }

    fn shorten(&mut self, iri: &str, always: bool) -> Option<String> {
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
            Node::Tagged(language, text) => format!("{}@{language}", quoted(text)),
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

//! Reading RDF/XML.
//!
//! [`parse`] turns the document into statements in the order it completes
//! them, naming each blank node as it is made, and [`order`] follows the
//! reader's translation of those statements to tell which name each
//! anonymous individual takes. [`Statements`] records both, for this parse
//! and for the Turtle reader's.

pub(crate) mod order;
pub(crate) mod parse;

use std::collections::{HashMap, HashSet};

use anyhow::Result;
use oxigraph::model::{BlankNode, Literal, NamedNode, NamedOrBlankNode, Triple};

use crate::io::entities::Kind;
use crate::io::imports::KindSet;
use order::Term;

const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const XSD_STRING: &str = "http://www.w3.org/2001/XMLSchema#string";
const OWL_IMPORTS: &str = "http://www.w3.org/2002/07/owl#imports";

/// A document read: its statements, in the order the parse made them, and
/// what reading them names.
pub(crate) struct Read {
    /// The statements, their predicates and objects in the current vocabulary
    /// ([`order::Order::synonym`]). A blank node that is an anonymous
    /// individual is labelled with the name it takes; any other keeps the
    /// parse's label.
    pub statements: Vec<Triple>,
    /// The order its statements are read in, beyond the order the parse made
    /// them: the axiom nodes and `owl:Annotation` nodes, by label, in the order
    /// their annotations are read, and the statements whose literal the
    /// document types `xsd:string`.
    pub order: horned_owl::io::rdf::reader::StatementOrder,
    /// The count after the document: the next blank node's number.
    pub next: u64,
    /// The prefixes the document declares, in the order it declares them: the
    /// entities of its internal subset, then its namespace declarations (the
    /// default namespace's name is empty).
    pub prefixes: Vec<(String, String)>,
    /// What the document states of its anonymous individuals under OWL's own
    /// annotation properties ([`OWL_ANNOTATION_PROPERTIES`]), each statement
    /// once, in the order the parse made them, with whether the document types
    /// its literal `xsd:string`. They are not among `statements`: each is an
    /// annotation of its individual and nothing else, and is translated as
    /// one where the model is made ([`crate::io::model_from_statements`]).
    pub individual_annotations: Vec<(Triple, bool)>,
    /// The kinds the document's statements read an IRI under that only an
    /// ontology it imports gives it: the statements are translated as though it
    /// declared each, which it does not ([`crate::io::model_from_statements`]).
    pub lent: Vec<(Kind, String)>,
    /// The statements nothing is read from.
    pub unread: Vec<Unread>,
}

/// A statement of the document the reader reads nothing from: its nodes by name,
/// a literal by its lexical form.
#[derive(Clone, Debug)]
pub(crate) struct Unread {
    pub subject: String,
    pub predicate: String,
    pub object: String,
    /// Whether the object is a literal.
    pub literal: bool,
}

/// The annotation properties OWL defines in its own namespace. A statement
/// under one of them about an anonymous individual annotates the individual,
/// as a statement under any other annotation property does: the obsoletion
/// stub `_:x owl:deprecated true` beside `_:x obo:IAO_0100001 …` is one
/// individual with two annotations.
const OWL_ANNOTATION_PROPERTIES: [&str; 5] = [
    "http://www.w3.org/2002/07/owl#deprecated",
    "http://www.w3.org/2002/07/owl#versionInfo",
    "http://www.w3.org/2002/07/owl#priorVersion",
    "http://www.w3.org/2002/07/owl#backwardCompatibleWith",
    "http://www.w3.org/2002/07/owl#incompatibleWith",
];

#[derive(Clone, PartialEq, Eq, Hash)]
enum Object {
    Node(Term),
    Literal { value: String, lang: Option<String>, datatype: Option<Term> },
}

/// A document's statements as the parse makes them, and the order the reader
/// translates them in.
pub(crate) struct Statements {
    order: order::Order,
    statements: Vec<(Term, Term, Object)>,
    /// The subject, predicate and text of every untyped literal statement
    /// and every one typed `xsd:string`, which are one literal: of the two,
    /// the subject's statement is the one the document makes first.
    strings: std::collections::HashSet<(Term, Term, String)>,
    typed_strings: std::collections::HashSet<usize>,
    /// Each literal statement, by the subject, predicate and literal the
    /// reader files it under, with its index.
    literals: std::collections::HashMap<(Term, Term, u32), usize>,
    prefixes: Vec<(String, String)>,
    /// Whether the document's untyped literals are `xsd:string`s.
    pub types_strings: bool,
    trace: bool,
}

impl Statements {
    /// No statements yet, the anonymous individuals to be numbered from
    /// `first_id`. With `trace`, print each statement to stderr as the parse
    /// makes it — `T s p o` for a node object, `L s p "v" @lang ^^datatype`
    /// for a literal — and each anonymous individual as it is named,
    /// `MINT _:genid<n> for node`.
    pub(crate) fn new(first_id: u64, trace: bool) -> Statements {
        Statements {
            order: order::Order::new(first_id, trace),
            statements: Vec::new(),
            strings: Default::default(),
            typed_strings: Default::default(),
            literals: Default::default(),
            prefixes: Vec::new(),
            types_strings: false,
            trace,
        }
    }

    /// The statements the reader left, in the order a hash set of them iterates.
    fn unread(&self, left: Vec<(Term, Term, Result<Term, u32>)>) -> Vec<Unread> {
        use crate::owlapi_hash::{hashset_order, iri_hash, java_string_hash};
        // A blank node's name is one word, where an IRI's hash is of its two halves.
        let hash = |name: &str| if name.starts_with("_:") { java_string_hash(name) } else { iri_hash(name) };
        let mut found: Vec<(i32, Unread)> = Vec::with_capacity(left.len());
        for (s, p, o) in left {
            let (subject, predicate) = (self.order.name(s).to_string(), self.order.name(p).to_string());
            let (of_object, object, literal) = match o {
                Ok(o) => (hash(self.order.name(o)), self.order.name(o).to_string(), false),
                Err(l) => {
                    let (value, lang, datatype) = self.order.literal_parts(l);
                    // A string the document gives no datatype is a plain literal, as a
                    // tagged one is.
                    let typed = self.types_strings
                        || self.literals.get(&(s, p, l)).is_some_and(|at| self.typed_strings.contains(at));
                    let datatype = if !lang.is_empty() || datatype == XSD_STRING && !typed {
                        "http://www.w3.org/1999/02/22-rdf-syntax-ns#PlainLiteral"
                    } else {
                        datatype
                    };
                    let parts = [java_string_hash(value), java_string_hash(lang), hash(datatype)];
                    let of_literal = parts.into_iter().fold(37i32, |h, part| h.wrapping_mul(37).wrapping_add(part));
                    (of_literal, value.to_string(), true)
                }
            };
            let own = hash(&subject).wrapping_mul(37).wrapping_add(hash(&predicate).wrapping_mul(17));
            found.push((own.wrapping_add(of_object), Unread { subject, predicate, object, literal }));
        }
        let hashes: Vec<i32> = found.iter().map(|(h, _)| *h).collect();
        let mut found: Vec<Option<Unread>> = found.into_iter().map(|(_, u)| Some(u)).collect();
        hashset_order(&hashes).into_iter().filter_map(|at| found[at].take()).collect()
    }

    /// The document read: its statements, each once where the document first
    /// makes it, each anonymous individual labelled with the name it takes.
    pub(crate) fn finish(mut self) -> Read {
        let mut names = self.order.end();
        let unread = self.unread(std::mem::take(&mut names.unread));
        // The reader holds a document's statements as a set: a statement made
        // twice is one statement.
        let mut seen = std::collections::HashSet::with_capacity(self.statements.len());
        let mut kept = vec![false; self.statements.len()];
        // An anonymous individual's statements under OWL's own annotation
        // properties are set aside, with whether each literal is typed
        // `xsd:string`. The header of an ontology with no IRI is a blank node
        // that is no individual: what it states annotates the ontology.
        let mut individual_annotations: Vec<((Term, Term, Object), bool)> = Vec::new();
        for (i, statement) in self.statements.iter().enumerate() {
            if !seen.insert(statement) {
                continue;
            }
            let (s, p, _) = statement;
            if !names.individuals.is_empty()
                && OWL_ANNOTATION_PROPERTIES.contains(&self.order.name(*p))
                && names.individuals.contains_key(self.order.name(*s))
                && !self.order.is_ontology(*s)
            {
                individual_annotations.push((statement.clone(), self.typed_strings.contains(&i)));
            } else {
                kept[i] = true;
            }
        }
        drop(seen);
        let mut position = 0;
        let mut positions = vec![None; kept.len()];
        let mut typed_strings = std::collections::HashSet::with_capacity(self.typed_strings.len());
        for (i, &keep) in kept.iter().enumerate() {
            if keep {
                if self.typed_strings.contains(&i) {
                    typed_strings.insert(position);
                }
                positions[i] = Some(position);
                position += 1;
            }
        }
        let mut keep = kept.into_iter();
        self.statements.retain(|_| keep.next().unwrap_or(true));
        self.typed_strings = typed_strings;
        let order = &self.order;
        let label = |t: Term| -> String {
            let name = order.name(t);
            match names.individuals.get(name) {
                Some(n) => format!("genid{n}"),
                None => name.strip_prefix("_:").unwrap_or(name).to_string(),
            }
        };
        let node = |t: Term| -> NamedOrBlankNode {
            let name = order.name(t);
            if name.starts_with("_:") {
                BlankNode::new_unchecked(label(t)).into()
            } else {
                NamedNode::new_unchecked(name).into()
            }
        };
        let triple = |(s, p, o): &(Term, Term, Object)| -> Triple {
            let object: oxigraph::model::Term = match o {
                Object::Node(o) => node(*o).into(),
                Object::Literal { value, lang, datatype } => match (datatype, lang) {
                    (Some(d), _) => {
                        Literal::new_typed_literal(value.clone(), NamedNode::new_unchecked(order.name(*d))).into()
                    }
                    (None, Some(l)) => Literal::new_language_tagged_literal_unchecked(value.clone(), l.clone()).into(),
                    (None, None) => Literal::new_simple_literal(value.clone()).into(),
                },
            };
            Triple::new(node(*s), NamedNode::new_unchecked(order.name(*p)), object)
        };
        let statements = self.statements.iter().map(triple).collect();
        let lent = self.lent();
        let individual_annotations =
            individual_annotations.iter().map(|(statement, typed)| (triple(statement), *typed)).collect();
        let unlabel = |nodes: &[String]| -> Vec<String> {
            nodes.iter().map(|n| n.strip_prefix("_:").unwrap_or(n).to_string()).collect()
        };
        let header_copies = names
            .header_copies
            .iter()
            .filter_map(|copy| match copy {
                order::HeaderCopy::Statement(s, p, l) => self
                    .literals
                    .get(&(*s, *p, *l))
                    .and_then(|&i| positions[i])
                    .map(horned_owl::io::rdf::reader::HeaderCopy::Statement),
                order::HeaderCopy::Block(b) => Some(horned_owl::io::rdf::reader::HeaderCopy::Block(
                    b.strip_prefix("_:").unwrap_or(b).to_string(),
                )),
            })
            .collect();
        let order = horned_owl::io::rdf::reader::StatementOrder {
            axiom_nodes: unlabel(&names.axiom_nodes),
            annotation_nodes: unlabel(&names.annotation_nodes),
            typed_strings: self.typed_strings,
            header_copies,
        };
        Read { statements, order, next: names.next, prefixes: self.prefixes, individual_annotations, lent, unread }
    }

    /// What [`Read::lent`] holds: the kinds a statement of the document is read
    /// by and the document does not state.
    ///
    /// A property the document gives no kind has every one its imports give it,
    /// but that one of them an annotation property states no value as data. An
    /// annotation property of the document's own is still an object property
    /// where an import has it as one. A datatype is one, and a class beside it
    /// decides what is read of an IRI that is both. Any other class is taken for
    /// one where it stands, and has to be stated only where the document defines
    /// it by a connective of its own.
    fn lent(&self) -> Vec<(Kind, String)> {
        let mut stated: HashMap<Term, KindSet> = HashMap::new();
        let mut defined: HashSet<Term> = HashSet::new();
        let mut lent = self.order.lent().peekable();
        if lent.peek().is_none() {
            return Vec::new();
        }
        for (s, p, o) in &self.statements {
            let Object::Node(o) = o else { continue };
            match self.order.name(*p) {
                RDF_TYPE => {
                    let object = self.order.name(*o);
                    if let Some((_, kind)) = DECLARED.iter().find(|(name, _)| *name == object) {
                        stated.entry(*s).or_default().add(*kind);
                    }
                }
                p if CONNECTIVES.contains(&p) => {
                    defined.insert(*s);
                }
                _ => {}
            }
        }
        let mut out = Vec::new();
        for (t, known) in lent {
            use Kind::{AnnotationProperty as Annotation, Class, DataProperty as Data, Datatype, ObjectProperty as Object};
            let own = stated.get(&t).copied().unwrap_or_default();
            let mut read_as = |kind: Kind| out.push((kind, self.order.name(t).to_string()));
            if ![Object, Data, Annotation].iter().any(|kind| own.has(*kind)) {
                for kind in [Object, Annotation] {
                    if known.has(kind) {
                        read_as(kind);
                    }
                }
                if known.has(Data) && !known.has(Annotation) {
                    read_as(Data);
                }
            } else if known.has(Object) && !own.has(Object) && !own.has(Data) {
                read_as(Object);
            }
            if known.has(Datatype) && !own.has(Datatype) {
                read_as(Datatype);
            }
            let both = known.has(Datatype) || own.has(Datatype);
            if known.has(Class) && !own.has(Class) && (both || defined.contains(&t)) {
                read_as(Class);
            }
        }
        out
    }
}

/// The type a declaration of each kind of entity states.
pub(crate) const DECLARED: [(&str, Kind); 5] = [
    ("http://www.w3.org/2002/07/owl#Class", Kind::Class),
    ("http://www.w3.org/2002/07/owl#ObjectProperty", Kind::ObjectProperty),
    ("http://www.w3.org/2002/07/owl#DatatypeProperty", Kind::DataProperty),
    ("http://www.w3.org/2002/07/owl#AnnotationProperty", Kind::AnnotationProperty),
    ("http://www.w3.org/2000/01/rdf-schema#Datatype", Kind::Datatype),
];

/// The predicates that define a named class where it is their subject.
const CONNECTIVES: [&str; 4] = [
    "http://www.w3.org/2002/07/owl#intersectionOf",
    "http://www.w3.org/2002/07/owl#unionOf",
    "http://www.w3.org/2002/07/owl#oneOf",
    "http://www.w3.org/2002/07/owl#complementOf",
];

impl parse::Sink for Statements {
    fn next_id(&mut self) -> u64 {
        self.order.next_id()
    }
    fn resource(&mut self, s: &str, p: &str, o: &str) -> Result<()> {
        if self.trace {
            eprintln!("T {s} {p} {o}");
        }
        let (st, pt, ot) = (self.order.term(s), self.order.term(p), self.order.term(o));
        let (pt, ot) = (self.order.synonym(pt), self.order.synonym(ot));
        self.statements.push((st, pt, Object::Node(ot)));
        self.order.resource(s, p, o);
        // An imported document is numbered where its importer names it.
        if p == OWL_IMPORTS && !o.starts_with("_:") {
            let next = self.order.next();
            let named = crate::io::imports::named(o, next);
            let after = next + named.taken;
            if self.trace && after != next {
                eprintln!("IMPORT {o} takes {next}..{after}");
            }
            self.order.go_on_from(after);
            self.order.learn(named.kinds);
        }
        Ok(())
    }
    fn literal(&mut self, s: &str, p: &str, v: &str, lang: Option<&str>, dt: Option<&str>) -> Result<()> {
        if self.trace {
            eprintln!("{}", literal_line(s, p, v, lang, dt));
        }
        let (st, pt) = (self.order.term(s), self.order.term(p));
        let pt = self.order.synonym(pt);
        let datatype = dt.map(|d| self.order.term(d));
        let tag = lang.filter(|l| !l.is_empty()).map(str::to_ascii_lowercase);
        let typed = dt == Some(XSD_STRING);
        let string = typed || (dt.is_none() && tag.is_none());
        let filed = self.order.literal(s, p, v, lang, dt);
        if !string || self.strings.insert((st, pt, v.to_string())) {
            if typed {
                self.typed_strings.insert(self.statements.len());
            }
            self.literals.entry(filed).or_insert(self.statements.len());
            self.statements.push((st, pt, Object::Literal { value: v.to_string(), lang: tag, datatype }));
        }
        Ok(())
    }
    fn prefix(&mut self, name: &str, namespace: &str) {
        self.prefixes.push((name.to_string(), namespace.to_string()));
    }
}

/// Read an RDF/XML document, numbering its blank nodes and anonymous
/// individuals from `first_id`, its relative IRIs resolved against `base`, the
/// document's own IRI, where it states no `xml:base`. With `trace`, print what
/// [`Statements::new`] describes.
pub(crate) fn read(bytes: &[u8], first_id: u64, trace: bool, base: Option<String>) -> Result<Read> {
    let mut statements = Statements::new(first_id, trace);
    parse::Parser::new(&mut statements, base).parse(bytes)?;
    Ok(statements.finish())
}

fn literal_line(s: &str, p: &str, v: &str, lang: Option<&str>, dt: Option<&str>) -> String {
    let mut line = format!("L {s} {p} \"");
    for c in v.chars() {
        match c {
            '\\' | '"' => {
                line.push('\\');
                line.push(c);
            }
            '\n' => line.push_str("\\n"),
            '\r' => line.push_str("\\r"),
            '\t' => line.push_str("\\t"),
            c => line.push(c),
        }
    }
    line.push('"');
    if let Some(l) = lang {
        line.push_str(&format!(" @{l}"));
    }
    if let Some(d) = dt {
        line.push_str(&format!(" ^^{d}"));
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Anonymous individuals are named in the order the reader translates them,
    /// as OWL API 4.5.29 names them: the node typed with a named class as the
    /// parse makes that statement, the other two once the document is complete,
    /// in the hash order of the table of literal statements — the third node
    /// before the second. The parse's own blank nodes draw from the same count.
    #[test]
    fn anonymous_individuals_are_named_in_the_order_they_are_translated() {
        let doc = r#"<?xml version="1.0"?>
<rdf:RDF xmlns="http://example.org/anon#"
     xmlns:owl="http://www.w3.org/2002/07/owl#"
     xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"
     xmlns:rdfs="http://www.w3.org/2000/01/rdf-schema#">
    <owl:Ontology rdf:about="http://example.org/anon"/>
    <owl:DatatypeProperty rdf:about="http://example.org/anon#d"/>
    <owl:Class rdf:about="http://example.org/anon#A"/>
    <rdf:Description>
        <rdf:type rdf:resource="http://example.org/anon#A"/>
    </rdf:Description>
    <rdf:Description>
        <rdfs:label>two</rdfs:label>
    </rdf:Description>
    <rdf:Description>
        <d>3</d>
    </rdf:Description>
</rdf:RDF>
"#;
        let read = read(doc.as_bytes(), 2147483648, false, None).unwrap();
        let subject = |p: &str| -> String {
            let t = read.statements.iter().find(|t| t.predicate.as_str() == p && t.subject.is_blank_node()).unwrap();
            t.subject.to_string()
        };
        assert_eq!(subject("http://www.w3.org/1999/02/22-rdf-syntax-ns#type"), "_:genid2147483649");
        assert_eq!(subject("http://example.org/anon#d"), "_:genid2147483652");
        assert_eq!(subject("http://www.w3.org/2000/01/rdf-schema#label"), "_:genid2147483653");
        assert_eq!(read.next, 2147483654);
    }
}

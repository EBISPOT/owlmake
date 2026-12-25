//! Reading RDF/XML.
//!
//! [`parse`] turns the document into statements in the order it completes
//! them, naming each blank node as it is made, and [`order`] follows the
//! reader's translation of those statements to tell which name each
//! anonymous individual takes. [`Statements`] records both, for this parse
//! and for the Turtle reader's.

pub(crate) mod order;
pub(crate) mod parse;

use std::rc::Rc;

use anyhow::Result;
use oxigraph::model::{BlankNode, Literal, NamedNode, NamedOrBlankNode, Triple};
use rustc_hash::{FxHashMap, FxHashSet};

use order::{Lit, Term};

const XSD_STRING: &str = "http://www.w3.org/2001/XMLSchema#string";
const OWL_IMPORTS: &str = "http://www.w3.org/2002/07/owl#imports";

/// A document read: its statements, in the order the parse made them, and
/// what reading them names.
pub(crate) struct Read {
    /// The statements, their predicates and objects in the current vocabulary
    /// ([`order::Order::synonym`]).
    pub statements: Triples,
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

/// A statement: its subject, its predicate and its object, by number.
type Statement = (Term, Term, Object);

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Object {
    Node(Term),
    /// A literal as it is filed, and how the document spells it: a number
    /// among the document's spellings.
    Literal(Lit, u32),
}

/// How a document spells a literal beside its text: the datatype it states,
/// and the language tag in force, in lower case.
#[derive(Clone, PartialEq, Eq, Hash)]
struct Spelling {
    datatype: Option<Term>,
    lang: Option<String>,
}

/// A document's statements by the numbers of their terms and literals, with
/// what each number stands for. Each term's name and each literal's text is
/// held once, however many statements it is in, and a statement becomes a
/// [`Triple`] only as it is read.
pub(crate) struct Triples {
    statements: Vec<Statement>,
    names: Vec<Rc<str>>,
    texts: Vec<Rc<str>>,
    spellings: Vec<Spelling>,
    /// The number each anonymous individual's name takes, by its blank node.
    individuals: FxHashMap<Term, u64>,
}

impl Triples {
    /// Every statement, by number.
    pub(crate) fn stated(&self) -> impl Iterator<Item = (Term, Term, Object)> + '_ {
        self.statements.iter().copied()
    }

    /// The IRI `t` stands for; a blank node's name starts `_:`.
    pub(crate) fn name(&self, t: Term) -> &str {
        &self.names[t as usize]
    }

    /// Whether `t` is a blank node.
    pub(crate) fn is_blank(&self, t: Term) -> bool {
        self.name(t).starts_with("_:")
    }

    /// Whether `t` is the blank node of an anonymous individual.
    pub(crate) fn is_individual(&self, t: Term) -> bool {
        self.individuals.contains_key(&t)
    }

    /// The number of the term named `name`. The reader's own vocabulary has the
    /// first numbers, so a term of it is found at once.
    pub(crate) fn term(&self, name: &str) -> Option<Term> {
        self.names.iter().position(|n| **n == *name).map(|t| t as Term)
    }

    /// A node as a triple names it: a blank node that is an anonymous
    /// individual by the name it takes, any other by the parse's label.
    fn node(&self, t: Term) -> NamedOrBlankNode {
        let name = self.name(t);
        match (name.strip_prefix("_:"), self.individuals.get(&t)) {
            (Some(_), Some(n)) => BlankNode::new_unchecked(format!("genid{n}")).into(),
            (Some(label), None) => BlankNode::new_unchecked(label).into(),
            (None, _) => NamedNode::new_unchecked(name).into(),
        }
    }

    fn triple(&self, (s, p, o): Statement) -> Triple {
        let object: oxigraph::model::Term = match o {
            Object::Node(o) => self.node(o).into(),
            Object::Literal(l, spelling) => {
                let text = &*self.texts[l as usize];
                let Spelling { datatype, lang } = &self.spellings[spelling as usize];
                match (datatype, lang) {
                    (Some(d), _) => Literal::new_typed_literal(text, NamedNode::new_unchecked(self.name(*d))).into(),
                    (None, Some(l)) => Literal::new_language_tagged_literal_unchecked(text, l.clone()).into(),
                    (None, None) => Literal::new_simple_literal(text).into(),
                }
            }
        };
        Triple::new(self.node(s), NamedNode::new_unchecked(self.name(p)), object)
    }
}

impl IntoIterator for Triples {
    type Item = Triple;
    type IntoIter = IntoTriples;

    fn into_iter(self) -> IntoTriples {
        IntoTriples { triples: self, at: 0 }
    }
}

/// The triples of a document, each made as it is taken.
pub(crate) struct IntoTriples {
    triples: Triples,
    at: usize,
}

impl Iterator for IntoTriples {
    type Item = Triple;

    fn next(&mut self) -> Option<Triple> {
        let statement = *self.triples.statements.get(self.at)?;
        self.at += 1;
        Some(self.triples.triple(statement))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let left = self.triples.statements.len() - self.at;
        (left, Some(left))
    }
}

/// A document's statements as the parse makes them, and the order the reader
/// translates them in.
pub(crate) struct Statements {
    order: order::Order,
    statements: Vec<Statement>,
    /// The subject, predicate and text of every untyped literal statement
    /// and every one typed `xsd:string`, which are one literal: of the two,
    /// the subject's statement is the one the document makes first.
    strings: FxHashSet<(Term, Term, Lit)>,
    spellings: Vec<Spelling>,
    spelling_ids: FxHashMap<Spelling, u32>,
    /// The literal statements the reader files under another subject or
    /// predicate than the document's, by index, with what it files them under.
    refiled: FxHashMap<usize, (Term, Term, Lit)>,
    prefixes: Vec<(String, String)>,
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
            spellings: Vec::new(),
            spelling_ids: Default::default(),
            refiled: Default::default(),
            prefixes: Vec::new(),
            trace,
        }
    }

    /// The document read: its statements, each once where the document first
    /// makes it, each anonymous individual labelled with the name it takes.
    pub(crate) fn finish(mut self) -> Read {
        self.strings = Default::default();
        let names = self.order.end();
        // The reader holds a document's statements as a set: a statement made
        // twice is one statement.
        let mut seen = FxHashSet::with_capacity_and_hasher(self.statements.len(), Default::default());
        let mut kept = vec![false; self.statements.len()];
        // An anonymous individual's statements under OWL's own annotation
        // properties are set aside. The header of an ontology with no IRI is a
        // blank node that is no individual: what it states annotates the
        // ontology.
        let mut set_aside: Vec<Statement> = Vec::new();
        for (i, statement) in self.statements.iter().enumerate() {
            if !seen.insert(*statement) {
                continue;
            }
            let (s, p, _) = statement;
            if !names.individuals.is_empty()
                && OWL_ANNOTATION_PROPERTIES.contains(&self.order.name(*p))
                && names.individuals.contains_key(s)
                && !self.order.is_ontology(*s)
            {
                set_aside.push(*statement);
            } else {
                kept[i] = true;
            }
        }
        drop(seen);
        // Where each literal statement a header copy repeats is, among those
        // kept: the first filed as the copy names it.
        let mut copied: FxHashMap<(Term, Term, Lit), Option<usize>> = names
            .header_copies
            .iter()
            .filter_map(|copy| match copy {
                order::HeaderCopy::Statement(s, p, l) => Some(((*s, *p, *l), None)),
                order::HeaderCopy::Block(_) => None,
            })
            .collect();
        if !copied.is_empty() {
            let mut wanted = copied.len();
            let mut position = 0;
            for (i, &(s, p, o)) in self.statements.iter().enumerate() {
                if let Object::Literal(l, _) = o {
                    let filed = self.refiled.get(&i).copied().unwrap_or((s, p, l));
                    if let Some(at @ None) = copied.get_mut(&filed) {
                        // A later statement filed alike is not looked for, kept
                        // or not.
                        *at = Some(if kept[i] { position } else { usize::MAX });
                        wanted -= 1;
                        if wanted == 0 {
                            break;
                        }
                    }
                }
                position += usize::from(kept[i]);
            }
        }
        let mut keep = kept.into_iter();
        self.statements.retain(|_| keep.next().unwrap_or(true));
        drop(keep);
        let typed: Vec<bool> = self
            .spellings
            .iter()
            .map(|spelling| spelling.datatype.is_some_and(|d| self.order.name(d) == XSD_STRING))
            .collect();
        let is_typed_string = |o: Object| matches!(o, Object::Literal(_, spelling) if typed[spelling as usize]);
        let typed_strings = self
            .statements
            .iter()
            .enumerate()
            .filter(|(_, (_, _, o))| is_typed_string(*o))
            .map(|(i, _)| i)
            .collect();
        let unlabel = |nodes: &[String]| -> Vec<String> {
            nodes.iter().map(|n| n.strip_prefix("_:").unwrap_or(n).to_string()).collect()
        };
        let header_copies = names
            .header_copies
            .iter()
            .filter_map(|copy| match copy {
                order::HeaderCopy::Statement(s, p, l) => copied[&(*s, *p, *l)]
                    .filter(|&position| position != usize::MAX)
                    .map(horned_owl::io::rdf::reader::HeaderCopy::Statement),
                order::HeaderCopy::Block(b) => Some(horned_owl::io::rdf::reader::HeaderCopy::Block(
                    b.strip_prefix("_:").unwrap_or(b).to_string(),
                )),
            })
            .collect();
        let order = horned_owl::io::rdf::reader::StatementOrder {
            axiom_nodes: unlabel(&names.axiom_nodes),
            annotation_nodes: unlabel(&names.annotation_nodes),
            typed_strings,
            header_copies,
        };
        let (term_names, texts) = self.order.into_names();
        let statements = Triples {
            statements: self.statements,
            names: term_names,
            texts,
            spellings: self.spellings,
            individuals: names.individuals,
        };
        let individual_annotations =
            set_aside.into_iter().map(|t| (statements.triple(t), is_typed_string(t.2))).collect();
        Read { statements, order, next: names.next, prefixes: self.prefixes, individual_annotations }
    }

    fn spelling(&mut self, spelling: Spelling) -> u32 {
        if let Some(&n) = self.spelling_ids.get(&spelling) {
            return n;
        }
        let n = self.spellings.len() as u32;
        self.spellings.push(spelling.clone());
        self.spelling_ids.insert(spelling, n);
        n
    }
}

impl parse::Sink for Statements {
    fn next_id(&mut self) -> u64 {
        self.order.next_id()
    }
    fn resource(&mut self, s: &str, p: &str, o: &str) -> Result<()> {
        if self.trace {
            eprintln!("T {s} {p} {o}");
        }
        let (st, pt, ot) = (self.order.term(s), self.order.term(p), self.order.term(o));
        self.statements.push((st, self.order.synonym(pt), Object::Node(self.order.synonym(ot))));
        self.order.resource(st, pt, ot);
        // An imported document is numbered where its importer names it.
        if p == OWL_IMPORTS && !o.starts_with("_:") {
            let next = self.order.next();
            let after = crate::io::imports::named(o, next);
            if self.trace && after != next {
                eprintln!("IMPORT {o} takes {next}..{after}");
            }
            self.order.go_on_from(after);
        }
        Ok(())
    }
    fn literal(&mut self, s: &str, p: &str, v: &str, lang: Option<&str>, dt: Option<&str>) -> Result<()> {
        if self.trace {
            eprintln!("{}", literal_line(s, p, v, lang, dt));
        }
        let (st, named) = (self.order.term(s), self.order.term(p));
        let pt = self.order.synonym(named);
        let datatype = dt.map(|d| self.order.term(d));
        let tag = lang.filter(|l| !l.is_empty()).map(str::to_ascii_lowercase);
        let string = dt == Some(XSD_STRING) || (dt.is_none() && tag.is_none());
        let filed = self.order.literal(st, named, v, lang, dt);
        let literal = filed.2;
        if !string || self.strings.insert((st, pt, literal)) {
            if filed != (st, pt, literal) {
                self.refiled.insert(self.statements.len(), filed);
            }
            let spelling = self.spelling(Spelling { datatype, lang: tag });
            self.statements.push((st, pt, Object::Literal(literal, spelling)));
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
        let statements: Vec<Triple> = read.statements.into_iter().collect();
        let subject = |p: &str| -> String {
            let t = statements.iter().find(|t| t.predicate.as_str() == p && t.subject.is_blank_node()).unwrap();
            t.subject.to_string()
        };
        assert_eq!(subject("http://www.w3.org/1999/02/22-rdf-syntax-ns#type"), "_:genid2147483649");
        assert_eq!(subject("http://example.org/anon#d"), "_:genid2147483652");
        assert_eq!(subject("http://www.w3.org/2000/01/rdf-schema#label"), "_:genid2147483653");
        assert_eq!(read.next, 2147483654);
    }
}

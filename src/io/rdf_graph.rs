//! An ontology's RDF graph: its statements, in order, with every blank node
//! under the number the RDF/XML writer's numbering gives it.
//!
//! The numbering pass ([`crate::io::genid`]) walks the ontology graph by graph:
//! the header, each entity, each anonymous individual that stands by itself,
//! the annotations of an IRI that is no entity, each general axiom, the rules.
//! With a [`Recording`] it states what it walks as well. A graph is then laid
//! out from its roots: a node's statements in the order they were made, each
//! one followed by those about its object. A statement made in two graphs is
//! written in the first.
//!
//! A query runs over this graph, and the numbers decide the order an `ORDER BY`
//! puts blank nodes in.

use std::borrow::Cow;

use horned_owl::model::{Literal, RcStr};
use rustc_hash::{FxHashMap, FxHashSet};

const XSD: &str = "http://www.w3.org/2001/XMLSchema#";

/// A node of the graph.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Node {
    Iri(RcStr),
    /// The blank node numbered so.
    Blank(u64),
    Literal(Literal<RcStr>),
}

impl Node {
    /// The node of a literal. A plain string and one typed `xsd:string` are one
    /// literal of the graph.
    pub(crate) fn of_literal(l: &Literal<RcStr>) -> Node {
        Node::Literal(match l {
            Literal::Datatype { literal, datatype_iri }
                if matches!(
                    datatype_iri.as_ref(),
                    "http://www.w3.org/2001/XMLSchema#string" | "http://www.w3.org/1999/02/22-rdf-syntax-ns#PlainLiteral"
                ) =>
            {
                Literal::Simple { literal: literal.clone() }
            }
            l => l.clone(),
        })
    }
}

/// A statement: its subject, its predicate's IRI and its object.
pub type Statement = (Node, RcStr, Node);

/// What an entity is declared as.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    Class,
    ObjectProperty,
    DataProperty,
    NamedIndividual,
    Datatype,
    AnnotationProperty,
}

impl Kind {
    pub(crate) fn type_iri(self) -> &'static str {
        match self {
            Kind::Class => "http://www.w3.org/2002/07/owl#Class",
            Kind::ObjectProperty => "http://www.w3.org/2002/07/owl#ObjectProperty",
            Kind::DataProperty => "http://www.w3.org/2002/07/owl#DatatypeProperty",
            Kind::NamedIndividual => "http://www.w3.org/2002/07/owl#NamedIndividual",
            Kind::Datatype => "http://www.w3.org/2000/01/rdf-schema#Datatype",
            Kind::AnnotationProperty => "http://www.w3.org/2002/07/owl#AnnotationProperty",
        }
    }
}

/// Who a walk of the ontology hands what it states to.
pub(crate) enum Reader<'r> {
    /// The statements in the order of the document, some at a time.
    Statements(&'r mut dyn FnMut(Vec<Statement>)),
    /// Each graph by itself, as soon as it is whole.
    Graphs(&'r mut dyn FnMut(Graph<'_>)),
    /// Nobody: the walk is made for its numbers.
    Nobody,
}

/// One graph of a walk whose graphs share no node, whole.
pub(crate) struct Graph<'g> {
    /// What it is of: an entity or another IRI, or one of the names of
    /// [`crate::io::genid`] for the other graphs.
    pub(crate) of: &'g str,
    /// The kind of the entity it is of.
    pub(crate) kind: Option<Kind>,
    /// The nodes it is laid out from, before those that no statement names.
    pub(crate) roots: Vec<Node>,
    /// The blank nodes it calls by their numbers.
    pub(crate) called: &'g FxHashSet<u64>,
    recording: &'g Recording,
}

impl Graph<'_> {
    /// What the graph states of `subject`, in the order it was stated.
    pub(crate) fn about(&self, subject: &Node) -> impl Iterator<Item = (&RcStr, &Node)> {
        self.recording.graph.get(subject).into_iter().flatten().map(|(p, o, _)| (p, o))
    }

    /// Its blank nodes that no statement but one of their own names, in the order
    /// of their names.
    pub(crate) fn blank_roots(&self) -> Vec<Node> {
        self.recording.blank_roots().into_iter().map(Node::Blank).collect()
    }
}

/// The statements a walk of the ontology makes.
#[derive(Default)]
pub struct Recording {
    /// The entities the ontology names, declares nowhere and imports from no
    /// one: each is typed in every graph that names it.
    pub(crate) untyped: FxHashSet<(Kind, String)>,
    /// The nodes an anonymous expression's own statements name, by its number.
    pub(crate) parts: FxHashMap<u64, Vec<Node>>,
    /// The graph being made: each subject's statements in the order made, each
    /// with its hash.
    graph: FxHashMap<Node, Vec<(RcStr, Node, u128)>>,
    /// The statements of that graph, by hash.
    made: FxHashSet<u128>,
    /// The entities that open a layout of the graph besides its own.
    others: Vec<(Kind, RcStr)>,
    /// The statements written, by hash.
    written: FxHashSet<u128>,
    /// The IRIs of the vocabulary, each held once.
    vocabulary: FxHashMap<Cow<'static, str>, RcStr>,
    /// The statements written and not handed on yet.
    pub(crate) statements: Vec<Statement>,
}

fn hash(s: &Node, p: &RcStr, o: &Node) -> u128 {
    use std::hash::{Hash, Hasher};
    let of = |seed: u64| {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        seed.hash(&mut h);
        (s, AsRef::<str>::as_ref(p), o).hash(&mut h);
        h.finish()
    };
    (u128::from(of(1)) << 64) | u128::from(of(2))
}

impl Recording {
    /// An IRI of the vocabulary.
    pub(crate) fn iri(&mut self, iri: &'static str) -> RcStr {
        self.vocabulary.entry(Cow::Borrowed(iri)).or_insert_with(|| RcStr::from(iri)).clone()
    }

    pub(crate) fn state(&mut self, s: &Node, p: &RcStr, o: &Node) {
        let hash = hash(s, p, o);
        if self.made.insert(hash) {
            self.graph.entry(s.clone()).or_default().push((p.clone(), o.clone(), hash));
        }
    }

    /// Lay the graph out again from the entity `iri` once it is laid out from
    /// its own root.
    pub(crate) fn also_from(&mut self, kind: Kind, iri: &RcStr) {
        let entity = (kind, iri.clone());
        if !self.others.contains(&entity) {
            self.others.push(entity);
        }
    }

    /// Write what is about `root`, and about each node a statement written here
    /// names in turn, straight after the statement that names it. A node's
    /// statements after the first come last to first there.
    pub(crate) fn write_from(&mut self, root: &Node) {
        let mut reached: FxHashSet<Node> = FxHashSet::default();
        reached.insert(root.clone());
        let mut to_write: Vec<Statement> = Vec::new();
        self.unwritten(root, &mut to_write);
        to_write.reverse();
        while let Some(statement) = to_write.pop() {
            let object = statement.2.clone();
            self.statements.push(statement);
            if !matches!(object, Node::Literal(_)) && reached.insert(object.clone()) {
                self.unwritten(&object, &mut to_write);
            }
        }
    }

    /// Append the statements about `subject` that are not written yet, in the
    /// order made, and count them written.
    fn unwritten(&mut self, subject: &Node, to: &mut Vec<Statement>) {
        for (p, o, hash) in self.graph.get(subject).into_iter().flatten() {
            if self.written.insert(*hash) {
                to.push((subject.clone(), p.clone(), o.clone()));
            }
        }
    }

    /// The graph's blank nodes no statement of it names, in the order of their
    /// names.
    fn blank_roots(&self) -> Vec<u64> {
        let mut roots: FxHashSet<u64> =
            self.graph.keys().filter_map(|s| if let Node::Blank(n) = s { Some(*n) } else { None }).collect();
        for (s, statements) in &self.graph {
            for (_, o, _) in statements {
                if let (Node::Blank(n), true) = (o, s != o) {
                    roots.remove(n);
                }
            }
        }
        let mut roots: Vec<(String, u64)> = roots.into_iter().map(|n| (n.to_string(), n)).collect();
        roots.sort();
        roots.into_iter().map(|(_, n)| n).collect()
    }

    /// Write the graph from its blank nodes no statement of it names.
    fn write_from_blank_roots(&mut self) {
        for n in self.blank_roots() {
            self.write_from(&Node::Blank(n));
        }
    }

    /// Hand the graph that was being made to `to`, whole, and start another.
    pub(crate) fn hand_on(
        &mut self,
        of: &str,
        kind: Option<Kind>,
        roots: Vec<Node>,
        called: &FxHashSet<u64>,
        to: &mut dyn FnMut(Graph<'_>),
    ) {
        to(Graph { of, kind, roots, called, recording: self });
        self.others.clear();
        self.next_graph();
    }

    /// Write the graph that was being made, from `root` where it is a node's.
    pub(crate) fn finish(&mut self, root: Option<Node>) {
        if let Some(root) = root {
            self.write_from(&root);
        }
        self.write_from_blank_roots();
        let mut others = std::mem::take(&mut self.others);
        others.sort_by(|a, b| {
            a.0.cmp(&b.0).then_with(|| crate::owlapi_hash::iri_cmp(a.1.as_ref(), b.1.as_ref()))
        });
        for (_, iri) in others {
            self.write_from(&Node::Iri(iri));
            self.write_from_blank_roots();
        }
        self.next_graph();
    }

    /// Start another graph. A table is kept for it while it is small: to go
    /// through one takes as long as it has room for, however little it holds.
    fn next_graph(&mut self) {
        const SMALL: usize = 64;
        self.graph.clear();
        self.graph.shrink_to(SMALL);
        self.made.clear();
        self.made.shrink_to(SMALL);
    }

    /// Write the header's graph: from the ontology's node, and from each node a
    /// path of statements leads from to it that no statement names in turn — an
    /// annotation of the ontology that is annotated itself. What the header's
    /// anonymous individuals state of others is written in no graph.
    pub(crate) fn finish_header(&mut self, ontology: &Node) {
        self.write_from(ontology);
        let mut current = self.subjects_of(ontology);
        let mut visited: FxHashSet<Node> = FxHashSet::default();
        loop {
            let mut next = Vec::new();
            let mut climbed = false;
            for n in current {
                if !visited.insert(n.clone()) {
                    continue;
                }
                let subjects = self.subjects_of(&n);
                if subjects.is_empty() {
                    next.push(n);
                } else {
                    climbed = true;
                    next.extend(subjects);
                }
            }
            current = next;
            if !climbed {
                break;
            }
        }
        for n in current {
            self.write_from(&n);
        }
        self.next_graph();
    }

    /// The subjects of the statements whose object is `object`, a node of the
    /// graph being made, in the order of the hash set the statements are held in.
    fn subjects_of(&self, object: &Node) -> Vec<Node> {
        use crate::owlapi_hash::{hashset_order_of, iri_hash, java_string_hash};
        let hash = |n: &Node| match n {
            Node::Iri(iri) => iri_hash(iri),
            Node::Blank(id) => java_string_hash(&format!("_:genid{id}")),
            Node::Literal(_) => 0,
        };
        let mut found: Vec<(i32, &Node)> = Vec::new();
        for (s, statements) in &self.graph {
            for (p, o, _) in statements {
                if o == object {
                    let of = hash(s).wrapping_mul(37).wrapping_add(iri_hash(p).wrapping_mul(17));
                    found.push((of.wrapping_add(hash(o)), s));
                }
            }
        }
        // Two of one bucket stand as they were made, which is the order of their
        // numbers.
        found.sort_by_key(|(_, s)| if let Node::Blank(id) = s { *id } else { 0 });
        let hashes: Vec<i32> = found.iter().map(|(h, _)| *h).collect();
        hashset_order_of(&hashes, self.made.len()).into_iter().map(|i| found[i].1.clone()).collect()
    }

    /// A number a cardinality states.
    pub(crate) fn count(&mut self, n: u32) -> Node {
        Node::Literal(Literal::Datatype {
            literal: n.to_string(),
            datatype_iri: horned_owl::model::Build::new_rc().iri(format!("{XSD}nonNegativeInteger")),
        })
    }

    pub(crate) fn truth(&mut self) -> Node {
        Node::Literal(Literal::Datatype {
            literal: "true".to_string(),
            datatype_iri: horned_owl::model::Build::new_rc().iri(format!("{XSD}boolean")),
        })
    }
}

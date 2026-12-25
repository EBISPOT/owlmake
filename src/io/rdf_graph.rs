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

pub(crate) const OWL: &str = "http://www.w3.org/2002/07/owl#";
pub(crate) const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
pub(crate) const RDFS: &str = "http://www.w3.org/2000/01/rdf-schema#";
pub(crate) const SWRL: &str = "http://www.w3.org/2003/11/swrl#";
const XSD: &str = "http://www.w3.org/2001/XMLSchema#";

/// A node of the graph.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Node {
    Iri(RcStr),
    /// The blank node numbered so.
    Blank(u64),
    Literal(Literal<RcStr>),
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

/// The statements a walk of the ontology makes.
#[derive(Default)]
pub struct Recording {
    /// The entities the ontology names, declares nowhere and imports from no
    /// one: each is typed in every graph that names it.
    pub(crate) untyped: FxHashSet<(Kind, String)>,
    /// The nodes an anonymous expression's own statements name, by its number.
    pub(crate) parts: FxHashMap<u64, Vec<Node>>,
    /// The graph being made: each subject's statements in the order made.
    graph: FxHashMap<Node, Vec<(RcStr, Node)>>,
    /// The statements of that graph, by hash.
    made: FxHashSet<u128>,
    /// The entities that open a layout of the graph besides its own.
    others: Vec<(Kind, RcStr)>,
    /// The statements written, by hash.
    written: FxHashSet<u128>,
    /// The IRIs of the vocabulary, each held once.
    vocabulary: FxHashMap<Cow<'static, str>, RcStr>,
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
        if self.made.insert(hash(s, p, o)) {
            self.graph.entry(s.clone()).or_default().push((p.clone(), o.clone()));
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
    fn write_from(&mut self, root: &Node) {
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
        for (p, o) in self.graph.get(subject).into_iter().flatten() {
            if self.written.insert(hash(subject, p, o)) {
                to.push((subject.clone(), p.clone(), o.clone()));
            }
        }
    }

    /// Write the graph from its blank nodes no statement of it names, in the
    /// order of their names.
    fn write_from_blank_roots(&mut self) {
        let mut roots: FxHashSet<u64> =
            self.graph.keys().filter_map(|s| if let Node::Blank(n) = s { Some(*n) } else { None }).collect();
        for (s, statements) in &self.graph {
            for (_, o) in statements {
                if let (Node::Blank(n), true) = (o, s != o) {
                    roots.remove(n);
                }
            }
        }
        let mut roots: Vec<(String, u64)> = roots.into_iter().map(|n| (n.to_string(), n)).collect();
        roots.sort();
        for (_, n) in roots {
            self.write_from(&Node::Blank(n));
        }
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
        self.graph.clear();
        self.made.clear();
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

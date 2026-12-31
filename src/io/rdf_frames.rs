//! RDF/XML in the layout of the OWL API 4.5.6 profile
//! ([`crate::model::Model::owlapi_456`]): every node that is no IRI is written in place,
//! wherever a statement names it.
//!
//! The walk of the ontology ([`crate::io::genid::graphs`]) hands on one graph at a time:
//! the header, each entity with the axioms about it, each anonymous individual that no
//! other thing is said of, each IRI that is no entity, each general axiom, the rules. A
//! graph is written from its root, with each node a statement of it names inside that
//! statement, and then from its blank nodes that no statement names. So a node two
//! statements name is written twice, and an axiom about two entities is in the section of
//! each.
//!
//! A blank node has its number, as an `rdf:nodeID`, where it is an anonymous individual
//! that the ontology names twice, or an axiom whose annotations are annotated. In a
//! document that Turtle is made of ([`crate::io::owlapi_ttl`]), which has no way to say
//! what a node called by its number is where a statement names it, such a node is named
//! there and written once, after the root it is in.

use std::collections::{HashSet, VecDeque};
use std::fmt::Write as _;
use std::io::Write;

use anyhow::Result;
use horned_owl::model::{AnnotatedComponent, Component, RcStr};

use crate::io::genid::{is_entity_graph, ANON_GRAPH, GENERAL_GRAPH, HEADER_GRAPH, RULES_GRAPH};
use crate::io::owlrdf::{
    end_object, esc_attr, esc_comment, for_turtle, literal_parts, names_an_element, qname, write_banner, write_closing,
    write_opening,
};
use crate::io::rdf_graph::{Graph, Kind, Node};
use crate::model::Model;

const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";

/// Write `model`. When it holds axioms this layout has no place for, they come back, in
/// functional syntax, and what is written is to be left: anonymous individuals that only
/// name each other are in none of its graphs.
pub(crate) fn write<W: Write>(
    model: &Model,
    declared: &[(String, String)],
    prefixes: &[(String, String)],
    frame_orders: &std::collections::HashMap<String, Vec<&AnnotatedComponent<RcStr>>>,
    w: &mut W,
) -> Result<Vec<String>> {
    let iri = model.ont.iter().find_map(|ac| match &ac.component {
        Component::OntologyID(id) => id.iri.as_ref().map(|iri| iri.as_ref()),
        _ => None,
    });
    write_opening(model, iri, declared, w)?;
    // The section being written, by its banner.
    let mut section = "";
    let mut written = Ok(());
    let unplaced = crate::io::genid::graphs(model, frame_orders, &mut |graph| {
        if written.is_ok() {
            written = write_graph(&graph, prefixes, &mut section, w);
        }
    });
    written?;
    write_closing("4.5.6", w)?;
    let mut unplaced: Vec<String> = unplaced.into_iter().map(crate::io::owlfunc::render_component_line).collect();
    unplaced.sort();
    Ok(unplaced)
}

const OWL_ANNOTATION: &str = "http://www.w3.org/2002/07/owl#Annotation";

/// The banner of the section `graph` is in, where it is in one.
fn banner(graph: &Graph) -> Option<&'static str> {
    Some(match graph.kind {
        Some(Kind::AnnotationProperty) => "Annotation properties",
        Some(Kind::Datatype) => "Datatypes",
        Some(Kind::ObjectProperty) => "Object Properties",
        Some(Kind::DataProperty) => "Data properties",
        Some(Kind::Class) => "Classes",
        Some(Kind::NamedIndividual) => "Individuals",
        None if graph.of == HEADER_GRAPH || graph.of.starts_with(ANON_GRAPH) => return None,
        None if graph.of == RULES_GRAPH => "Rules",
        None if graph.of.starts_with(GENERAL_GRAPH) => "General axioms",
        None => "Annotations",
    })
}

fn write_graph<W: Write>(
    graph: &Graph,
    prefixes: &[(String, String)],
    section: &mut &'static str,
    w: &mut W,
) -> Result<()> {
    if let Some(banner) = banner(graph).filter(|banner| banner != section) {
        write_banner(w, banner)?;
        *section = banner;
    }
    if graph.kind.is_some() {
        write!(w, "    \n\n\n    <!-- {} -->\n\n", esc_comment(graph.of))?;
    }
    // The header holds what is said of the ontology and of its annotations, and nothing else
    // that its graph does.
    let is_annotation = |node: &Node| {
        let of_type = |(p, o): (&RcStr, &Node)| {
            p.strip_prefix(RDF) == Some("type") && matches!(o, Node::Iri(class) if **class == *OWL_ANNOTATION)
        };
        graph.about(node).any(of_type)
    };
    let mut blank_roots = graph.blank_roots();
    blank_roots.retain(|node| graph.of != HEADER_GRAPH || is_annotation(node));
    let mut text = Text {
        graph,
        prefixes,
        open: HashSet::new(),
        turtle: for_turtle(),
        named: VecDeque::new(),
        placed: HashSet::new(),
        out: String::new(),
    };
    for root in graph.roots.iter().chain(&blank_roots) {
        text.node(root, 4);
        while let Some(node) = text.named.pop_front() {
            if text.placed.insert(node) && graph.about(node).next().is_some() {
                text.node(node, 4);
            }
        }
    }
    w.write_all(text.out.as_bytes())?;
    if graph.of == HEADER_GRAPH || graph.of == RULES_GRAPH || graph.of.starts_with(ANON_GRAPH) {
        return Ok(());
    }
    debug_assert!(graph.kind.is_none() || is_entity_graph(graph.of));
    end_object(w)
}

/// The text of one graph.
struct Text<'t> {
    graph: &'t Graph<'t>,
    prefixes: &'t [(String, String)],
    /// The nodes being written, each inside the one before it.
    open: HashSet<&'t Node>,
    /// Whether Turtle is made of the document.
    turtle: bool,
    /// The nodes that the root being written names by their numbers there, in the order
    /// it names them, and those of the graph written so far.
    named: VecDeque<&'t Node>,
    placed: HashSet<&'t Node>,
    out: String,
}

impl<'t> Text<'t> {
    /// Write `node` at `indent`: its element, named after the last of its types that may
    /// name one, and in it every other statement about it. Turtle has them in the order
    /// they were stated, so there only a type that comes first names the element.
    fn node(&mut self, node: &'t Node, indent: usize) {
        let graph = self.graph;
        let statements: Vec<(&RcStr, &Node)> = graph.about(node).collect();
        let is_type = |p: &str| p.strip_prefix(RDF) == Some("type");
        let named_by = statements.iter().rposition(|(p, o)| match o {
            Node::Iri(class) => is_type(p) && names_an_element(class),
            _ => false,
        });
        let named_by = named_by.filter(|i| !self.turtle || *i == 0);
        let element = match named_by.map(|i| statements[i].1) {
            Some(Node::Iri(class)) => qname(class, self.prefixes),
            _ => "rdf:Description".to_string(),
        };
        let pad = " ".repeat(indent);
        let _ = write!(self.out, "{pad}<{element}");
        match node {
            Node::Iri(iri) => {
                let _ = write!(self.out, " rdf:about=\"{}\"", esc_attr(iri));
            }
            Node::Blank(n) if graph.called.contains(n) => {
                let _ = write!(self.out, " rdf:nodeID=\"genid{n}\"");
            }
            _ => {}
        }
        if statements.len() == usize::from(named_by.is_some()) {
            self.out.push_str("/>\n");
            return;
        }
        self.out.push_str(">\n");
        self.open.insert(node);
        for (i, (p, o)) in statements.iter().enumerate() {
            if Some(i) != named_by {
                self.statement(p, o, indent + 4);
            }
        }
        self.open.remove(node);
        let _ = writeln!(self.out, "{pad}</{element}>");
    }

    /// Write the statement that the node being written has `object` by `predicate`.
    fn statement(&mut self, predicate: &str, object: &'t Node, indent: usize) {
        let pad = " ".repeat(indent);
        let element = qname(predicate, self.prefixes);
        let _ = write!(self.out, "{pad}<{element}");
        match object {
            Node::Iri(iri) => {
                let _ = writeln!(self.out, " rdf:resource=\"{}\"/>", esc_attr(iri));
            }
            Node::Literal(literal) => {
                let (attributes, text) = literal_parts(literal);
                let _ = writeln!(self.out, "{attributes}>{text}</{element}>");
            }
            // A node inside itself is named there.
            Node::Blank(n) if self.open.contains(object) || self.apart(object) => {
                let _ = writeln!(self.out, " rdf:nodeID=\"genid{n}\"/>");
            }
            Node::Blank(_) => {
                match self.collection(object) {
                    Some(members) => {
                        self.out.push_str(" rdf:parseType=\"Collection\">\n");
                        for member in members {
                            self.member(member, indent + 4);
                        }
                    }
                    None => {
                        self.out.push_str(">\n");
                        self.node(object, indent + 4);
                    }
                }
                let _ = writeln!(self.out, "{pad}</{element}>");
            }
        }
    }

    /// Write a member of a collection. Of an IRI nothing is said there.
    fn member(&mut self, member: &'t Node, indent: usize) {
        match member {
            Node::Iri(iri) => {
                let _ = writeln!(self.out, "{}<rdf:Description rdf:about=\"{}\"/>", " ".repeat(indent), esc_attr(iri));
            }
            Node::Blank(n) if self.apart(member) => {
                let _ = writeln!(self.out, "{}<rdf:Description rdf:nodeID=\"genid{n}\"/>", " ".repeat(indent));
            }
            _ => self.node(member, indent),
        }
    }

    /// Whether `node` is written apart from the statement that names it, which it then is
    /// after the root being written.
    fn apart(&mut self, node: &'t Node) -> bool {
        let apart = self.turtle && matches!(node, Node::Blank(n) if self.graph.called.contains(n));
        if apart && !self.open.contains(node) {
            self.named.push_back(node);
        }
        apart
    }

    /// The members of `list`, where it is an `rdf:List` that holds no literal. Any other
    /// list is written cell by cell.
    fn collection(&self, list: &'t Node) -> Option<Vec<&'t Node>> {
        let graph = self.graph;
        let has = |node: &Node, name: &str| {
            graph.about(node).find(|(p, _)| p.strip_prefix(RDF) == Some(name)).map(|(_, o)| o)
        };
        let is_list = graph
            .about(list)
            .any(|(p, o)| p.strip_prefix(RDF) == Some("type") && matches!(o, Node::Iri(c) if c.strip_prefix(RDF) == Some("List")));
        if !is_list {
            return None;
        }
        let mut members = Vec::new();
        let mut cell = Some(list);
        while let Some(at @ Node::Blank(_)) = cell {
            members.extend(has(at, "first"));
            cell = has(at, "rest");
        }
        (!members.iter().any(|m| matches!(m, Node::Literal(_)))).then_some(members)
    }
}

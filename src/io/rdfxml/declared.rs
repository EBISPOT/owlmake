//! What a strict reading asks of a document: that every statement read by the kind of the
//! things it is about, as an `rdfs:domain` or an `rdfs:subClassOf` is, have those kinds said
//! by the document, by an ontology it imports or by the vocabulary. A reading that is not
//! strict takes the kind from the statement, and so reads a misspelled name as a new thing.
//!
//! What stands under a property that nothing declares is read as an annotation where it is a
//! node, and so are the members of a list and the class of an individual by where they stand.

use rustc_hash::{FxHashMap, FxHashSet};

use super::order::{Lit, Order, Term, RDF};
use super::{Object, Statements};
use crate::io::entities::Kind;

const RDFS: &str = "http://www.w3.org/2000/01/rdf-schema#";
const OWL: &str = "http://www.w3.org/2002/07/owl#";
const XSD: &str = "http://www.w3.org/2001/XMLSchema#";

type Filed = (Term, Term, Result<Term, Lit>);

/// The kinds a document says its nodes are of.
#[derive(Default)]
struct Declared {
    of: FxHashSet<(Kind, Term)>,
}

impl Declared {
    /// Take down what the statement `s rdf:type o` declares. A node read as an expression
    /// is declared by the kind of expression it is.
    fn declare(&mut self, order: &Order, s: Term, o: Term) {
        let kind = match order.name(o).strip_prefix(OWL) {
            Some("Class" | "Restriction") => Kind::Class,
            Some("ObjectProperty" | "InverseFunctionalProperty" | "TransitiveProperty" | "SymmetricProperty") => {
                Kind::ObjectProperty
            }
            Some("DatatypeProperty") => Kind::DataProperty,
            Some("AnnotationProperty" | "OntologyProperty") => Kind::AnnotationProperty,
            Some("DataRange") => Kind::Datatype,
            None if order.name(o).strip_prefix(RDFS) == Some("Datatype") => Kind::Datatype,
            _ => return,
        };
        self.of.insert((kind, s));
    }

    fn is(&self, order: &Order, t: Term, kind: Kind) -> bool {
        let name = order.name(t);
        self.of.contains(&(kind, t))
            || order.imports_have(t, kind)
            || match kind {
                Kind::Class => matches!(name.strip_prefix(OWL), Some("Thing" | "Nothing")),
                Kind::ObjectProperty => {
                    matches!(name.strip_prefix(OWL), Some("topObjectProperty" | "bottomObjectProperty"))
                }
                Kind::DataProperty => {
                    matches!(name.strip_prefix(OWL), Some("topDataProperty" | "bottomDataProperty"))
                }
                Kind::AnnotationProperty => order.annotates_by_itself(t),
                Kind::Datatype => {
                    name.starts_with(XSD)
                        || matches!(name.strip_prefix(RDFS), Some("Literal"))
                        || matches!(name.strip_prefix(RDF), Some("PlainLiteral" | "XMLLiteral" | "langString"))
                        || matches!(name.strip_prefix(OWL), Some("real" | "rational"))
                }
                Kind::NamedIndividual => false,
            }
    }

    /// Whether the statement `s p o` is read by kinds that are said.
    fn reads(&self, order: &Order, s: Term, p: Term, o: Result<Term, Lit>) -> bool {
        use Kind::*;
        let is = |t: Term, kind: Kind| self.is(order, t, kind);
        let both = |o: Term, kind: Kind| is(s, kind) && is(o, kind);
        let name = order.name(p);
        let word = name.strip_prefix(OWL).or_else(|| name.strip_prefix(RDFS));
        match (word, o) {
            (Some("subClassOf" | "disjointWith"), Ok(o)) => both(o, Class),
            (Some("equivalentClass"), Ok(o)) => both(o, Class) || both(o, Datatype),
            (Some("subPropertyOf"), Ok(o)) => {
                both(o, ObjectProperty) || both(o, DataProperty) || both(o, AnnotationProperty)
            }
            (Some("domain"), Ok(o)) => {
                is(s, ObjectProperty) || is(s, DataProperty) || is(s, AnnotationProperty) && !order.blank(o)
            }
            (Some("range"), Ok(o)) => {
                is(s, ObjectProperty) && is(o, Class)
                    || is(s, DataProperty) && is(o, Datatype)
                    || is(s, AnnotationProperty) && !order.blank(o)
            }
            (Some("inverseOf"), Ok(o)) => is(o, ObjectProperty) && (order.blank(s) || is(s, ObjectProperty)),
            (Some("someValuesFrom" | "allValuesFrom"), Ok(o)) => is(o, Class) || is(o, Datatype),
            (Some("onClass"), Ok(o)) => is(o, Class),
            (Some("disjointUnionOf" | "hasKey"), Ok(_)) => is(s, Class),
            (None, Err(_)) if !order.is_of_the_vocabulary(p) => is(p, DataProperty) || is(p, AnnotationProperty),
            _ => true,
        }
    }
}

/// The statements of a document that are read by a kind nothing says, among them those an
/// `owl:Axiom` node annotates, and each that says that another thing than the first is the
/// document's ontology.
pub(super) fn undeclared(document: &mut Statements) -> Vec<Filed> {
    let mut term = |space: &str, word: &str| document.order.term(&format!("{space}{word}"));
    let (rdf_type, inverse_of) = (term(RDF, "type"), term(OWL, "inverseOf"));
    let parts = ["annotatedSource", "annotatedProperty", "annotatedTarget"].map(|part| term(OWL, part));
    let (assertion_property, target_individual) = (term(OWL, "assertionProperty"), term(OWL, "targetIndividual"));
    let ontology = term(OWL, "Ontology");
    let order = &document.order;

    let mut blocks: FxHashMap<Term, [Option<Result<Term, Lit>>; 3]> = FxHashMap::default();
    let mut statements: Vec<Filed> = Vec::with_capacity(document.statements.len());
    for &(s, p, o) in &document.statements {
        let o = match o {
            Object::Node(o) => Ok(o),
            Object::Literal(l, _) => Err(l),
        };
        if let Some(part) = parts.iter().position(|part| *part == p) {
            blocks.entry(s).or_default()[part] = Some(o);
        }
        statements.push((s, p, o));
    }
    let stated: FxHashSet<Filed> = statements.iter().copied().collect();
    let annotated = blocks.into_values().filter_map(|[source, property, target]| {
        let (Some(Ok(source)), Some(Ok(property)), Some(target)) = (source, property, target) else { return None };
        Some((source, property, target))
    });
    statements.extend(annotated.filter(|statement| !stated.contains(statement)).collect::<Vec<_>>());

    let mut declared = Declared::default();
    let mut of_individuals = FxHashSet::default();
    for &(s, p, o) in &statements {
        match o {
            Ok(o) if p == rdf_type => declared.declare(order, s, o),
            Ok(_) if p == inverse_of && order.blank(s) => {
                declared.of.insert((Kind::ObjectProperty, s));
            }
            Ok(_) if p == target_individual => {
                of_individuals.insert(s);
            }
            _ => {}
        }
    }
    let header = statements.iter().find(|(_, p, o)| *p == rdf_type && *o == Ok(ontology)).map(|(s, ..)| *s);
    statements.retain(|&(s, p, o)| match o {
        Ok(o) if p == rdf_type && o == ontology => Some(s) != header,
        Ok(property) if p == assertion_property => {
            let kind = if of_individuals.contains(&s) { Kind::ObjectProperty } else { Kind::DataProperty };
            !declared.is(order, property, kind)
        }
        _ => !declared.reads(order, s, p, o),
    });
    statements
}

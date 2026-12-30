//! Reading RDF/XML.
//!
//! [`parse`] turns the document into statements in the order it completes
//! them, naming each blank node as it is made, and [`order`] follows the
//! reader's translation of those statements to tell which name each
//! anonymous individual takes. [`Statements`] records both, for this parse
//! and for the Turtle reader's.

mod annotations;
mod declared;
pub(crate) mod dtd;
pub(crate) mod order;
pub(crate) mod parse;

use std::borrow::Cow;
use std::rc::Rc;
use std::sync::Arc;

use anyhow::Result;
use horned_owl::model::{
    AnnotatedComponent, Annotation, AnnotationProperty, AnnotationValue, Atom, Build, DArgument, IArgument, RcStr, Variable,
};
use oxigraph::model::{BlankNode, Literal, NamedNode, NamedOrBlankNode, Triple};
use rustc_hash::{FxHashMap, FxHashSet};

use crate::io::entities::Kind;
use crate::io::imports::KindSet;
use order::{Lit, Order, Term, RDF, SWRL};

const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const XSD_STRING: &str = "http://www.w3.org/2001/XMLSchema#string";
const XSD_BOOLEAN: &str = "http://www.w3.org/2001/XMLSchema#boolean";
const OWL_IMPORTS: &str = "http://www.w3.org/2002/07/owl#imports";
const OWL_FUNCTIONAL: &str = "http://www.w3.org/2002/07/owl#FunctionalProperty";
const OWL_CLASS: &str = "http://www.w3.org/2002/07/owl#Class";
const OWL_COMPLEMENT_OF: &str = "http://www.w3.org/2002/07/owl#complementOf";
const OWL_DATA_RANGE: &str = "http://www.w3.org/2002/07/owl#DataRange";
const OWL_EQUIVALENT_CLASS: &str = "http://www.w3.org/2002/07/owl#equivalentClass";
const OWL_DATATYPE_COMPLEMENT_OF: &str = "http://www.w3.org/2002/07/owl#datatypeComplementOf";
const OWL_INVERSE_OF: &str = "http://www.w3.org/2002/07/owl#inverseOf";
const OWL_ON_PROPERTY: &str = "http://www.w3.org/2002/07/owl#onProperty";
const OWL_RESTRICTION: &str = "http://www.w3.org/2002/07/owl#Restriction";
const RDFS_CLASS: &str = "http://www.w3.org/2000/01/rdf-schema#Class";
const RDFS_DATATYPE: &str = "http://www.w3.org/2000/01/rdf-schema#Datatype";
const OWL_DEPRECATED: &str = "http://www.w3.org/2002/07/owl#deprecated";
const OWL_AXIOM_PARTS: [&str; 2] =
    ["http://www.w3.org/2002/07/owl#annotatedSource", "http://www.w3.org/2002/07/owl#annotatedTarget"];
const OWL_NAMED_INDIVIDUAL: &str = "http://www.w3.org/2002/07/owl#NamedIndividual";
const OWL_ANNOTATED_PROPERTY: &str = "http://www.w3.org/2002/07/owl#annotatedProperty";
/// What the reader names an entity it makes for a node it can read none from,
/// before its number.
const MADE_ENTITY: &str = "http://org.semanticweb.owlapi/error#Error";
/// The types that say a class or a property is deprecated.
const DEPRECATED_TYPES: [&str; 2] =
    ["http://www.w3.org/2002/07/owl#DeprecatedClass", "http://www.w3.org/2002/07/owl#DeprecatedProperty"];

/// A document read: its statements, in the order the parse made them, and
/// what reading them names.
pub(crate) struct Read {
    /// The statements, their predicates and objects in the current vocabulary
    /// ([`order::Order::synonym`]).
    pub statements: Triples,
    /// The order its statements are read in, beyond the order the parse made them.
    order: ReadingOrder,
    /// The count after the document: the next blank node's number.
    pub next: u64,
    /// The prefixes the document declares, in the order it declares them: the
    /// entities of its internal subset, then its namespace declarations (the
    /// default namespace's name is empty).
    pub prefixes: Vec<(String, String)>,
    /// Whether an ontology goes by another IRI in what `statements` say of the
    /// ontology ([`stood_for_iri`]): the document says something else of its
    /// own, as that it is an individual of a class, or the ontology has no IRI and an
    /// axiom node annotates its header.
    pub ontologies_apart: bool,
    /// Whether a datatype goes by another IRI ([`stood_for_iri`]) where `statements`
    /// say that it is equivalent to a class, or a data property where they list it with
    /// object properties.
    pub entities_apart: bool,
    /// The properties of the OWL, RDF, RDFS and XSD vocabularies that `statements` use
    /// as they do the document's own. A triple names a stand-in for each as it is read
    /// ([`Ordinary::named`]).
    pub ordinary: Ordinary,
    /// The classes and the datatypes among the IRIs of the document's statements that
    /// only an ontology it imports says are one: the statements are translated as
    /// though the document declared each, which it does not
    /// ([`crate::io::model_from_statements`]). So are the datatypes of `made_entities`.
    pub lent: Vec<(Kind, Term)>,
    /// Each kind of property a named one is, by the document or by its imports.
    pub property_kinds: Vec<order::PropertyKind>,
    /// What each `rdfs:domain` and `rdfs:range` statement is read as.
    pub sides: Vec<order::Side>,
    /// What each `rdfs:subPropertyOf` statement between two named properties is read as.
    pub sub_properties: Vec<order::SubProperty>,
    /// What each statement that properties are equivalent or disjoint is read as, where
    /// it names them all.
    pub related: Vec<order::Related>,
    /// The statements nothing is read from. In a strict reading, those read by a kind that
    /// nothing says, where there are any.
    pub unread: Vec<Unread>,
    /// Whether every statement a strict reading reads by a kind has that kind said.
    pub kinds_said: bool,
    /// The classes and the datatypes the reader made, in the order it made them: each
    /// stands where the document has a blank node no expression is read from.
    pub made_entities: Vec<(Kind, String)>,
    /// How many entities the run has made after the document.
    pub made: u64,
    /// The statements each blank node is read by as an expression.
    pub definitions: Vec<order::Definition>,
    /// The blank nodes a cardinality or a facet annotates ([`order::Names::annotated`]).
    pub annotated_by_cardinality: Vec<Term>,
    /// What the reader makes of the statements it reads as assertions itself, which
    /// `statements` leave out ([`order::Names::assertions`]).
    pub assertions: Vec<AnnotatedComponent<RcStr>>,
    /// The atoms of the rules, which `statements` have others stand for
    /// ([`Statements::state_rules`]).
    pub atoms: Vec<Atom<RcStr>>,
    /// For each of `atoms` that is an atom of a list two rules have, which it is: the
    /// same number for the same atom.
    pub one_atom: FxHashMap<usize, u64>,
    /// The axioms about expressions that are blank nodes ([`order::Names::of_expressions`]),
    /// where another may say the same over other nodes ([`Statements::said_beside`]).
    pub of_expressions: Vec<OfExpressions>,
}

/// A statement read as an axiom about expressions, with the annotations of the axiom.
pub(crate) type OfExpressions = ((Term, Term, Term), std::collections::BTreeSet<Annotation<RcStr>>);

/// What of a document's nodes and statements is read before what, as
/// [`horned_owl::io::rdf::reader::StatementOrder`] tells it.
struct ReadingOrder {
    /// The axiom nodes, and the `owl:Annotation` nodes, in the order their annotations are
    /// read.
    axiom_nodes: Vec<Term>,
    annotation_nodes: Vec<Term>,
    header_copies: Vec<horned_owl::io::rdf::reader::HeaderCopy>,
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

/// What the label of a node that stands for an anonymous individual ends with,
/// after the individual's.
const STOOD_IN: char = '~';

/// What an IRI that stands for an ontology's starts with, before the ontology's, or
/// before the label of its node where it has none.
const ONTOLOGY_STAND_IN: &str = "urn:owlmake:names-an-ontology:";

/// What an IRI that stands for a property's where it is a class or a datatype, or for a
/// datatype's where it is a class, starts with, before the other's.
const CLASS_STAND_IN: &str = "urn:owlmake:names-a-class:";

/// What an IRI that stands for that of a datatype which is defined by another, or by a
/// data range, starts with, before the datatype's.
const DATATYPE_STAND_IN: &str = "urn:owlmake:names-a-datatype:";

/// What an IRI that stands for a data property's where it is an object property starts
/// with, before the other's.
const OBJECT_PROPERTY_STAND_IN: &str = "urn:owlmake:names-an-object-property:";

/// The IRI that `iri` stands for in statements with [`Read::ontologies_apart`] or
/// [`Read::entities_apart`], or where [`Triples::declare_properties_last`] named a
/// class.
pub(crate) fn stood_for_iri(iri: &str) -> Option<&str> {
    [ONTOLOGY_STAND_IN, CLASS_STAND_IN, DATATYPE_STAND_IN, OBJECT_PROPERTY_STAND_IN]
        .iter()
        .find_map(|stand_in| iri.strip_prefix(stand_in))
}

/// What the label of a node that stands for the expression a name is defined by starts
/// with ([`Statements::state_definitions`]).
pub(crate) const DEFINITION_STAND_IN: &str = "_:owlmake-stand-in-definition-";

/// What the variable of an atom that stands for one of a rule's starts with, before the
/// atom's place in [`Read::atoms`]. The atom that stands for a side of a rule with nothing
/// on it has no place.
const ATOM_STAND_IN: &str = "urn:owlmake:atom:";

/// The class of an atom that stands for one that no class expression is a part of.
const NO_CLASS: &str = "urn:owlmake:no-class";

/// The place in [`Read::atoms`] of the atom that `read` stands for ([`atom_stood_for`]).
pub(crate) fn place_stood_for(read: &Atom<RcStr>) -> Option<usize> {
    use horned_owl::model::{Atom::*, IArgument};
    let (ClassAtom { arg: IArgument::Variable(at), .. }
    | DataRangeAtom { arg: DArgument::Variable(at), .. }
    | ObjectPropertyAtom { args: (IArgument::Variable(at), _), .. }) = read
    else {
        return None;
    };
    at.0.strip_prefix(ATOM_STAND_IN)?.parse().ok()
}

/// The atom of a rule that `read`, of a rule read from the statements of
/// [`Statements::state_rules`], stands for: the one of `atoms` its variable names, with
/// the expression that `read` has. `None` where it stands for nothing.
pub(crate) fn atom_stood_for(read: &Atom<RcStr>, atoms: &[Atom<RcStr>]) -> Option<Atom<RcStr>> {
    use horned_owl::model::{Atom::*, ClassExpression};
    let mut atom = atoms.get(place_stood_for(read)?)?.clone();
    match (&mut atom, read) {
        (ClassAtom { pred, .. }, ClassAtom { pred: read, .. })
            if !matches!(read, ClassExpression::Class(none) if none.0.as_ref() == NO_CLASS) =>
        {
            *pred = read.clone()
        }
        (DataRangeAtom { pred, .. }, DataRangeAtom { pred: read, .. }) => *pred = read.clone(),
        (ObjectPropertyAtom { pred, .. }, ObjectPropertyAtom { pred: read, .. }) => *pred = read.clone(),
        _ => {}
    }
    Some(atom)
}

/// What an IRI that stands for a property's starts with, before the property's, where
/// the property is one of [`Read::ordinary`].
const PROPERTY_STAND_IN: &str = "urn:owlmake:names-a-property:";

/// The property that `iri` stands for in a triple [`Ordinary::named`] gave.
pub(crate) fn property_stood_for(iri: &str) -> Option<&str> {
    iri.strip_prefix(PROPERTY_STAND_IN)
}

/// The names of a document's properties of [`order::Order::is_ordinary`], as
/// `rdf:value`: those of its statements and of the ones its axiom nodes annotate.
#[derive(Default)]
pub(crate) struct Ordinary(FxHashSet<String>);

impl Ordinary {
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// `triple` with a stand-in for each of these properties ([`property_stood_for`]):
    /// the reader takes a property of the OWL, RDF, RDFS or XSD vocabulary that it does
    /// not know for none that says anything of an individual.
    pub(crate) fn named(&self, mut triple: Triple) -> Triple {
        if self.0.is_empty() {
            return triple;
        }
        let name = |node: &mut NamedNode| {
            if self.0.contains(node.as_str()) {
                *node = NamedNode::new_unchecked(format!("{PROPERTY_STAND_IN}{}", node.as_str()));
            }
        };
        if let NamedOrBlankNode::NamedNode(s) = &mut triple.subject {
            name(s);
        }
        name(&mut triple.predicate);
        if let oxigraph::model::Term::NamedNode(o) = &mut triple.object {
            name(o);
        }
        triple
    }
}

/// The label of the anonymous individual numbered `n`.
fn individual_label(n: u64) -> String {
    format!("genid{n}")
}

/// A statement: its subject, its predicate and its object, by number.
type Statement = (Term, Term, Object);

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Object {
    Node(Term),
    /// A literal as it is filed, and how the document spells it: a number
    /// among the document's spellings.
    Literal(Lit, u32),
}

impl Object {
    /// The node it is, where it is no literal.
    pub(crate) fn node(self) -> Option<Term> {
        self.filed().ok()
    }

    /// It as the reader files it.
    fn filed(self) -> Result<Term, Lit> {
        match self {
            Object::Node(t) => Ok(t),
            Object::Literal(l, _) => Err(l),
        }
    }
}

/// What the reader files a literal statement under: a subject, a predicate and
/// the literal.
type Filed = (Term, Term, Lit);

/// How a document spells a literal beside its text: the datatype it states,
/// and the language tag in force, in lower case.
struct Spelling {
    datatype: Option<Term>,
    lang: Option<String>,
}

impl Read {
    /// Leave out the statements at `places`, in ascending order and counted as
    /// [`Triples::stated`] gives them.
    pub(crate) fn leave_out(&mut self, places: &[usize]) {
        let mut places = places.iter().copied().peekable();
        self.keep(|at, _| places.next_if_eq(&at).is_none());
    }

    /// State of each of `nodes` that it has the IRI `mark` for the property `mark`, after what
    /// the document states.
    pub(crate) fn state_of_each(&mut self, nodes: &[Term], mark: &str) {
        let term = self.statements.names.len() as Term;
        self.statements.names.push(mark.into());
        self.statements.statements.extend(nodes.iter().map(|node| (*node, term, Object::Node(term))));
    }

    /// Leave out the statements `keep` does not keep, of each of which it is told where it
    /// is, and what it states. The order names statements by where they are, so what it
    /// names after one of them moves up.
    pub(crate) fn keep(&mut self, mut keep: impl FnMut(usize, &(Term, Term, Object)) -> bool) {
        use horned_owl::io::rdf::reader::HeaderCopy;
        let copied = self.order.header_copies.iter_mut().filter_map(|copy| match copy {
            HeaderCopy::Statement(at) => Some(at),
            HeaderCopy::Block(_) => None,
        });
        let mut copied: Vec<(&mut usize, usize)> = copied.map(|at| (at, 0)).collect();
        let mut at = 0;
        self.statements.statements.retain(|statement| {
            let kept = keep(at, statement);
            if !kept {
                copied.iter_mut().filter(|(copy, _)| at < **copy).for_each(|(_, before)| *before += 1);
            }
            at += 1;
            kept
        });
        copied.into_iter().for_each(|(at, before)| *at -= before);
    }

    /// The order the statements there are now are read in, for the reader they are given to.
    pub(crate) fn statement_order(&self) -> horned_owl::io::rdf::reader::StatementOrder {
        let labels = |nodes: &[Term]| -> Vec<String> {
            let label = |node: &Term| {
                let name = self.statements.name(*node);
                name.strip_prefix("_:").unwrap_or(name).to_string()
            };
            nodes.iter().map(label).collect()
        };
        let stated = self.statements.stated().enumerate();
        horned_owl::io::rdf::reader::StatementOrder {
            axiom_nodes: labels(&self.order.axiom_nodes),
            annotation_nodes: labels(&self.order.annotation_nodes),
            typed_strings: stated.filter(|(_, (_, _, o))| self.statements.is_typed_string(*o)).map(|(at, _)| at).collect(),
            header_copies: self.order.header_copies.clone(),
        }
    }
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

    /// The text of `o`, where it is a literal.
    pub(crate) fn text(&self, o: Object) -> Option<&str> {
        match o {
            Object::Literal(l, _) => Some(&self.texts[l as usize]),
            Object::Node(_) => None,
        }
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

    /// Add a declaration of each of `lent`, after what the document states.
    pub(crate) fn lend(&mut self, lent: &[(Kind, Term)]) {
        let Some(rdf_type) = self.term(RDF_TYPE) else { return };
        for (kind, t) in lent {
            let named = DECLARED.iter().find(|(_, k)| k == kind).and_then(|(name, _)| self.term(name));
            self.statements.extend(named.map(|named| (*t, rdf_type, Object::Node(named))));
        }
    }

    /// The kind a statement of `p` and `o` declares its subject.
    fn declares(&self, p: Term, o: Object) -> Option<Kind> {
        let Object::Node(o) = o else { return None };
        if self.name(p) != RDF_TYPE {
            return None;
        }
        DECLARED.iter().find(|(name, _)| *name == self.name(o)).map(|(_, kind)| *kind)
    }

    /// Declare each property that is also an individual, a class or a datatype as the
    /// property last, since the reader takes an IRI for what it was last declared. One
    /// that is a class or a datatype goes by a name of its own where it stands as that
    /// ([`Self::name_classes_apart`]).
    ///
    /// Returns what those names are declared, by name.
    pub(crate) fn declare_properties_last(&mut self) -> Vec<(Kind, String)> {
        let rank = |kind: Kind| match kind {
            Kind::NamedIndividual => 0,
            Kind::Class | Kind::Datatype => 1,
            _ => 2,
        };
        let mut ranks: FxHashMap<Term, u8> = FxHashMap::default();
        for (s, p, o) in &self.statements {
            if let Some(kind) = self.declares(*p, *o) {
                *ranks.entry(*s).or_default() |= 1 << rank(kind);
            }
        }
        ranks.retain(|_, ranks| ranks.count_ones() > 1);
        if ranks.is_empty() {
            return Vec::new();
        }
        // Where each is declared, by the rank of the kind.
        let mut declared: FxHashMap<Term, Vec<(u8, usize)>> = FxHashMap::default();
        let mut classes: FxHashMap<Term, Vec<Kind>> = FxHashMap::default();
        for (at, (s, p, o)) in self.statements.iter().enumerate() {
            let Some(ranks) = ranks.get(s) else { continue };
            let Some(kind) = self.declares(*p, *o) else { continue };
            declared.entry(*s).or_default().push((rank(kind), at));
            if rank(kind) == 1 && ranks & 0b100 != 0 {
                classes.entry(*s).or_default().push(kind);
            }
        }
        for mut by_rank in declared.into_values() {
            let places: Vec<usize> = by_rank.iter().map(|(_, at)| *at).collect();
            by_rank.sort_unstable();
            let ranked: Vec<Statement> = by_rank.iter().map(|(_, at)| self.statements[*at]).collect();
            for (at, statement) in places.into_iter().zip(ranked) {
                self.statements[at] = statement;
            }
        }
        if classes.is_empty() {
            return Vec::new();
        }
        self.name_classes_apart(&classes)
    }

    /// Have each property of `classes`, which has the kinds a class or a datatype it is
    /// too is declared, go by a name of its own ([`stood_for_iri`]) where the reader asks
    /// whether what stands there is a class or a datatype: as the subject of a statement
    /// of `CLASSES`, and, for a datatype, as the object of one of `RANGES`.
    ///
    /// Returns what those names are declared, by name.
    fn name_classes_apart(&mut self, classes: &FxHashMap<Term, Vec<Kind>>) -> Vec<(Kind, String)> {
        let terms = |names: &[&str]| names.iter().filter_map(|name| self.term(name)).collect::<FxHashSet<Term>>();
        let (as_class, as_range) = (terms(&CLASSES), terms(&RANGES));
        let property = self.term(OWL_ANNOTATED_PROPERTY);
        let [source, target] = OWL_AXIOM_PARTS.map(|part| self.term(part));
        // The property of the statement each axiom node annotates.
        let annotated: FxHashMap<Term, Term> = self
            .statements
            .iter()
            .filter_map(|(s, p, o)| match o {
                Object::Node(o) if Some(*p) == property => Some((*s, *o)),
                _ => None,
            })
            .collect();
        let mut names: FxHashMap<Term, Term> = FxHashMap::default();
        for t in classes.keys() {
            names.insert(*t, self.names.len() as Term);
            self.names.push(Rc::from(format!("{CLASS_STAND_IN}{}", self.name(*t))));
        }
        for (s, p, o) in &mut self.statements {
            if let (true, Some(class)) = (as_class.contains(p), names.get(s)) {
                *s = *class;
            }
            let Object::Node(node) = o else { continue };
            let Some(class) = names.get(node) else { continue };
            // An axiom node has either end of the statement it annotates as an object.
            let of = annotated.get(s).copied().unwrap_or(*p);
            let subject = Some(*p) == source && as_class.contains(&of);
            let object = (Some(*p) == target || of == *p) && as_range.contains(&of);
            if subject || object && classes[node].contains(&Kind::Datatype) {
                *node = *class;
            }
        }
        let declared: Vec<(Kind, Term)> =
            classes.iter().flat_map(|(t, kinds)| kinds.iter().map(|kind| (*kind, names[t]))).collect();
        self.lend(&declared);
        declared.into_iter().map(|(kind, t)| (kind, self.name(t).to_string())).collect()
    }

    /// A node as a triple names it: a blank node that is an anonymous
    /// individual by the name it takes, any other by the parse's label.
    fn node(&self, t: Term) -> NamedOrBlankNode {
        let name = self.name(t);
        match (name.strip_prefix("_:"), self.individuals.get(&t)) {
            (Some(_), Some(n)) => BlankNode::new_unchecked(individual_label(*n)).into(),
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

/// The terms of the vocabulary that a statement is told by as it is made.
#[derive(Clone, Copy)]
struct Words {
    rdf_type: Term,
    /// [`DEPRECATED_TYPES`].
    deprecated_types: [Term; 2],
    deprecated: Term,
    class: Term,
    rdfs_class: Term,
    annotated_target: Term,
    imports: Term,
    boolean: Term,
    string: Term,
}

impl Words {
    fn of(order: &mut order::Order) -> Words {
        Words {
            rdf_type: order.term(RDF_TYPE),
            deprecated_types: DEPRECATED_TYPES.map(|name| order.term(name)),
            deprecated: order.term(OWL_DEPRECATED),
            class: order.term(OWL_CLASS),
            rdfs_class: order.term(RDFS_CLASS),
            annotated_target: order.term(OWL_AXIOM_PARTS[1]),
            imports: order.term(OWL_IMPORTS),
            boolean: order.term(XSD_BOOLEAN),
            string: order.term(XSD_STRING),
        }
    }
}

/// A document's statements as the parse makes them, and the order the reader
/// translates them in.
pub(crate) struct Statements {
    order: order::Order,
    words: Words,
    statements: Vec<Statement>,
    /// The subject, predicate and text of every untyped literal statement
    /// and every one typed `xsd:string`, which are one literal: of the two,
    /// the subject's statement is the one the document makes first.
    strings: FxHashSet<(Term, Term, Lit)>,
    spellings: Vec<Spelling>,
    spelling_ids: FxHashMap<(Option<Term>, order::Lang), u32>,
    /// The literal statements the reader files under another subject or
    /// predicate than the document's, by index, with what it files them under.
    refiled: FxHashMap<usize, Filed>,
    prefixes: Vec<(String, String)>,
    /// Where an `owl:annotatedTarget` is `rdfs:Class`, among `statements`.
    annotated_classes: Vec<usize>,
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
        let mut order = order::Order::new(first_id, trace);
        let words = Words::of(&mut order);
        Statements {
            order,
            words,
            statements: Vec::new(),
            strings: Default::default(),
            spellings: Vec::new(),
            spelling_ids: Default::default(),
            refiled: Default::default(),
            prefixes: Vec::new(),
            annotated_classes: Vec::new(),
            types_strings: false,
            trace,
        }
    }

    /// Where the first literal statement filed under each of `wanted` is.
    fn first_filed(&self, wanted: impl Iterator<Item = Filed>) -> FxHashMap<Filed, usize> {
        let mut wanted: FxHashSet<Filed> = wanted.collect();
        let mut found = FxHashMap::default();
        for (i, &(s, p, o)) in self.statements.iter().enumerate() {
            if wanted.is_empty() {
                break;
            }
            if let Object::Literal(l, _) = o {
                let filed = self.refiled.get(&i).copied().unwrap_or((s, p, l));
                if wanted.remove(&filed) {
                    found.insert(filed, i);
                }
            }
        }
        found
    }

    /// Whether the document states `xsd:string` as the datatype of this object.
    fn is_typed_string(&self, o: Object) -> bool {
        let Object::Literal(_, spelling) = o else { return false };
        self.spellings[spelling as usize].datatype.is_some_and(|d| self.order.name(d) == XSD_STRING)
    }

    /// The statements the reader left, in the order a hash set of them iterates.
    fn unread(&self, left: Vec<(Term, Term, Result<Term, u32>)>) -> Vec<Unread> {
        use crate::owlapi_hash::{hashset_order, iri_hash, java_string_hash};
        // A blank node's name is one word, where an IRI's hash is of its two halves.
        let hash = |name: &str| if name.starts_with("_:") { java_string_hash(name) } else { iri_hash(name) };
        let filed = self.first_filed(left.iter().filter_map(|(s, p, o)| Some((*s, *p, o.err()?))));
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
                        || filed.get(&(s, p, l)).is_some_and(|&at| self.is_typed_string(self.statements[at].2));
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

    /// The statements of `unread` that give an axiom node a part it has another of: the
    /// axiom is read by the other.
    fn parts_left(&self, unread: &[(Term, Term, Result<Term, Lit>)]) -> Vec<(Term, Term, Result<Term, Lit>)> {
        let left: FxHashSet<(Term, Term, Result<Term, Lit>)> = unread
            .iter()
            .filter(|(s, p, o)| {
                self.order.is_a_block(*s) && self.order.states_an_axiom(*p, o.ok()) && self.order.name(*p) != RDF_TYPE
            })
            .copied()
            .collect();
        if left.is_empty() {
            return Vec::new();
        }
        let read: FxHashSet<(Term, Term)> = self
            .statements
            .iter()
            .filter(|(s, p, o)| !left.contains(&(*s, *p, o.filed())))
            .map(|(s, p, _)| (*s, *p))
            .collect();
        left.into_iter().filter(|(s, p, _)| read.contains(&(*s, *p))).collect()
    }

    /// What is said of each node with an IRI that is typed as one that states an axiom or an
    /// annotation and has none of what that is about: its type, and those statements about
    /// it that are among `unread`. The node is no individual of a class that is called as
    /// the type is. An axiom is read from each of `blocks`.
    fn blocks_left(
        &self,
        unread: &[(Term, Term, Result<Term, Lit>)],
        blocks: &FxHashSet<Term>,
    ) -> Vec<(Term, Term, Result<Term, Lit>)> {
        let of_a_block = || {
            let named = self.statements.iter().filter(|(s, p, o)| {
                self.order.states_an_axiom(*p, o.filed().ok()) && !self.order.blank(*s)
            });
            named.map(|(s, p, o)| ((*s, *p, o.filed()), self.order.name(*p) == RDF_TYPE))
        };
        let with_parts: FxHashSet<Term> = of_a_block().filter(|(_, is_type)| !is_type).map(|((s, ..), _)| s).collect();
        let mut left: Vec<(Term, Term, Result<Term, Lit>)> = of_a_block()
            .filter(|((s, ..), is_type)| *is_type && !with_parts.contains(s) && !blocks.contains(s))
            .map(|(statement, _)| statement)
            .collect();
        if !left.is_empty() {
            let nodes: FxHashSet<Term> = left.iter().map(|(s, ..)| *s).collect();
            left.extend(unread.iter().filter(|(s, ..)| nodes.contains(s)));
        }
        left
    }

    /// Have each axiom node that annotates that something is an `rdfs:Class`
    /// annotate that it is a class, as the statement itself says.
    fn annotate_classes(&mut self) {
        if self.annotated_classes.is_empty() {
            return;
        }
        let (property, rdf_type) = (self.order.term(OWL_ANNOTATED_PROPERTY), self.order.term(RDF_TYPE));
        let of_types: FxHashSet<Term> = self
            .statements
            .iter()
            .filter(|(_, p, o)| *p == property && *o == Object::Node(rdf_type))
            .map(|(s, _, _)| *s)
            .collect();
        let class = Object::Node(self.order.term(OWL_CLASS));
        for at in std::mem::take(&mut self.annotated_classes) {
            let (node, _, target) = &mut self.statements[at];
            if of_types.contains(node) {
                *target = class;
            }
        }
    }

    /// Have each blank node that `names` reads as an expression say that it is one of the
    /// kind it was read as, where it says that it is another: a restriction where it was
    /// read by an `owl:onProperty`, and otherwise a data range or a class. A data range
    /// says so where it says nothing, and a complement that was read as one is a
    /// datatype's.
    fn type_expressions(&mut self, names: &mut order::Names) {
        if names.definitions.is_empty() {
            return;
        }
        let kinds @ [class, restriction, datatype, _] =
            [OWL_CLASS, OWL_RESTRICTION, RDFS_DATATYPE, OWL_DATA_RANGE].map(|name| self.order.term(name));
        let [rdf_type, on_property, complement, datatype_complement] =
            [RDF_TYPE, OWL_ON_PROPERTY, OWL_COMPLEMENT_OF, OWL_DATATYPE_COMPLEMENT_OF]
                .map(|name| self.order.term(name));
        let mut read_as: FxHashMap<Term, Term> = FxHashMap::default();
        for (node, p, _) in names.definitions.iter_mut().filter(|(node, _, _)| self.order.blank(*node)) {
            if names.data_ranges.contains(node) {
                read_as.insert(*node, datatype);
                if *p == complement {
                    *p = datatype_complement;
                }
            } else if *p == on_property {
                read_as.insert(*node, restriction);
            } else {
                read_as.entry(*node).or_insert(class);
            }
        }
        let mut untyped = names.data_ranges.clone();
        for (s, p, o) in &mut self.statements {
            if *p == rdf_type {
                let Some(kind) = read_as.get(s) else { continue };
                if let Object::Node(stated) = o {
                    if kinds.contains(stated) {
                        *stated = *kind;
                        untyped.remove(s);
                    }
                }
            } else if *p == complement && names.data_ranges.contains(s) {
                *p = datatype_complement;
            }
        }
        let mut untyped: Vec<Term> = untyped.into_iter().collect();
        untyped.sort_unstable();
        self.statements.extend(untyped.into_iter().map(|node| (node, rdf_type, Object::Node(datatype))));
    }

    /// Have the subject of each `owl:equivalentClass` statement that is read as an axiom
    /// of a `kind`, a class or a datatype, go by a name of its own there
    /// ([`stood_for_iri`]), and in the axiom nodes that annotate the statement, where the
    /// document declares it another kind: the reader takes the kind of the axiom from
    /// that. A datatype goes by one where nothing declares it too. Returns these names.
    fn name_equivalent_apart(&mut self, equivalent: &FxHashSet<(Term, Term)>, kind: Kind) -> Vec<Term> {
        if equivalent.is_empty() {
            return Vec::new();
        }
        let rdf_type = self.order.term(RDF_TYPE);
        let of: FxHashSet<Term> = equivalent.iter().map(|(s, _)| *s).collect();
        let mut declared: FxHashMap<Term, KindSet> = FxHashMap::default();
        for (s, _, o) in self.statements.iter().filter(|(s, p, _)| *p == rdf_type && of.contains(s)) {
            let kind = DECLARED.iter().find(|(name, _)| o.node().is_some_and(|o| self.order.name(o) == *name));
            if let Some((_, kind)) = kind {
                declared.entry(*s).or_default().add(*kind);
            }
        }
        let mut only = KindSet::default();
        only.add(kind);
        let read = |s: &Term| declared.get(s).map_or(kind == Kind::Class, |declared| *declared == only);
        let equivalent: FxHashSet<(Term, Term)> = equivalent.iter().filter(|(s, _)| !read(s)).copied().collect();
        if equivalent.is_empty() {
            return Vec::new();
        }
        let stand_in = if kind == Kind::Class { CLASS_STAND_IN } else { DATATYPE_STAND_IN };
        let equivalent_class = self.order.term(OWL_EQUIVALENT_CLASS);
        let property = self.order.term(OWL_ANNOTATED_PROPERTY);
        let [source, target] = OWL_AXIOM_PARTS.map(|part| self.order.term(part));
        let names: FxHashMap<Term, Term> = equivalent
            .iter()
            .map(|(s, _)| (*s, self.order.term(&format!("{stand_in}{}", self.order.name(*s)))))
            .collect();
        let of_equivalents: FxHashSet<Term> = self
            .statements
            .iter()
            .filter(|(_, p, o)| *p == property && *o == Object::Node(equivalent_class))
            .map(|(s, _, _)| *s)
            .collect();
        let targets: FxHashMap<Term, Term> = self
            .statements
            .iter()
            .filter_map(|(s, p, o)| match o {
                Object::Node(o) if *p == target && of_equivalents.contains(s) => Some((*s, *o)),
                _ => None,
            })
            .collect();
        for (s, p, o) in &mut self.statements {
            let Object::Node(o) = o else { continue };
            if *p == equivalent_class && equivalent.contains(&(*s, *o)) {
                *s = names[s];
            } else if *p == source && targets.get(s).is_some_and(|to| equivalent.contains(&(*o, *to))) {
                *o = names[o];
            }
        }
        names.into_values().collect()
    }

    /// State each of `definitions` that the reader would take nothing from, since the
    /// document does not declare the name a class or the definition lists literals, and each
    /// that an axiom node annotates, as an equivalence: of the name and a node that is the expression. The name goes by one of
    /// its own there ([`stood_for_iri`]), since the document may declare it something else
    /// than what it defines. Whether any does.
    fn state_definitions(&mut self, definitions: &[order::NamedDefinition]) -> bool {
        if definitions.is_empty() {
            return false;
        }
        let [rdf_type, class, datatype, equivalent] =
            [RDF_TYPE, OWL_CLASS, RDFS_DATATYPE, OWL_EQUIVALENT_CLASS].map(|name| self.order.term(name));
        let property = self.order.term(OWL_ANNOTATED_PROPERTY);
        let [source, target] = OWL_AXIOM_PARTS.map(|part| self.order.term(part));
        let declares = |(_, p, o): &&Statement| *p == rdf_type && *o == Object::Node(class);
        let declared: FxHashSet<Term> = self.statements.iter().filter(declares).map(|(s, ..)| *s).collect();
        // Each statement to restate, with the name and the node to state it of.
        let mut restated: FxHashMap<Statement, (Term, Term)> = FxHashMap::default();
        // The axiom nodes that annotate one, with the statement each annotates.
        let mut blocks: FxHashMap<Term, Statement> = FxHashMap::default();
        let mut stated: Vec<Statement> = Vec::new();
        let is_read = |of: &order::NamedDefinition| {
            declared.contains(&of.name) && !of.data && !of.literals && of.block.is_none()
        };
        for of in definitions.iter().filter(|of| !is_read(of)) {
            let statement = (of.name, of.connective, Object::Node(of.object));
            blocks.extend(of.block.map(|block| (block, statement)));
            if restated.contains_key(&statement) {
                continue;
            }
            let name = self.order.term(&format!("{CLASS_STAND_IN}{}", self.order.name(of.name)));
            let node = self.order.term(&format!("{DEFINITION_STAND_IN}{}", restated.len()));
            restated.insert(statement, (name, node));
            stated.push((node, rdf_type, Object::Node(if of.data { datatype } else { class })));
            stated.push((node, of.connective, Object::Node(of.object)));
        }
        for statement in &mut self.statements {
            if let Some((name, node)) = restated.get(statement) {
                *statement = (*name, equivalent, Object::Node(*node));
            } else if let Some((name, node)) = blocks.get(&statement.0).map(|of| restated[of]) {
                match statement.1 {
                    p if p == source => statement.2 = Object::Node(name),
                    p if p == property => statement.2 = Object::Node(equivalent),
                    p if p == target => statement.2 = Object::Node(node),
                    _ => {}
                }
            }
        }
        self.statements.extend(stated);
        !restated.is_empty()
    }

    /// Have each data property of `members`, which a list has in the cell it is given with,
    /// go by a name of its own there ([`stood_for_iri`]): the list is of object properties,
    /// and the reader takes one with a data property for a list of those. Whether any does.
    fn name_object_members(&mut self, members: &FxHashSet<(Term, Term)>) -> bool {
        if members.is_empty() {
            return false;
        }
        let first = self.order.term(&format!("{RDF}first"));
        for (s, p, o) in &mut self.statements {
            if let Object::Node(member) = o {
                if *p == first && members.contains(&(*s, *member)) {
                    *member = self.order.term(&format!("{OBJECT_PROPERTY_STAND_IN}{}", self.order.name(*member)));
                }
            }
        }
        true
    }

    /// Have each cell of a list that has an IRI go by a label where it is that: the reader
    /// takes a blank node for a cell and no other. What else the document says of the IRI is
    /// about what else it names.
    fn name_cells_apart(&mut self, cells: &FxHashSet<Term>) {
        if cells.is_empty() {
            return;
        }
        let labels = self.labels(cells.iter().copied());
        let (property, target) = (self.order.term(OWL_ANNOTATED_PROPERTY), self.order.term(OWL_AXIOM_PARTS[1]));
        // The axiom nodes that annotate a statement whose object is a list.
        let of_lists: FxHashSet<Term> = self
            .statements
            .iter()
            .filter(|(_, p, o)| *p == property && matches!(o, Object::Node(of) if self.order.has_a_list(*of)))
            .map(|(s, ..)| *s)
            .collect();
        for (s, p, o) in &mut self.statements {
            if let Object::Node(cell) = o {
                if self.order.has_a_list(*p) || *p == target && of_lists.contains(s) {
                    *cell = labels.get(cell).copied().unwrap_or(*cell);
                }
            }
            if self.order.describes_a_cell(*p, o.node()) {
                *s = labels.get(s).copied().unwrap_or(*s);
            }
        }
    }

    /// Have each thing that has a list hold cells of its own, where the document gives two
    /// the same, or lists that end in the same cells: the reader takes the cells of a list
    /// for the first thing that has it. An axiom node that annotates an axiom of a list is
    /// one of these things, since the reader finds the axiom by what the list holds.
    fn copy_shared_lists(&mut self, names: &mut order::Names) {
        let [first, rest, nil] = ["first", "rest", "nil"].map(|name| self.order.term(&format!("{RDF}{name}")));
        let (property, target) = (self.order.term(OWL_ANNOTATED_PROPERTY), self.order.term(OWL_AXIOM_PARTS[1]));
        let of_a_list = |(_, p, o): &&Statement| *p == property && o.node().is_some_and(|p| self.order.is_of_a_list(p));
        let blocks: FxHashSet<Term> = self.statements.iter().filter(of_a_list).map(|(s, ..)| *s).collect();
        let mut held: FxHashSet<Term> = FxHashSet::default();
        let list_of = |order: &Order, (s, p, o): Statement| {
            let of_a_list = order.has_a_list(p) || p == target && blocks.contains(&s);
            o.node().filter(|o| *o != nil && of_a_list)
        };
        let mut lists = self.statements.iter().filter_map(|statement| list_of(&self.order, *statement));
        if lists.all(|list| held.insert(list)) {
            return;
        }
        let mut rests: FxHashMap<Term, Term> = FxHashMap::default();
        let mut firsts: FxHashMap<Term, Vec<Object>> = FxHashMap::default();
        for &(s, p, o) in &self.statements {
            if p == first {
                firsts.entry(s).or_default().push(o);
            } else if let (true, Object::Node(o)) = (p == rest && o != Object::Node(nil), o) {
                rests.insert(s, o);
            }
        }
        let mut taken: FxHashSet<Term> = FxHashSet::default();
        let mut copied: FxHashMap<Statement, Term> = FxHashMap::default();
        let mut copies: Vec<Statement> = Vec::new();
        for &statement in &self.statements {
            let Some(list) = list_of(&self.order, statement).filter(|_| statement.1 != rest) else { continue };
            // The statement whose object the cell is, the thing's own or the one of the cell
            // ahead: that of a cell another thing took names a copy. A list ends where it
            // comes back to a cell of its own.
            let (mut holds, mut cell) = (statement, Some(list));
            let mut seen: FxHashSet<Term> = FxHashSet::default();
            while let Some(at) = cell.filter(|cell| !taken.contains(cell)) {
                seen.insert(at);
                taken.insert(at);
                cell = rests.get(&at).copied();
                holds = (at, rest, Object::Node(cell.unwrap_or(nil)));
            }
            let mut before = None;
            while let Some(at) = cell.filter(|cell| seen.insert(*cell)) {
                let copy = self.order.term(&format!("_:owlmake-stand-in-copy-{}-{}", copied.len(), copies.len()));
                if let Some(before) = before {
                    copies.push((before, rest, Object::Node(copy)));
                } else {
                    copied.insert(holds, copy);
                }
                copies.extend(firsts.get(&at).into_iter().flatten().map(|member| (copy, first, *member)));
                before = Some(copy);
                cell = rests.get(&at).copied();
            }
            copies.extend(before.map(|last| (last, rest, Object::Node(nil))));
        }
        for statement in &mut self.statements {
            if let Some(copy) = copied.get(statement) {
                statement.2 = Object::Node(*copy);
            }
        }
        for (node, p, o) in &mut names.definitions {
            if let Some(copy) = o.ok().and_then(|o| copied.get(&(*node, *p, Object::Node(o)))) {
                *o = Ok(*copy);
            }
        }
        self.statements.extend(copies);
    }

    /// State each of `annotated`, which an axiom node annotates, where the document has it
    /// in the node alone: the reader takes an axiom of an expression from its statement.
    /// Where the object is blank, any statement of the subject and the property with a blank
    /// object states it: the axiom node may name a copy of the expression.
    fn state_annotated(&mut self, annotated: &[(Term, Term, Term)]) {
        if annotated.is_empty() {
            return;
        }
        let named = |order: &Order, o: Term| Some(o).filter(|o| !order.blank(*o));
        let mut unstated = annotated.to_vec();
        unstated.sort_unstable();
        unstated.dedup();
        let wanted: FxHashSet<(Term, Term)> = unstated.iter().map(|(s, p, _)| (*s, *p)).collect();
        let stated: FxHashSet<(Term, Term, Option<Term>)> = self
            .statements
            .iter()
            .filter(|(s, p, _)| wanted.contains(&(*s, *p)))
            .filter_map(|(s, p, o)| Some((*s, *p, named(&self.order, o.node()?))))
            .collect();
        unstated.retain(|(s, p, o)| !stated.contains(&(*s, *p, named(&self.order, *o))));
        self.statements.extend(unstated.into_iter().map(|(s, p, o)| (s, p, Object::Node(o))));
    }

    /// Have each axiom node whose target is a copy of the inverse property its axiom states
    /// name the one the axiom states: the reader finds the axiom by that node. Each of
    /// several such axiom nodes of one statement takes a node of its own, while there is
    /// one.
    fn annotate_inverses(&mut self) {
        let [source, target] = OWL_AXIOM_PARTS.map(|iri| self.order.term(iri));
        let (property, inverse_of) = (self.order.term(OWL_ANNOTATED_PROPERTY), self.order.term(OWL_INVERSE_OF));
        // The inverse nodes of no other statement, and the property each is of.
        let mut inverses: FxHashMap<Term, Option<Term>> = FxHashMap::default();
        for &(s, p, o) in &self.statements {
            if p == inverse_of && self.order.blank(s) {
                let of = o.node().filter(|of| !self.order.blank(*of));
                inverses.entry(s).and_modify(|other| *other = None).or_insert(of);
            }
        }
        if inverses.is_empty() {
            return;
        }
        let inverse = |o: Object| Some((o.node()?, (*inverses.get(&o.node()?)?)?));
        let mut blocks: Vec<(Term, Term, Term)> = Vec::new();
        for &(s, p, o) in &self.statements {
            if let (true, Some((node, of))) = (p == target, inverse(o)) {
                blocks.push((s, node, of));
            }
        }
        if blocks.is_empty() {
            return;
        }
        let nodes: FxHashSet<Term> = blocks.iter().map(|(block, ..)| *block).collect();
        let mut parts: FxHashMap<Term, (Option<Term>, Option<Term>)> = FxHashMap::default();
        let mut stated: FxHashMap<(Term, Term, Term), Vec<Term>> = FxHashMap::default();
        for &(s, p, o) in &self.statements {
            if nodes.contains(&s) && (p == source || p == property) {
                let of = parts.entry(s).or_default();
                *(if p == source { &mut of.0 } else { &mut of.1 }) = o.node();
            } else if let (true, Some((node, of))) = (p != target, inverse(o)) {
                stated.entry((s, p, of)).or_default().push(node);
            }
        }
        let mut names: FxHashMap<(Term, Term), Term> = FxHashMap::default();
        let mut next: FxHashMap<(Term, Term, Term), usize> = FxHashMap::default();
        for (block, node, of) in blocks {
            let Some((Some(s), Some(p))) = parts.get(&block).copied() else { continue };
            let Some(stated) = stated.get(&(s, p, of)).filter(|stated| !stated.contains(&node)) else { continue };
            let at = next.entry((s, p, of)).or_default();
            names.insert((block, node), stated[(*at).min(stated.len() - 1)]);
            *at += 1;
        }
        let copies: FxHashSet<Term> = names.keys().map(|(_, node)| *node).collect();
        for (s, p, o) in &mut self.statements {
            if let Some(stated) = (*p == target).then(|| names.get(&(*s, o.node()?))).flatten() {
                *o = Object::Node(*stated);
            }
        }
        // A copy that nothing names any more says nothing.
        let named: FxHashSet<Term> =
            self.statements.iter().filter_map(|(_, _, o)| o.node()).filter(|o| copies.contains(o)).collect();
        self.statements.retain(|(s, ..)| !copies.contains(s) || named.contains(s));
    }

    /// Those of `bare`, axiom nodes that annotate a statement with nothing
    /// ([`order::Names::bare_blocks`]), whose statement another axiom node annotates. The
    /// statement is that annotated axiom, and the node with no annotation says no more. An
    /// annotation of the ontology is no axiom, and the ontology is given a copy of it for such
    /// a node.
    fn blocks_beside_annotated(&mut self, mut bare: Vec<(Term, (Term, Term, Result<Term, Lit>))>) -> Vec<Term> {
        bare.retain(|(_, (s, p, o))| !self.order.is_ontology(*s) || self.order.describes_an_entity(*p, o.ok()));
        if bare.is_empty() {
            return Vec::new();
        }
        let [source, target] = OWL_AXIOM_PARTS.map(|iri| self.order.term(iri));
        let property = self.order.term(OWL_ANNOTATED_PROPERTY);
        let nodes: FxHashSet<Term> = bare.iter().map(|(node, _)| *node).collect();
        let sources: FxHashSet<Term> = bare.iter().map(|(_, (s, ..))| *s).collect();
        let mut others: FxHashMap<Term, (Option<Term>, Option<Term>, Option<Result<Term, Lit>>)> = FxHashMap::default();
        for &(node, p, o) in &self.statements {
            if p == source && !nodes.contains(&node) && o.node().is_some_and(|o| sources.contains(&o)) {
                others.entry(node).or_default().0 = o.node();
            }
        }
        for &(node, p, o) in self.statements.iter().filter(|(_, p, _)| *p == property || *p == target) {
            if let Some(parts) = others.get_mut(&node) {
                if p == property {
                    parts.1 = o.node();
                } else {
                    parts.2 = Some(o.filed());
                }
            }
        }
        let annotated: FxHashSet<(Term, Term, Result<Term, Lit>)> =
            others.into_values().filter_map(|(s, p, o)| Some((s?, p?, o?))).collect();
        bare.iter().filter(|(_, statement)| annotated.contains(statement)).map(|(node, _)| *node).collect()
    }

    /// The label each of `iris` goes by where it is a node that the reader takes only a
    /// blank one for.
    fn labels(&mut self, iris: impl Iterator<Item = Term>) -> FxHashMap<Term, Term> {
        iris.map(|iri| (iri, self.order.term(&format!("_:{}", self.order.name(iri))))).collect()
    }

    /// The document read: its statements, each once where the document first
    /// makes it, each anonymous individual labelled with the name it takes.
    pub(crate) fn finish(mut self) -> Result<Read> {
        self.strings = Default::default();
        self.annotate_classes();
        let undeclared = match crate::io::run_options().strict {
            true => declared::undeclared(&mut self),
            false => Vec::new(),
        };
        let mut names = self.order.end();
        if let Some(refused) = names.refused.take() {
            anyhow::bail!(refused);
        }
        // What is functional, and neither an object nor a data property, is no
        // functional property of either kind.
        let kindless: FxHashSet<Term> = names
            .unread
            .iter()
            .filter(|(_, p, o)| {
                self.order.name(*p) == RDF_TYPE && o.as_ref().is_ok_and(|o| self.order.name(*o) == OWL_FUNCTIONAL)
            })
            .map(|(s, _, _)| *s)
            .collect();
        let beside_annotated = self.blocks_beside_annotated(std::mem::take(&mut names.bare_blocks));
        names.idle_blocks.extend(beside_annotated);
        // A strict reading has the reader report what nothing is read from.
        let in_the_way: FxHashSet<(Term, Term, Result<Term, Lit>)> = names
            .unread
            .iter()
            .filter(|(s, p, o)| !crate::io::run_options().strict && self.order.is_in_the_way(*s, *p, *o))
            .copied()
            .chain(self.parts_left(&names.unread))
            .chain(self.blocks_left(&names.unread, &names.named_blocks))
            .collect();
        let kinds_said = undeclared.is_empty();
        let mut left = undeclared;
        for statement in std::mem::take(&mut names.unread) {
            if !left.contains(&statement) {
                left.push(statement);
            }
        }
        let unread = self.unread(left);
        // Under `--strict` a restriction on an annotation property is an error, so
        // none is taken for anything else.
        let strict = crate::io::run_options().strict;
        if strict {
            names.annotation_restrictions.clear();
            names.made_entities.clear();
            names.annotated.clear();
            names.equivalent_as_classes.clear();
            names.equivalent_as_datatypes.clear();
        } else {
            self.type_expressions(&mut names);
        }
        let before = crate::io::made_entities();
        let mut made: Vec<(u64, Kind, Term)> =
            names.made_entities.iter().map(|(node, (kind, n))| (*n, *kind, *node)).collect();
        made.sort_unstable_by_key(|(n, ..)| *n);
        let made_entities: Vec<(Kind, String)> =
            made.iter().map(|(n, kind, _)| (*kind, format!("{MADE_ENTITY}{}", before + n + 1))).collect();
        let entity_of: FxHashMap<Term, Term> = made
            .iter()
            .zip(&made_entities)
            .map(|((_, _, node), (_, entity))| (*node, self.order.term(entity)))
            .chain(names.unrestricted.iter().map(|(node, datatype)| (*node, *datatype)))
            .collect();
        // The reader holds a document's statements as a set: a statement made
        // twice is one statement.
        let mut seen = FxHashSet::with_capacity_and_hasher(self.statements.len(), Default::default());
        let mut kept = vec![false; self.statements.len()];
        let asserted: FxHashSet<(Term, Term, Result<Term, Lit>)> =
            names.assertions.iter().map(|a| (a.subject, a.property, a.value)).collect();
        for (i, statement) in self.statements.iter().enumerate() {
            if !seen.insert(*statement) {
                continue;
            }
            let (s, p, o) = statement;
            if kindless.contains(s)
                && self.order.name(*p) == RDF_TYPE
                && matches!(o, Object::Node(o) if self.order.name(*o) == OWL_FUNCTIONAL)
            {
                continue;
            }
            // Neither what has the form of an axiom or an annotation and is none, nor
            // what annotates it, states anything, and nor does what nothing is read from.
            let filed = match o {
                Object::Node(o) => Ok(*o),
                Object::Literal(l, _) => Err(*l),
            };
            if names.idle_blocks.contains(s)
                || names.idle.contains(&(*s, *p, filed))
                || names.restated.contains(&(*s, *p, filed))
                || filed.is_ok_and(|o| names.turned_round.contains(&(*s, *p, o)))
                || matches!(o, Object::Node(o) if self.order.is_a_rule_part(*p, *o)
                    || self.order.is_a_named_restriction(*s, *p, *o))
                || self.order.is_a_part_of_no_block(*s, *p)
                || asserted.contains(&(*s, *p, filed))
                || in_the_way.contains(&(*s, *p, filed))
            {
                continue;
            }
            // Nor does what makes a node a restriction, on an annotation property.
            if names.annotation_restrictions.contains(s)
                && matches!(o, Object::Node(o) if self.order.describes_restriction(*p, *o))
            {
                continue;
            }
            // Nor does what a node says it is, where no expression is read from it, unless
            // it is an ontology's.
            if entity_of.contains_key(s)
                && !self.order.is_ontology(*s)
                && matches!(o, Object::Node(o) if self.order.is_builtin_type(*p, *o)
                    && !self.order.is_a_rule(*p, *o))
            {
                continue;
            }
            kept[i] = true;
        }
        drop(seen);
        self.state_blocks(&names, &mut kept);
        self.said_beside(&mut names.of_expressions);
        let (assertions, atoms, of_expressions) = self.making(&names);
        let one_atom = Self::one_atom(&names.rules);
        // Where each literal statement a header copy repeats is, among those
        // kept. The header comes first, so there is little before it to count.
        let copied: FxHashMap<Filed, usize> = self
            .first_filed(names.header_copies.iter().filter_map(|copy| match copy {
                order::HeaderCopy::Statement(s, p, l) => Some((*s, *p, *l)),
                order::HeaderCopy::Block(_) => None,
            }))
            .into_iter()
            .filter(|(_, at)| kept[*at])
            .map(|(filed, at)| (filed, kept[..at].iter().filter(|&&keep| keep).count()))
            .collect();
        let facets = names.datatype_restrictions.iter().flat_map(|(_, facets)| facets.iter().copied());
        let facets: FxHashMap<Filed, Object> =
            self.first_filed(facets).into_iter().map(|(facet, at)| (facet, self.statements[at].2)).collect();
        let mut keep = kept.into_iter();
        self.statements.retain(|_| keep.next().unwrap_or(true));
        drop(keep);
        self.state_rules(&names.rules);
        self.state_facets(&mut names, &facets);
        self.state_annotated(&names.annotated_expressions);
        self.annotate_inverses();
        let mut entities_apart = !self.name_equivalent_apart(&names.equivalent_as_classes, Kind::Class).is_empty();
        let mut defined = self.name_equivalent_apart(&names.equivalent_as_datatypes, Kind::Datatype);
        defined.sort_unstable();
        entities_apart |= !defined.is_empty();
        entities_apart |= self.state_definitions(&names.named_definitions);
        entities_apart |= self.name_object_members(&names.object_members);
        self.name_cells_apart(&names.named_cells);
        self.copy_shared_lists(&mut names);
        self.name_made_entities(&entity_of);
        let ontologies_apart = self.name_ontologies_apart();
        self.name_expressions_apart(&mut names);
        self.name_blocks_apart(&mut names);
        let header_copies = names
            .header_copies
            .iter()
            .filter_map(|copy| match copy {
                order::HeaderCopy::Statement(s, p, l) => copied
                    .get(&(*s, *p, *l))
                    .map(|&position| horned_owl::io::rdf::reader::HeaderCopy::Statement(position)),
                order::HeaderCopy::Block(b) => Some(horned_owl::io::rdf::reader::HeaderCopy::Block(
                    b.strip_prefix("_:").unwrap_or(b).to_string(),
                )),
            })
            .collect();
        let order = ReadingOrder {
            axiom_nodes: std::mem::take(&mut names.axiom_nodes),
            annotation_nodes: std::mem::take(&mut names.annotation_nodes),
            header_copies,
        };
        let mut lent = self.lent();
        // What the reader made is known by its kind alone.
        let datatypes = made.iter().filter(|(_, kind, _)| *kind == Kind::Datatype);
        lent.extend(datatypes.map(|(_, kind, node)| (*kind, entity_of[node])));
        lent.extend(defined.into_iter().map(|name| (Kind::Datatype, name)));
        let annotated = self.order.term(OWL_ANNOTATED_PROPERTY);
        let mut properties: FxHashSet<Term> = self.statements.iter().map(|(_, p, _)| *p).collect();
        properties.extend(self.statements.iter().filter(|(_, p, _)| *p == annotated).filter_map(|(_, _, o)| match o {
            Object::Node(o) => Some(*o),
            Object::Literal(..) => None,
        }));
        properties.retain(|p| self.order.is_ordinary(*p));
        let ordinary = Ordinary(properties.iter().map(|p| self.order.name(*p).to_string()).collect());
        let (term_names, texts) = self.order.into_names();
        let statements = Triples {
            statements: self.statements,
            names: term_names,
            texts,
            spellings: self.spellings,
            individuals: names.individuals,
        };
        Ok(Read {
            statements,
            order,
            next: names.next,
            prefixes: self.prefixes,
            ontologies_apart,
            entities_apart,
            ordinary,
            lent,
            property_kinds: names.property_kinds,
            sides: names.sides,
            sub_properties: names.sub_properties,
            related: names.related,
            unread,
            kinds_said,
            made_entities,
            made: before + names.made,
            definitions: names.definitions,
            annotated_by_cardinality: names.annotated.into_iter().collect(),
            assertions,
            atoms,
            one_atom,
            of_expressions,
        })
    }

    /// State the axiom nodes for the reader, which knows the parts of one by OWL 2's words
    /// ([`order::Names::parts`]) and one that annotates an annotation by the type
    /// `owl:Annotation`, which it states once ([`order::Names::nested_blocks`]). It takes
    /// such a node to annotate one annotation, so that is all it is told
    /// ([`order::Names::annotating_again`]).
    fn state_blocks(&mut self, names: &order::Names, kept: &mut [bool]) {
        if names.parts.is_empty() && names.nested_blocks.is_empty() && names.annotating_again.is_empty() {
            return;
        }
        let source = self.order.term("http://www.w3.org/2002/07/owl#annotatedSource");
        let rdf_type = self.order.term(RDF_TYPE);
        let [axiom, annotation] =
            ["Axiom", "Annotation"].map(|name| Object::Node(self.order.term(&format!("http://www.w3.org/2002/07/owl#{name}"))));
        let typed: FxHashSet<Term> =
            self.statements.iter().filter(|(_, p, o)| *p == rdf_type && *o == annotation).map(|(s, ..)| *s).collect();
        for ((s, p, o), keep) in self.statements.iter_mut().zip(kept) {
            if let Some(part) = names.parts.get(&(*s, *p)) {
                *p = *part;
            }
            if let (true, Object::Node(of)) = (*p == source, *o) {
                *keep &= !names.annotating_again.contains(&(*s, of));
            }
            if *p == rdf_type && *o == axiom && names.nested_blocks.contains(s) {
                *o = annotation;
                *keep &= !typed.contains(s);
            }
        }
    }

    /// State each of `rules` for the reader, which takes a rule by the lists of its sides,
    /// both with an atom, and each atom by the form it has: a list of the atoms that stand
    /// for its own ([`ATOM_STAND_IN`]). An atom that has an expression is stood for by one
    /// that has it too, since the reader makes the expression.
    fn state_rules(&mut self, rules: &[order::Rule]) {
        if rules.is_empty() {
            return;
        }
        let [rdf_type, first, rest, nil] = ["type", "first", "rest", "nil"]
            .map(|name| self.order.term(&format!("{RDF}{name}")));
        let [variable, argument1, argument2] =
            ["Variable", "argument1", "argument2"].map(|name| self.order.term(&format!("{SWRL}{name}")));
        let forms = [
            ("ClassAtom", "classPredicate"),
            ("DataRangeAtom", "dataRange"),
            ("IndividualPropertyAtom", "propertyPredicate"),
        ];
        let [class, range, property] =
            forms.map(|names| [names.0, names.1].map(|name| self.order.term(&format!("{SWRL}{name}"))));
        let no_class = self.order.term(NO_CLASS);
        let none = self.order.term(&format!("{ATOM_STAND_IN}none"));
        self.statements.push((none, rdf_type, Object::Node(variable)));
        let mut nodes = 0;
        let mut node = |order: &mut Order| {
            nodes += 1;
            order.term(&format!("_:owlmake-stand-in-{nodes}"))
        };
        let mut at = 0;
        for rule in rules {
            for (side, atoms) in [("head", &rule.head), ("body", &rule.body)] {
                let side = self.order.term(&format!("{SWRL}{side}"));
                let mut stated: Vec<(Term, [Term; 2], Term)> = Vec::with_capacity(atoms.len().max(1));
                for atom in atoms {
                    let blank = |t: Term| self.order.name(t).starts_with("_:");
                    let (form, expression) = match atom {
                        order::Atom::Class { class: node, .. } if blank(*node) => (class, *node),
                        order::Atom::DataRange { range: node, .. } if blank(*node) => (range, *node),
                        order::Atom::ObjectProperty { property: node, .. } if blank(*node) => (property, *node),
                        _ => (class, no_class),
                    };
                    let place = self.order.term(&format!("{ATOM_STAND_IN}{at}"));
                    self.statements.push((place, rdf_type, Object::Node(variable)));
                    at += 1;
                    stated.push((place, form, expression));
                }
                if stated.is_empty() {
                    stated.push((none, class, no_class));
                }
                let mut before = (rule.node, side);
                for (place, form, expression) in stated {
                    let (cell, atom) = (node(&mut self.order), node(&mut self.order));
                    self.statements.extend([
                        (before.0, before.1, Object::Node(cell)),
                        (cell, first, Object::Node(atom)),
                        (atom, rdf_type, Object::Node(form[0])),
                        (atom, argument1, Object::Node(place)),
                        (atom, form[1], Object::Node(expression)),
                    ]);
                    if form == property {
                        self.statements.push((atom, argument2, Object::Node(place)));
                    }
                    before = (cell, rest);
                }
                self.statements.push((before.0, before.1, Object::Node(nil)));
            }
        }
    }

    /// State the facets of each of [`order::Names::datatype_restrictions`] for the reader,
    /// which takes a restriction by a list of facets, each its member's one statement.
    /// `stated` are the literals of the facets, as the document spells them.
    fn state_facets(&mut self, names: &mut order::Names, stated: &FxHashMap<Filed, Object>) {
        if names.datatype_restrictions.is_empty() {
            return;
        }
        let [first, rest, nil] = ["first", "rest", "nil"].map(|name| self.order.term(&format!("{RDF}{name}")));
        let with_restrictions = self.order.term("http://www.w3.org/2002/07/owl#withRestrictions");
        let mut nodes = 0;
        for (restriction, facets) in &names.datatype_restrictions {
            let mut before = (*restriction, with_restrictions);
            for (facet, literal) in facets.iter().filter_map(|f| Some((f.1, *stated.get(f)?))) {
                nodes += 1;
                let [cell, member] =
                    ["cell", "facet"].map(|what| self.order.term(&format!("_:owlmake-stand-in-{what}-{nodes}")));
                self.statements.extend([
                    (before.0, before.1, Object::Node(cell)),
                    (cell, first, Object::Node(member)),
                    (member, facet, literal),
                ]);
                if before.0 == *restriction {
                    names.definitions.push((before.0, before.1, Ok(cell)));
                }
                before = (cell, rest);
            }
            self.statements.push((before.0, before.1, Object::Node(nil)));
        }
    }

    /// Those of `stated` that are not alone in what they say of a name under a predicate, or
    /// in relating two expressions by it: no other can say what one that is alone does.
    fn said_beside(&self, stated: &mut Vec<order::OfExpressions>) {
        let about = |(s, p, o): (Term, Term, Term)| ([s, o].into_iter().find(|t| !self.order.blank(*t)), p);
        let mut times: FxHashMap<(Option<Term>, Term), usize> = FxHashMap::default();
        for axiom in &*stated {
            *times.entry(about(axiom.statement)).or_default() += 1;
        }
        stated.retain(|axiom| times[&about(axiom.statement)] > 1);
    }

    /// The axioms of [`order::Names::assertions`] and the atoms of [`order::Names::rules`],
    /// in the order [`Self::state_rules`] states them, each literal spelled as the document
    /// spells the statement that has it, and the axioms of [`order::Names::of_expressions`].
    /// An atom's expression is the reader's to make.
    fn making(&self, names: &order::Names) -> (Vec<AnnotatedComponent<RcStr>>, Vec<Atom<RcStr>>, Vec<OfExpressions>) {
        if names.assertions.is_empty() && names.rules.is_empty() && names.of_expressions.is_empty() {
            return Default::default();
        }
        use horned_owl::model::{
            AnnotationAssertion, ClassAssertion, Component, DataPropertyAssertion, Individual, Literal,
            ObjectPropertyAssertion,
        };
        let b: Build<RcStr> = Build::new_rc();
        let anon = |t: Term| names.individuals.get(&t).map(|n| b.anon(individual_label(*n)));
        let individual = |t: Term| -> Individual<RcStr> {
            anon(t).map_or_else(|| b.named_individual(self.order.name(t)).into(), Into::into)
        };
        let typed: FxHashSet<Lit> = self
            .statements
            .iter()
            .filter(|(_, _, o)| self.is_typed_string(*o))
            .filter_map(|(_, _, o)| match o {
                Object::Literal(l, _) => Some(*l),
                Object::Node(_) => None,
            })
            .collect();
        let literal = |l: Lit| -> Literal<RcStr> {
            let (text, lang, datatype) = self.order.literal_parts(l);
            let literal = text.to_string();
            if !lang.is_empty() {
                Literal::Language { literal, lang: lang.to_string() }
            } else if datatype == XSD_STRING && !typed.contains(&l) {
                Literal::Simple { literal }
            } else {
                Literal::Datatype { literal, datatype_iri: b.iri(datatype) }
            }
        };
        let value = |v: Result<Term, Lit>| -> AnnotationValue<RcStr> {
            match v {
                Ok(t) => anon(t).map_or_else(|| b.iri(self.order.name(t)).into(), Into::into),
                Err(l) => literal(l).into(),
            }
        };
        fn annotations(
            of: &[order::Annotation],
            made: &impl Fn(&order::Annotation) -> (AnnotationProperty<RcStr>, AnnotationValue<RcStr>),
        ) -> std::collections::BTreeSet<Annotation<RcStr>> {
            of.iter()
                .map(|a| {
                    let (ap, av) = made(a);
                    Annotation { ap, av, ann: annotations(&a.annotations, made) }
                })
                .collect()
        }
        let made = |a: &order::Annotation| (b.annotation_property(self.order.name(a.property)), value(a.value));
        let component = |a: &order::Assertion| -> Component<RcStr> {
            let property = self.order.name(a.property);
            match (a.kind, a.value) {
                (Kind::ObjectProperty, Ok(to)) => ObjectPropertyAssertion {
                    ope: b.object_property(property).into(),
                    from: individual(a.subject),
                    to: individual(to),
                }
                .into(),
                (Kind::DataProperty, Err(l)) => DataPropertyAssertion {
                    dp: b.data_property(property),
                    from: individual(a.subject),
                    to: literal(l),
                }
                .into(),
                (Kind::Class, Ok(class)) => {
                    ClassAssertion { ce: b.class(self.order.name(class)).into(), i: individual(a.subject) }.into()
                }
                _ => AnnotationAssertion {
                    subject: anon(a.subject).map_or_else(|| b.iri(self.order.name(a.subject)).into(), Into::into),
                    ann: Annotation {
                        ap: b.annotation_property(property),
                        av: value(a.value),
                        ann: Default::default(),
                    },
                }
                .into(),
            }
        };
        let assertions = names
            .assertions
            .iter()
            .map(|a| AnnotatedComponent { component: component(a), ann: annotations(&a.annotations, &made) })
            .collect();
        let argument = |a: &order::Argument| -> IArgument<RcStr> {
            match a {
                order::Argument::Variable(t) => Variable(b.iri(self.order.name(*t))).into(),
                order::Argument::Individual(t) => individual(*t).into(),
            }
        };
        let data_argument = |a: &order::DataArgument| -> DArgument<RcStr> {
            match a {
                Ok(t) => DArgument::Variable(Variable(b.iri(self.order.name(*t)))),
                Err(l) => DArgument::Literal(literal(*l)),
            }
        };
        let atom = |a: &order::Atom| -> Atom<RcStr> {
            use order::Atom::*;
            match a {
                BuiltIn { builtin, arguments } => Atom::BuiltInAtom {
                    pred: b.iri(self.order.name(*builtin)),
                    args: arguments.iter().map(data_argument).collect(),
                },
                Class { class, argument: a } => {
                    Atom::ClassAtom { pred: b.class(self.order.name(*class)).into(), arg: argument(a) }
                }
                DataRange { range, argument: a } => {
                    Atom::DataRangeAtom { pred: b.datatype(self.order.name(*range)).into(), arg: data_argument(a) }
                }
                DataProperty { property, arguments: (from, to) } => Atom::DataPropertyAtom {
                    pred: b.data_property(self.order.name(*property)),
                    args: (argument(from), data_argument(to)),
                },
                ObjectProperty { property, arguments: (from, to) } => Atom::ObjectPropertyAtom {
                    pred: b.object_property(self.order.name(*property)).into(),
                    args: (argument(from), argument(to)),
                },
                Same(one, other) => Atom::SameIndividualAtom(argument(one), argument(other)),
                Different(one, other) => Atom::DifferentIndividualsAtom(argument(one), argument(other)),
            }
        };
        let atoms = names.rules.iter().flat_map(|rule| rule.head.iter().chain(&rule.body)).map(atom).collect();
        let of_expressions = names
            .of_expressions
            .iter()
            .map(|axiom| (axiom.statement, annotations(&axiom.annotations, &made)))
            .collect();
        (assertions, atoms, of_expressions)
    }

    /// [`Read::one_atom`], of the atoms of `rules` in the order [`Self::state_rules`] has
    /// them.
    fn one_atom(rules: &[order::Rule]) -> FxHashMap<usize, u64> {
        let mut places: FxHashMap<(Term, usize), Vec<usize>> = FxHashMap::default();
        let mut at = 0;
        for rule in rules {
            for (list, atoms) in rule.lists.iter().zip([&rule.head, &rule.body]) {
                if let Some(list) = list {
                    (0..atoms.len()).for_each(|i| places.entry((*list, i)).or_default().push(at + i));
                }
                at += atoms.len();
            }
        }
        // An atom is called by the first of its places.
        let shared = places.into_values().filter(|places| places.len() > 1);
        shared.flat_map(|places| places.clone().into_iter().map(move |at| (at, places[0] as u64))).collect()
    }

    /// Where the document says of an ontology's IRI, or of its node, what is no
    /// annotation of the ontology, as that it is an individual of a class, a class
    /// below another or an individual with a value of an object property, have what it
    /// says of the ontology name a stand-in: the header's statements, and the axiom
    /// nodes that annotate one of them. So does the header of an ontology with no IRI
    /// that an axiom node annotates, since the reader reads such a node of an IRI. Whether
    /// any does.
    fn name_ontologies_apart(&mut self) -> bool {
        let [source, target] = OWL_AXIOM_PARTS.map(|part| self.order.term(part));
        let property = self.order.term(OWL_ANNOTATED_PROPERTY);
        let mut described: FxHashSet<Term> = FxHashSet::default();
        // The node an object is, where it is no literal.
        let node = |o: Object| match o {
            Object::Node(o) => Some(o),
            Object::Literal(..) => None,
        };
        // The axiom nodes about an ontology, with the property and the target each names.
        let mut nodes: FxHashMap<Term, (Term, Option<Term>, Option<Object>)> = FxHashMap::default();
        for &(s, p, o) in &self.statements {
            if self.order.is_ontology(s) && self.order.describes_an_entity(p, node(o)) {
                described.insert(s);
            }
            if let Some(o) = node(o).filter(|o| p == source && self.order.is_ontology(*o)) {
                nodes.insert(s, (o, None, None));
            }
        }
        if !nodes.is_empty() {
            for &(s, p, o) in &self.statements {
                let Some((_, of, to)) = nodes.get_mut(&s) else { continue };
                if p == property {
                    *of = node(o);
                } else if p == target {
                    *to = Some(o);
                }
            }
        }
        nodes.retain(|_, (ontology, of, to)| {
            let of_an_entity = of.zip(*to).is_some_and(|(p, o)| self.order.describes_an_entity(p, node(o)));
            if of_an_entity {
                described.insert(*ontology);
            }
            !of_an_entity
        });
        let annotated = nodes.values().map(|(ontology, ..)| *ontology);
        described.extend(annotated.filter(|ontology| self.order.blank(*ontology)));
        let stand_ins: FxHashMap<Term, Term> = described
            .into_iter()
            .map(|t| (t, self.order.term(&format!("{ONTOLOGY_STAND_IN}{}", self.order.name(t)))))
            .collect();
        if stand_ins.is_empty() {
            return false;
        }
        for (s, p, o) in &mut self.statements {
            let object = node(*o);
            let of_an_ontology = self.order.is_ontology(*s) && !self.order.describes_an_entity(*p, object);
            if of_an_ontology || nodes.contains_key(s) && [source, target].contains(p) {
                // A blank node that is a value is an individual there.
                let named = object.filter(|o| *p == source || !self.order.blank(*o));
                if let Some(stand_in) = named.and_then(|o| stand_ins.get(&o)) {
                    *o = Object::Node(*stand_in);
                }
            }
            if of_an_ontology {
                if let Some(stand_in) = stand_ins.get(s) {
                    *s = *stand_in;
                }
            }
        }
        true
    }

    /// Where a blank node is both an anonymous individual and an expression, a cell of a
    /// list, or what a built-in type says, as a restriction with a label is, have it go by
    /// a label of its own as the second. A statement is about the one or the other by its
    /// predicate, and an axiom node's part by what the node annotates.
    fn name_expressions_apart(&mut self, names: &mut order::Names) {
        // One that a document only types owl:NamedIndividual is an individual nothing is
        // said of, and takes no name.
        let mut individuals: FxHashSet<Term> = names.individuals.keys().copied().collect();
        individuals.extend(
            self.statements
                .iter()
                .filter(|(s, p, o)| {
                    matches!(o, Object::Node(o) if self.order.is_named_individual(*p, *o))
                        && self.order.name(*s).starts_with("_:")
                })
                .map(|(s, _, _)| *s),
        );
        if individuals.is_empty() {
            return;
        }
        let of_an_expression = |order: &order::Order, (_, p, o): Statement| match o {
            Object::Node(o) => order.describes_an_expression(p, Some(o)),
            Object::Literal(..) => order.describes_an_expression(p, None),
        };
        let nodes: FxHashSet<Term> = self
            .statements
            .iter()
            .filter(|(s, p, o)| {
                individuals.contains(s)
                    && !self.order.is_ontology(*s)
                    && of_an_expression(&self.order, (*s, *p, *o))
            })
            .map(|(s, _, _)| *s)
            .collect();
        if nodes.is_empty() {
            return;
        }
        let expressions: FxHashMap<Term, Term> = nodes
            .into_iter()
            .map(|node| (node, self.order.term(&format!("{}{STOOD_IN}", self.order.name(node)))))
            .collect();
        let [source, target] = OWL_AXIOM_PARTS.map(|part| self.order.term(part));
        let property = self.order.term(OWL_ANNOTATED_PROPERTY);
        // What each axiom node about one of them annotates: its property and its target.
        let mut annotated: FxHashMap<Term, (Option<Term>, Option<Term>)> = self
            .statements
            .iter()
            .filter(|(_, p, o)| {
                [source, target].contains(p) && matches!(o, Object::Node(o) if expressions.contains_key(o))
            })
            .map(|(s, _, _)| (*s, (None, None)))
            .collect();
        if !annotated.is_empty() {
            for (s, p, o) in &self.statements {
                let Object::Node(o) = o else { continue };
                let Some((of, to)) = annotated.get_mut(s) else { continue };
                if *p == property {
                    *of = Some(*o);
                } else if *p == target {
                    *to = Some(*o);
                }
            }
        }
        for (s, p, o) in &mut self.statements {
            let as_expression = of_an_expression(&self.order, (*s, *p, *o));
            if let Object::Node(node) = o {
                if let Some(expression) = expressions.get(node) {
                    let individual = match annotated.get(s) {
                        Some((of, to)) if *p == source => {
                            of.is_some_and(|of| !self.order.describes_an_expression(of, *to))
                        }
                        Some((of, _)) if *p == target => of.is_some_and(|of| self.order.has_an_individual(of)),
                        _ => self.order.has_an_individual(*p),
                    };
                    if !individual {
                        *node = *expression;
                    }
                }
            }
            if let Some(expression) = expressions.get(s).filter(|_| as_expression) {
                *s = *expression;
            }
        }
        for (node, p, o) in &mut names.definitions {
            *node = expressions.get(node).copied().unwrap_or(*node);
            if let Ok(o) = o {
                if !self.order.has_an_individual(*p) {
                    *o = expressions.get(o).copied().unwrap_or(*o);
                }
            }
        }
        names.annotated = std::mem::take(&mut names.annotated)
            .into_iter()
            .map(|node| expressions.get(&node).copied().unwrap_or(node))
            .collect();
    }

    /// Have an axiom node that has an IRI, or that is an individual too, go by a label of
    /// its own as the axiom node: in what says which axiom it states, and in the
    /// annotations of the axiom. The reader takes a blank node for one and no other. What
    /// else the document says is about what the node is beside: of an IRI, anything, and of
    /// a blank node the classes it is an individual of and the values it has.
    fn name_blocks_apart(&mut self, names: &mut order::Names) {
        let types = |order: &Order, p: Term, o: Object| o.node().is_some_and(|o| order.types_an_individual(p, o));
        let mut labels = self.labels(names.named_blocks.iter().copied());
        let individuals: FxHashSet<Term> = self
            .statements
            .iter()
            .filter(|(s, p, o)| types(&self.order, *p, *o) && self.order.is_a_block(*s) && self.order.blank(*s))
            .map(|(s, ..)| *s)
            .chain(names.block_assertions.iter().map(|(s, ..)| *s))
            .collect();
        for node in individuals {
            labels.insert(node, self.order.term(&format!("{}{STOOD_IN}", self.order.name(node))));
        }
        if labels.is_empty() {
            return;
        }
        let of_the_block = |order: &Order, (s, p, o): Statement| match order.blank(s) {
            true => !types(order, p, o) && !names.block_assertions.contains(&(s, p, o.filed())),
            false => order.states_an_axiom(p, o.node()) || names.block_annotations.contains(&(s, p, o.filed())),
        };
        let [source, target] = OWL_AXIOM_PARTS.map(|part| self.order.term(part));
        let property = self.order.term(OWL_ANNOTATED_PROPERTY);
        // What each axiom node that annotates a statement about one annotates: its property
        // and its target.
        let mut annotated: FxHashMap<Term, (Option<Term>, Option<Object>)> = self
            .statements
            .iter()
            .filter(|(_, p, o)| *p == source && o.node().is_some_and(|o| labels.contains_key(&o)))
            .map(|(s, ..)| (*s, (None, None)))
            .collect();
        if !annotated.is_empty() {
            for (s, p, o) in &self.statements {
                let Some((of, to)) = annotated.get_mut(s) else { continue };
                if *p == property {
                    *of = o.node();
                } else if *p == target {
                    *to = Some(*o);
                }
            }
        }
        for statement in &mut self.statements {
            let (s, p, o) = *statement;
            if let Some(label) = labels.get(&s).filter(|_| of_the_block(&self.order, (s, p, o))) {
                statement.0 = *label;
            }
            if p != source {
                continue;
            }
            if let (Object::Node(of), Some((Some(p), Some(o)))) = (o, annotated.get(&s)) {
                if let Some(label) = labels.get(&of).filter(|_| of_the_block(&self.order, (of, *p, *o))) {
                    statement.2 = Object::Node(*label);
                }
            }
        }
        for node in names.axiom_nodes.iter_mut().chain(&mut names.annotation_nodes) {
            *node = labels.get(node).copied().unwrap_or(*node);
        }
    }

    /// Name the entity of each node of `entity_of` where a statement wants a class or a
    /// datatype of the node. Where one is about individuals or properties the node stays
    /// the individual or the property it is there. So does the source or the target of an
    /// axiom node that annotates a statement about individuals.
    fn name_made_entities(&mut self, entity_of: &FxHashMap<Term, Term>) {
        if entity_of.is_empty() {
            return;
        }
        let about_individuals: FxHashSet<Term> = self
            .statements
            .iter()
            .filter(|(_, p, o)| {
                self.order.name(*p) == OWL_ANNOTATED_PROPERTY
                    && matches!(o, Object::Node(o) if self.order.is_about_individuals(*o))
            })
            .map(|(s, _, _)| *s)
            .collect();
        for (s, p, o) in &mut self.statements {
            let part = OWL_AXIOM_PARTS.contains(&self.order.name(*p));
            if self.order.is_about_individuals(*p)
                || self.order.relates_properties(*p)
                || part && about_individuals.contains(s)
            {
                continue;
            }
            // A type a node still has here is a class it is an individual of.
            if let Some(entity) = entity_of.get(s).filter(|_| self.order.name(*p) != RDF_TYPE) {
                *s = *entity;
            }
            if let Object::Node(o) = o {
                if let Some(entity) = entity_of.get(o) {
                    *o = *entity;
                }
            }
        }
    }

    /// What [`Read::lent`] holds: the kinds a statement of the document is read
    /// by and the document does not state.
    ///
    /// A datatype is one, and a class beside it decides what is read of an IRI that
    /// is both. Any other class is taken for one where it stands, and has to be
    /// stated only where the document defines it by a connective of its own. The
    /// kinds of a property are [`Read::property_kinds`].
    fn lent(&self) -> Vec<(Kind, Term)> {
        let mut stated: FxHashMap<Term, KindSet> = FxHashMap::default();
        let mut defined: FxHashSet<Term> = FxHashSet::default();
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
            use Kind::{Class, Datatype};
            let own = stated.get(&t).copied().unwrap_or_default();
            let mut read_as = |kind: Kind| out.push((kind, t));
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

    /// The number of the spelling with this datatype and this language.
    fn spelling(&mut self, datatype: Option<Term>, lang: order::Lang) -> u32 {
        *self.spelling_ids.entry((datatype, lang)).or_insert_with(|| {
            self.spellings.push(Spelling { datatype, lang: self.order.tag(lang).map(str::to_string) });
            self.spellings.len() as u32 - 1
        })
    }
}

/// The type a declaration of each kind of entity states.
pub(crate) const DECLARED: [(&str, Kind); 6] = [
    ("http://www.w3.org/2002/07/owl#Class", Kind::Class),
    ("http://www.w3.org/2002/07/owl#ObjectProperty", Kind::ObjectProperty),
    ("http://www.w3.org/2002/07/owl#DatatypeProperty", Kind::DataProperty),
    ("http://www.w3.org/2002/07/owl#AnnotationProperty", Kind::AnnotationProperty),
    ("http://www.w3.org/2000/01/rdf-schema#Datatype", Kind::Datatype),
    (OWL_NAMED_INDIVIDUAL, Kind::NamedIndividual),
];

/// The predicates whose subject is read by whether it is a class.
const CLASSES: [&str; 5] = [
    "http://www.w3.org/2002/07/owl#equivalentClass",
    CONNECTIVES[0],
    CONNECTIVES[1],
    CONNECTIVES[2],
    CONNECTIVES[3],
];

/// The predicates whose object is read by whether it is a datatype.
const RANGES: [&str; 5] = [
    "http://www.w3.org/2000/01/rdf-schema#range",
    "http://www.w3.org/2002/07/owl#equivalentClass",
    "http://www.w3.org/2002/07/owl#someValuesFrom",
    "http://www.w3.org/2002/07/owl#allValuesFrom",
    "http://www.w3.org/2002/07/owl#onDataRange",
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
        let (s, p, o) = (self.order.term(s), self.order.term(p), self.order.term(o));
        self.state_resource(s, p, o);
        Ok(())
    }
    fn literal(&mut self, s: &str, p: &str, v: &str, lang: Option<&str>, dt: Option<&str>) -> Result<()> {
        let (s, p) = (self.order.term(s), self.order.term(p));
        let datatype = dt.map(|d| self.order.term(d));
        self.state_literal(s, p, v, lang, datatype);
        Ok(())
    }
    fn prefix(&mut self, name: &str, namespace: &str) {
        self.prefixes.push((name.to_string(), namespace.to_string()));
    }
}

impl Statements {
    /// Take the statement `s p o` of the document, whose object is a node.
    fn state_resource(&mut self, s: Term, p: Term, o: Term) {
        if self.trace {
            eprintln!("T {} {} {}", self.order.name(s), self.order.name(p), self.order.name(o));
        }
        let words = self.words;
        let of = self.order.subject(s);
        // A deprecated class or property is annotated `owl:deprecated true`, and
        // its type says no more of it. An `rdfs:Class` is a class.
        let statement = if p == words.rdf_type
            && words.deprecated_types.contains(&o)
            && !self.order.name(s).starts_with("_:")
        {
            let spelling = self.spelling(Some(words.boolean), 0);
            let literal = self.order.lit("true", 0, Some(words.boolean));
            (of, words.deprecated, Object::Literal(literal, spelling))
        } else if p == words.rdf_type && o == words.rdfs_class && !crate::io::run_options().strict {
            (of, p, Object::Node(words.class))
        } else {
            (of, self.order.synonym(p), Object::Node(self.order.synonym(o)))
        };
        if p == words.annotated_target && o == words.rdfs_class && !crate::io::run_options().strict {
            self.annotated_classes.push(self.statements.len());
        }
        self.statements.push(statement);
        self.order.resource(of, p, o);
        if self.order.is_a_rule(statement.1, o) {
            if let Some((rule, ..)) = self.statements.last_mut() {
                *rule = self.order.rule_node(of);
            }
        }
        // An imported document is numbered where its importer names it.
        if p == words.imports && names_import(OWL_IMPORTS, self.order.name(o)) {
            let import = self.order.name(o).to_string();
            let next = self.order.next();
            let named = crate::io::imports::named(&import, next);
            let after = next + named.taken;
            if self.trace && after != next {
                eprintln!("IMPORT {import} takes {next}..{after}");
            }
            self.order.go_on_from(after);
            self.order.learn(named.kinds);
        }
    }

    /// Take the statement of the document that the value of `p` for `s` is a literal.
    fn state_literal(&mut self, s: Term, p: Term, v: &str, lang: Option<&str>, datatype: Option<Term>) {
        if self.trace {
            let datatype = datatype.map(|d| self.order.name(d));
            eprintln!("{}", literal_line(self.order.name(s), self.order.name(p), v, lang, datatype));
        }
        let of = self.order.rule_node(s);
        let property = self.order.synonym(p);
        let lang = lang.map_or(0, |tag| self.order.lang(tag));
        let string = datatype == Some(self.words.string) || (datatype.is_none() && lang == 0);
        let filed = self.order.literal(of, p, v, lang, datatype);
        let literal = filed.2;
        if !string || self.strings.insert((of, property, literal)) {
            if filed != (of, property, literal) {
                self.refiled.insert(self.statements.len(), filed);
            }
            let spelling = self.spelling(datatype, lang);
            self.statements.push((of, property, Object::Literal(literal, spelling)));
        }
    }

    /// Take the statements of an RDF/XML document as its parse hands them over.
    fn take(&mut self, handed: &mut dyn Iterator<Item = Handed<'_>>) {
        let mut unnamed: Vec<u64> = Vec::new();
        let mut terms: Vec<Term> = Vec::new();
        for item in handed {
            match item {
                Handed::Prefix(name, namespace) => self.prefixes.push((name, namespace)),
                Handed::Unnamed => unnamed.push(self.order.next_id()),
                Handed::Named(name) => terms.push(self.order.term(&name)),
                Handed::Stated(n) => {
                    let label = format!("_:{}", individual_label(unnamed[n as usize]));
                    terms.push(self.order.term(&label));
                }
                Handed::Resource(statement) => {
                    let [s, p, o] = statement.map(|n| terms[n as usize]);
                    self.state_resource(s, p, o);
                }
                Handed::Literal([s, p], value, lang, datatype) => {
                    let datatype = datatype.map(|n| terms[n as usize]);
                    self.state_literal(terms[s as usize], terms[p as usize], &value, lang.as_deref(), datatype);
                }
            }
        }
    }
}

/// What the parse of an RDF/XML document hands over, in the order of the document. A node
/// goes by how many are named before it, each at the first statement it is in.
enum Handed<'d> {
    Prefix(String, String),
    /// A blank node the document has no name for takes its number.
    Unnamed,
    /// The next node: the one of this name, or the blank node that this many took a number
    /// before.
    Named(Arc<str>),
    Stated(u32),
    Resource([u32; 3]),
    /// A subject and a predicate, the text of the literal, its language and its datatype.
    Literal([u32; 2], Cow<'d, str>, Option<Arc<str>>, Option<u32>),
}

/// The end of an RDF/XML document's parse that hands over what it reads.
struct Hands<'t, 'd> {
    to: &'t mut dyn FnMut(Handed<'d>) -> bool,
    ids: FxHashMap<Arc<str>, u32>,
    nodes: Vec<HandedNode>,
    /// How many blank nodes without a name there are, and how many nodes a statement names.
    unnamed: u32,
    stated: u32,
}

/// A node of a parse: what it is until a statement names it, and then its number.
enum HandedNode {
    Named(Arc<str>),
    Unnamed(u32),
    Stated(u32),
}

impl<'d> Hands<'_, 'd> {
    /// Hand on `item`. The parse ends where nothing takes it.
    fn hand(&mut self, item: Handed<'d>) -> Result<()> {
        anyhow::ensure!((self.to)(item), "nothing reads the statements of the document");
        Ok(())
    }

    /// The number of a node that a statement names.
    fn stated(&mut self, node: u32) -> Result<u32> {
        let node = &mut self.nodes[node as usize];
        let first = match node {
            HandedNode::Stated(n) => return Ok(*n),
            HandedNode::Named(name) => Handed::Named(name.clone()),
            HandedNode::Unnamed(n) => Handed::Stated(*n),
        };
        let n = self.stated;
        *node = HandedNode::Stated(n);
        self.stated += 1;
        self.hand(first)?;
        Ok(n)
    }
}

impl<'d> parse::NodeSink<'d> for Hands<'_, 'd> {
    type Node = u32;

    fn named(&mut self, name: &str) -> u32 {
        if let Some(&node) = self.ids.get(name) {
            return node;
        }
        let (name, node): (Arc<str>, u32) = (name.into(), self.nodes.len() as u32);
        self.nodes.push(HandedNode::Named(name.clone()));
        self.ids.insert(name, node);
        node
    }

    fn unnamed(&mut self) -> u32 {
        self.nodes.push(HandedNode::Unnamed(self.unnamed));
        self.unnamed += 1;
        // Where nothing takes it, nothing takes the statement the node is in.
        (self.to)(Handed::Unnamed);
        self.nodes.len() as u32 - 1
    }

    fn resource(&mut self, s: &u32, p: &u32, o: &u32) -> Result<()> {
        let statement = [self.stated(*s)?, self.stated(*p)?, self.stated(*o)?];
        self.hand(Handed::Resource(statement))
    }

    fn literal(
        &mut self,
        s: &u32,
        p: &u32,
        value: Cow<'d, str>,
        lang: Option<&Arc<str>>,
        datatype: Option<&u32>,
    ) -> Result<()> {
        let of = [self.stated(*s)?, self.stated(*p)?];
        let datatype = datatype.map(|d| self.stated(*d)).transpose()?;
        self.hand(Handed::Literal(of, value, lang.cloned(), datatype))
    }

    fn prefix(&mut self, name: &str, namespace: &str) {
        (self.to)(Handed::Prefix(name.to_string(), namespace.to_string()));
    }
}

/// Whether a statement of the property `p` with the node `o` names an import: a
/// blank node names none.
fn names_import(p: &str, o: &str) -> bool {
    p == OWL_IMPORTS && !o.starts_with("_:")
}

/// The IRIs the statements of an RDF document name as imports, in document order,
/// and nothing else of what it states.
#[derive(Default)]
pub(crate) struct ImportStatements {
    pub(crate) iris: Vec<String>,
    /// How many nodes the document has that it does not name.
    nodes: u64,
}

impl parse::Sink for ImportStatements {
    fn next_id(&mut self) -> u64 {
        self.nodes += 1;
        self.nodes
    }
    fn resource(&mut self, _: &str, p: &str, o: &str) -> Result<()> {
        if names_import(p, o) {
            self.iris.push(o.to_string());
        }
        Ok(())
    }
    fn literal(&mut self, _: &str, _: &str, _: &str, _: Option<&str>, _: Option<&str>) -> Result<()> {
        Ok(())
    }
}

/// The imports an RDF/XML document names, its relative IRIs resolved against `base`
/// as [`read`] resolves them.
pub(crate) fn imports(bytes: &[u8], base: Option<String>) -> Result<Vec<String>> {
    let mut named = ImportStatements::default();
    parse::parse(bytes, &mut named, base)?;
    Ok(named.iris)
}

/// Read an RDF/XML document, numbering its blank nodes and anonymous
/// individuals from `first_id`, its relative IRIs resolved against `base`, the
/// document's own IRI, where it states no `xml:base`. With `trace`, print what
/// [`Statements::new`] describes.
pub(crate) fn read(bytes: &[u8], first_id: u64, trace: bool, base: Option<String>) -> Result<Read> {
    let mut statements = Statements::new(first_id, trace);
    statements.order.rules_go_by_node = true;
    let text = parse::text(bytes)?;
    let ((), parsed) = crate::read_ahead(
        |to| {
            let hands = Hands { to, ids: Default::default(), nodes: Vec::new(), unnamed: 0, stated: 0 };
            parse::Parser::new(hands, base).parse(&text)
        },
        |handed| statements.take(handed),
    );
    parsed?;
    drop(text);
    statements.finish()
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

    /// A document of `things` classes, each under a class of no name, that closes with `end`.
    fn long(things: usize, end: &str) -> String {
        let mut doc = String::from(
            r#"<rdf:RDF xmlns:owl="http://www.w3.org/2002/07/owl#"
     xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"
     xmlns:rdfs="http://www.w3.org/2000/01/rdf-schema#">
"#,
        );
        for i in 0..things {
            doc.push_str(&format!(
                "<owl:Class rdf:about=\"http://example.org/c{i}\"><rdfs:subClassOf><owl:Class>\
                 <owl:complementOf rdf:resource=\"http://example.org/c0\"/></owl:Class></rdfs:subClassOf></owl:Class>\n"
            ));
        }
        doc + end
    }

    /// Of a document of many more statements than the parse is ahead by, all are there, in
    /// the order the document states them, with its blank nodes numbered in that order.
    #[test]
    fn a_long_document_is_read_in_its_order() {
        let read = read(long(30_000, "</rdf:RDF>").as_bytes(), 0, false, None).unwrap();
        let stated: Vec<String> =
            read.statements.into_iter().filter(|t| !t.subject.is_blank_node()).map(|t| format!("{} {}", t.subject, t.object)).collect();
        let class = "<http://www.w3.org/2002/07/owl#Class>";
        let expected = (0..30_000).flat_map(|i| {
            let subject = format!("<http://example.org/c{i}>");
            [format!("{subject} {class}"), format!("{subject} _:genid{i}")]
        });
        assert_eq!(stated.len(), 60_000);
        for (stated, expected) in stated.into_iter().zip(expected) {
            assert_eq!(stated, expected);
        }
    }

    #[test]
    fn a_long_document_that_breaks_off_is_refused_as_a_short_one_is() {
        let refused = |things| read(long(things, "<owl:Class></rdf:RDF>").as_bytes(), 0, false, None).err().unwrap().to_string();
        let place = |message: String| message.chars().filter(|c| !c.is_ascii_digit()).collect::<String>();
        assert_eq!(place(refused(30_000)), place(refused(1)));
    }
}

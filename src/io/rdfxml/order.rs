//! The order the reader translates a document in, and the names the
//! anonymous individuals in it take.
//!
//! The reader takes the parse's statements one at a time. It translates some at
//! once: declarations, list cells, a node typed with a named class,
//! `owl:sameAs` and `owl:differentFrom`. It files the rest under their subject
//! in hash tables keyed on IRIs, and when the document is complete it
//! translates what it filed:
//! 1. the SWRL rules, in the hash order of their nodes;
//! 2. every `rdfs:range` statement;
//! 3. every statement whose predicate is outside the built-in vocabularies —
//!    property assertions and annotations;
//! 4. the reifications and the other axiom nodes (`owl:Axiom`,
//!    `owl:AllDifferent`, `owl:AllDisjointClasses`, `owl:AllDisjointProperties`,
//!    `owl:NegativePropertyAssertion`);
//! 5. every statement still filed, resources then literals;
//! 6. `owl:inverseOf`.
//!
//! Each pass walks the tables in their own iteration order: the subjects in
//! hash order, then each subject's predicates, then the objects of each. Hash
//! order is that of a `java.util.HashMap` holding the keys: by bucket over the
//! table its largest size grew it to, and in insertion order within a bucket
//! ([`JMap`]). An IRI hashes as the string hashes of its namespace and local
//! name added together; a blank node hashes as its whole label.
//!
//! An anonymous individual is named the first time anything translates it, and
//! takes the next value of the count the parse's own blank nodes draw from. So
//! its name records when it was first translated: during the parse, at the
//! statement that typed it with a named class, or in the pass and table
//! position that first reached it.
//!
//! A translated statement is consumed; a pass meets only what earlier passes
//! left. What a pass meets also depends on what the reader had learned by then
//! of each IRI — which are classes, which object, data or annotation
//! properties — so that is kept as the reader keeps it, including what it
//! infers from where an IRI is used.
//!
//! A document it imports is read where this one names it
//! ([`crate::io::imports`]): the import's nodes take their numbers there, so the
//! nodes after that statement are numbered after them, and what the import's
//! ontologies take an IRI for is learned with the rest ([`Order::learn`]).

use std::collections::hash_map::Entry;
use std::rc::Rc;
use std::sync::Arc;

use rustc_hash::{FxHashMap as HashMap, FxHashSet as HashSet};

use anyhow::Result;

use crate::io::entities::Kind;
use crate::io::imports::{KindSet, Kinds};

use super::parse::{self, Sink};
use crate::owlapi_hash::{iri_split, java_hashset_capacity, java_string_hash, literal_parts_hash};

pub(crate) type Term = u32;
pub(crate) type Lit = u32;

pub(super) const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const RDFS: &str = "http://www.w3.org/2000/01/rdf-schema#";
const OWL: &str = "http://www.w3.org/2002/07/owl#";
const XSD: &str = "http://www.w3.org/2001/XMLSchema#";
pub(super) const SWRL: &str = "http://www.w3.org/2003/11/swrl#";
const SWRLB: &str = "http://www.w3.org/2003/11/swrlb#";

macro_rules! vocabulary {
    ($($field:ident = $ns:ident $local:literal,)*) => {
        /// The vocabulary the reader dispatches on.
        struct Vocab { $($field: Term,)* }
        impl Vocab {
            fn new(terms: &mut Terms) -> Vocab {
                Vocab { $($field: terms.id(&format!("{}{}", $ns, $local)),)* }
            }
        }
    };
}

vocabulary! {
    rdf_type = RDF "type", rdf_first = RDF "first", rdf_rest = RDF "rest", rdf_nil = RDF "nil",
    rdf_list = RDF "List", rdf_property = RDF "Property", rdf_subject = RDF "subject",
    rdf_predicate = RDF "predicate", rdf_object = RDF "object",
    rdfs_subclassof = RDFS "subClassOf", rdfs_subpropertyof = RDFS "subPropertyOf", rdfs_domain = RDFS "domain",
    rdfs_range = RDFS "range", rdfs_class = RDFS "Class", rdfs_datatype = RDFS "Datatype",
    rdfs_label = RDFS "label", rdfs_comment = RDFS "comment", rdfs_seealso = RDFS "seeAlso",
    rdfs_isdefinedby = RDFS "isDefinedBy",
    owl_class = OWL "Class", owl_thing = OWL "Thing", owl_nothing = OWL "Nothing", owl_restriction = OWL "Restriction",
    owl_ontology = OWL "Ontology", owl_axiom = OWL "Axiom", owl_annotation = OWL "Annotation",
    owl_alldifferent = OWL "AllDifferent", owl_alldisjointclasses = OWL "AllDisjointClasses",
    owl_alldisjointproperties = OWL "AllDisjointProperties",
    owl_negativepropertyassertion = OWL "NegativePropertyAssertion", owl_namedindividual = OWL "NamedIndividual",
    owl_objectproperty = OWL "ObjectProperty", owl_datatypeproperty = OWL "DatatypeProperty",
    owl_annotationproperty = OWL "AnnotationProperty", owl_ontologyproperty = OWL "OntologyProperty",
    owl_functionalproperty = OWL "FunctionalProperty", owl_inversefunctionalproperty = OWL "InverseFunctionalProperty",
    owl_transitiveproperty = OWL "TransitiveProperty", owl_symmetricproperty = OWL "SymmetricProperty",
    owl_asymmetricproperty = OWL "AsymmetricProperty", owl_reflexiveproperty = OWL "ReflexiveProperty",
    owl_irreflexiveproperty = OWL "IrreflexiveProperty", owl_deprecatedclass = OWL "DeprecatedClass",
    owl_deprecatedproperty = OWL "DeprecatedProperty", owl_selfrestriction = OWL "SelfRestriction",
    owl_sameas = OWL "sameAs", owl_differentfrom = OWL "differentFrom", owl_disjointunionof = OWL "disjointUnionOf",
    owl_disjointwith = OWL "disjointWith", owl_equivalentclass = OWL "equivalentClass",
    owl_equivalentproperty = OWL "equivalentProperty", owl_imports = OWL "imports",
    owl_intersectionof = OWL "intersectionOf", owl_unionof = OWL "unionOf", owl_complementof = OWL "complementOf",
    owl_oneof = OWL "oneOf", owl_somevaluesfrom = OWL "someValuesFrom", owl_allvaluesfrom = OWL "allValuesFrom",
    owl_hasvalue = OWL "hasValue", owl_hasself = OWL "hasSelf", owl_onproperty = OWL "onProperty",
    owl_onclass = OWL "onClass", owl_ondatarange = OWL "onDataRange",
    owl_datatypecomplementof = OWL "datatypeComplementOf", owl_declaredas = OWL "declaredAs",
    owl_haskey = OWL "hasKey", owl_versioniri = OWL "versionIRI", owl_propertychainaxiom = OWL "propertyChainAxiom",
    owl_propertychain = OWL "propertyChain",
    owl_annotatedsource = OWL "annotatedSource", owl_annotatedproperty = OWL "annotatedProperty",
    owl_annotatedtarget = OWL "annotatedTarget", owl_propertydisjointwith = OWL "propertyDisjointWith",
    owl_inverseof = OWL "inverseOf", owl_members = OWL "members", owl_distinctmembers = OWL "distinctMembers",
    owl_sourceindividual = OWL "sourceIndividual", owl_assertionproperty = OWL "assertionProperty",
    owl_targetindividual = OWL "targetIndividual", owl_targetvalue = OWL "targetValue",
    owl_ondatatype = OWL "onDatatype", owl_withrestrictions = OWL "withRestrictions",
    owl_mincardinality = OWL "minCardinality", owl_maxcardinality = OWL "maxCardinality",
    owl_cardinality = OWL "cardinality", owl_minqualifiedcardinality = OWL "minQualifiedCardinality",
    owl_maxqualifiedcardinality = OWL "maxQualifiedCardinality", owl_qualifiedcardinality = OWL "qualifiedCardinality",
    owl_versioninfo = OWL "versionInfo", owl_priorversion = OWL "priorVersion", owl_deprecated = OWL "deprecated",
    owl_backwardcompatiblewith = OWL "backwardCompatibleWith", owl_incompatiblewith = OWL "incompatibleWith",
    owl_topobjectproperty = OWL "topObjectProperty", owl_bottomobjectproperty = OWL "bottomObjectProperty",
    owl_topdataproperty = OWL "topDataProperty", owl_bottomdataproperty = OWL "bottomDataProperty",
    xsd_string = XSD "string",
    swrl_imp = SWRL "Imp", swrl_head = SWRL "head", swrl_body = SWRL "body", swrl_atomlist = SWRL "AtomList",
    swrl_classatom = SWRL "ClassAtom", swrl_individualpropertyatom = SWRL "IndividualPropertyAtom",
    swrl_datavaluedpropertyatom = SWRL "DatavaluedPropertyAtom", swrl_sameindividualatom = SWRL "SameIndividualAtom",
    swrl_differentindividualsatom = SWRL "DifferentIndividualsAtom", swrl_builtinatom = SWRL "BuiltinAtom",
    swrl_datarangeatom = SWRL "DataRangeAtom", swrl_variable = SWRL "Variable", swrl_builtin_type = SWRL "Builtin",
    swrl_argument1 = SWRL "argument1", swrl_argument2 = SWRL "argument2", swrl_arguments = SWRL "arguments",
    swrl_classpredicate = SWRL "classPredicate", swrl_propertypredicate = SWRL "propertyPredicate",
    swrl_datarange = SWRL "dataRange", swrl_builtin = SWRL "builtin",
}

/// The datatypes every document starts out knowing: the OWL 2 datatypes and
/// the XML Schema vocabulary.
const DATATYPES: &[&str] = &[
    "http://www.w3.org/1999/02/22-rdf-syntax-ns#XMLLiteral",
    "http://www.w3.org/1999/02/22-rdf-syntax-ns#PlainLiteral",
    "http://www.w3.org/1999/02/22-rdf-syntax-ns#langString",
    "http://www.w3.org/2000/01/rdf-schema#Literal",
    "http://www.w3.org/2002/07/owl#real",
    "http://www.w3.org/2002/07/owl#rational",
    "http://www.w3.org/2001/XMLSchema#anyType",
    "http://www.w3.org/2001/XMLSchema#anySimpleType",
    "http://www.w3.org/2001/XMLSchema#string",
    "http://www.w3.org/2001/XMLSchema#integer",
    "http://www.w3.org/2001/XMLSchema#long",
    "http://www.w3.org/2001/XMLSchema#int",
    "http://www.w3.org/2001/XMLSchema#short",
    "http://www.w3.org/2001/XMLSchema#byte",
    "http://www.w3.org/2001/XMLSchema#decimal",
    "http://www.w3.org/2001/XMLSchema#float",
    "http://www.w3.org/2001/XMLSchema#boolean",
    "http://www.w3.org/2001/XMLSchema#double",
    "http://www.w3.org/2001/XMLSchema#nonPositiveInteger",
    "http://www.w3.org/2001/XMLSchema#positiveInteger",
    "http://www.w3.org/2001/XMLSchema#negativeInteger",
    "http://www.w3.org/2001/XMLSchema#nonNegativeInteger",
    "http://www.w3.org/2001/XMLSchema#unsignedLong",
    "http://www.w3.org/2001/XMLSchema#unsignedInt",
    "http://www.w3.org/2001/XMLSchema#unsignedShort",
    "http://www.w3.org/2001/XMLSchema#unsignedByte",
    "http://www.w3.org/2001/XMLSchema#normalizedString",
    "http://www.w3.org/2001/XMLSchema#token",
    "http://www.w3.org/2001/XMLSchema#language",
    "http://www.w3.org/2001/XMLSchema#Name",
    "http://www.w3.org/2001/XMLSchema#NCName",
    "http://www.w3.org/2001/XMLSchema#NMTOKEN",
    "http://www.w3.org/2001/XMLSchema#hexBinary",
    "http://www.w3.org/2001/XMLSchema#base64Binary",
    "http://www.w3.org/2001/XMLSchema#anyURI",
    "http://www.w3.org/2001/XMLSchema#dateTime",
    "http://www.w3.org/2001/XMLSchema#dateTimeStamp",
    "http://www.w3.org/2001/XMLSchema#duration",
    "http://www.w3.org/2001/XMLSchema#dayTimeDuration",
    "http://www.w3.org/2001/XMLSchema#yearMonthDuration",
    "http://www.w3.org/2001/XMLSchema#time",
    "http://www.w3.org/2001/XMLSchema#date",
    "http://www.w3.org/2001/XMLSchema#gYearMonth",
    "http://www.w3.org/2001/XMLSchema#gYear",
    "http://www.w3.org/2001/XMLSchema#gMonthDay",
    "http://www.w3.org/2001/XMLSchema#gDay",
    "http://www.w3.org/2001/XMLSchema#gMonth",
    "http://www.w3.org/2001/XMLSchema#NOTATION",
    "http://www.w3.org/2001/XMLSchema#QName",
    "http://www.w3.org/2001/XMLSchema#ID",
    "http://www.w3.org/2001/XMLSchema#IDREF",
    "http://www.w3.org/2001/XMLSchema#IDREFS",
    "http://www.w3.org/2001/XMLSchema#ENTITY",
    "http://www.w3.org/2001/XMLSchema#ENTITIES",
    "http://www.w3.org/2001/XMLSchema#NMTOKENS",
];

/// The facets, in the order a facet list's item is searched for one.
const FACETS: &[&str] = &[
    "http://www.w3.org/2001/XMLSchema#length",
    "http://www.w3.org/2001/XMLSchema#minLength",
    "http://www.w3.org/2001/XMLSchema#maxLength",
    "http://www.w3.org/2001/XMLSchema#pattern",
    "http://www.w3.org/2001/XMLSchema#minInclusive",
    "http://www.w3.org/2001/XMLSchema#minExclusive",
    "http://www.w3.org/2001/XMLSchema#maxInclusive",
    "http://www.w3.org/2001/XMLSchema#maxExclusive",
    "http://www.w3.org/2001/XMLSchema#totalDigits",
    "http://www.w3.org/2001/XMLSchema#fractionDigits",
    "http://www.w3.org/1999/02/22-rdf-syntax-ns#langRange",
];

/// The local names of the OWL vocabulary that the OWL 1.1 and draft OWL 2
/// namespaces read as, by namespace.
const LEGACY_NAMES: &[(&str, &str)] = &[
    (OWL, "Thing"), (OWL, "Nothing"), (OWL, "Class"), (OWL, "Ontology"), (OWL, "imports"), (OWL, "versionIRI"),
    (OWL, "versionInfo"), (OWL, "equivalentClass"), (OWL, "ObjectProperty"), (OWL, "DatatypeProperty"),
    (OWL, "FunctionalProperty"), (OWL, "AsymmetricProperty"), (OWL, "SymmetricProperty"), (OWL, "Restriction"),
    (OWL, "onProperty"), (OWL, "intersectionOf"), (OWL, "unionOf"), (OWL, "allValuesFrom"), (OWL, "someValuesFrom"),
    (OWL, "hasValue"), (OWL, "disjointWith"), (OWL, "oneOf"), (OWL, "hasSelf"), (OWL, "disjointUnionOf"),
    (OWL, "minCardinality"), (OWL, "cardinality"), (OWL, "qualifiedCardinality"), (OWL, "AnnotationProperty"),
    (OWL, "Annotation"), (OWL, "Individual"), (OWL, "NamedIndividual"), (OWL, "Datatype"), (RDFS, "subClassOf"),
    (RDFS, "subPropertyOf"), (RDF, "type"), (RDF, "nil"), (RDF, "rest"), (RDF, "first"), (RDF, "List"),
    (OWL, "maxCardinality"), (RDFS, "label"), (RDFS, "comment"), (RDFS, "seeAlso"), (RDFS, "isDefinedBy"),
    (RDFS, "Resource"), (RDFS, "Literal"), (RDFS, "Datatype"), (OWL, "TransitiveProperty"),
    (OWL, "ReflexiveProperty"), (OWL, "IrreflexiveProperty"), (OWL, "inverseOf"), (OWL, "complementOf"),
    (OWL, "datatypeComplementOf"), (OWL, "AllDifferent"), (OWL, "distinctMembers"), (OWL, "sameAs"),
    (OWL, "differentFrom"), (OWL, "DeprecatedProperty"), (OWL, "equivalentProperty"), (OWL, "DeprecatedClass"),
    (OWL, "DataRange"), (RDFS, "domain"), (RDFS, "range"), (RDFS, "Class"), (RDF, "Property"),
    (OWL, "priorVersion"), (OWL, "deprecated"), (OWL, "incompatibleWith"), (OWL, "propertyDisjointWith"),
    (OWL, "onClass"), (OWL, "onDataRange"), (OWL, "onDatatype"), (OWL, "withRestrictions"), (OWL, "Axiom"),
    (OWL, "propertyChainAxiom"), (OWL, "AllDisjointClasses"), (OWL, "members"), (OWL, "AllDisjointProperties"),
    (OWL, "topObjectProperty"), (OWL, "bottomObjectProperty"), (OWL, "topDataProperty"),
    (OWL, "bottomDataProperty"), (OWL, "hasKey"), (OWL, "annotatedSource"), (OWL, "annotatedProperty"),
    (OWL, "annotatedTarget"), (OWL, "sourceIndividual"), (OWL, "assertionProperty"), (OWL, "targetIndividual"),
    (OWL, "targetValue"), (OWL, "InverseFunctionalProperty"), (OWL, "minQualifiedCardinality"),
    (OWL, "maxQualifiedCardinality"), (OWL, "NegativePropertyAssertion"), (RDF, "langString"),
    (RDF, "PlainLiteral"), (RDF, "Description"), (RDF, "XMLLiteral"), (OWL, "backwardCompatibleWith"),
];

/// The terms of a document: every IRI and blank node it names.
#[derive(Default)]
struct Terms {
    ids: HashMap<Rc<str>, Term>,
    names: Vec<Rc<str>>,
    hashes: Vec<i32>,
    blank: Vec<bool>,
    reserved: Vec<bool>,
}

impl Terms {
    fn id(&mut self, name: &str) -> Term {
        if let Some(&t) = self.ids.get(name) {
            return t;
        }
        let t = self.names.len() as Term;
        // A blank node's label is never split: it hashes whole.
        let (ns, local) = if name.starts_with("_:") { (name, "") } else { iri_split(name) };
        self.hashes.push(java_string_hash(ns).wrapping_add(java_string_hash(local)));
        self.reserved.push([OWL, RDF, RDFS, XSD].contains(&ns));
        self.blank.push(parse::is_blank(name));
        let name: Rc<str> = name.into();
        self.names.push(name.clone());
        self.ids.insert(name, t);
        t
    }
}

/// The keys of a `java.util.HashMap` and the order it iterates them in: by
/// bucket over the table the map grew to at its largest, and in insertion
/// order within a bucket.
///
/// A document files a table for each subject and one for each of its
/// predicates, nearly all of them of a key or a few, so those are a list; a
/// table that outgrows [`FEW`] keys is indexed.
struct JMap<V> {
    entries: Entries<V>,
    max: u32,
}

/// How many keys a table holds as a list.
const FEW: usize = 16;

enum Entries<V> {
    /// The keys in insertion order.
    Few(Vec<(Term, V)>),
    Many(Box<Many<V>>),
}

struct Many<V> {
    /// Every key ever inserted, in order. A key that was removed is no longer
    /// in the index, or is there at a later slot.
    slots: Vec<Term>,
    index: HashMap<Term, (u32, V)>,
}

impl<V> Default for JMap<V> {
    fn default() -> Self {
        JMap { entries: Entries::Few(Vec::new()), max: 0 }
    }
}

impl<V> JMap<V> {
    fn get(&self, k: Term) -> Option<&V> {
        match &self.entries {
            Entries::Few(list) => list.iter().find(|(key, _)| *key == k).map(|(_, v)| v),
            Entries::Many(many) => many.index.get(&k).map(|(_, v)| v),
        }
    }

    fn get_mut(&mut self, k: Term) -> Option<&mut V> {
        match &mut self.entries {
            Entries::Few(list) => list.iter_mut().find(|(key, _)| *key == k).map(|(_, v)| v),
            Entries::Many(many) => many.index.get_mut(&k).map(|(_, v)| v),
        }
    }

    fn contains(&self, k: Term) -> bool {
        self.get(k).is_some()
    }

    fn len(&self) -> usize {
        match &self.entries {
            Entries::Few(list) => list.len(),
            Entries::Many(many) => many.index.len(),
        }
    }

    fn insert_with(&mut self, k: Term, f: impl FnOnce() -> V) -> &mut V {
        if !self.contains(k) {
            self.insert_new(k, f());
        }
        self.get_mut(k).expect("inserted")
    }

    fn insert_new(&mut self, k: Term, v: V) {
        if let Entries::Few(list) = &mut self.entries {
            if list.len() == FEW {
                let list = std::mem::take(list);
                self.entries = Entries::Many(Box::new(Many {
                    slots: list.iter().map(|(k, _)| *k).collect(),
                    index: list.into_iter().enumerate().map(|(slot, (k, v))| (k, (slot as u32, v))).collect(),
                }));
            }
        }
        match &mut self.entries {
            Entries::Few(list) => {
                if list.capacity() == 0 {
                    list.reserve_exact(1);
                }
                list.push((k, v));
            }
            Entries::Many(many) => {
                many.index.insert(k, (many.slots.len() as u32, v));
                many.slots.push(k);
            }
        }
        self.max = self.max.max(self.len() as u32);
    }

    fn remove(&mut self, k: Term) -> Option<V> {
        match &mut self.entries {
            Entries::Few(list) => list.iter().position(|(key, _)| *key == k).map(|i| list.remove(i).1),
            Entries::Many(many) => many.index.remove(&k).map(|(_, v)| v),
        }
    }

    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn order(&self, hashes: &[i32]) -> Keys {
        if let Entries::Few(list) = &self.entries {
            if list.len() <= 1 {
                return Keys::One(list.first().map(|(k, _)| *k));
            }
        }
        let mask = java_hashset_capacity(self.max as usize) as u32 - 1;
        let bucket = |k: Term| {
            let h = hashes[k as usize] as u32;
            (h ^ (h >> 16)) & mask
        };
        let mut live: Vec<(u32, Term)> = match &self.entries {
            Entries::Few(list) => list.iter().map(|&(k, _)| (bucket(k), k)).collect(),
            Entries::Many(many) => many
                .slots
                .iter()
                .enumerate()
                .filter(|(i, k)| many.index.get(k).is_some_and(|(slot, _)| *slot as usize == *i))
                .map(|(_, &k)| (bucket(k), k))
                .collect(),
        };
        live.sort_by_key(|(bucket, _)| *bucket);
        Keys::Several(live.into_iter())
    }

    fn first(&self, hashes: &[i32]) -> Option<Term> {
        self.order(hashes).next()
    }

    /// How often a key was inserted in a table that is indexed, and how many it holds:
    /// while both are what they were, so is the order of its keys.
    fn changes(&self) -> Option<(usize, usize)> {
        match &self.entries {
            Entries::Few(_) => None,
            Entries::Many(many) => Some((many.slots.len(), many.index.len())),
        }
    }
}

/// The keys of a [`JMap`] as they were when it was asked for them, in their order. Most
/// tables hold one, which needs no list.
enum Keys {
    One(Option<Term>),
    /// Each with its bucket.
    Several(std::vec::IntoIter<(u32, Term)>),
}

impl Iterator for Keys {
    type Item = Term;

    fn next(&mut self) -> Option<Term> {
        match self {
            Keys::One(key) => key.take(),
            Keys::Several(keys) => keys.next().map(|(_, key)| key),
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        match self {
            Keys::One(key) => (usize::from(key.is_some()), Some(usize::from(key.is_some()))),
            Keys::Several(keys) => keys.size_hint(),
        }
    }
}

/// The keys of a table that is gone through again and again, in their order, with what the
/// table had been through ([`JMap::changes`]).
#[derive(Default)]
struct Ordered {
    changes: Option<(usize, usize)>,
    keys: Rc<[Term]>,
}

impl Ordered {
    fn of<V>(&mut self, table: &JMap<V>, hashes: &[i32]) -> Rc<[Term]> {
        let changes = table.changes();
        if changes.is_none() || changes != self.changes {
            *self = Ordered { changes, keys: table.order(hashes).collect() };
        }
        self.keys.clone()
    }
}

type Objects = JMap<()>;

/// The literal objects of one subject and predicate: a `java.util.HashSet`,
/// iterated by bucket over the table it grew to at its largest, and in
/// insertion order within a bucket.
#[derive(Clone, Default)]
struct Lits {
    items: Vec<Lit>,
    max: usize,
}

impl Lits {
    fn insert(&mut self, l: Lit) {
        if !self.items.contains(&l) {
            self.items.push(l);
            self.max = self.max.max(self.items.len());
        }
    }

    fn remove(&mut self, l: Lit) {
        self.items.retain(|x| *x != l);
    }

    fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    fn order(&self, hashes: &[i32]) -> Keys {
        if self.items.len() <= 1 {
            return Keys::One(self.items.first().copied());
        }
        let mask = java_hashset_capacity(self.max) as u32 - 1;
        let mut live: Vec<(u32, Lit)> = self
            .items
            .iter()
            .map(|&l| {
                let h = hashes[l as usize] as u32;
                ((h ^ (h >> 16)) & mask, l)
            })
            .collect();
        live.sort_by_key(|(bucket, _)| *bucket);
        Keys::Several(live.into_iter())
    }
}

/// The type handlers the reader dispatches `rdf:type` statements to.
#[derive(Clone, Copy, PartialEq, Eq)]
enum TypeKind {
    OntologyProperty,
    Asymmetric,
    Class,
    ObjectProperty,
    DataProperty,
    Datatype,
    Functional,
    InverseFunctional,
    Irreflexive,
    Reflexive,
    Symmetric,
    Transitive,
    Restriction,
    List,
    AnnotationProperty,
    DeprecatedClass,
    DeprecatedProperty,
    Ontology,
    RdfsClass,
    SelfRestriction,
    Property,
    NamedIndividual,
    Annotation,
    SwrlAtomList,
    SwrlBuiltinAtom,
    SwrlBuiltin,
    SwrlClassAtom,
    SwrlDataRangeAtom,
    SwrlDataValuedPropertyAtom,
    SwrlDifferentIndividualsAtom,
    SwrlImp,
    SwrlIndividualPropertyAtom,
    SwrlSameIndividualAtom,
    SwrlVariable,
}

/// The node types whose statements stand for an axiom.
#[derive(Clone, Copy, PartialEq, Eq)]
enum AxiomKind {
    Axiom,
    AllDifferent,
    AllDisjointClasses,
    AllDisjointProperties,
    NegativePropertyAssertion,
}

/// The handlers the reader dispatches statements to by predicate.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PredKind {
    DifferentFrom,
    DisjointUnion,
    DisjointWith,
    EquivalentClass,
    EquivalentProperty,
    Domain,
    Range,
    SameAs,
    SubClassOf,
    SubPropertyOf,
    Imports,
    IntersectionOf,
    UnionOf,
    ComplementOf,
    OneOf,
    SomeValuesFrom,
    AllValuesFrom,
    Rest,
    First,
    DeclaredAs,
    HasKey,
    VersionIri,
    PropertyChainAxiom,
    Annotated,
    PropertyDisjointWith,
    InverseOf,
    OnProperty,
    OnClass,
    OnDataRange,
    DatatypeComplementOf,
}

/// A language tag in lower case, by number. No language is the first.
pub(crate) type Lang = u32;

/// A literal's identity: lexical form, datatype, language.
struct LitKey {
    value: Rc<str>,
    datatype: Term,
    lang: Lang,
}

/// A cardinality restriction: its cardinality predicate, whether it is
/// qualified, and the predicate naming its filler.
type Cardinality = (Term, bool, Term);

/// A bare copy of an annotation of an ontology. The reader reads every
/// annotation of the ontology at the first of its literal statements it
/// handles, and gives the ontology a bare copy of each later one it handles,
/// a statement's or an `owl:Axiom` block's naming one.
pub(crate) enum HeaderCopy {
    /// The literal statement, by subject, predicate and literal.
    Statement(Term, Term, Lit),
    /// The `owl:Axiom` block, by its node's name: its property and its target.
    Block(String),
}

/// A statement an expression is read by: its node, predicate, and object or literal.
pub(crate) type Definition = (Term, Term, Result<Term, Lit>);

/// A statement read as an assertion about its subject, with the annotations an
/// `owl:Axiom` block gives it.
#[derive(Clone)]
pub(crate) struct Assertion {
    pub subject: Term,
    /// The property, and what it is there: an object, a data or an annotation property. For
    /// a type, `rdf:type` and a class, which the value is.
    pub property: Term,
    pub kind: Kind,
    pub value: Result<Term, Lit>,
    pub annotations: Vec<Annotation>,
}

/// An annotation, with the annotations it has itself.
#[derive(Clone)]
pub(crate) struct Annotation {
    pub property: Term,
    pub value: Result<Term, Lit>,
    pub annotations: Vec<Annotation>,
}

/// A statement read as an axiom about a class expression that is a blank node, with the
/// annotations an `owl:Axiom` block gives it. For the classes an `owl:AllDisjointClasses`
/// node says are disjoint it is the one that gives the node its list.
pub(crate) struct OfExpressions {
    pub statement: (Term, Term, Term),
    pub annotations: Vec<Annotation>,
}

/// A SWRL rule: its node, and the atoms of its two sides as their lists give them.
pub(crate) struct Rule {
    pub node: Term,
    pub head: Vec<Atom>,
    pub body: Vec<Atom>,
    /// The lists of its head and of its body, each where a rule may have it that another
    /// rule has too.
    pub lists: [Option<Term>; 2],
}

/// An atom of a rule. A class, a data range and an object property are the node the
/// document names, which may be an expression.
#[derive(Clone)]
pub(crate) enum Atom {
    BuiltIn { builtin: Term, arguments: Vec<DataArgument> },
    Class { class: Term, argument: Argument },
    DataRange { range: Term, argument: DataArgument },
    DataProperty { property: Term, arguments: (Argument, DataArgument) },
    ObjectProperty { property: Term, arguments: (Argument, Argument) },
    Same(Argument, Argument),
    Different(Argument, Argument),
}

/// What an atom says something of, where it is not a literal.
#[derive(Clone, Copy)]
pub(crate) enum Argument {
    Variable(Term),
    Individual(Term),
}

/// What an atom says something of, where it is a variable or a literal.
pub(crate) type DataArgument = Result<Term, Lit>;

/// A facet of a restriction of a datatype: the statement that gives it, which is about the
/// restriction's node or a member of its list.
pub(crate) type Facet = (Term, Term, Lit);

/// What reading a document made of its anonymous individuals and axiom nodes.
pub(crate) struct Names {
    /// Each anonymous individual's blank node, with the number its name takes.
    pub individuals: HashMap<Term, u64>,
    /// The axiom nodes, in the order the reader translated them.
    pub axiom_nodes: Vec<Term>,
    /// The `owl:Annotation` nodes, in the order the reader translated them.
    pub annotation_nodes: Vec<Term>,
    /// The parts of axiom nodes that the document states under a word of an older
    /// vocabulary, as `rdf:subject`: the node and the word, with the word the reader knows.
    pub parts: HashMap<(Term, Term), Term>,
    /// The nodes typed `owl:Axiom` that annotate an annotation of another node, as one
    /// typed `owl:Annotation` does.
    pub nested_blocks: HashSet<Term>,
    /// The nodes an annotation node annotates beside the one whose annotations were read
    /// first, each with the annotation node. Its own annotations are those of the first.
    pub annotating_again: HashSet<(Term, Term)>,
    /// The bare copies of its annotations the reader gives an ontology after
    /// those it reads, in order.
    pub header_copies: Vec<HeaderCopy>,
    /// The count after the document: the next blank node's number.
    pub next: u64,
    /// The statements no axiom, annotation or expression is read from.
    pub unread: Vec<(Term, Term, Result<Term, Lit>)>,
    /// The statements each blank node was read by as an expression.
    pub definitions: Vec<Definition>,
    /// Those of these nodes that were read as a data range. The other blank ones are
    /// class expressions.
    pub data_ranges: HashSet<Term>,
    /// The `owl:equivalentClass` statements about an IRI that are read as two equivalent
    /// classes, by subject and object.
    pub equivalent_as_classes: HashSet<(Term, Term)>,
    /// Those that are read as the definition of a datatype.
    pub equivalent_as_datatypes: HashSet<(Term, Term)>,
    /// Each kind of property a named one is as its values are read, by what the
    /// document says and by its imports, and the properties that are annotation
    /// properties by their `rdfs:domain` alone. A property chain is read after the
    /// values and makes its members object properties for what follows it alone.
    pub property_kinds: Vec<PropertyKind>,
    /// The unread statements that would otherwise be taken for an axiom or an
    /// annotation: those of [`Order::states_nothing`], and a literal under a property
    /// of [`Order::is_ordinary`].
    pub idle: HashSet<(Term, Term, Result<Term, Lit>)>,
    /// The `owl:Axiom` nodes that annotate a statement of [`Order::states_nothing`], or
    /// one of `assertions`.
    pub idle_blocks: HashSet<Term>,
    /// The `owl:Axiom` nodes that annotate a statement with nothing, each with the statement.
    pub bare_blocks: Vec<(Term, (Term, Term, Result<Term, Lit>))>,
    /// The statements that say what a rule is ([`Order::is_of_a_rule`]) and that no rule is
    /// read by. Each says of its subject what one under an ordinary property does.
    pub assertions: Vec<Assertion>,
    /// The rules of the document.
    pub rules: Vec<Rule>,
    /// The restrictions of a datatype that the document states another way than by a list
    /// with a facet for each member: the node of each, and its facets.
    pub datatype_restrictions: Vec<(Term, Vec<Facet>)>,
    /// The nodes that restrict a datatype by no facet, each with the datatype, which is
    /// what it is.
    pub unrestricted: HashMap<Term, Term>,
    /// The statements the rules and those restrictions are read by, which the reader states
    /// in a form of its own.
    pub restated: HashSet<(Term, Term, Result<Term, Lit>)>,
    /// What is wrong with the first atom that cannot be read, where one cannot.
    pub refused: Option<String>,
    /// The nodes that restrict an annotation property, which no class expression
    /// does.
    pub annotation_restrictions: HashSet<Term>,
    /// The blank nodes that stand where a class or a data range is wanted and are none: a
    /// restriction that names no property or no filler, a node with nothing that says what
    /// it is, an expression of another kind than the one wanted. Each is read as a class or
    /// a datatype of the reader's own making: its kind, and its number, from 0, among the
    /// entities the reader made for this document.
    pub made_entities: HashMap<Term, (Kind, u64)>,
    /// How many entities the reader made for nodes it reads no class expression
    /// and no data range from.
    pub made: u64,
    /// The blank nodes that a cardinality or a facet of theirs annotates.
    pub annotated: HashSet<Term>,
    /// What each `rdfs:domain` and `rdfs:range` statement is read as.
    pub sides: Vec<Side>,
    /// What each `rdfs:subPropertyOf` statement between two named properties is read as.
    pub sub_properties: Vec<SubProperty>,
    /// What each statement that properties are equivalent or disjoint is read as, where
    /// it names them all.
    pub related: Vec<Related>,
    /// The axiom nodes that have an IRI, and the statements about one that are the
    /// annotations of its axiom, or of an annotation.
    pub named_blocks: HashSet<Term>,
    pub block_annotations: HashSet<(Term, Term, Result<Term, Lit>)>,
    /// The statements about a blank axiom node that say something of an individual: the
    /// values it has of object and data properties.
    pub block_assertions: HashSet<(Term, Term, Result<Term, Lit>)>,
    /// The statements that an `owl:Axiom` node annotates and whose subject is a blank node
    /// that is an expression or the inverse of a property.
    pub annotated_expressions: Vec<(Term, Term, Term)>,
    /// The cells of lists that have an IRI.
    pub named_cells: HashSet<Term>,
    /// The data properties an `owl:AllDisjointProperties` node lists with the inverse of
    /// a property, which makes all of them object properties, each with the cell it is in.
    pub object_members: HashSet<(Term, Term)>,
    /// The statements that define a name by a connective.
    pub named_definitions: Vec<NamedDefinition>,
    /// The axioms about expressions that are blank nodes, in the order they were read.
    pub of_expressions: Vec<OfExpressions>,
    /// The statements that say, with the sides exchanged, what an `owl:Axiom` block
    /// annotates, and that no block annotates themselves. The axiom is the annotated one.
    pub turned_round: HashSet<(Term, Term, Term)>,
}

/// A statement that defines a name by a connective, as `owl:unionOf` of a list.
pub(crate) struct NamedDefinition {
    pub name: Term,
    pub connective: Term,
    pub object: Term,
    /// The `owl:Axiom` node that annotates it, where one does.
    pub block: Option<Term>,
    /// Whether it lists a literal.
    pub literals: bool,
    /// Whether the definition is of a datatype, by what only a data range is made of. Any
    /// other says that a class is equivalent to an expression.
    pub data: bool,
}

/// One of the kinds a property is.
#[derive(Clone, Copy)]
pub(crate) struct PropertyKind {
    pub property: Term,
    pub kind: Kind,
    /// Whether the document declares it so: by its type, or by one that only an object
    /// property has. An asymmetric, a reflexive or an irreflexive property is an object
    /// property and not declared one.
    pub declared: bool,
}

/// An `rdfs:subPropertyOf` statement, with the kind of properties the axiom it is read
/// as is about. Which kind that is depends on what the statements ahead of it say.
pub(crate) struct SubProperty {
    pub sub: Term,
    pub sup: Term,
    pub kind: Kind,
}

/// A statement that two properties are equivalent or disjoint, or an
/// `owl:AllDisjointProperties` node of any number, with the kinds of properties the
/// axioms it is read as are about. Two properties that are both kinds have an axiom of
/// each, and the properties of a node are of the kind its first is.
pub(crate) struct Related {
    pub disjoint: bool,
    pub properties: Vec<Term>,
    pub object: bool,
    pub data: bool,
}

/// An `rdfs:domain` or an `rdfs:range` statement, with the kind of property the
/// axiom it is read as is about. A property may be declared as several kinds, and
/// the kind its domain is read by need not be the one its range is.
pub(crate) struct Side {
    pub property: Term,
    pub range: bool,
    pub object: Term,
    pub kind: Kind,
}

pub(crate) struct Order {
    terms: Terms,
    v: Vocab,
    lits: Vec<LitKey>,
    /// The last literal of each hash of a key, and the one before each literal that has
    /// the same hash.
    lit_ids: HashMap<u64, Lit>,
    lit_before: Vec<Option<Lit>>,
    langs: Vec<Rc<str>>,
    /// Each literal's hash, as a hash set of literals hashes it.
    lit_hashes: Vec<i32>,
    synonyms: HashMap<Term, Term>,
    builtin_types: HashMap<Term, TypeKind>,
    axiom_types: HashMap<Term, AxiomKind>,
    predicates: HashMap<Term, PredKind>,
    builtin_annotation_properties: HashSet<Term>,
    facets: Vec<Term>,
    object_cardinalities: Vec<Cardinality>,
    data_cardinalities: Vec<Cardinality>,

    // what the reader has filed
    res: JMap<JMap<Objects>>,
    lit: JMap<JMap<Lits>>,
    /// The subjects of `res` and of `lit`, in their order.
    res_subjects: Ordered,
    lit_subjects: Ordered,
    single: HashMap<Term, HashMap<Term, Term>>,
    first_res: HashMap<Term, Term>,
    first_lit: HashMap<Term, Lit>,
    rest: HashMap<Term, Term>,

    /// What the ontologies of the document's imports take each IRI for.
    lent: Vec<Arc<Kinds>>,

    // what the reader knows of each term
    class_expressions: HashSet<Term>,
    object_properties: HashSet<Term>,
    data_properties: HashSet<Term>,
    /// Each kind of property the document declares a node ([`PropertyKind::declared`]).
    declared_properties: HashSet<(Kind, Term)>,
    /// [`Names::property_kinds`].
    property_kinds: Vec<PropertyKind>,
    annotation_properties: HashSet<Term>,
    /// The properties that are of a kind by their `rdfs:range` or by an
    /// `owl:inverseOf`, where no statement read before it says so.
    kind_by_use: HashSet<Term>,
    /// [`Names::sides`].
    sides: Vec<Side>,
    /// [`Names::sub_properties`].
    sub_properties: Vec<SubProperty>,
    /// [`Names::related`].
    related: Vec<Related>,
    data_ranges: HashSet<Term>,
    individuals: HashSet<Term>,
    restrictions: HashSet<Term>,
    axioms: HashSet<Term>,
    annotations: HashSet<Term>,
    ontologies: HashSet<Term>,
    swrl_rules: JMap<()>,
    swrl_individual_property_atoms: HashSet<Term>,
    swrl_data_valued_property_atoms: HashSet<Term>,
    swrl_class_atoms: HashSet<Term>,
    swrl_data_range_atoms: HashSet<Term>,
    swrl_builtin_atoms: HashSet<Term>,
    swrl_variables: HashSet<Term>,
    swrl_same_as_atoms: HashSet<Term>,
    swrl_different_from_atoms: HashSet<Term>,
    annotated: HashMap<Term, JMap<()>>,
    /// The `owl:Annotation` nodes, in the order their annotations are read.
    annotation_order: Vec<Term>,
    /// The node each annotates, the first whose annotations are read.
    annotation_seen: HashMap<Term, Term>,
    /// The nodes whose annotations are being translated, each annotating the one before it.
    annotating: Vec<Term>,
    /// [`Names::annotating_again`].
    annotating_again: HashSet<(Term, Term)>,
    remapped: HashMap<Term, Term>,
    translated_classes: HashSet<Term>,
    translated_properties: HashSet<Term>,
    /// The blank nodes that are the inverse of a property, and each statement that takes a
    /// blank node for a property, with the node. An inverse is the only property a blank
    /// node is.
    inverses: HashSet<Term>,
    of_blank_properties: Vec<(Term, (Term, Term, Term))>,
    shared_lists: HashSet<Term>,
    /// What each list named by `rdf:nodeID` that a rule has holds.
    atom_lists: HashMap<Term, Vec<Atom>>,
    argument_lists: HashMap<Term, Vec<DataArgument>>,
    /// What each list named by `rdf:nodeID` that a restriction of a datatype has holds.
    facet_lists: HashMap<Term, Vec<Facet>>,
    parsed_all: bool,
    inverse_axioms: bool,

    // what reading names
    next: u64,
    named: HashMap<Term, u64>,
    axiom_nodes: Vec<Term>,
    /// [`Names::parts`] and [`Names::nested_blocks`].
    parts: HashMap<(Term, Term), Term>,
    nested_blocks: HashSet<Term>,
    /// The ontologies whose annotations the reader has read.
    annotated_ontologies: HashSet<Term>,
    /// The `owl:Axiom` block whose statement the reader is handling.
    block: Option<Term>,
    header_copies: Vec<HeaderCopy>,
    /// The annotations of the `owl:Axiom` block whose statement the reader is handling.
    pending: Vec<Annotation>,
    /// Whether a statement about a rule's IRI whose object is a node, below the one that
    /// says it is a rule, is about the rule's node: in RDF/XML, and not in Turtle. One
    /// whose object is a literal is in both.
    pub(crate) rules_go_by_node: bool,
    /// [`Names::idle_blocks`], [`Names::assertions`],
    /// [`Names::annotation_restrictions`], [`Names::made_entities`], [`Names::made`]
    /// and [`Names::annotated`].
    idle_blocks: HashSet<Term>,
    /// [`Names::bare_blocks`].
    bare_blocks: Vec<(Term, (Term, Term, Result<Term, Lit>))>,
    assertions: Vec<Assertion>,
    /// [`Names::rules`], [`Names::datatype_restrictions`], [`Names::unrestricted`],
    /// [`Names::restated`] and [`Names::refused`].
    rules: Vec<Rule>,
    datatype_restrictions: Vec<(Term, Vec<Facet>)>,
    unrestricted: HashMap<Term, Term>,
    restated: HashSet<(Term, Term, Result<Term, Lit>)>,
    refused: Option<String>,
    annotation_restrictions: HashSet<Term>,
    made_entities: HashMap<Term, (Kind, u64)>,
    made: u64,
    annotated_nodes: HashSet<Term>,
    /// The nodes read as an expression, and those of them that are one of an
    /// annotation property: by a filler or a value, which say what it is.
    expressions: HashSet<Term>,
    annotation_expressions: HashSet<Term>,
    definitions: Vec<Definition>,
    /// [`Names::data_ranges`].
    data_range_expressions: HashSet<Term>,
    equivalent_as_classes: HashSet<(Term, Term)>,
    equivalent_as_datatypes: HashSet<(Term, Term)>,
    /// [`Names::named_blocks`], [`Names::block_annotations`], [`Names::block_assertions`],
    /// [`Names::annotated_expressions`], [`Names::named_cells`], [`Names::object_members`],
    /// [`Names::named_definitions`], [`Names::of_expressions`] and the statements
    /// [`Names::turned_round`] is made of.
    named_blocks: HashSet<Term>,
    block_annotations: HashSet<(Term, Term, Result<Term, Lit>)>,
    block_assertions: HashSet<(Term, Term, Result<Term, Lit>)>,
    annotated_expressions: Vec<(Term, Term, Term)>,
    named_cells: HashSet<Term>,
    object_members: HashSet<(Term, Term)>,
    named_definitions: Vec<NamedDefinition>,
    of_expressions: Vec<OfExpressions>,
    annotated_either_way: HashSet<(Term, Term, Term)>,
    trace: bool,
}

impl Order {
    pub(crate) fn new(first_id: u64, trace: bool) -> Order {
        let mut terms = Terms::default();
        let v = Vocab::new(&mut terms);
        let mut o = Order {
            terms,
            v,
            lits: Vec::new(),
            lit_ids: HashMap::default(),
            lit_before: Vec::new(),
            langs: vec!["".into()],
            lit_hashes: Vec::new(),
            synonyms: HashMap::default(),
            builtin_types: HashMap::default(),
            axiom_types: HashMap::default(),
            predicates: HashMap::default(),
            builtin_annotation_properties: HashSet::default(),
            facets: Vec::new(),
            object_cardinalities: Vec::new(),
            data_cardinalities: Vec::new(),
            res: JMap::default(),
            lit: JMap::default(),
            res_subjects: Ordered::default(),
            lit_subjects: Ordered::default(),
            single: HashMap::default(),
            first_res: HashMap::default(),
            first_lit: HashMap::default(),
            rest: HashMap::default(),
            lent: Vec::new(),
            class_expressions: HashSet::default(),
            object_properties: HashSet::default(),
            data_properties: HashSet::default(),
            declared_properties: HashSet::default(),
            property_kinds: Vec::new(),
            annotation_properties: HashSet::default(),
            kind_by_use: HashSet::default(),
            sides: Vec::new(),
            sub_properties: Vec::new(),
            related: Vec::new(),
            data_ranges: HashSet::default(),
            individuals: HashSet::default(),
            restrictions: HashSet::default(),
            axioms: HashSet::default(),
            annotations: HashSet::default(),
            ontologies: HashSet::default(),
            swrl_rules: JMap::default(),
            swrl_individual_property_atoms: HashSet::default(),
            swrl_data_valued_property_atoms: HashSet::default(),
            swrl_class_atoms: HashSet::default(),
            swrl_data_range_atoms: HashSet::default(),
            swrl_builtin_atoms: HashSet::default(),
            swrl_variables: HashSet::default(),
            swrl_same_as_atoms: HashSet::default(),
            swrl_different_from_atoms: HashSet::default(),
            annotated: HashMap::default(),
            annotation_order: Vec::new(),
            annotation_seen: HashMap::default(),
            annotating: Vec::new(),
            annotating_again: HashSet::default(),
            remapped: HashMap::default(),
            translated_classes: HashSet::default(),
            translated_properties: HashSet::default(),
            inverses: HashSet::default(),
            of_blank_properties: Vec::new(),
            shared_lists: HashSet::default(),
            atom_lists: HashMap::default(),
            argument_lists: HashMap::default(),
            facet_lists: HashMap::default(),
            parsed_all: false,
            inverse_axioms: false,
            next: first_id,
            named: HashMap::default(),
            axiom_nodes: Vec::new(),
            parts: HashMap::default(),
            nested_blocks: HashSet::default(),
            annotated_ontologies: HashSet::default(),
            block: None,
            header_copies: Vec::new(),
            pending: Vec::new(),
            rules_go_by_node: false,
            idle_blocks: HashSet::default(),
            bare_blocks: Vec::new(),
            assertions: Vec::new(),
            rules: Vec::new(),
            datatype_restrictions: Vec::new(),
            unrestricted: HashMap::default(),
            restated: HashSet::default(),
            refused: None,
            annotation_restrictions: HashSet::default(),
            made_entities: HashMap::default(),
            made: 0,
            annotated_nodes: HashSet::default(),
            expressions: HashSet::default(),
            annotation_expressions: HashSet::default(),
            definitions: Vec::new(),
            data_range_expressions: HashSet::default(),
            equivalent_as_classes: HashSet::default(),
            equivalent_as_datatypes: HashSet::default(),
            named_blocks: HashSet::default(),
            block_annotations: HashSet::default(),
            block_assertions: HashSet::default(),
            annotated_expressions: Vec::new(),
            named_cells: HashSet::default(),
            object_members: HashSet::default(),
            named_definitions: Vec::new(),
            of_expressions: Vec::new(),
            annotated_either_way: HashSet::default(),
            trace,
        };
        o.setup();
        o
    }

    fn setup(&mut self) {
        let v = &self.v;
        for (t, k) in [
            (v.owl_ontologyproperty, TypeKind::OntologyProperty),
            (v.owl_asymmetricproperty, TypeKind::Asymmetric),
            (v.owl_class, TypeKind::Class),
            (v.owl_objectproperty, TypeKind::ObjectProperty),
            (v.owl_datatypeproperty, TypeKind::DataProperty),
            (v.rdfs_datatype, TypeKind::Datatype),
            (v.owl_functionalproperty, TypeKind::Functional),
            (v.owl_inversefunctionalproperty, TypeKind::InverseFunctional),
            (v.owl_irreflexiveproperty, TypeKind::Irreflexive),
            (v.owl_reflexiveproperty, TypeKind::Reflexive),
            (v.owl_symmetricproperty, TypeKind::Symmetric),
            (v.owl_transitiveproperty, TypeKind::Transitive),
            (v.owl_restriction, TypeKind::Restriction),
            (v.rdf_list, TypeKind::List),
            (v.owl_annotationproperty, TypeKind::AnnotationProperty),
            (v.owl_deprecatedclass, TypeKind::DeprecatedClass),
            (v.owl_deprecatedproperty, TypeKind::DeprecatedProperty),
            (v.owl_ontology, TypeKind::Ontology),
            (v.rdfs_class, TypeKind::RdfsClass),
            (v.owl_selfrestriction, TypeKind::SelfRestriction),
            (v.rdf_property, TypeKind::Property),
            (v.owl_namedindividual, TypeKind::NamedIndividual),
            (v.owl_annotation, TypeKind::Annotation),
            (v.swrl_atomlist, TypeKind::SwrlAtomList),
            (v.swrl_builtinatom, TypeKind::SwrlBuiltinAtom),
            (v.swrl_builtin_type, TypeKind::SwrlBuiltin),
            (v.swrl_classatom, TypeKind::SwrlClassAtom),
            (v.swrl_datarangeatom, TypeKind::SwrlDataRangeAtom),
            (v.swrl_datavaluedpropertyatom, TypeKind::SwrlDataValuedPropertyAtom),
            (v.swrl_differentindividualsatom, TypeKind::SwrlDifferentIndividualsAtom),
            (v.swrl_imp, TypeKind::SwrlImp),
            (v.swrl_individualpropertyatom, TypeKind::SwrlIndividualPropertyAtom),
            (v.swrl_sameindividualatom, TypeKind::SwrlSameIndividualAtom),
            (v.swrl_variable, TypeKind::SwrlVariable),
        ] {
            self.builtin_types.insert(t, k);
        }
        for (t, k) in [
            (v.owl_axiom, AxiomKind::Axiom),
            (v.owl_alldifferent, AxiomKind::AllDifferent),
            (v.owl_alldisjointclasses, AxiomKind::AllDisjointClasses),
            (v.owl_alldisjointproperties, AxiomKind::AllDisjointProperties),
            (v.owl_negativepropertyassertion, AxiomKind::NegativePropertyAssertion),
        ] {
            self.axiom_types.insert(t, k);
        }
        for (t, k) in [
            (v.owl_differentfrom, PredKind::DifferentFrom),
            (v.owl_disjointunionof, PredKind::DisjointUnion),
            (v.owl_disjointwith, PredKind::DisjointWith),
            (v.owl_equivalentclass, PredKind::EquivalentClass),
            (v.owl_equivalentproperty, PredKind::EquivalentProperty),
            (v.rdfs_domain, PredKind::Domain),
            (v.rdfs_range, PredKind::Range),
            (v.owl_sameas, PredKind::SameAs),
            (v.rdfs_subclassof, PredKind::SubClassOf),
            (v.rdfs_subpropertyof, PredKind::SubPropertyOf),
            (v.owl_imports, PredKind::Imports),
            (v.owl_intersectionof, PredKind::IntersectionOf),
            (v.owl_unionof, PredKind::UnionOf),
            (v.owl_complementof, PredKind::ComplementOf),
            (v.owl_oneof, PredKind::OneOf),
            (v.owl_somevaluesfrom, PredKind::SomeValuesFrom),
            (v.owl_allvaluesfrom, PredKind::AllValuesFrom),
            (v.rdf_rest, PredKind::Rest),
            (v.rdf_first, PredKind::First),
            (v.owl_declaredas, PredKind::DeclaredAs),
            (v.owl_haskey, PredKind::HasKey),
            (v.owl_versioniri, PredKind::VersionIri),
            (v.owl_propertychainaxiom, PredKind::PropertyChainAxiom),
            (v.owl_annotatedsource, PredKind::Annotated),
            (v.owl_annotatedproperty, PredKind::Annotated),
            (v.owl_annotatedtarget, PredKind::Annotated),
            (v.owl_propertydisjointwith, PredKind::PropertyDisjointWith),
            (v.owl_inverseof, PredKind::InverseOf),
            (v.owl_onproperty, PredKind::OnProperty),
            (v.owl_onclass, PredKind::OnClass),
            (v.owl_ondatarange, PredKind::OnDataRange),
            (v.owl_datatypecomplementof, PredKind::DatatypeComplementOf),
        ] {
            self.predicates.insert(t, k);
        }
        let builtin_aps = [
            v.rdfs_label,
            v.rdfs_comment,
            v.rdfs_seealso,
            v.rdfs_isdefinedby,
            v.owl_deprecated,
            v.owl_versioninfo,
            v.owl_priorversion,
            v.owl_backwardcompatiblewith,
            v.owl_incompatiblewith,
        ];
        self.builtin_annotation_properties.extend(builtin_aps);
        self.annotation_properties.extend(builtin_aps);
        let single = [v.owl_onproperty, v.owl_somevaluesfrom, v.owl_allvaluesfrom, v.owl_onclass, v.owl_ondatarange];
        for p in single {
            self.single.insert(p, HashMap::default());
        }
        self.class_expressions.extend([v.owl_thing, v.owl_nothing]);
        self.object_properties.extend([v.owl_topobjectproperty, v.owl_bottomobjectproperty]);
        self.data_properties.extend([v.owl_topdataproperty, v.owl_bottomdataproperty]);
        // In the order their restrictions are tried.
        let kinds = [
            (v.owl_minqualifiedcardinality, true),
            (v.owl_maxqualifiedcardinality, true),
            (v.owl_qualifiedcardinality, true),
            (v.owl_mincardinality, false),
            (v.owl_maxcardinality, false),
            (v.owl_cardinality, false),
        ];
        self.object_cardinalities = kinds.iter().map(|&(c, q)| (c, q, v.owl_onclass)).collect();
        self.data_cardinalities = kinds.iter().map(|&(c, q)| (c, q, v.owl_ondatarange)).collect();
        // Older vocabularies read as the current one.
        let owl = OWL.to_string();
        let mut synonyms = vec![(format!("{owl}valuesFrom"), format!("{owl}onClass"))];
        const DAML: &str = "http://www.daml.org/2001/03/daml+oil#";
        for (from, to) in [
            ("subClassOf", "http://www.w3.org/2000/01/rdf-schema#subClassOf"),
            ("imports", "http://www.w3.org/2002/07/owl#imports"),
            ("range", "http://www.w3.org/2000/01/rdf-schema#range"),
            ("hasValue", "http://www.w3.org/2002/07/owl#hasValue"),
            ("type", "http://www.w3.org/1999/02/22-rdf-syntax-ns#type"),
            ("domain", "http://www.w3.org/2000/01/rdf-schema#domain"),
            ("versionInfo", "http://www.w3.org/2002/07/owl#versionInfo"),
            ("comment", "http://www.w3.org/2000/01/rdf-schema#comment"),
            ("onProperty", "http://www.w3.org/2002/07/owl#onProperty"),
            ("toClass", "http://www.w3.org/2002/07/owl#allValuesFrom"),
            ("hasClass", "http://www.w3.org/2002/07/owl#someValuesFrom"),
            ("Restriction", "http://www.w3.org/2002/07/owl#Restriction"),
            ("Class", "http://www.w3.org/2002/07/owl#Class"),
            ("Thing", "http://www.w3.org/2002/07/owl#Thing"),
            ("Nothing", "http://www.w3.org/2002/07/owl#Nothing"),
            ("minCardinality", "http://www.w3.org/2002/07/owl#minCardinality"),
            ("cardinality", "http://www.w3.org/2002/07/owl#cardinality"),
            ("maxCardinality", "http://www.w3.org/2002/07/owl#maxCardinality"),
            ("inverseOf", "http://www.w3.org/2002/07/owl#inverseOf"),
            ("samePropertyAs", "http://www.w3.org/2002/07/owl#equivalentProperty"),
            ("hasClassQ", "http://www.w3.org/2002/07/owl#onClass"),
            ("cardinalityQ", "http://www.w3.org/2002/07/owl#cardinality"),
            ("maxCardinalityQ", "http://www.w3.org/2002/07/owl#maxCardinality"),
            ("minCardinalityQ", "http://www.w3.org/2002/07/owl#minCardinality"),
            ("complementOf", "http://www.w3.org/2002/07/owl#complementOf"),
            ("unionOf", "http://www.w3.org/2002/07/owl#unionOf"),
            ("intersectionOf", "http://www.w3.org/2002/07/owl#intersectionOf"),
            ("label", "http://www.w3.org/2000/01/rdf-schema#label"),
            ("ObjectProperty", "http://www.w3.org/2002/07/owl#ObjectProperty"),
            ("DatatypeProperty", "http://www.w3.org/2002/07/owl#DatatypeProperty"),
        ] {
            synonyms.push((format!("{DAML}{from}"), to.to_string()));
        }
        for (ns, local) in LEGACY_NAMES {
            for legacy in ["http://www.w3.org/2006/12/owl2#", "http://www.w3.org/2006/12/owl11#"] {
                synonyms.push((format!("{legacy}{local}"), format!("{ns}{local}")));
            }
        }
        for facet in FACETS {
            let local = facet.rsplit('#').next().unwrap_or("");
            for legacy in [OWL, "http://www.w3.org/2006/12/owl11#", "http://www.w3.org/2006/12/owl2#"] {
                synonyms.push((format!("{legacy}{local}"), facet.to_string()));
            }
        }
        for (from, to) in [
            ("NegativeDataPropertyAssertion", "NegativePropertyAssertion"),
            ("NegativeObjectPropertyAssertion", "NegativePropertyAssertion"),
            ("subject", "annotatedSource"),
            ("predicate", "annotatedProperty"),
            ("object", "annotatedTarget"),
            ("cardinalityType", "onClass"),
            ("dataComplementOf", "complementOf"),
            ("AntisymmetricProperty", "AsymmetricProperty"),
            ("FunctionalDataProperty", "FunctionalProperty"),
            ("FunctionalObjectProperty", "FunctionalProperty"),
            ("ObjectRestriction", "Restriction"),
            ("DataRestriction", "Restriction"),
            ("disjointDataProperties", "propertyDisjointWith"),
            ("disjointObjectProperties", "propertyDisjointWith"),
            ("equivalentDataProperty", "equivalentProperty"),
            ("equivalentObjectProperty", "equivalentProperty"),
        ] {
            synonyms.push((format!("{owl}{from}"), format!("{owl}{to}")));
        }
        for (from, to) in [
            ("subDataPropertyOf", "http://www.w3.org/2000/01/rdf-schema#subPropertyOf"),
            ("subObjectPropertyOf", "http://www.w3.org/2000/01/rdf-schema#subPropertyOf"),
            ("objectPropertyRange", "http://www.w3.org/2000/01/rdf-schema#range"),
            ("dataPropertyRange", "http://www.w3.org/2000/01/rdf-schema#range"),
            ("objectPropertyDomain", "http://www.w3.org/2000/01/rdf-schema#domain"),
            ("dataPropertyDomain", "http://www.w3.org/2000/01/rdf-schema#domain"),
            ("DataRange", "http://www.w3.org/2000/01/rdf-schema#Datatype"),
        ] {
            synonyms.push((format!("{owl}{from}"), to.to_string()));
        }
        for (from, to) in synonyms {
            let (f, t) = (self.terms.id(&from), self.terms.id(&to));
            self.synonyms.insert(f, t);
        }
        for d in DATATYPES {
            let t = self.terms.id(d);
            self.data_ranges.insert(t);
        }
        self.facets = FACETS.iter().map(|f| self.terms.id(f)).collect();
    }

    // -- the parse's statements, as they come ---------------------------------

    pub(crate) fn term(&mut self, name: &str) -> Term {
        let known = self.terms.names.len();
        let t = self.terms.id(name);
        if t as usize == known {
            self.learn_of(t, 0);
        }
        t
    }

    /// Take each IRI from here on for what the ontology of an import does,
    /// beside what the document has made of it.
    pub(crate) fn learn(&mut self, kinds: Vec<Arc<Kinds>>) {
        let before = self.lent.len();
        self.lent.extend(kinds);
        for t in 0..self.terms.names.len() {
            self.learn_of(t as Term, before);
        }
    }

    /// Take `t` for what the imported ontologies from the `from`-th on do.
    fn learn_of(&mut self, t: Term, from: usize) {
        for i in from..self.lent.len() {
            let Some(kinds) = self.lent[i].get(self.name(t)) else { continue };
            for (kind, known) in [
                (Kind::Class, &mut self.class_expressions),
                (Kind::ObjectProperty, &mut self.object_properties),
                (Kind::DataProperty, &mut self.data_properties),
                (Kind::AnnotationProperty, &mut self.annotation_properties),
                (Kind::Datatype, &mut self.data_ranges),
                (Kind::NamedIndividual, &mut self.individuals),
            ] {
                if kinds.has(kind) {
                    known.insert(t);
                }
            }
        }
    }

    /// Whether an imported ontology has `t` in its signature as a `kind`.
    pub(super) fn imports_have(&self, t: Term, kind: Kind) -> bool {
        self.lent.iter().any(|kinds| kinds.get(self.name(t)).is_some_and(|k| k.has(kind)))
    }

    /// Each IRI the document names outside the built-in vocabularies that an
    /// imported ontology has in its signature, with the kinds it has there.
    pub(crate) fn lent(&self) -> impl Iterator<Item = (Term, KindSet)> + '_ {
        let terms = if self.lent.is_empty() { 0 } else { self.terms.names.len() };
        (0..terms as Term).filter(|&t| !self.reserved(t)).filter_map(|t| {
            let mut kinds = KindSet::default();
            for known in &self.lent {
                kinds.join(known.get(self.name(t)).unwrap_or_default());
            }
            (kinds != KindSet::default()).then_some((t, kinds))
        })
    }

    pub(crate) fn name(&self, t: Term) -> &str {
        &self.terms.names[t as usize]
    }

    /// Whether `t` is a node of the ontology's header: typed `owl:Ontology`, or
    /// either end of an `owl:imports`. Known once the document is complete.
    pub(crate) fn is_ontology(&self, t: Term) -> bool {
        self.ontologies.contains(&t)
    }

    /// Whether the statement `p o` of an ontology says something of an entity its IRI,
    /// or its node, names beside the ontology: a type but `owl:Ontology`, what relates
    /// classes, properties or individuals, or the value of an object or a data property.
    /// `o` is `None` for a literal.
    pub(crate) fn describes_an_entity(&self, p: Term, o: Option<Term>) -> bool {
        let Some(o) = o else { return self.has_values(p, Kind::DataProperty) };
        if p == self.v.rdf_type {
            return o != self.v.owl_ontology;
        }
        match self.predicates.get(&p) {
            Some(kind) => !matches!(kind, PredKind::Imports | PredKind::VersionIri),
            None => self.has_values(p, Kind::ObjectProperty),
        }
    }

    /// Whether what stands under `p` is a value of it as a property of `kind`, an
    /// object or a data property: a node for the one, a literal for the other. A strict
    /// reading asks that `p` be of that kind alone, and that a type or an import say so.
    fn has_values(&self, p: Term, kind: Kind) -> bool {
        let (applies, alone) = match kind {
            Kind::ObjectProperty => (self.object_assertion_applies(p), self.object_property_only(p)),
            _ => (self.data_assertion_applies(p), self.data_property_only(p)),
        };
        applies
            && (!crate::io::run_options().strict
                || alone
                    && !self.builtin_annotation_properties.contains(&p)
                    && (self.declared_properties.contains(&(kind, p)) || self.imports_have(p, kind)))
    }

    /// The term the reader takes `t` as: a term of an older vocabulary — OWL
    /// 1.1, DAML+OIL, deprecated OWL 2 names — as the current one.
    pub(crate) fn synonym(&self, t: Term) -> Term {
        self.synonyms.get(&t).copied().unwrap_or(t)
    }

    /// What a statement the document makes about `t` is about, its object a node: the node
    /// of the rule `t` names, where the rule goes by it ([`Self::rules_go_by_node`]).
    pub(crate) fn subject(&self, t: Term) -> Term {
        if self.rules_go_by_node { self.rule_node(t) } else { t }
    }

    /// The node of the rule `t` names, or `t` where it names none.
    pub(crate) fn rule_node(&self, t: Term) -> Term {
        self.remapped.get(&t).copied().unwrap_or(t)
    }

    /// Whether the statement `p o` says that its subject is a rule.
    pub(crate) fn is_a_rule(&self, p: Term, o: Term) -> bool {
        p == self.v.rdf_type && o == self.v.swrl_imp
    }

    pub(crate) fn next_id(&mut self) -> u64 {
        let n = self.next;
        self.next += 1;
        n
    }

    /// The names of the document's terms and the texts of its literals, by
    /// their numbers, without what was filed of them.
    pub(crate) fn into_names(self) -> (Vec<Rc<str>>, Vec<Rc<str>>) {
        (self.terms.names, self.lits.into_iter().map(|l| l.value).collect())
    }

    /// The number the next blank node takes.
    pub(crate) fn next(&self) -> u64 {
        self.next
    }

    /// Number the next blank node `next`: the numbers before it are those of
    /// a document this one imports.
    pub(crate) fn go_on_from(&mut self, next: u64) {
        self.next = next;
    }

    /// File the statement `s p o`.
    pub(crate) fn resource(&mut self, s: Term, p: Term, o: Term) {
        let (s, p, o) = (self.subject(s), self.synonym(p), self.synonym(o));
        self.stream_resource(s, p, o);
    }

    /// File the statement `s p` of the literal: by the subject the reader
    /// takes, the predicate, and the literal, as returned.
    pub(crate) fn literal(
        &mut self,
        s: Term,
        p: Term,
        value: &str,
        lang: Lang,
        datatype: Option<Term>,
    ) -> (Term, Term, Lit) {
        let (s, p) = (self.rule_node(s), self.synonym(p));
        let l = self.lit(value, lang, datatype);
        if p == self.v.rdf_first {
            self.first_lit.insert(s, l);
        } else {
            self.add_lit(s, p, l);
        }
        (s, p, l)
    }

    /// The number of a language tag, whatever letters it is written in.
    pub(crate) fn lang(&mut self, tag: &str) -> Lang {
        let known = self.langs.iter().position(|known| known.eq_ignore_ascii_case(tag));
        known.unwrap_or_else(|| {
            self.langs.push(tag.to_ascii_lowercase().into());
            self.langs.len() - 1
        }) as Lang
    }

    /// The language tag numbered `lang`, where there is one.
    pub(crate) fn tag(&self, lang: Lang) -> Option<&str> {
        Some(&*self.langs[lang as usize]).filter(|tag| !tag.is_empty())
    }

    /// The number of a literal. One with a datatype has no language.
    pub(crate) fn lit(&mut self, value: &str, lang: Lang, datatype: Option<Term>) -> Lit {
        use std::hash::{BuildHasher, Hash, Hasher};
        let (datatype, lang) = match datatype {
            Some(d) => (d, 0),
            None => (self.v.xsd_string, lang),
        };
        let mut key = rustc_hash::FxBuildHasher.build_hasher();
        (value, datatype, lang).hash(&mut key);
        let last = self.lit_ids.entry(key.finish());
        let before = match &last {
            Entry::Occupied(last) => Some(*last.get()),
            Entry::Vacant(_) => None,
        };
        let mut of_the_hash = before;
        while let Some(l) = of_the_hash {
            let known = &self.lits[l as usize];
            if *known.value == *value && known.datatype == datatype && known.lang == lang {
                return l;
            }
            of_the_hash = self.lit_before[l as usize];
        }
        let l = self.lits.len() as Lit;
        last.insert_entry(l);
        self.lit_before.push(before);
        let hash = match (self.tag(lang), datatype == self.v.xsd_string) {
            (None, true) => literal_parts_hash(value, None, None),
            (None, false) => literal_parts_hash(value, Some(self.name(datatype)), None),
            (lang, _) => literal_parts_hash(value, None, lang),
        };
        self.lit_hashes.push(hash);
        self.lits.push(LitKey { value: value.into(), datatype, lang });
        l
    }

    fn stream_resource(&mut self, s: Term, p: Term, o: Term) {
        let v = &self.v;
        let mut consumed = false;
        if p == v.rdf_type {
            if let Some(&kind) = self.builtin_types.get(&o) {
                if self.type_can_stream(kind, s, p) {
                    self.type_handle(kind, s, p, o);
                    consumed = true;
                }
            } else if !self.axiom_types.contains_key(&o) {
                self.individuals.insert(s);
                // A named class, or owl:Thing, types an individual at once.
                self.class_expressions.insert(o);
                let streams = !self.blank(o) && (!self.reserved(o) || o == self.v.owl_thing);
                if streams {
                    self.translate_class(o);
                    self.individual(s);
                    self.consume(s, p, o);
                    consumed = true;
                }
            } else {
                self.axioms.insert(s);
            }
        } else if let Some(&kind) = self.predicates.get(&p) {
            if self.pred_can_stream(kind, s, p, o) {
                self.pred_handle(kind, s, p, o);
                consumed = true;
            }
        }
        if !consumed {
            self.add_res(s, p, o);
        }
    }

    fn type_can_stream(&mut self, kind: TypeKind, s: Term, p: Term) -> bool {
        let named = !self.blank(s);
        match kind {
            TypeKind::Asymmetric | TypeKind::Irreflexive | TypeKind::Reflexive => {
                self.object_properties.insert(s);
                named
            }
            TypeKind::Functional => false,
            TypeKind::InverseFunctional | TypeKind::Transitive => {
                let op = self.v.owl_objectproperty;
                self.handle_resource(s, p, op);
                named
            }
            TypeKind::Symmetric => {
                if named {
                    let op = self.v.owl_objectproperty;
                    self.handle_resource(s, p, op);
                }
                self.object_properties.insert(s);
                named
            }
            _ => true,
        }
    }

    fn type_handle(&mut self, kind: TypeKind, s: Term, p: Term, o: Term) {
        match kind {
            TypeKind::OntologyProperty => {
                self.consume(s, p, o);
                let ap = self.v.owl_annotationproperty;
                self.handle_resource(s, p, ap);
            }
            TypeKind::Asymmetric | TypeKind::Irreflexive | TypeKind::Reflexive | TypeKind::Symmetric => {
                if self.object_properties.contains(&s) {
                    self.translate_property(s);
                    self.consume(s, p, o);
                }
            }
            TypeKind::Class => {
                self.class_expressions.insert(s);
            }
            TypeKind::ObjectProperty => {
                self.object_properties.insert(s);
                self.declared_properties.insert((Kind::ObjectProperty, s));
            }
            TypeKind::DataProperty => {
                self.data_properties.insert(s);
                self.declared_properties.insert((Kind::DataProperty, s));
            }
            TypeKind::Datatype => {
                self.data_ranges.insert(s);
            }
            TypeKind::Functional => {
                if self.object_properties.contains(&s) {
                    self.translate_property(s);
                    self.consume(s, p, o);
                }
                if self.data_properties.contains(&s) {
                    self.consume(s, p, o);
                }
            }
            TypeKind::InverseFunctional => {
                if self.object_properties.contains(&s) {
                    self.translate_property(s);
                    self.consume(s, p, o);
                }
            }
            TypeKind::Transitive => {
                self.translate_property(s);
                self.consume(s, p, o);
            }
            TypeKind::Restriction => {
                self.consume(s, p, o);
                self.restrictions.insert(s);
                self.class_expressions.insert(s);
            }
            TypeKind::List | TypeKind::DeprecatedProperty | TypeKind::Property | TypeKind::SwrlAtomList
            | TypeKind::SwrlBuiltin => {
                self.consume(s, p, o);
            }
            TypeKind::AnnotationProperty => {
                if !self.blank(s) {
                    self.consume(s, p, o);
                }
                self.annotation_properties.insert(s);
                self.declared_properties.insert((Kind::AnnotationProperty, s));
            }
            TypeKind::DeprecatedClass => {
                self.class_expressions.insert(s);
                self.consume(s, p, o);
            }
            TypeKind::Ontology => {
                self.consume(s, p, o);
                self.ontologies.insert(s);
            }
            TypeKind::RdfsClass => {
                self.class_expressions.insert(s);
                self.consume(s, p, o);
                let c = self.v.owl_class;
                self.handle_resource(s, p, c);
            }
            TypeKind::SelfRestriction => {
                self.consume(s, p, o);
                self.restrictions.insert(s);
                let has_self = self.v.owl_hasself;
                let boolean = self.term("http://www.w3.org/2001/XMLSchema#boolean");
                let t = self.lit("true", 0, Some(boolean));
                self.add_lit(s, has_self, t);
            }
            TypeKind::NamedIndividual => {
                self.individuals.insert(s);
            }
            TypeKind::Annotation => {
                self.annotations.insert(s);
            }
            TypeKind::SwrlBuiltinAtom => {
                self.swrl_builtin_atoms.insert(s);
                self.consume(s, p, o);
            }
            TypeKind::SwrlClassAtom => {
                self.swrl_class_atoms.insert(s);
                self.consume(s, p, o);
            }
            TypeKind::SwrlDataRangeAtom => {
                self.swrl_data_range_atoms.insert(s);
                self.consume(s, p, o);
            }
            TypeKind::SwrlDataValuedPropertyAtom => {
                self.consume(s, p, o);
                self.swrl_data_valued_property_atoms.insert(s);
            }
            TypeKind::SwrlDifferentIndividualsAtom => {
                self.swrl_different_from_atoms.insert(s);
                self.consume(s, p, o);
            }
            TypeKind::SwrlImp => {
                let r = self.remap(s);
                self.consume(r, p, o);
                self.swrl_rules.insert_with(r, || ());
            }
            TypeKind::SwrlIndividualPropertyAtom => {
                self.consume(s, p, o);
                self.swrl_individual_property_atoms.insert(s);
            }
            TypeKind::SwrlSameIndividualAtom => {
                self.swrl_same_as_atoms.insert(s);
                self.consume(s, p, o);
            }
            TypeKind::SwrlVariable => {
                self.swrl_variables.insert(s);
                self.consume(s, p, o);
            }
        }
    }

    /// A rule named by an IRI is read as a blank node: one fresh node per IRI.
    fn remap(&mut self, t: Term) -> Term {
        if self.blank(t) {
            return t;
        }
        if let Some(&r) = self.remapped.get(&t) {
            return r;
        }
        let label = format!("_:genid{}", self.next_id());
        let r = self.terms.id(&label);
        self.remapped.insert(t, r);
        r
    }

    fn infer_types(&mut self, s: Term, o: Term) {
        if self.class_expressions.contains(&o) {
            self.class_expressions.insert(s);
        } else if self.data_ranges.contains(&o) {
            self.data_ranges.insert(s);
        } else if self.class_expressions.contains(&s) {
            self.class_expressions.insert(o);
        } else if self.data_ranges.contains(&s) {
            self.data_ranges.insert(o);
        }
    }

    fn both_classes(&self, s: Term, o: Term) -> bool {
        self.class_expressions.contains(&s) && self.class_expressions.contains(&o)
    }

    fn both_data_ranges(&self, s: Term, o: Term) -> bool {
        self.data_ranges.contains(&s) && self.data_ranges.contains(&o)
    }

    fn pred_can_stream(&mut self, kind: PredKind, s: Term, p: Term, o: Term) -> bool {
        let anonymous = self.blank(s) || self.blank(o);
        match kind {
            PredKind::DifferentFrom
            | PredKind::SameAs
            | PredKind::Imports
            | PredKind::Rest
            | PredKind::First
            | PredKind::DeclaredAs
            | PredKind::VersionIri => true,
            PredKind::DisjointUnion | PredKind::HasKey => {
                self.class_expressions.insert(s);
                false
            }
            PredKind::DisjointWith => {
                self.class_expressions.insert(s);
                self.class_expressions.insert(o);
                !anonymous && self.both_classes(s, o)
            }
            PredKind::EquivalentClass => {
                self.infer_types(s, o);
                !anonymous && (self.both_classes(s, o) || self.both_data_ranges(s, o))
            }
            PredKind::EquivalentProperty | PredKind::Domain | PredKind::UnionOf | PredKind::OneOf => false,
            PredKind::Range | PredKind::PropertyDisjointWith => {
                self.infer_types(s, o);
                false
            }
            PredKind::SubClassOf => {
                self.class_expressions.insert(s);
                self.class_expressions.insert(o);
                !anonymous
            }
            PredKind::SubPropertyOf => {
                if self.object_properties.contains(&o) {
                    self.object_properties.insert(s);
                } else if self.data_properties.contains(&o) {
                    self.data_properties.insert(o);
                } else if self.is_annotation_property(o) {
                    self.annotation_properties.insert(s);
                } else if self.object_properties.contains(&s) {
                    self.object_properties.insert(o);
                } else if self.data_properties.contains(&s) {
                    self.data_properties.insert(o);
                } else if self.is_annotation_property(s) {
                    self.annotation_properties.insert(o);
                }
                false
            }
            PredKind::IntersectionOf => {
                if self.class_expressions.contains(&s) {
                    self.class_expressions.insert(o);
                } else if self.class_expressions.contains(&o) {
                    self.class_expressions.insert(s);
                } else if self.data_ranges.contains(&s) {
                    self.data_ranges.insert(o);
                } else if self.data_ranges.contains(&o) {
                    self.data_ranges.insert(s);
                }
                false
            }
            PredKind::ComplementOf => {
                self.class_expressions.insert(s);
                self.class_expressions.insert(o);
                false
            }
            PredKind::SomeValuesFrom => {
                self.some_values_from(s, o);
                false
            }
            PredKind::AllValuesFrom => {
                self.restrictions.insert(s);
                let property = self.resource_object(s, self.v.owl_onproperty, false);
                if let Some(property) = property {
                    if (!self.blank(o) || self.translated_classes.contains(&o)) && self.object_property_only(property) {
                        self.class_expressions.insert(o);
                        self.add_res(s, p, o);
                        self.translate_class(s);
                        return true;
                    }
                }
                false
            }
            PredKind::PropertyChainAxiom => {
                self.object_properties.insert(o);
                false
            }
            PredKind::Annotated => {
                self.annotated.entry(o).or_default().insert_with(s, || ());
                self.annotated_declaration(s);
                false
            }
            PredKind::InverseOf => {
                // A strict reading takes no kind from an inverse.
                let strict = crate::io::run_options().strict;
                for t in [s, o] {
                    if self.object_properties.insert(t) && !self.blank(t) && !strict {
                        self.kind_by_use.insert(t);
                    }
                }
                false
            }
            PredKind::OnProperty => {
                self.restrictions.insert(s);
                false
            }
            PredKind::OnClass => {
                self.class_expressions.insert(o);
                false
            }
            PredKind::OnDataRange => {
                self.data_ranges.insert(o);
                false
            }
            PredKind::DatatypeComplementOf => {
                self.data_ranges.insert(s);
                self.data_ranges.insert(o);
                false
            }
        }
    }

    fn some_values_from(&mut self, s: Term, o: Term) {
        self.restrictions.insert(s);
        if self.data_ranges.contains(&o) {
            if let Some(property) = self.resource_object(s, self.v.owl_onproperty, false) {
                self.data_properties.insert(property);
            }
        }
    }

    /// A reification of an entity declaration declares the entity at once.
    fn annotated_declaration(&mut self, node: Term) {
        let v = &self.v;
        let (ap, at, asrc, ty) = (v.owl_annotatedproperty, v.owl_annotatedtarget, v.owl_annotatedsource, v.rdf_type);
        let entity_types = [
            v.owl_class,
            v.owl_objectproperty,
            v.owl_datatypeproperty,
            v.owl_annotationproperty,
            v.rdfs_datatype,
            v.owl_namedindividual,
        ];
        if self.resource_object(node, ap, false) != Some(ty) {
            return;
        }
        let Some(target) = self.resource_object(node, at, false) else { return };
        let Some(source) = self.resource_object(node, asrc, false) else { return };
        if entity_types.contains(&target) {
            self.handle_resource(source, ty, target);
        }
    }

    // -- what the reader keeps ------------------------------------------------

    /// Whether `t` is a blank node.
    pub(crate) fn blank(&self, t: Term) -> bool {
        self.terms.blank[t as usize]
    }

    fn reserved(&self, t: Term) -> bool {
        self.terms.reserved[t as usize]
    }

    fn add_res(&mut self, s: Term, p: Term, o: Term) {
        if let Some(map) = self.single.get_mut(&p) {
            map.insert(s, o);
            return;
        }
        self.res.insert_with(s, JMap::default).insert_with(p, JMap::default).insert_with(o, || ());
    }

    fn add_lit(&mut self, s: Term, p: Term, l: Lit) {
        self.lit.insert_with(s, JMap::default).insert_with(p, Lits::default).insert(l);
    }

    /// The first object of `s p`, consumed when `consume` says so.
    fn resource_object(&mut self, s: Term, p: Term, consume: bool) -> Option<Term> {
        if let Some(map) = self.single.get_mut(&p) {
            let o = map.get(&s).copied();
            if consume {
                map.remove(&s);
            }
            return o;
        }
        let hashes = &self.terms.hashes;
        let objects = self.res.get_mut(s)?.get_mut(p)?;
        let o = objects.first(hashes)?;
        if consume {
            objects.remove(o);
        }
        Some(o)
    }

    fn literal_object(&mut self, s: Term, p: Term, consume: bool) -> Option<Lit> {
        let map = self.lit.get_mut(s)?;
        let objects = map.get_mut(p)?;
        let l = objects.order(&self.lit_hashes).next()?;
        if consume {
            objects.remove(l);
            if objects.is_empty() {
                map.remove(p);
            }
        }
        Some(l)
    }

    /// [`Self::resource_object`], consumed as a part of the expression `n` is.
    fn definition(&mut self, n: Term, p: Term) -> Option<Term> {
        let o = self.resource_object(n, p, true)?;
        if p == self.v.owl_onproperty && self.annotation_property_only(o) {
            self.annotation_expressions.insert(n);
        }
        self.expressions.insert(n);
        self.definitions.push((n, p, Ok(o)));
        Some(o)
    }

    /// [`Self::definition`], of a node read as a data range.
    fn data_range_definition(&mut self, n: Term, p: Term) -> Option<Term> {
        let o = self.definition(n, p)?;
        if self.blank(n) {
            self.data_range_expressions.insert(n);
        }
        Some(o)
    }

    /// [`Self::literal_object`], consumed as a part of the expression `n` is.
    fn literal_definition(&mut self, n: Term, p: Term) -> Option<Lit> {
        let l = self.literal_object(n, p, true)?;
        self.expressions.insert(n);
        self.definitions.push((n, p, Err(l)));
        Some(l)
    }

    /// Consume the statement `s p o`.
    fn consume(&mut self, s: Term, p: Term, o: Term) {
        if let Some(map) = self.single.get_mut(&p) {
            map.remove(&s);
            return;
        }
        if let Some(objects) = self.res.get_mut(s).and_then(|m| m.get_mut(p)) {
            objects.remove(o);
        }
    }

    fn consume_literal(&mut self, s: Term, p: Term, l: Lit) {
        let Some(map) = self.lit.get_mut(s) else { return };
        let Some(objects) = map.get_mut(p) else { return };
        if objects.items.contains(&l) {
            objects.remove(l);
            if objects.is_empty() {
                map.remove(p);
                if map.is_empty() {
                    self.lit.remove(s);
                }
            }
        }
    }

    fn has_predicate(&self, s: Term, p: Term) -> bool {
        if let Some(map) = self.single.get(&p) {
            return map.contains_key(&s);
        }
        self.res.get(s).is_some_and(|m| m.contains(p)) || self.lit.get(s).is_some_and(|m| m.contains(p))
    }

    /// The predicates `s` has statements under, in the order a hash set
    /// filled with them iterates.
    fn predicates_of(&self, s: Term) -> Keys {
        let mut set: JMap<()> = JMap::default();
        if let Some(m) = self.res.get(s) {
            for p in m.order(&self.terms.hashes) {
                set.insert_with(p, || ());
            }
        }
        if let Some(m) = self.lit.get(s) {
            for p in m.order(&self.terms.hashes) {
                set.insert_with(p, || ());
            }
        }
        set.order(&self.terms.hashes)
    }

    fn is_annotation_property(&self, t: Term) -> bool {
        self.annotation_properties.contains(&t) || self.builtin_annotation_properties.contains(&t)
    }

    fn object_property_only(&self, t: Term) -> bool {
        self.object_properties.contains(&t) && !self.data_properties.contains(&t) && !self.annotation_properties.contains(&t)
    }

    fn data_property_only(&self, t: Term) -> bool {
        self.data_properties.contains(&t) && !self.object_properties.contains(&t) && !self.annotation_properties.contains(&t)
    }

    fn annotation_property_only(&self, t: Term) -> bool {
        self.annotation_properties.contains(&t) && !self.object_properties.contains(&t) && !self.data_properties.contains(&t)
    }

    /// Whether `p` is a predicate that states a cardinality.
    fn is_cardinality(&self, p: Term) -> bool {
        self.object_cardinalities.iter().any(|(cardinality, ..)| *cardinality == p)
    }

    /// Whether a blank node a statement under `p` names, its subject or its object,
    /// is an individual there and no class expression.
    pub(crate) fn is_about_individuals(&self, p: Term) -> bool {
        let v = &self.v;
        ![v.swrl_classpredicate, v.swrl_datarange].contains(&p)
            && (self.is_general(p) || self.is_cardinality(p) || [v.owl_sameas, v.owl_differentfrom].contains(&p))
    }

    /// Whether the statement `s p` of `o` says what restriction the node `s` is:
    /// a type of the built-in vocabulary, the property or the filler.
    pub(crate) fn describes_restriction(&self, p: Term, o: Term) -> bool {
        let v = &self.v;
        [v.owl_onproperty, v.owl_onclass, v.owl_ondatarange].contains(&p) || self.is_builtin_type(p, o)
    }

    /// Whether the statement `p` of `o` is a type of the built-in vocabulary.
    pub(crate) fn is_builtin_type(&self, p: Term, o: Term) -> bool {
        p == self.v.rdf_type && self.builtin_types.contains_key(&o)
    }

    /// Whether the statement `p` of `o`, or of a literal, says of a blank node what
    /// expression, cell of a list, class, property or datatype it is, or relates it as one.
    pub(crate) fn describes_an_expression(&self, p: Term, o: Option<Term>) -> bool {
        let v = &self.v;
        if p == v.rdf_type {
            return o.and_then(|o| self.builtin_types.get(&o)).is_some_and(|kind| {
                use TypeKind::*;
                matches!(
                    kind,
                    Class | RdfsClass | DeprecatedClass | Restriction | SelfRestriction | Datatype | List | Property
                        | ObjectProperty | DataProperty | AnnotationProperty | OntologyProperty | DeprecatedProperty
                        | Functional | InverseFunctional | Transitive | Symmetric | Asymmetric | Reflexive | Irreflexive
                )
            });
        }
        [v.owl_hasvalue, v.owl_hasself, v.owl_ondatatype, v.owl_withrestrictions].contains(&p)
            || self.is_cardinality(p)
            || self.facets.contains(&p)
            || self.predicates.get(&p).is_some_and(|kind| {
                use PredKind::*;
                !matches!(kind, SameAs | DifferentFrom | Imports | VersionIri | DeclaredAs | Annotated)
            })
    }

    /// Whether the statement `p` of `o` says something of a class or a property that its
    /// subject may be as an expression, and is no part of the expression.
    fn relates_expressions(&self, p: Term, o: Term) -> bool {
        use {PredKind::*, TypeKind::*};
        if p == self.v.rdf_type {
            return self.builtin_types.get(&o).is_some_and(|kind| {
                matches!(kind, Functional | InverseFunctional | Transitive | Symmetric | Asymmetric | Reflexive | Irreflexive)
            });
        }
        self.relates_properties(p)
            || matches!(self.predicates.get(&p), Some(SubClassOf | EquivalentClass | DisjointWith | Domain | Range))
    }

    /// Whether a statement under `p` relates its subject to its object as properties.
    pub(crate) fn relates_properties(&self, p: Term) -> bool {
        use PredKind::*;
        matches!(self.predicates.get(&p), Some(InverseOf | EquivalentProperty | PropertyDisjointWith | SubPropertyOf))
    }

    /// Whether the statement `s p o`, which nothing is read from, says nothing to the reader
    /// either and keeps it from the rest of what is said of a blank node: it is about one,
    /// or relates a property to one. The parts of an axiom node are read, and so is a header.
    pub(crate) fn is_in_the_way(&self, s: Term, p: Term, o: Result<Term, Lit>) -> bool {
        let v = &self.v;
        if !self.blank(s) {
            return self.relates_properties(p) && o.is_ok_and(|o| self.blank(o));
        }
        let part = matches!(self.predicates.get(&p), Some(PredKind::Annotated))
            || [
                v.rdf_type,
                v.owl_sourceindividual,
                v.owl_assertionproperty,
                v.owl_targetindividual,
                v.owl_targetvalue,
                v.owl_members,
                v.owl_distinctmembers,
            ]
            .contains(&p);
        !self.is_ontology(s) && !(self.is_a_block(s) && part)
    }

    /// Whether the statement `s p` names a part of an axiom node, and `s` is none.
    pub(crate) fn is_a_part_of_no_block(&self, s: Term, p: Term) -> bool {
        matches!(self.predicates.get(&p), Some(PredKind::Annotated)) && !self.is_a_block(s)
    }

    /// Whether the statement `p` of `o` says of an axiom node what axiom it states, or
    /// that it states one.
    pub(crate) fn states_an_axiom(&self, p: Term, o: Option<Term>) -> bool {
        let v = &self.v;
        if p == v.rdf_type {
            return o.is_some_and(|o| self.axiom_types.contains_key(&o) || o == v.owl_annotation);
        }
        [
            v.owl_annotatedsource,
            v.owl_annotatedproperty,
            v.owl_annotatedtarget,
            v.owl_sourceindividual,
            v.owl_assertionproperty,
            v.owl_targetindividual,
            v.owl_targetvalue,
            v.owl_members,
            v.owl_distinctmembers,
        ]
        .contains(&p)
    }

    /// Whether the statement `p` of `o` says that its subject is a cell of a list.
    pub(crate) fn describes_a_cell(&self, p: Term, o: Option<Term>) -> bool {
        [self.v.rdf_first, self.v.rdf_rest].contains(&p) || p == self.v.rdf_type && o == Some(self.v.rdf_list)
    }

    /// Whether the object of a statement under `p` is a list.
    pub(crate) fn has_a_list(&self, p: Term) -> bool {
        let v = &self.v;
        [
            v.rdf_rest,
            v.owl_members,
            v.owl_distinctmembers,
            v.owl_intersectionof,
            v.owl_unionof,
            v.owl_oneof,
            v.owl_disjointunionof,
            v.owl_haskey,
            v.owl_propertychainaxiom,
            v.owl_propertychain,
            v.owl_withrestrictions,
        ]
        .contains(&p)
    }

    /// Whether a statement under `p` states an axiom of the members of the list that is its
    /// object, and of no expression that the list is of.
    pub(crate) fn is_of_a_list(&self, p: Term) -> bool {
        [self.v.owl_propertychainaxiom, self.v.owl_disjointunionof, self.v.owl_haskey].contains(&p)
    }

    /// Whether the document types `t` as a node that states an axiom or an annotation, as
    /// `owl:Axiom` is.
    pub(crate) fn is_a_block(&self, t: Term) -> bool {
        self.axioms.contains(&t) || self.annotations.contains(&t)
    }

    /// Whether the statement `p` of `o` says that its subject is an individual of `o`.
    pub(crate) fn types_an_individual(&self, p: Term, o: Term) -> bool {
        p == self.v.rdf_type && !self.builtin_types.contains_key(&o) && !self.axiom_types.contains_key(&o)
    }

    /// Whether the statement `p o` types its subject `owl:NamedIndividual`.
    pub(crate) fn is_named_individual(&self, p: Term, o: Term) -> bool {
        p == self.v.rdf_type && o == self.v.owl_namedindividual
    }

    /// Whether the object of a statement under `p` is an individual where it is a blank
    /// node, and no expression.
    pub(crate) fn has_an_individual(&self, p: Term) -> bool {
        let v = &self.v;
        let of_a_rule = [SWRL, SWRLB].iter().any(|ns| self.name(p).starts_with(ns));
        self.is_general(p) && !of_a_rule
            || [
                v.owl_sameas,
                v.owl_differentfrom,
                v.owl_hasvalue,
                v.owl_sourceindividual,
                v.owl_targetindividual,
                v.swrl_argument1,
                v.swrl_argument2,
            ]
            .contains(&p)
    }

    /// Whether `s p o` is of a form that states something and does not: it relates no
    /// two properties ([`Self::relates_nothing`]), or it has an IRI or a blank node
    /// under a property of [`Self::is_ordinary`] that is no object property.
    fn states_nothing(&self, s: Term, p: Term, o: Term) -> bool {
        self.relates_nothing(s, p, o) || self.is_ordinary(p) && !self.object_assertion_applies(p)
    }

    /// Whether `p`, of the OWL, RDF, RDFS or XSD vocabulary, says nothing there of what
    /// its subject is, as `rdf:value` and `rdf:_1` do not: a literal under it is an
    /// annotation or a value, as it is under a property of the document's own.
    pub(crate) fn is_ordinary(&self, p: Term) -> bool {
        use horned_owl::vocab::Vocab;
        self.reserved(p)
            && !self.builtin_annotation_properties.contains(&p)
            && !self.predicates.contains_key(&p)
            && matches!(Vocab::lookup(self.name(p)), None | Some(Vocab::XSD(_) | Vocab::Namespace(_)))
    }

    /// Whether `s p o` would relate two properties and does not: a statement of
    /// equivalent or disjoint properties, one of them for annotations or of a kind
    /// its range or its inverse alone says, that are neither both object properties
    /// nor both data properties. Two properties are equivalent or disjoint as object or
    /// as data properties.
    fn relates_nothing(&self, s: Term, p: Term, o: Term) -> bool {
        [self.v.owl_equivalentproperty, self.v.owl_propertydisjointwith].contains(&p)
            && (self.is_annotation_property(s)
                || self.is_annotation_property(o)
                || self.kind_by_use.contains(&s)
                || self.kind_by_use.contains(&o))
            && !(self.object_properties.contains(&s) && self.object_properties.contains(&o))
            && !(self.data_properties.contains(&s) && self.data_properties.contains(&o))
    }

    /// Whether `p` is one of the annotation properties no document has to declare.
    pub(super) fn annotates_by_itself(&self, p: Term) -> bool {
        self.builtin_annotation_properties.contains(&p)
    }

    /// Whether `t` is of the OWL, RDF, RDFS, XSD or SWRL vocabulary.
    pub(super) fn is_of_the_vocabulary(&self, t: Term) -> bool {
        self.reserved(t) || self.name(t).starts_with(SWRL) || self.name(t).starts_with(SWRLB)
    }

    fn class_lax(&self, t: Term) -> bool {
        self.class_expressions.contains(&t) || (self.parsed_all && !self.data_ranges.contains(&t))
    }

    fn data_range_lax(&self, t: Term) -> bool {
        self.parsed_all && self.data_ranges.contains(&t)
    }

    fn is_general(&self, p: Term) -> bool {
        let name = self.name(p);
        !self.reserved(p)
            || self.builtin_annotation_properties.contains(&p)
            || name.starts_with(SWRL)
            || name.starts_with(SWRLB)
    }

    // -- naming ---------------------------------------------------------------

    /// The individual a node names: a blank node takes the next number the
    /// first time it is met.
    fn individual(&mut self, t: Term) {
        if !self.blank(t) || self.named.contains_key(&t) {
            return;
        }
        let n = self.next_id();
        self.named.insert(t, n);
        if self.trace {
            eprintln!("MINT _:genid{n} for {}", self.name(t));
        }
    }

    // -- translating a statement ----------------------------------------------

    /// Translate the statement `s p o` wherever it is met after the parse.
    fn handle_resource(&mut self, s: Term, p: Term, o: Term) {
        if p == self.v.rdf_type {
            if let Some(&kind) = self.builtin_types.get(&o) {
                self.type_handle(kind, s, p, o);
            } else if !self.axiom_types.contains_key(&o) {
                self.individual(s);
                self.translate_class(o);
                self.about_expressions(s, p, o);
                // The reader knows no class by a word of OWL's vocabularies, as
                // `rdf:Statement`.
                let known = self.blank(o) || !self.reserved(o) || [self.v.owl_thing, self.v.owl_nothing].contains(&o);
                if self.blank(s) && !known && !crate::io::run_options().strict {
                    self.keep(s, p, Kind::Class, Ok(o));
                }
                self.consume(s, p, o);
            }
            return;
        }
        if let Some(&kind) = self.predicates.get(&p) {
            if self.pred_can_handle(kind, s, o) {
                self.pred_handle(kind, s, p, o);
                return;
            }
        }
        if self.object_assertion_applies(p) {
            self.object_assertion(s, p, o);
        } else if self.annotation_assertion_applies(s, p) {
            self.annotation_assertion(s, p, o);
        }
    }

    fn object_assertion_applies(&self, p: Term) -> bool {
        self.object_properties.contains(&p) && !self.annotation_property_only(p)
    }

    fn object_assertion(&mut self, s: Term, p: Term, o: Term) {
        if self.object_properties.contains(&p) {
            self.consume(s, p, o);
            self.translate_property(p);
            self.individual(s);
            self.individual(o);
            self.assert_of_a_block(s, p, Ok(o));
            self.assert(s, p, Kind::ObjectProperty, Ok(o));
        }
    }

    fn annotation_assertion_applies(&self, s: Term, p: Term) -> bool {
        !self.is_a_block(s)
            && (self.builtin_annotation_properties.contains(&p) || !self.reserved(p))
    }

    fn annotation_assertion(&mut self, s: Term, p: Term, o: Term) {
        // The value is named before the subject.
        self.individual(o);
        self.individual(s);
        if !self.ontologies.contains(&s) {
            self.assert(s, p, Kind::AnnotationProperty, Ok(o));
        }
        self.consume(s, p, o);
    }

    /// Keep the statement `s p` of `value`, read as an assertion about `s`, where it is one
    /// of [`Names::assertions`].
    fn assert(&mut self, s: Term, p: Term, kind: Kind, value: Result<Term, Lit>) {
        if self.is_asserted(s, p) {
            self.keep(s, p, kind, value);
        }
    }

    fn keep(&mut self, s: Term, p: Term, kind: Kind, value: Result<Term, Lit>) {
        // One that a block annotates stands for the bare one the statement itself makes.
        let annotations = std::mem::take(&mut self.pending);
        if !annotations.is_empty() {
            self.assertions.retain(|a| {
                !a.annotations.is_empty() || (a.subject, a.property, a.kind, a.value) != (s, p, kind, value)
            });
        }
        self.idle_blocks.extend(self.block);
        self.assertions.push(Assertion { subject: s, property: p, kind, value, annotations });
    }

    /// Whether a statement `s p` that is read as an assertion about `s` is one of
    /// [`Names::assertions`]: one that says elsewhere what a node is. It is one an atom or a
    /// side of a rule is read by, or is about an atom; it has one of OWL's own annotation
    /// properties and is about a blank node; or it has another word that OWL gives a use, and
    /// no expression is read from its subject. A cardinality of a node that restricts an
    /// annotation property is one beside an expression, and so is a facet, which no
    /// restriction of a datatype is read by.
    fn is_asserted(&self, s: Term, p: Term) -> bool {
        if self.builtin_annotation_properties.contains(&p) {
            return self.is_atom(s) || self.blank(s) && self.name(p).starts_with(OWL);
        }
        if crate::io::run_options().strict {
            return false;
        }
        if self.is_of_a_rule(s, p) {
            return true;
        }
        if self.facets.contains(&p) {
            return self.blank(s);
        }
        self.reserved(p)
            && !self.is_ordinary(p)
            && (!self.expressions.contains(&s) || self.is_cardinality(p) && self.annotation_expressions.contains(&s))
    }

    /// Whether a statement `s p` is one of those an atom or a side of a rule is read by, or
    /// is about an atom.
    fn is_of_a_rule(&self, s: Term, p: Term) -> bool {
        self.name(p).starts_with(SWRL) || self.is_atom(s)
    }

    /// Whether the document types `t` as an atom of a rule.
    fn is_atom(&self, t: Term) -> bool {
        [
            &self.swrl_builtin_atoms,
            &self.swrl_class_atoms,
            &self.swrl_data_range_atoms,
            &self.swrl_data_valued_property_atoms,
            &self.swrl_individual_property_atoms,
            &self.swrl_same_as_atoms,
            &self.swrl_different_from_atoms,
        ]
        .iter()
        .any(|atoms| atoms.contains(&t))
    }

    /// Take down the assertion `s p` of `value`, if it is about a blank axiom node.
    fn assert_of_a_block(&mut self, s: Term, p: Term, value: Result<Term, Lit>) {
        if self.blank(s) && self.is_a_block(s) {
            self.block_assertions.insert((s, p, value));
        }
    }

    fn data_assertion(&mut self, s: Term, p: Term, l: Lit) {
        self.individual(s);
        self.assert_of_a_block(s, p, Err(l));
        self.assert(s, p, Kind::DataProperty, Err(l));
        self.consume_literal(s, p, l);
    }

    fn handle_literal(&mut self, s: Term, p: Term, l: Lit) {
        if self.data_assertion_applies(p) {
            self.data_assertion(s, p, l);
        } else if p == self.v.rdf_first {
            self.first_lit.insert(s, l);
            self.consume_literal(s, p, l);
        } else if self.annotation_literal_applies(s, p) {
            self.annotation_literal(s, p, l);
        }
    }

    fn data_assertion_applies(&self, p: Term) -> bool {
        self.data_properties.contains(&p) && !self.is_annotation_property(p)
    }

    fn annotation_literal_applies(&self, s: Term, p: Term) -> bool {
        if self.is_a_block(s) {
            return false;
        }
        if self.is_annotation_property(p) {
            return true;
        }
        if !self.blank(s) {
            return self.class_lax(s)
                || self.data_range_lax(s)
                || self.object_properties.contains(&s)
                || self.data_properties.contains(&s);
        }
        true
    }

    fn annotation_literal(&mut self, s: Term, p: Term, l: Lit) {
        self.individual(s);
        let cardinality = self.blank(s) && self.is_cardinality(p);
        if cardinality {
            let on = self.resource_object(s, self.v.owl_onproperty, false);
            if on.is_some_and(|property| self.annotation_property_only(property)) {
                self.annotation_restrictions.insert(s);
                self.annotation_expressions.insert(s);
            }
        }
        if self.ontologies.contains(&s) {
            let first = self.annotated_ontologies.insert(s);
            self.translate_annotations(s);
            if !first {
                let copy = match self.block {
                    Some(b) => HeaderCopy::Block(self.name(b).to_string()),
                    None => HeaderCopy::Statement(s, p, l),
                };
                self.header_copies.push(copy);
            }
        } else {
            self.assert(s, p, Kind::AnnotationProperty, Err(l));
        }
        if (cardinality || self.facets.contains(&p)) && self.is_asserted(s, p) {
            self.annotated_nodes.insert(s);
        }
        self.consume_literal(s, p, l);
    }

    fn pred_can_handle(&mut self, kind: PredKind, s: Term, o: Term) -> bool {
        match kind {
            PredKind::VersionIri => return true,
            PredKind::OnClass | PredKind::OnDataRange | PredKind::DatatypeComplementOf => return false,
            _ => {}
        }
        self.infer_types(s, o);
        match kind {
            PredKind::DisjointUnion => !self.blank(s) && self.class_expressions.contains(&s),
            PredKind::DisjointWith | PredKind::SubClassOf => self.both_classes(s, o),
            PredKind::EquivalentClass => {
                self.infer_types(s, o);
                self.both_classes(s, o) || self.both_data_ranges(s, o)
            }
            PredKind::IntersectionOf | PredKind::UnionOf | PredKind::ComplementOf | PredKind::OneOf => !self.blank(s),
            PredKind::PropertyDisjointWith => {
                self.infer_types(s, o);
                (self.object_properties.contains(&s) && self.object_properties.contains(&o))
                    || (self.data_properties.contains(&s) && self.data_properties.contains(&o))
            }
            PredKind::InverseOf => self.object_properties.contains(&s) && self.object_properties.contains(&o),
            _ => true,
        }
    }

    fn pred_handle(&mut self, kind: PredKind, s: Term, p: Term, o: Term) {
        match kind {
            PredKind::DifferentFrom | PredKind::SameAs => {
                self.individual(s);
                self.individual(o);
                self.consume(s, p, o);
            }
            PredKind::DisjointUnion => {
                if !self.blank(s) {
                    self.translate_class(s);
                    self.translate_class_list(o);
                    self.about_expressions(s, p, o);
                    self.consume(s, p, o);
                }
            }
            PredKind::DisjointWith => {
                self.translate_class(s);
                self.translate_class(o);
                self.about_expressions(s, p, o);
                self.consume(s, p, o);
            }
            PredKind::EquivalentClass => {
                if self.class_lax(s) && self.class_lax(o) {
                    if !self.blank(s) {
                        self.equivalent_as_classes.insert((s, o));
                    }
                    self.translate_class(s);
                    self.translate_class(o);
                    self.about_expressions(s, p, o);
                    self.consume(s, p, o);
                } else if self.data_ranges.contains(&s) || self.data_ranges.contains(&o) {
                    if !self.blank(s) {
                        self.equivalent_as_datatypes.insert((s, o));
                    }
                    self.translate_data_range(o);
                    self.about_expressions(s, p, o);
                    self.consume(s, p, o);
                }
            }
            PredKind::EquivalentProperty => {
                self.relate(false, s, o);
                if self.object_properties.contains(&s) && self.object_properties.contains(&o) {
                    self.translate_property(s);
                    self.translate_property(o);
                    self.about_expressions(s, p, o);
                    self.consume(s, p, o);
                }
                if self.data_properties.contains(&s) && self.data_properties.contains(&o) {
                    self.consume(s, p, o);
                }
            }
            PredKind::Domain => {
                let kind = if self.object_properties.contains(&s) {
                    self.translate_property(s);
                    self.translate_class(o);
                    Kind::ObjectProperty
                } else if self.data_properties.contains(&s) {
                    self.translate_class(o);
                    Kind::DataProperty
                } else {
                    if !self.is_annotation_property(s) && self.annotation_properties.insert(s) && !self.blank(s) {
                        self.property_kinds.push(PropertyKind { property: s, kind: Kind::AnnotationProperty, declared: false });
                    }
                    Kind::AnnotationProperty
                };
                if kind != Kind::AnnotationProperty {
                    self.about_expressions(s, p, o);
                }
                self.sides.push(Side { property: s, range: false, object: o, kind });
                self.of_a_property(s, p, o);
            }
            PredKind::Range => self.range(s, p, o),
            PredKind::SubClassOf => {
                if self.class_lax(s) && self.class_lax(o) {
                    self.translate_class(s);
                    self.translate_class(o);
                    self.about_expressions(s, p, o);
                    self.consume(s, p, o);
                }
            }
            PredKind::SubPropertyOf => self.sub_property(s, p, o),
            PredKind::Imports => {
                self.consume(s, p, o);
                self.ontologies.insert(s);
                self.ontologies.insert(o);
            }
            PredKind::IntersectionOf | PredKind::UnionOf | PredKind::ComplementOf | PredKind::OneOf => {
                self.consume(s, p, o);
                let data = self.defines_a_datatype(s, p, o);
                let literals = kind == PredKind::OneOf && self.cells(o).iter().any(|cell| self.first_lit.contains_key(cell));
                let block = self.block;
                self.named_definitions.push(NamedDefinition { name: s, connective: p, object: o, block, literals, data });
                self.translate_class(s);
                match (kind, data) {
                    (PredKind::IntersectionOf | PredKind::UnionOf, true) => self.translate_list(o, Item::DataRange),
                    (PredKind::ComplementOf, true) => self.translate_data_range(o),
                    (_, true) => self.translate_list(o, Item::Ignore),
                    (PredKind::IntersectionOf | PredKind::UnionOf, false) => self.translate_class_list(o),
                    (PredKind::ComplementOf, false) => self.translate_class(o),
                    (_, false) => self.translate_individual_list(o),
                }
            }
            PredKind::SomeValuesFrom => self.some_values_from(s, o),
            PredKind::Rest => {
                if o != self.v.rdf_nil {
                    self.rest.insert(s, o);
                }
                self.consume(s, p, o);
            }
            PredKind::First => {
                self.first_res.insert(s, o);
                self.consume(s, p, o);
            }
            PredKind::HasKey => {
                if self.class_expressions.contains(&s) {
                    self.consume(s, p, o);
                    self.translate_class(s);
                    self.translate_list(o, Item::Key);
                    self.about_expressions(s, p, o);
                }
            }
            PredKind::VersionIri => self.consume(s, p, o),
            PredKind::PropertyChainAxiom => {
                self.translate_property(s);
                self.translate_list(o, Item::ObjectProperty);
                self.about_expressions(s, p, o);
                self.of_a_property(s, p, o);
            }
            PredKind::PropertyDisjointWith => {
                self.relate(true, s, o);
                if self.data_properties.contains(&s) && self.data_properties.contains(&o) {
                    self.consume(s, p, o);
                }
                if self.object_properties.contains(&s) && self.object_properties.contains(&o) {
                    self.translate_property(s);
                    self.translate_property(o);
                    self.about_expressions(s, p, o);
                    self.consume(s, p, o);
                }
            }
            PredKind::InverseOf => {
                if self.inverse_axioms && self.object_properties.contains(&s) && self.object_properties.contains(&o) {
                    self.translate_property(s);
                    self.translate_property(o);
                    self.consume(s, p, o);
                }
            }
            PredKind::DeclaredAs
            | PredKind::AllValuesFrom
            | PredKind::Annotated
            | PredKind::OnProperty
            | PredKind::OnClass
            | PredKind::OnDataRange
            | PredKind::DatatypeComplementOf => {}
        }
    }

    /// Whether the statement `s p o`, which defines the name `s` by a connective, defines a
    /// datatype: the document does not have `s` as a class alone, and the definition holds
    /// a literal or another thing that only a data range holds.
    fn defines_a_datatype(&mut self, s: Term, p: Term, o: Term) -> bool {
        if self.class_expressions.contains(&s) && !self.data_ranges.contains(&s) {
            return false;
        }
        let v = &self.v;
        let (complement, one_of) = (v.owl_complementof, v.owl_oneof);
        let lists = [v.owl_intersectionof, v.owl_unionof, one_of];
        let of_data = [v.owl_ondatatype, v.owl_datatypecomplementof];
        let on_property = v.owl_onproperty;
        let mut seen = HashSet::default();
        let mut within = vec![(p, o)];
        let mut data = false;
        while let Some((connective, object)) = within.pop() {
            let members = if connective == complement {
                vec![object]
            } else {
                let cells = self.cells(object);
                data |= connective == one_of && cells.iter().any(|cell| self.first_lit.contains_key(cell));
                cells.iter().filter_map(|cell| self.first_res.get(cell)).copied().collect()
            };
            for member in members {
                if connective == one_of || !self.blank(member) || !seen.insert(member) {
                    continue;
                }
                if self.has_predicate(member, on_property) {
                    return false;
                }
                data |= of_data.iter().any(|p| self.has_predicate(member, *p));
                for connective in lists.into_iter().chain([complement]) {
                    within.extend(self.resource_object(member, connective, false).map(|object| (connective, object)));
                }
            }
        }
        data
    }

    /// Take down that the statement `s p o` was read as an axiom about expressions, if one of
    /// them is a blank node ([`Names::of_expressions`]).
    fn about_expressions(&mut self, s: Term, p: Term, o: Term) {
        if self.blank(s) || self.blank(o) {
            self.of_expressions.push(OfExpressions { statement: (s, p, o), annotations: self.pending.clone() });
        }
    }

    fn range(&mut self, s: Term, p: Term, o: Term) {
        let kind = if self.object_property_only(s) && self.class_expressions.contains(&o) {
            Kind::ObjectProperty
        } else if self.data_property_only(s) && self.data_ranges.contains(&o) {
            Kind::DataProperty
        } else if self.is_annotation_property(s) && !self.blank(o) {
            Kind::AnnotationProperty
        } else if self.class_lax(o) {
            self.kind_by_range(s, Kind::ObjectProperty);
            Kind::ObjectProperty
        } else if self.data_range_lax(o) {
            self.kind_by_range(s, Kind::DataProperty);
            Kind::DataProperty
        } else if self.object_properties.contains(&s) {
            Kind::ObjectProperty
        } else if self.data_properties.contains(&s) {
            Kind::DataProperty
        } else {
            self.annotation_properties.insert(s);
            Kind::AnnotationProperty
        };
        match kind {
            Kind::ObjectProperty => {
                self.translate_property(s);
                self.translate_class(o);
                self.about_expressions(s, p, o);
            }
            Kind::DataProperty => {
                self.translate_data_range(o);
                self.about_expressions(s, p, o);
            }
            _ => {}
        }
        self.sides.push(Side { property: s, range: true, object: o, kind });
        self.of_a_property(s, p, o);
    }

    /// Take down the kinds the properties of a statement `s p o` that they are
    /// equivalent or disjoint have in common.
    fn relate(&mut self, disjoint: bool, s: Term, o: Term) {
        let both = |of: &HashSet<Term>| of.contains(&s) && of.contains(&o);
        let (object, data) = (both(&self.object_properties), both(&self.data_properties));
        if (object || data) && !self.blank(s) && !self.blank(o) {
            self.related.push(Related { disjoint, properties: vec![s, o], object, data });
        }
    }

    /// Consume the statement `s p o`, which is about the property `s`.
    fn of_a_property(&mut self, s: Term, p: Term, o: Term) {
        let sup = (p == self.v.rdfs_subpropertyof).then_some(o);
        if let Some(node) = [Some(s), sup].into_iter().flatten().find(|t| self.blank(*t)) {
            self.of_blank_properties.push((node, (s, p, o)));
        }
        self.consume(s, p, o);
    }

    /// Take the property `s` for one of `kind`, which its range is of. A strict
    /// reading takes no kind from a range.
    fn kind_by_range(&mut self, s: Term, kind: Kind) {
        let known = match kind {
            Kind::ObjectProperty => &mut self.object_properties,
            _ => &mut self.data_properties,
        };
        if known.insert(s) && !self.blank(s) && !crate::io::run_options().strict {
            self.kind_by_use.insert(s);
        }
    }

    fn sub_property(&mut self, s: Term, p: Term, o: Term) {
        let (chain, first) = (self.v.owl_propertychain, self.v.rdf_first);
        if self.has_predicate(s, chain) {
            if let Some(list) = self.resource_object(s, chain, true) {
                self.translate_list(list, Item::ObjectProperty);
            }
            self.translate_property(o);
            self.consume(s, p, o);
        } else if self.has_predicate(s, first) {
            self.translate_list(s, Item::ObjectProperty);
            self.translate_property(o);
            self.consume(s, p, o);
        } else {
            let both = |of: &HashSet<Term>| of.contains(&s) && of.contains(&o);
            let kind = if both(&self.object_properties) {
                Kind::ObjectProperty
            } else if both(&self.data_properties) {
                Kind::DataProperty
            } else if self.object_properties.contains(&o) {
                Kind::ObjectProperty
            } else if self.data_properties.contains(&o) {
                Kind::DataProperty
            } else {
                Kind::AnnotationProperty
            };
            if kind == Kind::ObjectProperty {
                self.translate_property(s);
                self.translate_property(o);
            }
            if !self.blank(s) && !self.blank(o) {
                self.sub_properties.push(SubProperty { sub: s, sup: o, kind });
            }
            self.about_expressions(s, p, o);
            self.of_a_property(s, p, o);
        }
    }

    /// The kinds of property the named nodes are by what is read so far. A strict
    /// reading has those the document or an import declares them, and no other.
    fn kinds_so_far(&self) -> Vec<PropertyKind> {
        let strict = crate::io::run_options().strict;
        let mut kinds = Vec::new();
        for (kind, of) in [
            (Kind::ObjectProperty, &self.object_properties),
            (Kind::DataProperty, &self.data_properties),
            (Kind::AnnotationProperty, &self.annotation_properties),
        ] {
            for &property in of.iter().filter(|t| !self.blank(**t)) {
                let declared = self.declared_properties.contains(&(kind, property));
                if !strict || declared || self.imports_have(property, kind) {
                    kinds.push(PropertyKind { property, kind, declared });
                }
            }
        }
        kinds.sort_unstable_by_key(|k| (k.kind, k.property));
        kinds
    }

    // -- the end of the document ----------------------------------------------

    pub(crate) fn end(&mut self) -> Names {
        if self.trace {
            eprintln!("END-MODEL");
        }
        self.parsed_all = true;
        for rule in self.swrl_rules.order(&self.terms.hashes) {
            self.translate_rule(rule);
        }
        let range = self.v.rdfs_range;
        // Ranges first, every statement inferring its terms' kinds on the way.
        self.each_resource(|this, s, p, o| {
            this.infer_types(s, o);
            if p == range {
                this.range(s, p, o);
            }
        });
        // Property assertions and annotations.
        self.each_resource(|this, s, p, o| {
            if this.is_general(p) {
                if this.object_assertion_applies(p) {
                    this.object_assertion(s, p, o);
                } else if this.annotation_assertion_applies(s, p) {
                    this.annotation_assertion(s, p, o);
                }
            }
        });
        self.each_literal(|this, s, p, l| {
            if this.is_general(p) {
                if this.data_assertion_applies(p) {
                    this.data_assertion(s, p, l);
                } else if p == this.v.rdf_first {
                    this.first_lit.insert(s, l);
                    this.consume_literal(s, p, l);
                } else if this.annotation_literal_applies(s, p) {
                    this.annotation_literal(s, p, l);
                }
            }
        });
        self.property_kinds = self.kinds_so_far();
        // The axiom nodes.
        let ty = self.v.rdf_type;
        self.each_resource(|this, s, p, o| {
            if p == ty {
                if let Some(&kind) = this.axiom_types.get(&o) {
                    this.axiom_node(kind, s, p, o);
                }
            }
        });
        // Everything left.
        self.each_resource(|this, s, p, o| this.handle_resource(s, p, o));
        self.each_literal(|this, s, p, l| this.handle_literal(s, p, l));
        self.inverse_axioms = true;
        let inverse = self.v.owl_inverseof;
        self.each_resource(|this, s, p, o| {
            if p == inverse && this.object_properties.contains(&s) && this.object_properties.contains(&o) {
                this.pred_handle(PredKind::InverseOf, s, p, o);
            }
        });
        let mut unread = self.unread();
        let of_no_property = |(node, (s, p, o)): (Term, (Term, Term, Term))| {
            let inverse = self.inverses.contains(&node) || self.has_predicate(node, inverse);
            (!inverse).then_some((s, p, Ok(o)))
        };
        if !crate::io::run_options().strict {
            unread.extend(self.of_blank_properties.iter().copied().filter_map(of_no_property));
        }
        // What no kind is known of is a class where it is said to be equivalent to one,
        // whatever else the document has it as.
        let equivalent = unread.iter().filter(|(_, p, _)| *p == self.v.owl_equivalentclass);
        let of_names = equivalent.filter_map(|(s, _, o)| o.ok().filter(|_| !self.blank(*s)).map(|o| (*s, o)));
        self.equivalent_as_classes.extend(of_names.collect::<Vec<_>>());
        let idle = unread
            .iter()
            .filter(|(s, p, o)| match o {
                Ok(o) => self.states_nothing(*s, *p, *o),
                Err(_) => self.is_ordinary(*p),
            })
            .copied()
            .collect();
        let annotated = std::mem::take(&mut self.annotated_either_way);
        let turned_round: HashSet<(Term, Term, Term)> =
            annotated.iter().map(|&(s, p, o)| (o, p, s)).filter(|statement| !annotated.contains(statement)).collect();
        let (disjoint, equivalent) = (self.v.owl_propertydisjointwith, self.v.owl_equivalentproperty);
        self.related.retain(|r| match r.properties[..] {
            [s, o] => !turned_round.contains(&(s, if r.disjoint { disjoint } else { equivalent }, o)),
            _ => true,
        });
        Names {
            unread,
            idle,
            idle_blocks: std::mem::take(&mut self.idle_blocks),
            bare_blocks: std::mem::take(&mut self.bare_blocks),
            assertions: std::mem::take(&mut self.assertions),
            rules: std::mem::take(&mut self.rules),
            datatype_restrictions: std::mem::take(&mut self.datatype_restrictions),
            unrestricted: std::mem::take(&mut self.unrestricted),
            restated: std::mem::take(&mut self.restated),
            refused: self.refused.take(),
            annotation_restrictions: std::mem::take(&mut self.annotation_restrictions),
            made_entities: std::mem::take(&mut self.made_entities),
            made: self.made,
            annotated: std::mem::take(&mut self.annotated_nodes),
            property_kinds: std::mem::take(&mut self.property_kinds),
            sides: std::mem::take(&mut self.sides),
            sub_properties: std::mem::take(&mut self.sub_properties),
            related: std::mem::take(&mut self.related),
            individuals: std::mem::take(&mut self.named),
            axiom_nodes: std::mem::take(&mut self.axiom_nodes),
            annotation_nodes: std::mem::take(&mut self.annotation_order),
            parts: std::mem::take(&mut self.parts),
            nested_blocks: std::mem::take(&mut self.nested_blocks),
            annotating_again: std::mem::take(&mut self.annotating_again),
            header_copies: std::mem::take(&mut self.header_copies),
            definitions: std::mem::take(&mut self.definitions),
            data_ranges: std::mem::take(&mut self.data_range_expressions),
            equivalent_as_classes: std::mem::take(&mut self.equivalent_as_classes),
            equivalent_as_datatypes: std::mem::take(&mut self.equivalent_as_datatypes),
            named_blocks: std::mem::take(&mut self.named_blocks),
            block_annotations: std::mem::take(&mut self.block_annotations),
            block_assertions: std::mem::take(&mut self.block_assertions),
            annotated_expressions: std::mem::take(&mut self.annotated_expressions),
            named_cells: std::mem::take(&mut self.named_cells),
            object_members: std::mem::take(&mut self.object_members),
            named_definitions: std::mem::take(&mut self.named_definitions),
            of_expressions: std::mem::take(&mut self.of_expressions),
            turned_round,
            next: self.next,
        }
    }

    /// The statements still filed once every other is read: by subject, predicate
    /// and object, or literal.
    fn unread(&mut self) -> Vec<(Term, Term, Result<Term, Lit>)> {
        let mut left = Vec::new();
        self.each_resource(|_, s, p, o| left.push((s, p, Ok(o))));
        self.each_literal(|_, s, p, l| left.push((s, p, Err(l))));
        left
    }

    /// The lexical form of a literal, its language and its datatype.
    pub(crate) fn literal_parts(&self, l: Lit) -> (&str, &str, &str) {
        let LitKey { value, datatype, lang } = &self.lits[l as usize];
        (value, &self.langs[*lang as usize], self.name(*datatype))
    }

    /// Walk the filed resource statements: subjects, then each subject's
    /// predicates, in hash order, then a copy of each predicate's objects.
    fn each_resource(&mut self, mut f: impl FnMut(&mut Self, Term, Term, Term)) {
        let subjects = self.res_subjects.of(&self.res, &self.terms.hashes);
        for &s in &*subjects {
            let predicates = match self.res.get(s) {
                Some(m) => m.order(&self.terms.hashes),
                None => continue,
            };
            for p in predicates {
                let objects = match self.res.get(s).and_then(|m| m.get(p)) {
                    Some(objects) => objects.order(&self.terms.hashes),
                    None => continue,
                };
                for o in objects {
                    f(self, s, p, o);
                }
            }
        }
    }

    fn each_literal(&mut self, mut f: impl FnMut(&mut Self, Term, Term, Lit)) {
        let subjects = self.lit_subjects.of(&self.lit, &self.terms.hashes);
        for &s in &*subjects {
            let predicates = match self.lit.get(s) {
                Some(m) => m.order(&self.terms.hashes),
                None => continue,
            };
            for p in predicates {
                let literals = match self.lit.get(s).and_then(|m| m.get(p)) {
                    Some(literals) => literals.order(&self.lit_hashes),
                    None => continue,
                };
                for l in literals {
                    f(self, s, p, l);
                }
            }
        }
    }

    fn axiom_node(&mut self, kind: AxiomKind, s: Term, p: Term, o: Term) {
        let v = &self.v;
        match kind {
            AxiomKind::Axiom => {
                let (asrc, aprop, atgt) = (v.owl_annotatedsource, v.owl_annotatedproperty, v.owl_annotatedtarget);
                let (rsub, rpred, robj, chain) = (v.rdf_subject, v.rdf_predicate, v.rdf_object, v.owl_propertychain);
                let source = self.part(s, asrc, &[rsub]);
                let property = self.part(s, aprop, &[rpred]);
                let target = self.part(s, atgt, &[robj, chain]);
                let target_literal = match target {
                    Some(_) => None,
                    None => self.literal_part(s, atgt, robj),
                };
                if let (Some(source), Some(property)) = (source, property) {
                    self.axiom_nodes.push(s);
                    // What annotates the type of a node, or a value it has as an individual,
                    // annotates that and no annotation.
                    let of_an_individual = property == self.v.rdf_type
                        || target.is_some() && self.object_assertion_applies(property)
                        || target_literal.is_some() && self.data_assertion_applies(property);
                    if self.is_a_block(source) && !of_an_individual {
                        self.nested_blocks.insert(s);
                    }
                    if let Some(target) = target.filter(|_| self.blank(source)) {
                        if self.relates_expressions(property, target) {
                            self.annotated_expressions.push((source, property, target));
                        }
                    }
                    if target.is_some() || target_literal.is_some() {
                        self.name_block(s);
                    }
                    self.pending = self.translate_annotations(s);
                    self.block = Some(s);
                    if let Some(object) = target.map(Ok).or(target_literal.map(Err)).filter(|_| self.pending.is_empty()) {
                        self.bare_blocks.push((s, (source, property, object)));
                    }
                    if let Some(target) = target {
                        let v = &self.v;
                        let either_way = [
                            v.owl_equivalentclass,
                            v.owl_disjointwith,
                            v.owl_equivalentproperty,
                            v.owl_propertydisjointwith,
                            v.owl_sameas,
                            v.owl_differentfrom,
                        ];
                        if either_way.contains(&property) && !self.pending.is_empty() {
                            self.annotated_either_way.insert((source, property, target));
                        }
                        self.handle_resource(source, property, target);
                        if self.states_nothing(source, property, target) {
                            self.idle_blocks.insert(s);
                        }
                    } else if let Some(l) = target_literal {
                        self.handle_literal(source, property, l);
                    }
                    self.block = None;
                    self.pending.clear();
                }
                self.consume(s, p, o);
            }
            AxiomKind::AllDifferent => {
                let (members, distinct) = (v.owl_members, v.owl_distinctmembers);
                if self.resource_object(s, members, false).is_none() && self.resource_object(s, distinct, false).is_none() {
                    return;
                }
                let list = self.resource_object(s, members, true).or_else(|| self.resource_object(s, distinct, true));
                if let Some(list) = list {
                    self.axiom_nodes.push(s);
                    self.name_block(s);
                    self.translate_individual_list(list);
                    self.translate_annotations(s);
                    self.consume(s, p, o);
                }
            }
            AxiomKind::AllDisjointClasses => {
                let members = v.owl_members;
                if self.resource_object(s, members, false).is_none() {
                    return;
                }
                if let Some(list) = self.resource_object(s, members, true) {
                    self.axiom_nodes.push(s);
                    self.name_block(s);
                    self.translate_class_list(list);
                    let annotations = self.translate_annotations(s);
                    self.of_expressions.push(OfExpressions { statement: (s, members, list), annotations });
                    self.consume(s, p, o);
                }
            }
            AxiomKind::AllDisjointProperties => {
                let members = v.owl_members;
                self.axiom_nodes.push(s);
                self.consume(s, p, o);
                if let Some(list) = self.resource_object(s, members, true) {
                    self.name_block(s);
                    self.translate_annotations(s);
                    let properties = self.cells(list).into_iter().filter_map(|at| Some((at, *self.first_res.get(&at)?)));
                    let properties: Vec<(Term, Term)> = properties.collect();
                    let is_object = |t: Term| self.object_properties.contains(&t);
                    // The inverse of a property is that of an object property wherever it stands.
                    let inverse = properties.iter().any(|(_, t)| self.blank(*t) && is_object(*t));
                    let object = inverse || properties.first().is_some_and(|(_, first)| is_object(*first));
                    if inverse {
                        self.object_members.extend(properties.iter().filter(|(_, t)| self.data_properties.contains(t)));
                    } else if !properties.is_empty() && !properties.iter().any(|(_, t)| self.blank(*t)) {
                        let properties = properties.into_iter().map(|(_, t)| t).collect();
                        self.related.push(Related { disjoint: true, properties, object, data: !object });
                    }
                    self.translate_list(list, if object { Item::ObjectProperty } else { Item::DataProperty });
                } else {
                    // One that lists classes that are disjoint has given its list to that.
                    let what = self.called(s);
                    self.refused.get_or_insert_with(|| {
                        format!("Don't know which properties are disjoint: the owl:AllDisjointProperties {what} has no owl:members for them")
                    });
                }
            }
            AxiomKind::NegativePropertyAssertion => {
                let (si, ap, ti, tv) =
                    (v.owl_sourceindividual, v.owl_assertionproperty, v.owl_targetindividual, v.owl_targetvalue);
                let (rsub, rpred, robj) = (v.rdf_subject, v.rdf_predicate, v.rdf_object);
                let source = self.part(s, si, &[rsub]);
                let property = self.part(s, ap, &[rpred]);
                let target = self.resource_object(s, ti, true);
                let target_literal = match target {
                    Some(_) => None,
                    None => self.literal_object(s, tv, true),
                };
                let (target, target_literal) = match (target, target_literal) {
                    (None, None) => {
                        let t = self.part(s, ti, &[robj]);
                        let l = if t.is_none() { self.literal_part(s, tv, robj) } else { None };
                        (t, l)
                    }
                    other => other,
                };
                let (Some(source), Some(property)) = (source, property) else { return };
                self.axiom_nodes.push(s);
                if target.is_some() || target_literal.is_some() {
                    self.name_block(s);
                }
                self.translate_annotations(s);
                if target_literal.is_some() {
                    self.individual(source);
                    self.consume(s, p, o);
                } else if let Some(target) = target {
                    self.individual(source);
                    self.translate_property(property);
                    self.individual(target);
                    self.consume(s, p, o);
                }
            }
        }
    }

    /// Take down the axiom node `s`, which an axiom is read from, if it has an IRI.
    fn name_block(&mut self, s: Term) {
        if !self.blank(s) {
            self.named_blocks.insert(s);
        }
    }

    /// The node that the axiom node `s` names under `p`, or under the first word of
    /// `older` it has one under ([`Names::parts`]).
    fn part(&mut self, s: Term, p: Term, older: &[Term]) -> Option<Term> {
        self.resource_object(s, p, true).or_else(|| {
            older.iter().find_map(|word| {
                let object = self.resource_object(s, *word, true)?;
                self.parts.insert((s, *word), p);
                Some(object)
            })
        })
    }

    /// [`Self::part`], for a literal.
    fn literal_part(&mut self, s: Term, p: Term, older: Term) -> Option<Lit> {
        self.literal_object(s, p, true).or_else(|| {
            let object = self.literal_object(s, older, true)?;
            self.parts.insert((s, older), p);
            Some(object)
        })
    }

    // -- translating ----------------------------------------------------------

    /// Translate the annotations on `node`: first those on the annotation
    /// nodes that annotate it, then its own, predicate by predicate in hash
    /// order, node values before literal ones. Its own, each with those of the first
    /// annotation node that names its property and its value.
    fn translate_annotations(&mut self, node: Term) -> Vec<Annotation> {
        let (property, target) = (self.v.owl_annotatedproperty, self.v.owl_annotatedtarget);
        let annotating = self.annotated.get(&node).map_or(Keys::One(None), |set| set.order(&self.terms.hashes));
        let mut nested = Vec::with_capacity(annotating.size_hint().0);
        self.annotating.push(node);
        for a in annotating {
            if let Some(from) = self.annotating.iter().position(|walked| *walked == a) {
                self.refuse_annotation_of_itself(from);
                continue;
            }
            match self.annotation_seen.get(&a) {
                None => {
                    self.annotation_seen.insert(a, node);
                    self.annotation_order.push(a);
                }
                Some(first) if *first != node => {
                    self.annotating_again.insert((a, node));
                }
                Some(_) => {}
            }
            if self.is_a_block(a) {
                self.name_block(a);
            }
            nested.push((a, self.translate_annotations(a)));
        }
        self.annotating.pop();
        let mut own = Vec::new();
        for p in self.predicates_of(node) {
            let is_ap = self.is_annotation_property(p)
                || (!self.object_properties.contains(&p) && !self.data_properties.contains(&p) && !self.reserved(p));
            if !is_ap {
                continue;
            }
            loop {
                let value = match self.resource_object(node, p, true) {
                    Some(value) => {
                        self.individual(value);
                        Ok(value)
                    }
                    None => match self.literal_object(node, p, true) {
                        Some(l) => {
                            self.consume_literal(node, p, l);
                            Err(l)
                        }
                        None => break,
                    },
                };
                let names = |this: &mut Self, a: Term| {
                    this.resource_object(a, property, false) == Some(p)
                        && match value {
                            Ok(value) => this.resource_object(a, target, false) == Some(value),
                            Err(l) => this.literal_object(a, target, false) == Some(l),
                        }
                };
                let annotations = nested.iter().find(|(a, _)| names(self, *a)).map(|(_, of)| of.clone());
                if self.named_blocks.contains(&node) {
                    self.block_annotations.insert((node, p, value));
                }
                own.push(Annotation { property: p, value, annotations: annotations.unwrap_or_default() });
            }
        }
        own
    }

    /// Refuse the document for the annotations being translated from place `from` on, each of
    /// which annotates the one before it, and the first the last.
    fn refuse_annotation_of_itself(&mut self, from: usize) {
        let mut names: Vec<String> = self.annotating[from..].iter().map(|node| self.called(*node)).collect();
        let first = names[0].clone();
        names.push(first.clone());
        let mut message = format!("The annotation {first} annotates itself");
        if names.len() > 2 {
            let pairs: Vec<String> = names.windows(2).map(|two| format!("{} annotates {}", two[1], two[0])).collect();
            message.push_str(&format!(": {}", pairs.join(", ")));
        }
        self.refused.get_or_insert(message);
    }

    fn translate_property(&mut self, t: Term) {
        if !self.translated_properties.insert(t) {
            return;
        }
        if self.blank(t) {
            if let Some(inverse) = self.resource_object(t, self.v.owl_inverseof, true) {
                if self.blank(inverse) {
                    let (it, of) = (self.called(t), self.called(inverse));
                    let message = format!("Only a named property has an inverse, and {it} is said to be that of {of}");
                    self.refused.get_or_insert(message);
                }
                self.inverses.insert(t);
                self.translate_property(inverse);
            }
            self.object_properties.insert(t);
        }
    }

    fn translate_class(&mut self, n: Term) {
        if !self.translated_classes.insert(n) {
            return;
        }
        let v = &self.v;
        if !self.blank(n) {
            return;
        }
        let (inter, union, compl, oneof) = (v.owl_intersectionof, v.owl_unionof, v.owl_complementof, v.owl_oneof);
        let (svf, avf, hasvalue, onp, hasself) =
            (v.owl_somevaluesfrom, v.owl_allvaluesfrom, v.owl_hasvalue, v.owl_onproperty, v.owl_hasself);
        if self.resource_object(n, inter, false).is_some() {
            if let Some(list) = self.definition(n, inter) {
                self.translate_class_list(list);
            }
            return;
        }
        if self.resource_object(n, union, false).is_some() {
            if let Some(list) = self.definition(n, union) {
                self.translate_class_list(list);
            }
            return;
        }
        if self.resource_object(n, compl, false).is_some() && self.class_lax(n) {
            if let Some(c) = self.definition(n, compl) {
                self.translate_class(c);
            }
            return;
        }
        if self.resource_object(n, oneof, false).is_some() {
            if let Some(list) = self.definition(n, oneof) {
                self.translate_individual_list(list);
            }
            return;
        }
        for filler in [svf, avf] {
            let object = self.resource_object(n, filler, false);
            let on = self.resource_object(n, onp, false).is_some();
            if (object.is_some_and(|f| self.class_lax(f)) && on) || (self.object_properties.contains(&n) && object.is_some()) {
                if let Some(prop) = self.definition(n, onp) {
                    self.translate_property(prop);
                }
                if let Some(f) = self.definition(n, filler) {
                    self.translate_class(f);
                }
                return;
            }
        }
        let on = self.resource_object(n, onp, false);
        if on.is_some() && self.resource_object(n, hasvalue, false).is_some() {
            if let Some(value) = self.definition(n, hasvalue) {
                self.individual(value);
            }
            if let Some(prop) = self.definition(n, onp) {
                self.translate_property(prop);
            }
            return;
        }
        if on.is_some() && self.literal_object(n, hasself, false).is_some() {
            self.literal_definition(n, hasself);
            if let Some(prop) = self.definition(n, onp) {
                self.translate_property(prop);
            }
            return;
        }
        for (cardinality, qualified, filler) in self.object_cardinalities.clone() {
            let on_object = on.is_some_and(|p| self.object_properties.contains(&p));
            let filler_ok = !qualified || self.resource_object(n, filler, false).is_some_and(|f| self.class_lax(f));
            if self.non_negative_integer(n, cardinality) && on_object && filler_ok {
                self.literal_definition(n, cardinality);
                if let Some(prop) = self.definition(n, onp) {
                    self.translate_property(prop);
                }
                if let Some(f) = self.definition(n, filler) {
                    self.translate_class(f);
                }
                return;
            }
        }
        for filler in [svf, avf] {
            let object = self.resource_object(n, filler, false);
            let on_data = on.is_some_and(|p| self.data_properties.contains(&p));
            if (object.is_some_and(|f| self.data_range_lax(f)) && on.is_some()) || (on_data && object.is_some()) {
                self.definition(n, onp);
                if let Some(f) = self.definition(n, filler) {
                    self.translate_data_range(f);
                }
                return;
            }
        }
        if on.is_some() && self.literal_object(n, hasvalue, false).is_some() {
            self.literal_definition(n, hasvalue);
            self.definition(n, onp);
            return;
        }
        for (cardinality, qualified, filler) in self.data_cardinalities.clone() {
            let on_data = on.is_some_and(|p| self.data_properties.contains(&p));
            let filler_ok = !qualified || self.resource_object(n, filler, false).is_some_and(|f| self.data_range_lax(f));
            if self.non_negative_integer(n, cardinality) && on_data && filler_ok {
                self.literal_definition(n, cardinality);
                self.definition(n, onp);
                if let Some(f) = self.definition(n, filler) {
                    self.translate_data_range(f);
                }
                return;
            }
        }
        if on.is_some_and(|p| self.annotation_property_only(p)) {
            self.annotation_restrictions.insert(n);
        }
        if !self.expressions.contains(&n) {
            self.make_entity(n, Kind::Class);
        }
        self.made += 1;
    }

    /// Read `n` as the next entity the reader makes ([`Names::made_entities`]).
    fn make_entity(&mut self, n: Term, kind: Kind) {
        self.made_entities.entry(n).or_insert((kind, self.made));
    }

    fn non_negative_integer(&mut self, n: Term, p: Term) -> bool {
        let Some(l) = self.literal_object(n, p, false) else { return false };
        let value = self.lits[l as usize].value.trim();
        let digits = value.strip_prefix(['+', '-']).unwrap_or(value);
        !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
    }

    fn translate_data_range(&mut self, n: Term) {
        let v = &self.v;
        if !self.blank(n) && self.data_ranges.contains(&n) {
            return;
        }
        let (inter, union, dcompl, compl, oneof) =
            (v.owl_intersectionof, v.owl_unionof, v.owl_datatypecomplementof, v.owl_complementof, v.owl_oneof);
        let (ondt, withr) = (v.owl_ondatatype, v.owl_withrestrictions);
        if let Some(list) = self.data_range_definition(n, inter) {
            self.translate_list(list, Item::DataRange);
            return;
        }
        if let Some(list) = self.data_range_definition(n, union) {
            self.translate_list(list, Item::DataRange);
            return;
        }
        let complement = self.data_range_definition(n, dcompl).or_else(|| self.data_range_definition(n, compl));
        if let Some(c) = complement {
            self.translate_data_range(c);
            return;
        }
        if let Some(list) = self.data_range_definition(n, oneof) {
            self.translate_list(list, Item::Ignore);
            return;
        }
        if let Some(dt) = self.data_range_definition(n, ondt) {
            if self.blank(dt) {
                self.make_entity(n, Kind::Datatype);
                return;
            }
            self.translate_data_range(dt);
            self.translate_facets(n, ondt, dt, withr);
            return;
        }
        if self.blank(n) && !self.expressions.contains(&n) && !self.unrestricted.contains_key(&n) {
            self.make_entity(n, Kind::Datatype);
        }
        self.made += 1;
    }

    /// Read the facets of the restriction `n` of the datatype `dt`, which is under `ondt`:
    /// those of its list, which is under `withr`, or where it has none its own. With no
    /// facet at all it is the datatype.
    fn translate_facets(&mut self, n: Term, ondt: Term, dt: Term, withr: Term) {
        let list = self.data_range_definition(n, withr);
        let known = list.and_then(|list| self.facet_lists.get(&list).cloned());
        let (facets, whole) = match (list, known) {
            (_, Some(facets)) => (facets, false),
            (Some(list), None) => {
                let members = self.list_of_facets(list);
                let whole = !members.is_empty() && members.iter().all(Option::is_some);
                let facets: Vec<Facet> = members.into_iter().flatten().collect();
                if self.is_shared(list) {
                    self.facet_lists.insert(list, facets.clone());
                }
                (facets, whole)
            }
            (None, None) => {
                let mut facets = Vec::new();
                for facet in self.facets.clone() {
                    while let Some(l) = self.literal_object(n, facet, true) {
                        self.consume_literal(n, facet, l);
                        self.restated.insert((n, facet, Err(l)));
                        facets.push((n, facet, l));
                    }
                }
                (facets, false)
            }
        };
        if whole || crate::io::run_options().strict {
            return;
        }
        self.restated.extend(list.map(|list| (n, withr, Ok(list))));
        if facets.is_empty() {
            self.restated.insert((n, ondt, Ok(dt)));
            self.unrestricted.insert(n, dt);
            self.expressions.remove(&n);
            self.data_range_expressions.remove(&n);
            self.definitions.retain(|(node, ..)| *node != n);
        } else {
            self.datatype_restrictions.push((n, facets));
        }
    }

    /// The first facet of each member of the list `list`, whose cells are read once.
    fn list_of_facets(&mut self, list: Term) -> Vec<Option<Facet>> {
        let mut members = Vec::new();
        let mut current = Some(list);
        while let Some(cell) = current {
            self.name_cell(cell);
            let member = self.first_res.remove(&cell);
            if member.is_some() || self.first_lit.contains_key(&cell) {
                members.push(member.and_then(|member| {
                    self.facets.clone().into_iter().find_map(|facet| {
                        self.literal_object(member, facet, true).map(|l| (member, facet, l))
                    })
                }));
            }
            current = self.rest.remove(&cell);
        }
        members
    }

    /// Whether `node` has a label, by which more than one statement can name it.
    fn is_shared(&self, node: Term) -> bool {
        self.name(node).contains("_:genid-nodeid-")
    }

    /// The cells of the list `list` that no other reading of it took.
    fn cells(&self, list: Term) -> Vec<Term> {
        let mut seen = HashSet::default();
        let mut cells = Vec::new();
        let mut cell = Some(list);
        while let Some(at) = cell.filter(|cell| seen.insert(*cell)) {
            cells.push(at);
            cell = self.rest.get(&at).copied();
        }
        cells
    }

    /// Take down the cell `cell` of a list, if it has an IRI.
    fn name_cell(&mut self, cell: Term) {
        if !self.blank(cell) && cell != self.v.rdf_nil {
            self.named_cells.insert(cell);
        }
    }

    fn translate_class_list(&mut self, list: Term) {
        self.translate_list(list, Item::Class);
    }

    fn translate_individual_list(&mut self, list: Term) {
        self.translate_list(list, Item::Individual);
    }

    /// Walk an RDF list from `list`, consuming its cells and translating each
    /// member. A list named by `rdf:nodeID` is walked once.
    fn translate_list(&mut self, list: Term, item: Item) {
        if self.is_shared(list) && !self.shared_lists.insert(list) {
            return;
        }
        let mut current = Some(list);
        while let Some(cell) = current {
            self.name_cell(cell);
            if let Some(first) = self.first_res.remove(&cell) {
                match item {
                    Item::Class => {
                        self.class_expressions.insert(first);
                        self.translate_class(first);
                    }
                    Item::Individual => self.individual(first),
                    Item::ObjectProperty => {
                        self.object_properties.insert(first);
                        self.translate_property(first);
                    }
                    Item::DataProperty => {
                        if self.data_properties.insert(first) && self.is_annotation_property(first) {
                            let kind = Kind::DataProperty;
                            self.property_kinds.push(PropertyKind { property: first, kind, declared: false });
                        }
                    }
                    Item::DataRange => self.translate_data_range(first),
                    Item::Key | Item::Ignore => {}
                }
            }
            current = self.rest.remove(&cell);
        }
    }

    fn translate_rule(&mut self, rule: Term) {
        let r = self.remap(rule);
        for p in self.predicates_of(r) {
            if self.is_annotation_property(p) {
                while self.literal_object(r, p, true).is_some() {}
            }
        }
        let (head, body) = (self.v.swrl_head, self.v.swrl_body);
        let lists = [head, body].map(|side| self.rule_part(r, side));
        let [head, body] = lists.map(|list| list.map(|list| self.atoms(list)).unwrap_or_default());
        let lists = lists.map(|list| list.filter(|list| self.is_shared(*list)));
        self.rules.push(Rule { node: r, head, body, lists });
    }

    /// The node the statement `s p` of a rule has, which is read as a part of the rule.
    fn rule_part(&mut self, s: Term, p: Term) -> Option<Term> {
        let o = self.resource_object(s, p, true)?;
        self.restated.insert((s, p, Ok(o)));
        Some(o)
    }

    /// What `read` makes of each member of an RDF list that is a part of a rule, whose
    /// cells are read once.
    fn rule_list<T>(
        &mut self,
        list: Term,
        mut read: impl FnMut(&mut Self, Result<Term, Lit>) -> Option<T>,
    ) -> Vec<T> {
        let (rdf_first, rdf_rest) = (self.v.rdf_first, self.v.rdf_rest);
        let mut members = Vec::new();
        let mut current = Some(list);
        while let Some(cell) = current {
            self.restated.insert((cell, self.v.rdf_type, Ok(self.v.rdf_list)));
            let first = match self.first_res.remove(&cell) {
                Some(first) => Some(Ok(first)),
                None => self.first_lit.get(&cell).copied().map(Err),
            };
            if let Some(first) = first {
                self.restated.insert((cell, rdf_first, first));
                members.extend(read(self, first));
            }
            current = self.rest.remove(&cell);
            self.restated.insert((cell, rdf_rest, Ok(current.unwrap_or(self.v.rdf_nil))));
        }
        members
    }

    /// The atoms of the list `list`. One named by `rdf:nodeID` that is a side of two rules
    /// is both rules'.
    fn atoms(&mut self, list: Term) -> Vec<Atom> {
        if let Some(atoms) = self.atom_lists.get(&list) {
            return atoms.clone();
        }
        let atoms = self.rule_list(list, Self::translate_atom);
        if self.is_shared(list) {
            self.atom_lists.insert(list, atoms.clone());
        }
        atoms
    }

    /// The arguments of a built-in atom. A node among them is a variable.
    fn arguments(&mut self, list: Term) -> Vec<DataArgument> {
        if let Some(arguments) = self.argument_lists.get(&list) {
            return arguments.clone();
        }
        let arguments = self.rule_list(list, |_, argument| Some(argument));
        if self.is_shared(list) {
            self.argument_lists.insert(list, arguments.clone());
        }
        arguments
    }

    /// The atom the member `a` of a side of a rule is, or `None` where it is not one that
    /// can be read, which refuses the document.
    fn translate_atom(&mut self, a: Result<Term, Lit>) -> Option<Atom> {
        let a = match a {
            Ok(a) => a,
            Err(l) => {
                let (text, ..) = self.literal_parts(l);
                return self.refuse_atom(format!("{text:?} is a literal"));
            }
        };
        let v = &self.v;
        let (arg1, arg2) = (v.swrl_argument1, v.swrl_argument2);
        let (class, range, property) = (v.swrl_classpredicate, v.swrl_datarange, v.swrl_propertypredicate);
        let (builtin, arguments) = (v.swrl_builtin, v.swrl_arguments);
        if self.swrl_builtin_atoms.contains(&a) {
            let builtin = self.atom_part(a, builtin);
            let arguments = self.atom_part(a, arguments)?;
            let arguments = self.arguments(arguments);
            Some(Atom::BuiltIn { builtin: builtin?, arguments })
        } else if self.swrl_class_atoms.contains(&a) {
            let argument = self.atom_individual(a, arg1)?;
            let class = self.atom_part(a, class)?;
            self.translate_class(class);
            Some(Atom::Class { class, argument })
        } else if self.swrl_data_range_atoms.contains(&a) {
            let argument = self.atom_data(a, arg1)?;
            let range = self.atom_part(a, range)?;
            self.translate_data_range(range);
            Some(Atom::DataRange { range, argument })
        } else if self.swrl_data_valued_property_atoms.contains(&a) {
            let arguments = (self.atom_individual(a, arg1)?, self.atom_data(a, arg2)?);
            Some(Atom::DataProperty { property: self.atom_part(a, property)?, arguments })
        } else if self.swrl_individual_property_atoms.contains(&a) {
            let arguments = (self.atom_individual(a, arg1)?, self.atom_individual(a, arg2)?);
            let property = self.atom_part(a, property)?;
            self.translate_property(property);
            Some(Atom::ObjectProperty { property, arguments })
        } else if self.swrl_same_as_atoms.contains(&a) {
            Some(Atom::Same(self.atom_individual(a, arg1)?, self.atom_individual(a, arg2)?))
        } else if self.swrl_different_from_atoms.contains(&a) {
            Some(Atom::Different(self.atom_individual(a, arg1)?, self.atom_individual(a, arg2)?))
        } else {
            self.refuse_atom(self.called(a))
        }
    }

    /// Refuse the document for an atom that cannot be read, `what` naming it. The first
    /// is the one reported.
    fn refuse_atom<T>(&mut self, what: String) -> Option<T> {
        self.refused.get_or_insert_with(|| format!("Don't know how to translate SWRL Atom: {what}"));
        None
    }

    /// What a message calls the node `t`: its IRI, or the label the document gives it.
    fn called(&self, t: Term) -> String {
        let name = self.name(t);
        let Some(blank) = name.strip_prefix("_:") else { return name.to_string() };
        let label = blank.strip_prefix("genid-nodeid-").filter(|id| !id.starts_with("node1hf7uaq00x"));
        // A label in Turtle is behind the document's own number.
        let label = label.map(|id| match id.strip_prefix("genid-").and_then(|id| id.split_once('-')) {
            Some((_, label)) => label,
            None => id,
        });
        label.map_or_else(|| "an unnamed node".to_string(), |label| format!("_:{label}"))
    }

    /// The node the atom `a` has under `p`, without which it cannot be read.
    fn atom_part(&mut self, a: Term, p: Term) -> Option<Term> {
        self.rule_part(a, p).or_else(|| self.refuse_atom_without(a, p, ", or only a literal"))
    }

    /// Refuse the document for the atom `a`, which has nothing left to read under `p`: each
    /// statement of an atom is read once, so one that two lists hold has nothing for the
    /// second.
    fn refuse_atom_without<T>(&mut self, a: Term, p: Term, literal: &str) -> Option<T> {
        let what = if self.restated.iter().any(|(s, q, _)| (*s, *q) == (a, p)) {
            format!("{} is a member of more than one list", self.called(a))
        } else {
            format!("{} has no {}{literal}", self.called(a), self.name(p).replace(SWRL, "swrl:"))
        };
        self.refuse_atom(what)
    }

    fn atom_individual(&mut self, a: Term, p: Term) -> Option<Argument> {
        let argument = self.atom_part(a, p)?;
        if self.swrl_variables.contains(&argument) {
            return Some(Argument::Variable(argument));
        }
        self.individual(argument);
        Some(Argument::Individual(argument))
    }

    /// The variable or the literal the atom `a` has under `p`. A node is a variable,
    /// whether or not the document says so.
    fn atom_data(&mut self, a: Term, p: Term) -> Option<DataArgument> {
        if let Some(variable) = self.rule_part(a, p) {
            return Some(Ok(variable));
        }
        let Some(l) = self.literal_object(a, p, true) else {
            return self.refuse_atom_without(a, p, "");
        };
        self.restated.insert((a, p, Err(l)));
        Some(Err(l))
    }

    /// Whether the statement `s p o` says that an IRI is a restriction, which only a blank
    /// node is: it says nothing of the IRI.
    pub(crate) fn is_a_named_restriction(&self, s: Term, p: Term, o: Term) -> bool {
        p == self.v.rdf_type && o == self.v.owl_restriction && !self.blank(s)
    }

    /// Whether the statement `p o` says that its subject is an atom, a list of atoms, a
    /// variable or a built-in, which the reader takes from what a rule has of it.
    pub(crate) fn is_a_rule_part(&self, p: Term, o: Term) -> bool {
        use TypeKind::*;
        p == self.v.rdf_type
            && self.builtin_types.get(&o).is_some_and(|kind| {
                matches!(
                    kind,
                    SwrlAtomList | SwrlBuiltin | SwrlBuiltinAtom | SwrlClassAtom | SwrlDataRangeAtom
                        | SwrlDataValuedPropertyAtom | SwrlDifferentIndividualsAtom | SwrlIndividualPropertyAtom
                        | SwrlSameIndividualAtom | SwrlVariable
                )
            })
    }
}

/// What a list's members are read as.
#[derive(Clone, Copy)]
enum Item {
    Class,
    Individual,
    ObjectProperty,
    DataProperty,
    DataRange,
    Key,
    Ignore,
}

impl Sink for Order {
    fn next_id(&mut self) -> u64 {
        Order::next_id(self)
    }

    fn resource(&mut self, s: &str, p: &str, o: &str) -> Result<()> {
        let (s, p, o) = (self.term(s), self.term(p), self.term(o));
        Order::resource(self, s, p, o);
        Ok(())
    }

    fn literal(&mut self, s: &str, p: &str, value: &str, lang: Option<&str>, datatype: Option<&str>) -> Result<()> {
        let (s, p, lang) = (self.term(s), self.term(p), self.lang(lang.unwrap_or_default()));
        let datatype = datatype.map(|d| self.term(d));
        Order::literal(self, s, p, value, lang, datatype);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn order_of(keys: &[String], map: &JMap<()>) -> String {
        let hashes: Vec<i32> = keys.iter().map(|k| java_string_hash(k)).collect();
        map.order(&hashes).into_iter().map(|k| keys[k as usize].as_str()).collect::<Vec<_>>().join(" ")
    }

    /// A table iterates its keys as a `java.util.HashMap<String, _>` holding
    /// them does on Java 21: by bucket over the table at its largest, in
    /// insertion order within a bucket (`Aa` and `BB` share a hash), and a key
    /// removed and put back at the end of its bucket.
    #[test]
    fn a_table_iterates_as_a_java_hash_map() {
        let keys: Vec<String> = (0..30).map(|i| format!("k{i}")).chain(["Aa".into(), "BB".into()]).collect();
        let mut map = JMap::default();
        for k in 0..30 {
            map.insert_with(k, || ());
        }
        map.remove(3);
        map.remove(10);
        for k in [3, 30, 31] {
            map.insert_with(k, || ());
        }
        assert_eq!(
            order_of(&keys, &map),
            "Aa BB k11 k13 k12 k15 k14 k17 k16 k19 k18 k0 k1 k2 k20 k3 k4 k5 k22 k6 k21 k7 k24 k8 k23 k9 k26 k25 k28 k27 k29"
        );

        let keys: Vec<String> = (0..13).map(|i| format!("n{i}")).collect();
        let mut map = JMap::default();
        for k in 0..13 {
            map.insert_with(k, || ());
        }
        for k in 0..10 {
            map.remove(k);
        }
        map.insert_with(0, || ());
        assert_eq!(order_of(&keys, &map), "n0 n10 n12 n11");
    }
}

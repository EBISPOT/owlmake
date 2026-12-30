//! The entities an ontology document mentions, by kind: what the OWL/XML
//! writer declares when the ontology did not, and what the Manchester writer
//! writes a frame for.
//!
//! The signature is every entity an axiom or an ontology annotation refers to —
//! in the axiom itself, in its annotations at any depth, and the datatype of
//! every literal (an untyped literal's being `rdf:PlainLiteral`, or `xsd:string`
//! in a document that types them). An annotation assertion's subject and an IRI
//! annotation value are IRIs, not entities, and are not in it.

use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap, HashSet};

use horned_owl::model::{
    AnnotationProperty, Class, Component, DataProperty, Datatype, Literal, NamedIndividual,
    ObjectProperty, RcStr,
};
use horned_owl::visitor::immutable::{Visit, Walk};

use crate::model::Model;
use crate::sig::Met;

const OWL: &str = "http://www.w3.org/2002/07/owl#";
const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const RDFS: &str = "http://www.w3.org/2000/01/rdf-schema#";
const XSD: &str = "http://www.w3.org/2001/XMLSchema#";
const RDFS_LABEL: &str = "http://www.w3.org/2000/01/rdf-schema#label";

/// The label an entity is named by: the first literal among its `rdfs:label`
/// assertions, in the order its assertions are held; an IRI value stands until
/// a literal follows it.
pub(crate) enum HeldLabel<'m> {
    Literal(&'m str),
    Iri(&'m str),
}

impl HeldLabel<'_> {
    /// The label as a label provider shows it: a literal's text, or the short
    /// form of an IRI.
    pub(crate) fn short_form(&self) -> String {
        match self {
            HeldLabel::Literal(text) => text.to_string(),
            HeldLabel::Iri(iri) => crate::owlapi_hash::iri_short_form(iri),
        }
    }
}

/// The entity `ac` gives a label.
pub(crate) fn label_subject(ac: &horned_owl::model::AnnotatedComponent<RcStr>) -> Option<&str> {
    match &ac.component {
        Component::AnnotationAssertion(aa) if aa.ann.ap.0.as_ref() == RDFS_LABEL => match &aa.subject {
            horned_owl::model::AnnotationSubject::IRI(subject) => Some(subject.as_ref()),
            horned_owl::model::AnnotationSubject::AnonymousIndividual(_) => None,
        },
        _ => None,
    }
}

/// The label of every entity of `model` that has one (see [`HeldLabel`]).
pub(crate) fn held_labels(model: &Model) -> HashMap<&str, HeldLabel<'_>> {
    use horned_owl::model::AnnotationValue;
    let mut labels: HashMap<&str, HeldLabel> = HashMap::new();
    for (subject, values) in labels_in_order(model, model.ont.iter()) {
        let mut found: Option<HeldLabel> = None;
        for value in values {
            match value {
                AnnotationValue::Literal(l) => {
                    found = Some(HeldLabel::Literal(l.literal().as_str()));
                    break;
                }
                AnnotationValue::IRI(iri) => found = Some(HeldLabel::Iri(iri.as_ref())),
                AnnotationValue::AnonymousIndividual(_) => {}
            }
        }
        if let Some(f) = found {
            labels.insert(subject, f);
        }
    }
    labels
}

/// The labels of every entity that `axioms`, those of `model` or some of them, give one, in
/// the order they are held.
///
/// An entity's labels are taken in the iteration order of its own set of
/// annotation assertions: by the axioms' hashes, not by document order and not
/// by the values. That set is sized by how many annotation assertions the
/// entity carries, and two of its members in one bucket stand in the order the
/// ontology's set of every annotation assertion holds them. `oboInOwl:hasDbXref`
/// carries both "database_cross_reference" and "has cross-reference", and the
/// order decides which one names it in every artefact.
///
/// Of two labels in one bucket of the entity's set, the one the ontology came to have
/// later stands behind ([`Model::labels_since`]). Any others in one bucket
/// at both levels stand in the order the document added them, which it does not
/// record; the lexically smaller is taken first, so the pick is the same from one
/// run to the next.
pub(crate) fn labels_in_order<'m>(
    model: &'m Model,
    axioms: impl Iterator<Item = &'m horned_owl::model::AnnotatedComponent<RcStr>>,
) -> HashMap<&'m str, Vec<&'m horned_owl::model::AnnotationValue<RcStr>>> {
    use horned_owl::model::{AnnotationSubject, AnnotationValue, Component};
    let mut assertions = 0usize;
    let mut per_subject: HashMap<&str, usize> = HashMap::new();
    let mut candidates: HashMap<&str, Vec<(i32, &AnnotationValue<RcStr>, crate::model::Came)>> = HashMap::new();
    for ac in axioms {
        if let Component::AnnotationAssertion(aa) = &ac.component {
            assertions += 1;
            if let AnnotationSubject::IRI(s) = &aa.subject {
                *per_subject.entry(s.as_ref()).or_default() += 1;
                if aa.ann.ap.0.as_ref() == RDFS_LABEL {
                    candidates.entry(s.as_ref()).or_default().push((
                        crate::owlapi_hash::annotation_assertion_hash(
                            s.as_ref(),
                            RDFS_LABEL,
                            &aa.ann.av,
                            &ac.ann,
                            model.natural_order(),
                        ),
                        &aa.ann.av,
                        model.labels_since.came(ac),
                    ));
                }
            }
        }
    }
    let text = |av: &AnnotationValue<RcStr>| -> String {
        match av {
            AnnotationValue::Literal(l) => l.literal().to_string(),
            AnnotationValue::IRI(iri) => iri.to_string(),
            AnnotationValue::AnonymousIndividual(a) => a.0.to_string(),
        }
    };
    let in_order = candidates.into_iter().map(|(subject, mut cands)| {
        cands.sort_by_key(|c| text(c.1));
        let ordered: Vec<usize> = if cands.len() == 1 {
            vec![0]
        } else {
            let hashes: Vec<i32> = cands.iter().map(|c| c.0).collect();
            crate::owlapi_hash::grown_assertion_order(&hashes, |i| cands[i].2, per_subject[subject], assertions)
        };
        (subject, ordered.into_iter().map(|i| cands[i].1).collect())
    });
    in_order.collect()
}

/// The node ID an anonymous individual is written with: its label, after `_:`.
pub fn node_id(label: &str) -> Cow<'_, str> {
    if label.starts_with("_:") {
        Cow::Borrowed(label)
    } else {
        Cow::Owned(format!("_:{label}"))
    }
}

/// The kind of a named entity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Class,
    ObjectProperty,
    DataProperty,
    NamedIndividual,
    AnnotationProperty,
    Datatype,
}

impl From<super::rdf_graph::Kind> for Kind {
    fn from(kind: super::rdf_graph::Kind) -> Kind {
        use super::rdf_graph::Kind as Of;
        match kind {
            Of::Class => Kind::Class,
            Of::ObjectProperty => Kind::ObjectProperty,
            Of::DataProperty => Kind::DataProperty,
            Of::NamedIndividual => Kind::NamedIndividual,
            Of::Datatype => Kind::Datatype,
            Of::AnnotationProperty => Kind::AnnotationProperty,
        }
    }
}

impl Kind {
    /// The kind's index in the natural order of OWL objects.
    pub fn index(self) -> i32 {
        match self {
            Kind::Class => 1001,
            Kind::ObjectProperty => 1002,
            Kind::DataProperty => 1004,
            Kind::NamedIndividual => 1005,
            Kind::AnnotationProperty => 1006,
            Kind::Datatype => 4001,
        }
    }

    /// The kind as horned-owl names it.
    pub fn named(self) -> horned_owl::model::NamedOWLEntityKind {
        use horned_owl::model::NamedOWLEntityKind as N;
        match self {
            Kind::Class => N::Class,
            Kind::ObjectProperty => N::ObjectProperty,
            Kind::DataProperty => N::DataProperty,
            Kind::NamedIndividual => N::NamedIndividual,
            Kind::AnnotationProperty => N::AnnotationProperty,
            Kind::Datatype => N::Datatype,
        }
    }

    /// The seed of an entity's content hash: `seed * 31 + hash(IRI)`.
    fn hash_seed(self) -> i32 {
        match self {
            Kind::Class => 2293,
            Kind::ObjectProperty => 4153,
            Kind::DataProperty => 4073,
            Kind::NamedIndividual => 4327,
            Kind::AnnotationProperty => 6067,
            Kind::Datatype => 3911,
        }
    }

    /// An entity's content hash, which places it in a hash set.
    pub fn hash(self, iri: &str) -> i32 {
        self.hash_seed()
            .wrapping_mul(31)
            .wrapping_add(crate::owlapi_hash::iri_hash(iri))
    }
}

/// Whether an entity is part of the OWL, RDF or XSD vocabulary itself — the
/// top and bottom entities, the built-in annotation properties, and the datatypes
/// of the OWL 2 datatype map. A built-in entity is never declared.
pub fn is_builtin(kind: Kind, iri: &str) -> bool {
    let local = |ns: &str| iri.strip_prefix(ns);
    match kind {
        Kind::Class => matches!(local(OWL), Some("Thing" | "Nothing")),
        Kind::ObjectProperty => matches!(local(OWL), Some("topObjectProperty" | "bottomObjectProperty")),
        Kind::DataProperty => matches!(local(OWL), Some("topDataProperty" | "bottomDataProperty")),
        Kind::NamedIndividual => false,
        Kind::AnnotationProperty => {
            matches!(local(RDFS), Some("label" | "comment" | "seeAlso" | "isDefinedBy"))
                || matches!(
                    local(OWL),
                    Some("versionInfo" | "backwardCompatibleWith" | "priorVersion" | "incompatibleWith" | "deprecated")
                )
        }
        Kind::Datatype => {
            matches!(local(RDF), Some("XMLLiteral" | "PlainLiteral" | "langString"))
                || matches!(local(RDFS), Some("Literal"))
                || matches!(local(OWL), Some("real" | "rational"))
                || matches!(
                    local(XSD),
                    Some(
                        "string"
                            | "normalizedString"
                            | "token"
                            | "language"
                            | "Name"
                            | "NCName"
                            | "NMTOKEN"
                            | "decimal"
                            | "integer"
                            | "nonNegativeInteger"
                            | "nonPositiveInteger"
                            | "positiveInteger"
                            | "negativeInteger"
                            | "long"
                            | "int"
                            | "short"
                            | "byte"
                            | "unsignedLong"
                            | "unsignedInt"
                            | "unsignedShort"
                            | "unsignedByte"
                            | "double"
                            | "float"
                            | "boolean"
                            | "hexBinary"
                            | "base64Binary"
                            | "anyURI"
                            | "dateTime"
                            | "dateTimeStamp"
                    )
                )
        }
    }
}

struct Collect {
    plain_typed: bool,
    met: [Met; 6],
    out: BTreeSet<(Kind, String)>,
}

impl Collect {
    fn note(&mut self, kind: Kind, iri: &str) {
        if self.met[kind as usize].first(iri) {
            self.out.insert((kind, iri.to_string()));
        }
    }
}

impl Visit<RcStr> for Collect {
    fn visit_class(&mut self, e: &Class<RcStr>) {
        self.note(Kind::Class, e.0.as_ref());
    }
    fn visit_object_property(&mut self, e: &ObjectProperty<RcStr>) {
        self.note(Kind::ObjectProperty, e.0.as_ref());
    }
    fn visit_data_property(&mut self, e: &DataProperty<RcStr>) {
        self.note(Kind::DataProperty, e.0.as_ref());
    }
    fn visit_named_individual(&mut self, e: &NamedIndividual<RcStr>) {
        self.note(Kind::NamedIndividual, e.0.as_ref());
    }
    fn visit_annotation_property(&mut self, e: &AnnotationProperty<RcStr>) {
        self.note(Kind::AnnotationProperty, e.0.as_ref());
    }
    fn visit_datatype(&mut self, e: &Datatype<RcStr>) {
        self.note(Kind::Datatype, e.0.as_ref());
    }
    fn visit_literal(&mut self, l: &Literal<RcStr>) {
        const PLAIN: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#PlainLiteral";
        const STRING: &str = "http://www.w3.org/2001/XMLSchema#string";
        self.note(
            Kind::Datatype,
            match l {
                Literal::Datatype { datatype_iri, .. } => datatype_iri.as_ref(),
                Literal::Simple { .. } if self.plain_typed => STRING,
                Literal::Language { .. } | Literal::Simple { .. } => PLAIN,
            },
        );
    }
}

/// The entities `model` mentions, each with its kind. An IRI used as two kinds
/// is two entities.
pub fn signature(model: &Model) -> BTreeSet<(Kind, String)> {
    signature_of(model.plain_literals_typed, model.ont.iter())
}

/// The entities the root document of `model` mentions, leaving out what only
/// its imports lend.
pub fn root_signature(model: &Model) -> BTreeSet<(Kind, String)> {
    signature_of(model.plain_literals_typed, model.ont.iter().filter(|ac| !model.imported_components.contains(*ac)))
}

/// The entities one axiom of `model` and its annotations name. The datatype of
/// the value an annotation assertion gives is not one of them.
pub(crate) fn axiom_signature(model: &Model, ax: &horned_owl::model::AnnotatedComponent<RcStr>) -> BTreeSet<(Kind, String)> {
    let mut collect =
        Collect { plain_typed: model.plain_literals_typed, met: Default::default(), out: BTreeSet::new() };
    if let Component::AnnotationAssertion(assertion) = &ax.component {
        collect.note(Kind::AnnotationProperty, assertion.ann.ap.0.as_ref());
    }
    let mut walk = Walk::new(collect);
    match &ax.component {
        Component::AnnotationAssertion(_) => walk.annotation_set(&ax.ann),
        _ => walk.annotated_component(ax),
    }
    walk.into_visit().out
}

/// The kinds of entity `ax` names `iri` as, and then those its annotations do where
/// `annotations` says to read them, each once, in the order they name it. What a
/// literal's datatype names is not one of them.
pub(crate) fn kinds_named(
    ax: &horned_owl::model::AnnotatedComponent<RcStr>,
    annotations: bool,
    iri: &str,
) -> Vec<Kind> {
    struct Named<'a> {
        iri: &'a str,
        kinds: Vec<Kind>,
    }
    impl Named<'_> {
        fn note(&mut self, kind: Kind, iri: &str) {
            if iri == self.iri && !self.kinds.contains(&kind) {
                self.kinds.push(kind);
            }
        }
    }
    impl Visit<RcStr> for Named<'_> {
        fn visit_class(&mut self, e: &Class<RcStr>) {
            self.note(Kind::Class, e.0.as_ref());
        }
        fn visit_object_property(&mut self, e: &ObjectProperty<RcStr>) {
            self.note(Kind::ObjectProperty, e.0.as_ref());
        }
        fn visit_data_property(&mut self, e: &DataProperty<RcStr>) {
            self.note(Kind::DataProperty, e.0.as_ref());
        }
        fn visit_named_individual(&mut self, e: &NamedIndividual<RcStr>) {
            self.note(Kind::NamedIndividual, e.0.as_ref());
        }
        fn visit_annotation_property(&mut self, e: &AnnotationProperty<RcStr>) {
            self.note(Kind::AnnotationProperty, e.0.as_ref());
        }
        fn visit_datatype(&mut self, e: &Datatype<RcStr>) {
            self.note(Kind::Datatype, e.0.as_ref());
        }
    }
    let mut walk = Walk::new(Named { iri, kinds: Vec::new() });
    walk.component(&ax.component);
    if annotations {
        walk.annotation_set(&ax.ann);
    }
    walk.into_visit().kinds
}

/// The entities `components` and their annotations name. An untyped literal's datatype
/// is `xsd:string` where `plain_typed`.
pub(crate) fn signature_of<'a>(
    plain_typed: bool,
    components: impl Iterator<Item = &'a horned_owl::model::AnnotatedComponent<RcStr>>,
) -> BTreeSet<(Kind, String)> {
    let mut walk = Walk::new(Collect {
        plain_typed,
        met: Default::default(),
        out: BTreeSet::new(),
    });
    for ac in components {
        match &ac.component {
            Component::OntologyID(_) | Component::DocIRI(_) | Component::Import(_) => {}
            _ => walk.annotated_component(ac),
        }
    }
    walk.into_visit().out
}

/// The `kind\0IRI` keys of the entities `model` mentions in the annotations of
/// the ontology and in no axiom.
pub(crate) fn header_only(model: &Model) -> HashSet<String> {
    let axioms = model.ont.iter().filter(|ac| !matches!(ac.component, Component::OntologyAnnotation(_)));
    let stated = signature_of(model.plain_literals_typed, axioms);
    signature(model).difference(&stated).map(|(kind, iri)| closure_key(*kind, iri)).collect()
}

/// The entity a declaration declares.
pub fn declaration(c: &Component<RcStr>) -> Option<(Kind, &str)> {
    match c {
        Component::DeclareClass(e) => Some((Kind::Class, e.0.as_ref())),
        Component::DeclareObjectProperty(e) => Some((Kind::ObjectProperty, e.0.as_ref())),
        Component::DeclareDataProperty(e) => Some((Kind::DataProperty, e.0.as_ref())),
        Component::DeclareNamedIndividual(e) => Some((Kind::NamedIndividual, e.0.as_ref())),
        Component::DeclareAnnotationProperty(e) => Some((Kind::AnnotationProperty, e.0.as_ref())),
        Component::DeclareDatatype(e) => Some((Kind::Datatype, e.0.as_ref())),
        _ => None,
    }
}

/// The declaration of `iri` as a `kind`.
pub(crate) fn declaration_of(b: &horned_owl::model::Build<RcStr>, kind: Kind, iri: &str) -> Component<RcStr> {
    use horned_owl::model as m;
    match kind {
        Kind::Class => m::DeclareClass(b.class(iri)).into(),
        Kind::ObjectProperty => m::DeclareObjectProperty(b.object_property(iri)).into(),
        Kind::DataProperty => m::DeclareDataProperty(b.data_property(iri)).into(),
        Kind::NamedIndividual => m::DeclareNamedIndividual(b.named_individual(iri)).into(),
        Kind::AnnotationProperty => m::DeclareAnnotationProperty(b.annotation_property(iri)).into(),
        Kind::Datatype => m::DeclareDatatype(b.datatype(iri)).into(),
    }
}

/// The entities `model` declares itself.
pub fn declared(model: &Model) -> HashSet<(Kind, String)> {
    model
        .ont
        .iter()
        .filter_map(|ac| declaration(&ac.component))
        .map(|(kind, iri)| (kind, iri.to_string()))
        .collect()
}

/// IRIs whose entities cannot be declared together: an IRI that is two of
/// object, data and annotation property, or both a class and a datatype.
/// Individuals never count.
pub fn illegal_punnings(signature: &BTreeSet<(Kind, String)>) -> HashSet<String> {
    let mut kinds: HashMap<&str, Vec<Kind>> = HashMap::new();
    for (k, iri) in signature {
        if *k != Kind::NamedIndividual {
            kinds.entry(iri.as_str()).or_default().push(*k);
        }
    }
    kinds
        .into_iter()
        .filter(|(_, ks)| {
            let has = |k: Kind| ks.contains(&k);
            (has(Kind::ObjectProperty) && has(Kind::AnnotationProperty))
                || (has(Kind::DataProperty) && has(Kind::AnnotationProperty))
                || (has(Kind::DataProperty) && has(Kind::ObjectProperty))
                || (has(Kind::Datatype) && has(Kind::Class))
        })
        .map(|(iri, _)| iri.to_string())
        .collect()
}

/// The IRIs `model` may not declare the kinds of: those that the ontology's signature,
/// with that of the ontologies it imports, has as two that go together in no document
/// ([`illegal_punnings`]).
pub(crate) fn undeclarable(model: &Model) -> HashSet<String> {
    let mut sig = signature(model);
    sig.extend(imported_signature(model));
    illegal_punnings(&sig)
}

/// The signature of the ontologies `model` imports, or outlives the imports of, where a
/// document written from it counts it: until a command changes the ontology
/// ([`Model::root_changed`]).
fn imported_signature(model: &Model) -> Vec<(Kind, String)> {
    use horned_owl::model::Component;
    let imports = || model.ont.iter().any(|ac| matches!(ac.component, Component::Import(_)));
    match &model.imports_closure {
        Some(closure) if (closure.outlives_imports || imports()) && !model.root_changed() => {
            closure.signature.iter().filter_map(|k| key_entity(k)).collect()
        }
        _ => Vec::new(),
    }
}

/// Every entity of the ontologies `model` was read with the imports of.
pub(crate) fn of_the_imports(model: &Model) -> impl Iterator<Item = (Kind, String)> + '_ {
    model.imports_closure.iter().flat_map(|closure| closure.signature.iter().filter_map(|key| key_entity(key)))
}

/// The `kind\0IRI` key of an entity in `Model::imports_closure`.
pub(crate) fn closure_key(kind: Kind, iri: &str) -> String {
    format!("{}\0{iri}", key_name(kind))
}

/// The kind a [`closure_key`] names.
fn key_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Class => "class",
        Kind::ObjectProperty => "op",
        Kind::DataProperty => "dp",
        Kind::NamedIndividual => "ni",
        Kind::AnnotationProperty => "ap",
        Kind::Datatype => "dt",
    }
}

/// The entity a [`closure_key`] names.
fn key_entity(key: &str) -> Option<(Kind, String)> {
    let (name, iri) = key.split_once('\0')?;
    let kind = [
        Kind::Class,
        Kind::ObjectProperty,
        Kind::DataProperty,
        Kind::NamedIndividual,
        Kind::AnnotationProperty,
        Kind::Datatype,
    ]
    .into_iter()
    .find(|k| key_name(*k) == name)?;
    Some((kind, iri.to_string()))
}

/// Whether a document written from `model` in RDF/XML or Turtle has to state
/// the type of `iri` as a `kind` itself: the entity is not built in, the
/// ontology does not declare it (`declared`, from [`declared`]), and no
/// ontology it imports has it in its signature.
pub fn missing_type(model: &Model, declared: &HashSet<(Kind, String)>, kind: Kind, iri: &str) -> bool {
    !is_builtin(kind, iri)
        && !declared.contains(&(kind, iri.to_string()))
        && !model.imports_have(&closure_key(kind, iri))
}

/// The section of a functional document that holds the frames of a kind's entities,
/// counted from the first.
fn section(kind: Kind) -> usize {
    match kind {
        Kind::AnnotationProperty => 0,
        Kind::ObjectProperty => 1,
        Kind::DataProperty => 2,
        Kind::Datatype => 3,
        Kind::Class => 4,
        Kind::NamedIndividual => 5,
    }
}

/// The entities of `signature` that a functional document writes the assertions about
/// their IRI under, although `declared` has the IRI as entities of later sections
/// alone. What is asserted of an IRI stands in the first section that has an entity of
/// it: the assertions about a class that annotates something, too, are under Annotation
/// Properties.
pub(crate) fn leading_entities<'a>(
    signature: &BTreeSet<(Kind, String)>,
    declared: impl Iterator<Item = (Kind, &'a str)>,
) -> Vec<(Kind, String)> {
    let mut first: HashMap<&str, Kind> = HashMap::new();
    let mut several: HashSet<&str> = HashSet::new();
    for (kind, iri) in signature {
        if let Some(other) = first.get_mut(iri.as_str()) {
            several.insert(iri);
            if section(*kind) < section(*other) {
                *other = *kind;
            }
        } else {
            first.insert(iri, *kind);
        }
    }
    if several.is_empty() {
        return Vec::new();
    }
    let mut stated: HashMap<&str, Kind> = HashMap::new();
    for (kind, iri) in declared.filter(|(_, iri)| several.contains(iri)) {
        let least = stated.entry(iri).or_insert(kind);
        if section(kind) < section(*least) {
            *least = kind;
        }
    }
    let mut out: Vec<(Kind, String)> = stated
        .into_iter()
        .filter(|(iri, kind)| section(first[iri]) < section(*kind))
        .map(|(iri, _)| (first[iri], iri.to_string()))
        .collect();
    out.sort();
    out
}

/// The entities a document written from `model` in functional syntax or
/// OWL/XML declares although the ontology does not: every entity of the
/// ontology's signature and its imports closure's that is not built in, not
/// illegally punned across the two, and declared by neither. Once a command has
/// changed the ontology ([`Model::root_changed`]), the closure's signature is
/// left out, and only what the ontology names itself is declared. An ontology
/// that imports nothing has no closure unless it outlives its imports
/// ([`ImportsClosure::outlives_imports`](crate::model::ImportsClosure)); one
/// that imports declares none while its closure is unread.
///
/// They come in the order a hash set built from that signature holds them: by
/// bucket, the table sized for the signature (at least 16 slots, a power of
/// two holding it at 3/4 load), and within one as they were put in: those the
/// ontology names itself in natural order, then those of the ontologies it imports
/// ([`ImportsClosure::first_named`](crate::model::ImportsClosure::first_named)).
pub fn missing_declarations(model: &Model) -> Vec<(Kind, String)> {
    missing_among(model, signature(model))
}

/// [`missing_declarations`], given the signature of `model`.
pub(crate) fn missing_among(model: &Model, mut sig: BTreeSet<(Kind, String)>) -> Vec<(Kind, String)> {
    use horned_owl::model::Component;
    let own = sig.clone();
    let mut declared = declared(model);
    let imports = model.ont.iter().any(|ac| matches!(ac.component, Component::Import(_)));
    match &model.imports_closure {
        Some(closure) if imports || closure.outlives_imports => {
            sig.extend(imported_signature(model));
            declared.extend(closure.declared.iter().filter_map(|k| key_entity(k)));
        }
        None if imports => return Vec::new(),
        _ => {}
    }
    let illegal = illegal_punnings(&sig);
    let cap = crate::owlapi_hash::java_hashset_capacity(sig.len());
    let bucket = |k: Kind, iri: &str| -> u32 {
        let h = k.hash(iri) as u32;
        (h ^ (h >> 16)) & (cap as u32 - 1)
    };
    let mut out: Vec<(Kind, String)> = sig
        .into_iter()
        .filter(|(k, iri)| {
            !is_builtin(*k, iri) && !declared.contains(&(*k, iri.clone())) && !illegal.contains(iri)
        })
        .collect();
    let imported = match &model.imports_closure {
        Some(closure) if out.iter().any(|entity| !own.contains(entity)) => closure.first_named(),
        _ => HashMap::new(),
    };
    let place = |entity: &(Kind, String)| match own.contains(entity) {
        true => None,
        false => Some(imported.get(closure_key(entity.0, &entity.1).as_str()).copied()),
    };
    out.sort_by(natural_order_of);
    out.sort_by_cached_key(|entity| (bucket(entity.0, &entity.1), place(entity)));
    out
}

/// The natural order of two entities: by kind, then by IRI.
pub(crate) fn natural_order_of((ka, a): &(Kind, String), (kb, b): &(Kind, String)) -> std::cmp::Ordering {
    ka.index().cmp(&kb.index()).then_with(|| crate::io::natural_order::iri_cmp(a, b))
}

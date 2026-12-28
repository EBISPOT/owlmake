//! What `om measure` counts of an ontology: entities, axioms, profiles, the
//! description logic it is written in, and the shape of its class hierarchy.
//!
//! A metric of the ontology itself has a plain name; the same one over the
//! ontology and its imports ends in `_incl`. Three metrics go through every
//! entity there is, those of the imports too, under either name: how many there
//! are (`signature_entity_count`), how many of each namespace
//! (`namespace_entity_count`) and how many undeclared (`undecl_entity_count`).
//! Where a metric looks at the axioms about a class, it is the ontology's own
//! that are looked at, whichever of the two sets of classes it goes through.

use std::collections::{hash_map::Entry, BTreeMap, BTreeSet, HashMap, HashSet};

use horned_owl::model::{
    AnnotatedComponent, ClassExpression as CE, Component, DataRange as DR,
    ObjectPropertyExpression as OPE, SubObjectPropertyExpression as SubOPE,
};

use crate::identity::compared;
use crate::io::entities::{self, is_builtin, Kind};
use crate::model::{ImportSource, Model, Str};
use crate::owlapi_hash::{hashset_order, java_string_hash};
use crate::profile::{self, Profile};

type Ax = AnnotatedComponent<Str>;
type Signature = BTreeSet<(Kind, String)>;

const OWL: &str = "http://www.w3.org/2002/07/owl#";
const RDFS_LITERAL: &str = "http://www.w3.org/2000/01/rdf-schema#Literal";

/// How much is measured. Each set holds the one before it.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Set {
    /// Counts of entities and axioms, and the OWL 2 profiles.
    Essential,
    /// Counts by kind of axiom, class expression, datatype and namespace, and
    /// the expressivity.
    Extended,
    /// Everything: the class hierarchy, general class axioms, tautologies.
    All,
}

/// One value.
#[derive(Clone, PartialEq, Debug)]
pub enum Value {
    Count(i64),
    Average(f64),
    Flag(bool),
    Text(String),
}

impl std::fmt::Display for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Value::Count(n) => write!(f, "{n}"),
            Value::Average(v) => f.write_str(&crate::java_number::double_to_string(*v)),
            Value::Flag(b) => write!(f, "{b}"),
            Value::Text(s) => f.write_str(s),
        }
    }
}

impl From<usize> for Value {
    fn from(n: usize) -> Value {
        Value::Count(n as i64)
    }
}
impl From<f64> for Value {
    fn from(v: f64) -> Value {
        Value::Average(v)
    }
}
impl From<bool> for Value {
    fn from(b: bool) -> Value {
        Value::Flag(b)
    }
}
impl From<String> for Value {
    fn from(s: String) -> Value {
        Value::Text(s)
    }
}

/// What was measured, by metric: one value each, a list, or a value for each
/// of several names. A list and a map are in the order a document states them.
#[derive(Clone, Default, Debug)]
pub struct Metrics {
    pub values: BTreeMap<String, Value>,
    pub lists: BTreeMap<String, Vec<String>>,
    pub maps: BTreeMap<String, Vec<(String, Value)>>,
}

impl Metrics {
    pub fn value(&mut self, name: impl Into<String>, value: impl Into<Value>) {
        self.values.insert(name.into(), value.into());
    }

    fn list(&mut self, name: impl Into<String>, members: Vec<String>) {
        let mut seen = HashSet::new();
        let members: Vec<String> = members.into_iter().filter(|m| seen.insert(m.clone())).collect();
        self.lists.insert(name.into(), by_hash(members, |m| m));
    }

    fn map<V: Into<Value>>(&mut self, name: impl Into<String>, entries: Vec<(String, V)>) {
        let entries = entries.into_iter().map(|(k, v)| (k, v.into())).collect();
        self.maps.insert(name.into(), by_hash(entries, |(k, _)| k));
    }
}

/// `items` in the order a hash table keyed by `key` holds them.
fn by_hash<T: Clone>(items: Vec<T>, key: impl Fn(&T) -> &str) -> Vec<T> {
    let hashes: Vec<i32> = items.iter().map(|i| java_string_hash(key(i))).collect();
    hashset_order(&hashes).into_iter().map(|i| items[i].clone()).collect()
}

/// How often each name was met, in the order they were first met.
#[derive(Default)]
struct Tally {
    place: HashMap<String, usize>,
    counts: Vec<(String, usize)>,
}

impl Tally {
    fn add(&mut self, name: &str) {
        *self.count(name) += 1;
    }

    fn count(&mut self, name: &str) -> &mut usize {
        let at = match self.place.get(name) {
            Some(&at) => at,
            None => {
                self.place.insert(name.to_string(), self.counts.len());
                self.counts.push((name.to_string(), 0));
                self.counts.len() - 1
            }
        };
        &mut self.counts[at].1
    }
}

/// The metrics `set` asks for of `root`, whose imports closure `imports` is.
pub fn measure(root: &Model, imports: &[(ImportSource, Model)], set: Set) -> anyhow::Result<Metrics> {
    let mut out = Metrics::default();
    let docs: Vec<Doc> = std::iter::once(root).chain(imports.iter().map(|(_, m)| m)).map(Doc::of).collect();
    let scopes = [Scope::own(&docs), Scope::closure(&docs)];
    essential(root, imports, &docs, &scopes, &mut out);
    if set >= Set::Extended {
        extended(root, &docs, &scopes, &mut out);
    }
    if set >= Set::All {
        all(&docs, &scopes, &mut out)?;
    }
    Ok(out)
}

/// One ontology of the closure.
struct Doc<'m> {
    model: &'m Model,
    /// Its axioms, in the order it lists them.
    axioms: Vec<Ax>,
    signature: Signature,
    declared: HashSet<(Kind, String)>,
    /// The ontology's ID, which the closure is sorted by.
    id: String,
    imports: Vec<String>,
}

impl<'m> Doc<'m> {
    fn of(model: &'m Model) -> Doc<'m> {
        let (iri, version) = crate::build::model_ontology_id(model);
        Doc {
            model,
            axioms: profile::listed_axioms(model),
            signature: entities::signature(model),
            declared: entities::declared(model),
            id: iri.map_or(String::new(), |iri| format!("<{iri}> <{}>", version.as_deref().unwrap_or("null"))),
            imports: model
                .ont
                .iter()
                .filter_map(|ac| match &ac.component {
                    Component::Import(i) => Some(i.0.to_string()),
                    _ => None,
                })
                .collect(),
        }
    }

    fn held(&self) -> impl Iterator<Item = Held<'_>> {
        self.axioms.iter().map(|ax| Held { ax, model: self.model })
    }

    fn classes(&self) -> impl Iterator<Item = &str> {
        classes(&self.signature)
    }
}

/// An axiom, and the ontology that states it.
#[derive(Clone, Copy)]
struct Held<'d> {
    ax: &'d Ax,
    model: &'d Model,
}

impl Held<'_> {
    /// The entities the axiom and its annotations name, in the order a hash
    /// table holds them.
    fn signature(self) -> Vec<(Kind, String)> {
        let named: Vec<(Kind, String)> = entities::axiom_signature(self.model, self.ax).into_iter().collect();
        let hashes: Vec<i32> = named.iter().map(|(kind, iri)| kind.hash(iri)).collect();
        hashset_order(&hashes).into_iter().map(|i| named[i].clone()).collect()
    }

    /// What kinds of class expression the axiom is made of, one for each of
    /// them, in the order a hash table holds the expressions.
    fn expression_kinds(self) -> Vec<&'static str> {
        let natural = self.model.natural_order();
        let mut found: Vec<(i32, &'static str)> = nested(&self.ax.component)
            .into_iter()
            .map(|ce| (crate::owlapi_hash::ce_hash(ce, natural), profile::kind_of(ce)))
            .collect();
        if names_a_class(&self.ax.component) {
            found.push((0, "Class"));
        }
        let hashes: Vec<i32> = found.iter().map(|(hash, _)| *hash).collect();
        hashset_order(&hashes).into_iter().map(|i| found[i].1).collect()
    }
}

/// `axioms` in the order a hash table holds them.
fn by_axiom_hash(axioms: Vec<Held>) -> Vec<Held> {
    let hashes: Vec<i32> =
        axioms.iter().map(|held| crate::owlapi_hash::any_axiom_hash(held.ax, held.model.natural_order())).collect();
    hashset_order(&hashes).into_iter().map(|i| axioms[i]).collect()
}

/// What a metric is of: the ontology itself, or it and its imports.
struct Scope<'d> {
    /// What the metric's name ends in.
    suffix: &'static str,
    /// The place of each ontology among those of the closure, in the order they
    /// are gone through.
    docs: Vec<usize>,
    /// The distinct axioms.
    axioms: Vec<Held<'d>>,
    /// Those the logical ones are of, where they are not `axioms`: the ontology's own,
    /// for a closure that outlives its imports ([`Model::outlives_imports`]).
    own: Option<Vec<Held<'d>>>,
    signature: Signature,
}

impl<'d> Scope<'d> {
    fn own(docs: &'d [Doc<'d>]) -> Scope<'d> {
        Scope {
            suffix: "",
            docs: vec![0],
            axioms: by_axiom_hash(docs[0].held().collect()),
            own: None,
            signature: docs[0].signature.clone(),
        }
    }

    fn closure(docs: &'d [Doc<'d>]) -> Scope<'d> {
        let mut sorted: Vec<usize> = (0..docs.len()).collect();
        sorted.sort_by(|&a, &b| docs[a].id.encode_utf16().cmp(docs[b].id.encode_utf16()));
        let mut seen = HashSet::new();
        Scope {
            suffix: "_incl",
            docs: sorted,
            axioms: by_axiom_hash(docs.iter().flat_map(Doc::held).filter(|held| seen.insert(compared(held.ax))).collect()),
            own: docs[0].model.outlives_imports().then(|| docs[0].held().collect()),
            signature: docs.iter().flat_map(|d| d.signature.iter().cloned()).collect(),
        }
    }

    fn name(&self, metric: &str) -> String {
        format!("{metric}{}", self.suffix)
    }

    fn classes(&self) -> impl Iterator<Item = &str> {
        classes(&self.signature)
    }

    fn count_of(&self, kind: Kind) -> usize {
        self.signature.iter().filter(|(k, _)| *k == kind).count()
    }

    /// The axioms of the three boxes, every logical one but a rule, in the order a
    /// hash table of these alone holds them.
    fn logical(&self) -> Vec<Held<'d>> {
        let axioms = self.own.as_ref().unwrap_or(&self.axioms);
        by_axiom_hash(axioms.iter().copied().filter(|held| part(held.ax).is_logical()).collect())
    }

    fn count_in(&self, wanted: Part) -> usize {
        self.axioms.iter().filter(|held| part(held.ax) == wanted).count()
    }
}

/// The box an axiom is in.
fn part(ax: &Ax) -> Part {
    axiom_type(&ax.component).map_or(Part::NotLogical, |(_, part)| part)
}

fn classes(signature: &Signature) -> impl Iterator<Item = &str> {
    signature.iter().filter(|(k, _)| *k == Kind::Class).map(|(_, iri)| iri.as_str())
}

/// The part of an ontology an axiom belongs to.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    /// Classes, and the domains, ranges and functionality of properties.
    T,
    /// Properties and how they relate.
    R,
    /// Individuals.
    A,
    /// A rule, which is in none of the three.
    Rule,
    /// A declaration, or an axiom about annotations.
    NotLogical,
}

impl Part {
    fn is_logical(self) -> bool {
        matches!(self, Part::T | Part::R | Part::A)
    }
}

/// What an axiom's type is called, and the box it is in. `None` for what is no
/// axiom: the ontology's ID, imports and annotations.
fn axiom_type(c: &Component<Str>) -> Option<(&'static str, Part)> {
    use Component as C;
    Some(match c {
        C::OntologyID(_) | C::DocIRI(_) | C::OntologyAnnotation(_) | C::Import(_) => return None,
        C::DeclareClass(_)
        | C::DeclareObjectProperty(_)
        | C::DeclareAnnotationProperty(_)
        | C::DeclareDataProperty(_)
        | C::DeclareNamedIndividual(_)
        | C::DeclareDatatype(_) => ("Declaration", Part::NotLogical),
        C::SubClassOf(_) => ("SubClassOf", Part::T),
        C::EquivalentClasses(_) => ("EquivalentClasses", Part::T),
        C::DisjointClasses(_) => ("DisjointClasses", Part::T),
        C::DisjointUnion(_) => ("DisjointUnion", Part::T),
        C::ObjectPropertyDomain(_) => ("ObjectPropertyDomain", Part::T),
        C::ObjectPropertyRange(_) => ("ObjectPropertyRange", Part::T),
        C::FunctionalObjectProperty(_) => ("FunctionalObjectProperty", Part::T),
        C::InverseFunctionalObjectProperty(_) => ("InverseFunctionalObjectProperty", Part::T),
        C::DataPropertyDomain(_) => ("DataPropertyDomain", Part::T),
        C::DataPropertyRange(_) => ("DataPropertyRange", Part::T),
        C::FunctionalDataProperty(_) => ("FunctionalDataProperty", Part::T),
        C::DatatypeDefinition(_) => ("DatatypeDefinition", Part::T),
        C::HasKey(_) => ("HasKey", Part::T),
        C::SubObjectPropertyOf(ax) => match ax.sub {
            SubOPE::ObjectPropertyChain(_) => ("SubPropertyChainOf", Part::R),
            SubOPE::ObjectPropertyExpression(_) => ("SubObjectPropertyOf", Part::R),
        },
        C::EquivalentObjectProperties(_) => ("EquivalentObjectProperties", Part::R),
        C::DisjointObjectProperties(_) => ("DisjointObjectProperties", Part::R),
        C::InverseObjectProperties(_) => ("InverseObjectProperties", Part::R),
        C::ReflexiveObjectProperty(_) => ("ReflexiveObjectProperty", Part::R),
        C::IrreflexiveObjectProperty(_) => ("IrrefexiveObjectProperty", Part::R),
        C::SymmetricObjectProperty(_) => ("SymmetricObjectProperty", Part::R),
        C::AsymmetricObjectProperty(_) => ("AsymmetricObjectProperty", Part::R),
        C::TransitiveObjectProperty(_) => ("TransitiveObjectProperty", Part::R),
        C::SubDataPropertyOf(_) => ("SubDataPropertyOf", Part::R),
        C::EquivalentDataProperties(_) => ("EquivalentDataProperties", Part::R),
        C::DisjointDataProperties(_) => ("DisjointDataProperties", Part::R),
        C::SameIndividual(_) => ("SameIndividual", Part::A),
        C::DifferentIndividuals(_) => ("DifferentIndividuals", Part::A),
        C::ClassAssertion(_) => ("ClassAssertion", Part::A),
        C::ObjectPropertyAssertion(_) => ("ObjectPropertyAssertion", Part::A),
        C::NegativeObjectPropertyAssertion(_) => ("NegativeObjectPropertyAssertion", Part::A),
        C::DataPropertyAssertion(_) => ("DataPropertyAssertion", Part::A),
        C::NegativeDataPropertyAssertion(_) => ("NegativeDataPropertyAssertion", Part::A),
        C::AnnotationAssertion(_) => ("AnnotationAssertion", Part::NotLogical),
        C::SubAnnotationPropertyOf(_) => ("SubAnnotationPropertyOf", Part::NotLogical),
        C::AnnotationPropertyDomain(_) => ("AnnotationPropertyDomain", Part::NotLogical),
        C::AnnotationPropertyRange(_) => ("AnnotationPropertyRangeOf", Part::NotLogical),
        C::Rule(_) => ("Rule", Part::Rule),
    })
}

// --- The essential set --------------------------------------------------------------

fn essential(
    root: &Model,
    imports: &[(ImportSource, Model)],
    docs: &[Doc],
    scopes: &[Scope],
    out: &mut Metrics,
) {
    let (iri, version) = crate::build::model_ontology_id(root);
    let version = match iri {
        Some(_) => version.unwrap_or_else(|| "no.iri".to_string()),
        None => "anonymousId".to_string(),
    };
    out.value("ontology_iri", iri.unwrap_or_else(|| "anonymousId".to_string()));
    out.value("ontology_version_iri", version);
    let annotations: BTreeSet<_> = root
        .ont
        .iter()
        .filter_map(|ac| match &ac.component {
            Component::OntologyAnnotation(a) => Some(&a.0),
            _ => None,
        })
        .collect();
    out.value("ontology_anno_count", annotations.len());

    for scope in scopes {
        out.value(scope.name("signature_entity_count"), scopes[1].signature.len());
        out.value(scope.name("class_count"), scope.count_of(Kind::Class));
        out.value(scope.name("obj_property_count"), scope.count_of(Kind::ObjectProperty));
        out.value(scope.name("dataproperty_count"), scope.count_of(Kind::DataProperty));
        out.value(scope.name("annotation_property_count"), scope.count_of(Kind::AnnotationProperty));
        out.value(scope.name("individual_count"), scope.count_of(Kind::NamedIndividual));
        out.value(scope.name("datatypes_count"), scope.count_of(Kind::Datatype));

        let (tbox, rbox, abox) = (scope.count_in(Part::T), scope.count_in(Part::R), scope.count_in(Part::A));
        out.value(scope.name("axiom_count"), scope.axioms.len());
        out.value(scope.name("logical_axiom_count"), scope.logical().len());
        out.value(scope.name("tbox_axiom_count"), tbox);
        out.value(scope.name("rbox_axiom_count"), rbox);
        out.value(scope.name("tboxrbox_axiom_count"), tbox + rbox);
        out.value(scope.name("abox_axiom_count"), abox);
        // A rule is in none of the three boxes the logical axioms are taken from.
        out.value(scope.name("rule_count"), 0);
    }

    let violations = |profile| profile::violations(root, imports, "Anonymous", profile);
    out.value("owl2", violations(Profile::Full).is_empty());
    out.value("owl2_el", violations(Profile::El).is_empty());
    out.value("owl2_ql", violations(Profile::Ql).is_empty());
    out.value("owl2_rl", violations(Profile::Rl).is_empty());
    let dl = violations(Profile::Dl);
    out.value("owl2_dl", dl.is_empty());
    let mut kinds = Tally::default();
    for violation in &dl {
        kinds.add(profile::violation_kind(violation));
    }
    out.map("owl2dl_profile_violation", kinds.counts);
    out.value("rdfs", scopes[1].axioms.iter().all(|held| is_rdfs(&held.ax.component)));

    // The one without a suffix is of every ontology of the closure, and the one
    // with it of the ontology alone.
    out.list("valid_imports", docs.iter().flat_map(|d| d.imports.iter().cloned()).collect());
    out.list("valid_imports_incl", docs[0].imports.clone());
}

/// Whether RDF Schema can state the axiom: it is no logical one, it types an
/// individual, relates two, gives a property a domain or a range, or puts one
/// named class or property under another.
fn is_rdfs(c: &Component<Str>) -> bool {
    use Component as C;
    let named = |ce: &CE<Str>| matches!(ce, CE::Class(_));
    match c {
        C::SubClassOf(ax) => named(&ax.sub) && named(&ax.sup),
        C::ClassAssertion(ax) => named(&ax.ce),
        C::SubObjectPropertyOf(ax) => {
            matches!(ax.sub, SubOPE::ObjectPropertyExpression(OPE::ObjectProperty(_)))
                && matches!(ax.sup, OPE::ObjectProperty(_))
        }
        C::ObjectPropertyDomain(_)
        | C::ObjectPropertyRange(_)
        | C::DataPropertyDomain(_)
        | C::DataPropertyRange(_)
        | C::ObjectPropertyAssertion(_)
        | C::DataPropertyAssertion(_) => true,
        _ => axiom_type(c).is_none_or(|(_, b)| b == Part::NotLogical),
    }
}

// --- The extended set ---------------------------------------------------------------

fn extended(root: &Model, docs: &[Doc], scopes: &[Scope], out: &mut Metrics) {
    let namespaces = Namespaces::of(root);
    let mut used: Vec<(String, String)> = Vec::new();
    out.value("syntax", syntax_name(root.syntax));

    for scope in scopes {
        let mut types = Tally::default();
        let mut expressions = Tally::default();
        for held in &scope.axioms {
            if let Some((name, _)) = axiom_type(&held.ax.component) {
                types.add(name);
            }
            for kind in held.expression_kinds() {
                expressions.add(kind);
            }
        }
        out.list(scope.name("axiom_types"), types.counts.iter().map(|(name, _)| name.clone()).collect());
        out.map(scope.name("axiom_type_count"), types.counts);
        out.map(scope.name("class_expression_count"), expressions.counts);

        let constructs = Constructs::of(scope.axioms.iter().map(|held| held.ax));
        out.value(scope.name("expressivity"), constructs.iter().map(|c| c.symbol()).collect::<String>());
        out.list(scope.name("constructs"), constructs.iter().map(|c| c.name().to_string()).collect());

        let builtin = datatypes(scope, docs, true);
        let own = datatypes(scope, docs, false);
        out.value(scope.name("dt_builtin_count"), builtin.len());
        out.value(scope.name("dt_notbuiltin_count"), own.len());

        // How many entities of each namespace the axioms name, counted once for
        // each axiom that names one.
        let mut by_axiom = Tally::default();
        for held in &scope.axioms {
            for (_, iri) in held.signature() {
                by_axiom.add(namespaces.note(&iri, &mut used));
            }
        }
        out.map(scope.name("namespace_axiom_count"), by_axiom.counts);
    }
    let mut by_entity = Tally::default();
    let mut seen = HashSet::new();
    for doc in std::iter::once(&docs[0]).chain(scopes[1].docs.iter().map(|&i| &docs[i])) {
        for entity in sorted_signature(doc) {
            if seen.insert(entity) {
                by_entity.add(namespaces.note(&entity.1, &mut used));
            }
        }
    }
    for scope in scopes {
        out.map(scope.name("namespace_entity_count"), by_entity.counts.clone());
    }
    out.map("curie_map", used);
}

/// The entities of an ontology in their own order: by kind, and by IRI.
fn sorted_signature<'d>(doc: &'d Doc) -> Vec<&'d (Kind, String)> {
    let mut out: Vec<&(Kind, String)> = doc.signature.iter().collect();
    out.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| crate::owlapi_hash::iri_cmp(&a.1, &b.1)));
    out
}

/// The prefixes an ontology's terms are counted under, the longest namespace
/// first. Of two that name one namespace, the earlier in the context counts.
struct Namespaces(Vec<(String, String)>);

impl Namespaces {
    fn of(model: &Model) -> Namespaces {
        let mut entries = model.context.entries();
        entries.sort_by_key(|(_, ns)| std::cmp::Reverse(ns.encode_utf16().count()));
        Namespaces(entries)
    }

    /// The prefix `iri` is under, which is added to `used` with its namespace;
    /// `prefix_unknown` when it is under none.
    fn note(&self, iri: &str, used: &mut Vec<(String, String)>) -> &str {
        match self.0.iter().find(|(_, ns)| iri.starts_with(ns.as_str())) {
            Some((prefix, ns)) => {
                if !used.iter().any(|(p, _)| p == prefix) {
                    used.push((prefix.clone(), ns.clone()));
                }
                prefix
            }
            None => "prefix_unknown",
        }
    }
}

/// What the syntax a document was read in is called. An ontology that a command
/// made is held as an RDF/XML document.
fn syntax_name(format: Option<crate::io::Format>) -> String {
    use crate::io::Format;
    match format {
        Some(Format::RdfXml) | None => "RDF/XML Syntax",
        Some(Format::OwlXml) => "OWL/XML Syntax",
        Some(Format::Functional) => "OWL Functional Syntax",
        Some(Format::Obo) => "OBO Format",
        Some(Format::OboGraph) => "OBO Graphs JSON",
        Some(Format::Manchester) => "Manchester OWL Syntax",
        Some(Format::Turtle) => "Turtle Syntax",
        Some(Format::NTriples) => "N-Triples Syntax",
    }
    .to_string()
}

/// The names of the datatypes a scope names that OWL 2 defines, or of those it
/// does not, each ontology's in their order.
fn datatypes(scope: &Scope, docs: &[Doc], builtin: bool) -> Vec<String> {
    let mut seen = HashSet::new();
    scope
        .docs
        .iter()
        .flat_map(|&place| sorted_signature(&docs[place]))
        .filter(|(kind, iri)| *kind == Kind::Datatype && builtin_datatype(iri).is_some() == builtin)
        .map(|(_, iri)| datatype_name(iri))
        .filter(|name| seen.insert(name.clone()))
        .collect()
}

/// A datatype's name: OWL 2's own in capitals, any other as an axiom writes it.
fn datatype_name(iri: &str) -> String {
    builtin_datatype(iri).unwrap_or_else(|| profile::iri_text(iri))
}

/// The name of a datatype OWL 2 defines, its words in capitals behind its
/// prefix: `XSD_NON_NEGATIVE_INTEGER`.
fn builtin_datatype(iri: &str) -> Option<String> {
    if !is_builtin(Kind::Datatype, iri) {
        return None;
    }
    let (namespace, local) = iri.split_once('#')?;
    let prefix = match namespace {
        "http://www.w3.org/1999/02/22-rdf-syntax-ns" => "RDF",
        "http://www.w3.org/2000/01/rdf-schema" => "RDFS",
        "http://www.w3.org/2002/07/owl" => "OWL",
        _ => "XSD",
    };
    let words = match local {
        "XMLLiteral" => "XML_LITERAL".to_string(),
        "NCName" | "NMTOKEN" | "anyURI" => match local {
            "anyURI" => "ANY_URI".to_string(),
            _ => local.to_uppercase(),
        },
        "dateTime" => "DATE_TIME".to_string(),
        "dateTimeStamp" => "DATE_TIME_STAMP".to_string(),
        _ => {
            let mut words = String::new();
            for (i, c) in local.chars().enumerate() {
                if c.is_ascii_uppercase() && i > 0 {
                    words.push('_');
                }
                words.push(c.to_ascii_uppercase());
            }
            words
        }
    };
    Some(format!("{prefix}_{words}"))
}

/// Whether the axiom names a class where no class expression can stand, and
/// not in one as well: the declaration of a class, or the class a disjoint
/// union makes.
fn names_a_class(c: &Component<Str>) -> bool {
    match c {
        Component::DeclareClass(_) => true,
        Component::DisjointUnion(ax) => !nested(c).contains(&CE::Class(ax.0.clone())),
        _ => false,
    }
}

/// The class expressions an axiom is made of, those inside another included,
/// each once.
fn nested(c: &Component<Str>) -> BTreeSet<&CE<Str>> {
    use horned_owl::model::Atom;
    use Component as C;
    let mut out = BTreeSet::new();
    match c {
        C::SubClassOf(ax) => {
            nested_in(&ax.sub, &mut out);
            nested_in(&ax.sup, &mut out);
        }
        C::EquivalentClasses(ax) => ax.0.iter().for_each(|ce| nested_in(ce, &mut out)),
        C::DisjointClasses(ax) => ax.0.iter().for_each(|ce| nested_in(ce, &mut out)),
        C::DisjointUnion(ax) => ax.1.iter().for_each(|ce| nested_in(ce, &mut out)),
        C::ObjectPropertyDomain(ax) => nested_in(&ax.ce, &mut out),
        C::ObjectPropertyRange(ax) => nested_in(&ax.ce, &mut out),
        C::DataPropertyDomain(ax) => nested_in(&ax.ce, &mut out),
        C::ClassAssertion(ax) => nested_in(&ax.ce, &mut out),
        C::HasKey(ax) => nested_in(&ax.ce, &mut out),
        C::Rule(rule) => {
            for atom in rule.head.iter().chain(&rule.body) {
                if let Atom::ClassAtom { pred, .. } = atom {
                    nested_in(pred, &mut out);
                }
            }
        }
        _ => {}
    }
    out
}

fn nested_in<'a>(ce: &'a CE<Str>, out: &mut BTreeSet<&'a CE<Str>>) {
    out.insert(ce);
    match ce {
        CE::ObjectIntersectionOf(v) | CE::ObjectUnionOf(v) => v.iter().for_each(|ce| nested_in(ce, out)),
        CE::ObjectComplementOf(bce)
        | CE::ObjectSomeValuesFrom { bce, .. }
        | CE::ObjectAllValuesFrom { bce, .. }
        | CE::ObjectMinCardinality { bce, .. }
        | CE::ObjectMaxCardinality { bce, .. }
        | CE::ObjectExactCardinality { bce, .. } => nested_in(bce, out),
        _ => {}
    }
}

// --- The description logic ----------------------------------------------------------

/// A construct of a description logic, in the order its symbols are written.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Construct {
    RoleDomainRange,
    ConceptComplexNegation,
    ConceptUnion,
    ConceptIntersection,
    UniversalRestriction,
    LimitedExistential,
    FullExistential,
    RoleHierarchy,
    RoleTransitive,
    RoleReflexivityChains,
    RoleComplex,
    Nominals,
    RoleInverse,
    F,
    N,
    Q,
    D,
}

impl Construct {
    fn name(self) -> &'static str {
        match self {
            Construct::RoleDomainRange => "ROLE_DOMAIN_RANGE",
            Construct::ConceptComplexNegation => "CONCEPT_COMPLEX_NEGATION",
            Construct::ConceptUnion => "CONCEPT_UNION",
            Construct::ConceptIntersection => "CONCEPT_INTERSECTION",
            Construct::UniversalRestriction => "UNIVERSAL_RESTRICTION",
            Construct::LimitedExistential => "LIMITED_EXISTENTIAL",
            Construct::FullExistential => "FULL_EXISTENTIAL",
            Construct::RoleHierarchy => "ROLE_HIERARCHY",
            Construct::RoleTransitive => "ROLE_TRANSITIVE",
            Construct::RoleReflexivityChains => "ROLE_REFLEXIVITY_CHAINS",
            Construct::RoleComplex => "ROLE_COMPLEX",
            Construct::Nominals => "NOMINALS",
            Construct::RoleInverse => "ROLE_INVERSE",
            Construct::F => "F",
            Construct::N => "N",
            Construct::Q => "Q",
            Construct::D => "D",
        }
    }

    fn symbol(self) -> &'static str {
        match self {
            Construct::RoleDomainRange => "RRESTR",
            Construct::ConceptComplexNegation => "C",
            Construct::ConceptUnion => "U",
            Construct::ConceptIntersection => "CINT",
            Construct::UniversalRestriction => "UNIVRESTR",
            Construct::LimitedExistential => "LIMEXIST",
            Construct::FullExistential => "E",
            Construct::RoleHierarchy => "H",
            Construct::RoleTransitive => "+",
            Construct::RoleReflexivityChains => "Rr",
            Construct::RoleComplex => "R",
            Construct::Nominals => "O",
            Construct::RoleInverse => "I",
            Construct::F => "F",
            Construct::N => "N",
            Construct::Q => "Q",
            Construct::D => "(D)",
        }
    }

    /// The constructs this one says already.
    fn covers(self) -> &'static [Construct] {
        match self {
            Construct::FullExistential => &[Construct::LimitedExistential],
            Construct::RoleReflexivityChains => &[Construct::RoleHierarchy, Construct::RoleTransitive],
            Construct::RoleComplex => {
                &[Construct::RoleReflexivityChains, Construct::RoleHierarchy, Construct::RoleTransitive]
            }
            Construct::N => &[Construct::F],
            Construct::Q => &[Construct::N, Construct::F],
            _ => &[],
        }
    }
}

/// The constructs a set of axioms uses.
#[derive(Default)]
struct Constructs(BTreeSet<Construct>);

impl Constructs {
    /// Those `axioms` use, without those another of them covers. Chains or
    /// reflexivity beside inverses make a complex role.
    fn of<'a>(axioms: impl Iterator<Item = &'a Ax>) -> BTreeSet<Construct> {
        let mut used = Constructs::default();
        for ax in axioms {
            used.axiom(&ax.component);
        }
        let mut found = used.0;
        if found.contains(&Construct::RoleReflexivityChains) && found.contains(&Construct::RoleInverse) {
            found.insert(Construct::RoleComplex);
        }
        let covered: Vec<Construct> = found.iter().flat_map(|c| c.covers()).copied().collect();
        for c in covered {
            found.remove(&c);
        }
        found
    }

    fn add(&mut self, c: Construct) {
        self.0.insert(c);
    }

    fn property(&mut self, p: &OPE<Str>) {
        if matches!(p, OPE::InverseObjectProperty(_)) {
            self.add(Construct::RoleInverse);
        }
    }

    fn axiom(&mut self, c: &Component<Str>) {
        use Component as C;
        use Construct as K;
        match c {
            C::SubClassOf(ax) => {
                self.class(&ax.sub);
                self.class(&ax.sup);
            }
            C::EquivalentClasses(ax) => ax.0.iter().for_each(|ce| self.class(ce)),
            C::DisjointClasses(ax) => {
                self.add(K::ConceptComplexNegation);
                ax.0.iter().for_each(|ce| self.class(ce));
            }
            C::DisjointUnion(ax) => {
                self.add(K::ConceptUnion);
                self.add(K::ConceptComplexNegation);
                ax.1.iter().for_each(|ce| self.class(ce));
            }
            C::ObjectPropertyDomain(ax) => {
                self.add(K::RoleDomainRange);
                self.class(&ax.ce);
                self.property(&ax.ope);
            }
            C::ObjectPropertyRange(ax) => {
                self.add(K::RoleDomainRange);
                self.class(&ax.ce);
                self.property(&ax.ope);
            }
            C::DataPropertyDomain(ax) => {
                self.add(K::RoleDomainRange);
                self.add(K::D);
                self.class(&ax.ce);
            }
            C::DataPropertyRange(_) => {
                self.add(K::RoleDomainRange);
                self.add(K::D);
            }
            C::FunctionalObjectProperty(ax) => {
                self.add(K::F);
                self.property(&ax.0);
            }
            C::InverseFunctionalObjectProperty(ax) => {
                self.add(K::RoleInverse);
                self.add(K::F);
                self.property(&ax.0);
            }
            C::FunctionalDataProperty(_) => {
                self.add(K::F);
                self.add(K::D);
            }
            C::SubObjectPropertyOf(ax) => {
                match &ax.sub {
                    SubOPE::ObjectPropertyChain(chain) => {
                        self.add(K::RoleReflexivityChains);
                        chain.iter().for_each(|p| self.property(p));
                    }
                    SubOPE::ObjectPropertyExpression(p) => {
                        self.add(K::RoleHierarchy);
                        self.property(p);
                    }
                }
                self.property(&ax.sup);
            }
            C::EquivalentObjectProperties(ax) => {
                self.add(K::RoleHierarchy);
                ax.0.iter().for_each(|p| self.property(p));
            }
            C::DisjointObjectProperties(ax) => {
                self.add(K::RoleComplex);
                ax.0.iter().for_each(|p| self.property(p));
            }
            C::InverseObjectProperties(_) => self.add(K::RoleInverse),
            C::SymmetricObjectProperty(ax) => {
                self.add(K::RoleInverse);
                self.property(&ax.0);
            }
            C::AsymmetricObjectProperty(ax) => {
                self.add(K::RoleComplex);
                self.property(&ax.0);
            }
            C::IrreflexiveObjectProperty(ax) => {
                self.add(K::RoleComplex);
                self.property(&ax.0);
            }
            C::ReflexiveObjectProperty(ax) => {
                self.add(K::RoleReflexivityChains);
                self.property(&ax.0);
            }
            C::TransitiveObjectProperty(ax) => {
                self.add(K::RoleTransitive);
                self.property(&ax.0);
            }
            C::SubDataPropertyOf(_) | C::EquivalentDataProperties(_) => {
                self.add(K::RoleHierarchy);
                self.add(K::D);
            }
            C::DisjointDataProperties(_) | C::DataPropertyAssertion(_) | C::NegativeDataPropertyAssertion(_) => {
                self.add(K::D)
            }
            C::ClassAssertion(ax) => self.class(&ax.ce),
            C::ObjectPropertyAssertion(ax) => self.property(&ax.ope),
            C::NegativeObjectPropertyAssertion(ax) => self.property(&ax.ope),
            C::DifferentIndividuals(_) => {
                self.add(K::ConceptUnion);
                self.add(K::Nominals);
                self.add(K::ConceptComplexNegation);
            }
            C::SameIndividual(_) => self.add(K::Nominals),
            _ => {}
        }
    }

    fn class(&mut self, ce: &CE<Str>) {
        use Construct as K;
        match ce {
            CE::Class(_) => {}
            CE::ObjectIntersectionOf(v) => {
                self.add(K::ConceptIntersection);
                v.iter().for_each(|ce| self.class(ce));
            }
            CE::ObjectUnionOf(v) => {
                self.add(K::ConceptUnion);
                v.iter().for_each(|ce| self.class(ce));
            }
            CE::ObjectComplementOf(ce) => {
                self.add(K::ConceptComplexNegation);
                self.class(ce);
            }
            CE::ObjectSomeValuesFrom { ope, bce } => {
                self.add(if is_thing(bce) { K::LimitedExistential } else { K::FullExistential });
                self.property(ope);
                self.class(bce);
            }
            CE::ObjectAllValuesFrom { ope, bce } => {
                self.add(K::UniversalRestriction);
                self.property(ope);
                self.class(bce);
            }
            CE::ObjectHasValue { ope, .. } => {
                self.add(K::Nominals);
                self.add(K::FullExistential);
                self.property(ope);
            }
            CE::ObjectMinCardinality { ope, bce, .. }
            | CE::ObjectMaxCardinality { ope, bce, .. }
            | CE::ObjectExactCardinality { ope, bce, .. } => {
                self.add(if is_thing(bce) { K::N } else { K::Q });
                self.class(bce);
                self.property(ope);
            }
            CE::ObjectHasSelf(ope) => {
                self.add(K::RoleComplex);
                self.property(ope);
            }
            CE::ObjectOneOf(_) => {
                self.add(K::ConceptUnion);
                self.add(K::Nominals);
            }
            CE::DataSomeValuesFrom { .. } => {
                self.add(K::FullExistential);
                self.add(K::D);
            }
            CE::DataAllValuesFrom { .. } | CE::DataHasValue { .. } => self.add(K::D),
            CE::DataMinCardinality { dr, .. }
            | CE::DataMaxCardinality { dr, .. }
            | CE::DataExactCardinality { dr, .. } => {
                self.add(if is_literal(dr) { K::N } else { K::Q });
                self.add(K::D);
            }
        }
    }
}

fn is_thing(ce: &CE<Str>) -> bool {
    matches!(ce, CE::Class(c) if c.0.as_ref().strip_prefix(OWL) == Some("Thing"))
}

// --- The whole set ------------------------------------------------------------------

fn all(docs: &[Doc], scopes: &[Scope], out: &mut Metrics) -> anyhow::Result<()> {
    let root = &docs[0];
    // How many of the ontology's axioms put something under a class, and how
    // many put an individual in one.
    let mut under: HashMap<&str, usize> = HashMap::new();
    let mut members: HashMap<&str, usize> = HashMap::new();
    for ax in &root.axioms {
        match &ax.component {
            Component::SubClassOf(ax) => {
                if let CE::Class(c) = &ax.sup {
                    *under.entry(c.0.as_ref()).or_default() += 1;
                }
            }
            Component::ClassAssertion(ax) => {
                if let CE::Class(c) = &ax.ce {
                    *members.entry(c.0.as_ref()).or_default() += 1;
                }
            }
            _ => {}
        }
    }
    let shapes: Vec<Shape> = docs.iter().map(Shape::of).collect();
    let checker = crate::cmd::reason::TautologyChecker::new();
    let mut tautologies: HashMap<&Ax, bool> = HashMap::new();
    let mut names = NamePatterns::default();

    for scope in scopes {
        let total = scope.classes().count() as f64;
        let sum = |of: &HashMap<&str, usize>| scope.classes().filter_map(|c| of.get(c)).sum::<usize>() as f64;
        out.value(scope.name("assert_n_subclass_avg"), sum(&under) / total);
        out.value(scope.name("instance_per_class_avg"), sum(&members) / total);
        out.value(
            scope.name("class_sgl_subcl_count"),
            scope.classes().filter(|c| under.get(c).is_some_and(|n| *n == 1)).count(),
        );

        // Each class is looked at in the first ontology that names it.
        let mut seen: HashSet<&str> = HashSet::new();
        let (mut supers, mut most, mut several) = (0, 0, 0);
        for &place in &scope.docs {
            let shape = &shapes[place];
            for class in docs[place].classes() {
                if !seen.insert(class) {
                    continue;
                }
                let named = shape.supers.get(class).copied().unwrap_or(0);
                supers += named.max(1);
                most = most.max(named);
                several += usize::from(shape.conjuncts.get(class).is_some_and(|ces| ces.len() > 1));
            }
        }
        out.value(scope.name("assert_n_superclass_avg"), supers as f64 / total);
        out.value(scope.name("named_supercl_count_max"), most);
        out.value(scope.name("multiple_inheritance_count"), several);

        let (mut subs, mut defined) = (HashSet::new(), HashSet::new());
        for &place in &scope.docs {
            subs.extend(shapes[place].subs.iter().copied());
            defined.extend(shapes[place].conjuncts.keys().copied());
        }
        out.value(scope.name("gci_hidden_count"), subs.intersection(&defined).count());
        out.value(scope.name("gci_count"), scope.axioms.iter().filter(|held| is_general(&held.ax.component)).count());

        let (mut complex, mut longest) = (0, 0);
        let (mut tbox_nominals, mut abox_nominals) = (false, false);
        let mut tautology_count = 0;
        let logical = scope.logical();
        for &held in &logical {
            let ax = held.ax;
            complex += usize::from(has_complex_side(&ax.component));
            longest = longest.max(length(held, &mut names)?);
            let nominal = nested(&ax.component)
                .iter()
                .any(|ce| matches!(ce, CE::ObjectOneOf(_) | CE::ObjectHasValue { .. }));
            match part(ax) {
                Part::A => abox_nominals |= nominal,
                _ => tbox_nominals |= nominal,
            }
            let tautology = *tautologies
                .entry(ax)
                .or_insert_with(|| !is_plain(&ax.component) && checker.is_tautology(&ax.component));
            tautology_count += usize::from(tautology);
        }
        out.value(scope.name("ax_complexrhs_count"), complex);
        out.value(scope.name("axiom_length_max"), longest);
        out.value(scope.name("tbox_nominals"), tbox_nominals);
        out.value(scope.name("abox_nominals"), abox_nominals);
        out.value(scope.name("tautology_count"), tautology_count);
        out.value(scope.name("most_freq_concept"), most_frequent_concept(&logical, &mut names)?);

        out.value(
            scope.name("undecl_entity_count"),
            scopes[1].signature.iter().filter(|e| !root.declared.contains(*e)).count(),
        );
        out.value(scope.name("certain_cycle"), has_cycle(&scope.axioms));

        let mut by_datatype = Tally::default();
        for held in &scope.axioms {
            for (kind, iri) in held.signature() {
                if kind == Kind::Datatype {
                    by_datatype.add(&datatype_name(&iri));
                }
            }
        }
        out.map(scope.name("datatypes_axiom_count"), by_datatype.counts);
        out.list(scope.name("datatypes_builtin"), datatypes(scope, docs, true));
        out.list(scope.name("datatypes_not_built_in"), datatypes(scope, docs, false));
    }
    Ok(())
}

/// What one ontology's axioms say of the classes they name.
struct Shape<'d> {
    /// How many axioms put the class under a named class.
    supers: HashMap<&'d str, usize>,
    /// The classes some axiom puts under anything.
    subs: HashSet<&'d str>,
    /// For each class of an equivalence, the members of its equivalences that
    /// are a named class or an intersection with one in it.
    conjuncts: HashMap<&'d str, BTreeSet<&'d CE<Str>>>,
}

impl<'d> Shape<'d> {
    fn of(doc: &'d Doc<'_>) -> Shape<'d> {
        let mut shape = Shape { supers: HashMap::new(), subs: HashSet::new(), conjuncts: HashMap::new() };
        for ax in &doc.axioms {
            match &ax.component {
                Component::SubClassOf(ax) => {
                    if let CE::Class(sub) = &ax.sub {
                        shape.subs.insert(sub.0.as_ref());
                        if matches!(ax.sup, CE::Class(_)) {
                            *shape.supers.entry(sub.0.as_ref()).or_default() += 1;
                        }
                    }
                }
                Component::EquivalentClasses(ax) => {
                    for ce in &ax.0 {
                        if let CE::Class(c) = ce {
                            let members = shape.conjuncts.entry(c.0.as_ref()).or_default();
                            members.extend(ax.0.iter().filter(|ce| has_named_conjunct(ce)));
                        }
                    }
                }
                _ => {}
            }
        }
        shape
    }
}

fn has_named_conjunct(ce: &CE<Str>) -> bool {
    match ce {
        CE::Class(_) => true,
        CE::ObjectIntersectionOf(v) => v.iter().any(has_named_conjunct),
        _ => false,
    }
}

/// Whether the axiom is about no named class: a subclass axiom over an
/// expression, or an equivalence or disjointness of nothing else.
fn is_general(c: &Component<Str>) -> bool {
    let anonymous = |ce: &CE<Str>| !matches!(ce, CE::Class(_));
    match c {
        Component::SubClassOf(ax) => anonymous(&ax.sub),
        Component::EquivalentClasses(ax) => ax.0.iter().all(anonymous),
        Component::DisjointClasses(ax) => ax.0.iter().all(anonymous),
        _ => false,
    }
}

/// Whether the superclass of a subclass axiom, or a member of an equivalence,
/// holds an expression other than a class, the complement of one, or an
/// intersection.
fn has_complex_side(c: &Component<Str>) -> bool {
    let complex = |ce: &CE<Str>| {
        let mut nested = BTreeSet::new();
        nested_in(ce, &mut nested);
        nested.iter().any(|ce| match ce {
            CE::Class(_) | CE::ObjectIntersectionOf(_) => false,
            CE::ObjectComplementOf(of) => !matches!(**of, CE::Class(_)),
            _ => true,
        })
    };
    match c {
        Component::SubClassOf(ax) => complex(&ax.sup),
        Component::EquivalentClasses(ax) => ax.0.iter().any(complex),
        _ => false,
    }
}

/// How many entities the axiom is written with, each as often as it is written
/// ([`NamePatterns`] says what counts as written).
/// The number and truth datatypes are not counted for a literal of theirs, but
/// where a data range names one, and neither is the range of a cardinality that
/// states none.
fn length(held: Held, names: &mut NamePatterns) -> anyhow::Result<usize> {
    const XSD: &str = "http://www.w3.org/2001/XMLSchema#";
    let bare = AnnotatedComponent { component: held.ax.component.clone(), ann: Default::default() };
    let text = crate::io::owlfunc::render_component_simple(&bare);
    let mut ranges = horned_owl::visitor::immutable::Walk::new(Ranges::default());
    ranges.component(&held.ax.component);
    let ranges = ranges.into_visit().0;
    entities::axiom_signature(held.model, held.ax)
        .iter()
        .filter(|(kind, iri)| {
            let unnamed = match iri.strip_prefix(XSD) {
                Some(local) => matches!(local, "integer" | "boolean" | "double" | "float"),
                None => iri == RDFS_LITERAL,
            };
            *kind != Kind::Datatype || !unnamed || ranges.get(iri).is_some_and(|n| *n > 0)
        })
        .map(|(_, iri)| names.count(iri, &text))
        .sum()
}

/// The names of entities, as patterns a text is searched for: a regular expression of
/// `java.util.regex`, in which a `.` is any character, a bracket groups and `?`, `*` and
/// `+` repeat what is before them. So `a.b` is found wherever `a_b` is, and `part(d)`
/// nowhere.
#[derive(Default)]
struct NamePatterns(HashMap<String, crate::dosdp::java::Regex>);

impl NamePatterns {
    /// How often the name of `iri` is found in `text`. A name that is no pattern, as
    /// one with a bracket that nothing closes, is an error.
    fn count(&mut self, iri: &str, text: &str) -> anyhow::Result<usize> {
        let name = profile::iri_text(iri);
        if name.is_ascii() && text.is_ascii() && !name.contains(['\\', '^', '$', '|', '?', '*', '+', '(', ')', '[', '{']) {
            return Ok(count_with_dots(&name, text));
        }
        let pattern = match self.0.entry(name) {
            Entry::Occupied(held) => held.into_mut(),
            Entry::Vacant(place) => {
                let pattern = crate::dosdp::java::Regex::new(place.key())
                    .map_err(|e| anyhow::anyhow!("the metrics search for each entity's IRI as a pattern, and {e}"))?;
                place.insert(pattern)
            }
        };
        Ok(pattern.find_all(text).map_err(anyhow::Error::msg)?.len())
    }
}

/// How often `name` is found in `text`, both of them ASCII, where each `.` of it stands
/// for any character but a line break. What is found does not overlap.
fn count_with_dots(name: &str, text: &str) -> usize {
    // The longest part of the name with no dot in it says where it can be.
    let mut at = 0;
    let parts = name.split('.').map(|part| {
        at += part.len() + 1;
        (at - part.len() - 1, part)
    });
    let (before, part) = parts.max_by_key(|(_, part)| part.len()).unwrap_or((0, name));
    let is_there = |start: usize| {
        text.as_bytes().get(start..start + name.len()).is_some_and(|there| {
            name.bytes().zip(there).all(|(n, t)| if n == b'.' { !matches!(t, b'\n' | b'\r') } else { n == *t })
        })
    };
    let (mut found, mut from) = (0, 0);
    while let Some(next) = text.get(from + before..).and_then(|rest| rest.find(part)) {
        let start = from + next;
        let is_there = is_there(start);
        found += usize::from(is_there);
        from = if is_there { start + name.len() } else { start + 1 };
    }
    found
}

/// How often each datatype is named by a data range.
#[derive(Default)]
struct Ranges(HashMap<String, i64>);

impl horned_owl::visitor::immutable::Visit<Str> for Ranges {
    fn visit_datatype(&mut self, d: &horned_owl::model::Datatype<Str>) {
        *self.0.entry(d.0.to_string()).or_default() += 1;
    }

    fn visit_class_expression(&mut self, ce: &CE<Str>) {
        if let CE::DataMinCardinality { dr, .. }
        | CE::DataMaxCardinality { dr, .. }
        | CE::DataExactCardinality { dr, .. } = ce
        {
            if is_literal(dr) {
                *self.0.entry(RDFS_LITERAL.to_string()).or_default() -= 1;
            }
        }
    }
}

fn is_literal(dr: &DR<Str>) -> bool {
    matches!(dr, DR::Datatype(d) if d.0.as_ref() == RDFS_LITERAL)
}

/// The class a superclass names most often ([`NamePatterns`]). A class counts as often as
/// the last subclass axiom about it names it in its superclass: one that names it in its
/// subclass alone sets it back to nothing, and no two axioms are added up. Of the
/// classes that count the same, it is the first a hash table holds.
fn most_frequent_concept(logical: &[Held], names: &mut NamePatterns) -> anyhow::Result<String> {
    let mut uses = Tally::default();
    for held in logical {
        let Component::SubClassOf(ax) = &held.ax.component else { continue };
        let superclass = profile::text(&ax.sup);
        for (kind, iri) in held.signature() {
            if kind == Kind::Class {
                *uses.count(&iri) = names.count(&iri, &superclass)?;
            }
        }
    }
    let mut most = (String::new(), 0);
    for (class, named) in by_hash(uses.counts, |(class, _)| class) {
        if named > most.1 {
            most = (class, named);
        }
    }
    Ok(most.0)
}

/// Whether the axiom is seen to be no tautology without asking a reasoner: it is
/// false in one of a few interpretations of a single element ([`World`]), or it
/// has a form that no property but a built-in one makes true of itself.
fn is_plain(c: &Component<Str>) -> bool {
    use Component as C;
    let own = |p: &OPE<Str>| !property_name(p).starts_with(OWL);
    let own_data = |p: &horned_owl::model::DataProperty<Str>| !p.0.as_ref().starts_with(OWL);
    let falsified = |ces: &[&CE<Str>], says: &dyn Fn(&[bool]) -> bool| {
        World::about(ces).iter().any(|world| {
            ces.iter().map(|ce| world.holds(ce)).collect::<Option<Vec<bool>>>().is_some_and(|values| !says(&values))
        })
    };
    match c {
        C::SubClassOf(ax) => falsified(&[&ax.sub, &ax.sup], &|v| !v[0] || v[1]),
        C::EquivalentClasses(ax) => {
            falsified(&ax.0.iter().collect::<Vec<_>>(), &|v| v.iter().all(|value| *value == v[0]))
        }
        C::DisjointClasses(ax) => {
            falsified(&ax.0.iter().collect::<Vec<_>>(), &|v| v.iter().filter(|value| **value).count() < 2)
        }
        C::ObjectPropertyDomain(ax) => own(&ax.ope) && World::FULL.holds(&ax.ce) == Some(false),
        C::ObjectPropertyRange(ax) => own(&ax.ope) && World::FULL.holds(&ax.ce) == Some(false),
        C::SubObjectPropertyOf(ax) => {
            own(&ax.sup)
                && match &ax.sub {
                    SubOPE::ObjectPropertyExpression(sub) => own(sub) && *sub != ax.sup,
                    SubOPE::ObjectPropertyChain(chain) => chain.len() > 1 && chain.iter().all(own),
                }
        }
        C::EquivalentObjectProperties(ax) => {
            ax.0.iter().all(own) && ax.0.iter().any(|p| property_name(p) != property_name(&ax.0[0]))
        }
        C::DisjointObjectProperties(ax) => ax.0.iter().all(own) && ax.0.len() > 1,
        C::InverseObjectProperties(ax) => own(&ax.0) && own(&ax.1),
        C::TransitiveObjectProperty(ax) => own(&ax.0),
        C::SymmetricObjectProperty(ax) => own(&ax.0),
        C::AsymmetricObjectProperty(ax) => own(&ax.0),
        C::ReflexiveObjectProperty(ax) => own(&ax.0),
        C::IrreflexiveObjectProperty(ax) => own(&ax.0),
        C::FunctionalObjectProperty(ax) => own(&ax.0),
        C::InverseFunctionalObjectProperty(ax) => own(&ax.0),
        C::SubDataPropertyOf(ax) => own_data(&ax.sub) && own_data(&ax.sup) && ax.sub != ax.sup,
        C::FunctionalDataProperty(ax) => own_data(&ax.0),
        C::DataPropertyRange(ax) => {
            own_data(&ax.dp) && matches!(ax.dr, DR::Datatype(_)) && !is_literal(&ax.dr)
        }
        C::ClassAssertion(ax) => falsified(&[&ax.ce], &|v| v[0]),
        C::ObjectPropertyAssertion(ax) => own(&ax.ope),
        C::NegativeObjectPropertyAssertion(ax) => own(&ax.ope),
        C::DataPropertyAssertion(ax) => own_data(&ax.dp),
        C::NegativeDataPropertyAssertion(ax) => own_data(&ax.dp),
        _ => false,
    }
}

fn property_name(p: &OPE<Str>) -> &str {
    let (OPE::ObjectProperty(p) | OPE::InverseObjectProperty(p)) = p;
    p.0.as_ref()
}

/// An interpretation of one element, which every individual is. Every object
/// property holds of it or none does, and no data property does.
struct World<'a> {
    members: Members<'a>,
    properties: bool,
}

/// The classes the element is in.
#[derive(Clone, Copy)]
enum Members<'a> {
    None,
    All,
    Only(&'a str),
    AllBut(&'a str),
}

impl World<'static> {
    /// The one where every property holds and every class is empty.
    const FULL: World<'static> = World { members: Members::None, properties: true };
}

impl<'a> World<'a> {
    /// Those that may tell an axiom over `ces` false.
    fn about(ces: &[&'a CE<Str>]) -> Vec<World<'a>> {
        let named = ces.iter().filter_map(|ce| match ce {
            CE::Class(c) if !c.0.as_ref().starts_with(OWL) => Some(c.0.as_ref()),
            _ => None,
        });
        let members = [Members::None, Members::All]
            .into_iter()
            .chain(named.flat_map(|name| [Members::Only(name), Members::AllBut(name)]));
        members
            .flat_map(|members| [false, true].map(|properties| World { members, properties }))
            .collect()
    }

    /// Whether the element is in `ce`. `None` where a data property that holds of
    /// everything would say.
    fn holds(&self, ce: &CE<Str>) -> Option<bool> {
        let property = |p: &OPE<Str>| match property_name(p).strip_prefix(OWL) {
            Some("topObjectProperty") => true,
            Some("bottomObjectProperty") => false,
            _ => self.properties,
        };
        // How many things of `bce` the element is related to by `p`.
        let related = |p: &OPE<Str>, bce: &CE<Str>| Some(u32::from(property(p) && self.holds(bce)?));
        let none = |dp: &horned_owl::model::DataProperty<Str>| {
            (dp.0.as_ref().strip_prefix(OWL) != Some("topDataProperty")).then_some(0u32)
        };
        Some(match ce {
            CE::Class(c) => match (c.0.as_ref().strip_prefix(OWL), self.members) {
                (Some("Thing"), _) => true,
                (Some("Nothing"), _) | (_, Members::None) => false,
                (_, Members::All) => true,
                (_, Members::Only(name)) => name == c.0.as_ref(),
                (_, Members::AllBut(name)) => name != c.0.as_ref(),
            },
            CE::ObjectIntersectionOf(v) => v.iter().try_fold(true, |all, ce| Some(self.holds(ce)? && all))?,
            CE::ObjectUnionOf(v) => v.iter().try_fold(false, |any, ce| Some(self.holds(ce)? || any))?,
            CE::ObjectComplementOf(ce) => !self.holds(ce)?,
            CE::ObjectOneOf(v) => !v.is_empty(),
            CE::ObjectSomeValuesFrom { ope, bce } => related(ope, bce)? > 0,
            CE::ObjectAllValuesFrom { ope, bce } => !property(ope) || self.holds(bce)?,
            CE::ObjectHasValue { ope, .. } | CE::ObjectHasSelf(ope) => property(ope),
            CE::ObjectMinCardinality { n, ope, bce } => related(ope, bce)? >= *n,
            CE::ObjectMaxCardinality { n, ope, bce } => related(ope, bce)? <= *n,
            CE::ObjectExactCardinality { n, ope, bce } => related(ope, bce)? == *n,
            CE::DataSomeValuesFrom { dp, .. } | CE::DataHasValue { dp, .. } => none(dp)? > 0,
            CE::DataAllValuesFrom { dp, .. } => none(dp)? == 0,
            CE::DataMinCardinality { n, dp, .. } => none(dp)? >= *n,
            CE::DataMaxCardinality { n, dp, .. } => none(dp)? <= *n,
            CE::DataExactCardinality { n, dp, .. } => none(dp)? == *n,
        })
    }
}

/// Whether the definition of some class, followed through the classes each
/// definition names, comes back to it. A class is defined by what it is put
/// under and what it is equivalent to.
fn has_cycle(axioms: &[Held]) -> bool {
    let mut uses: HashMap<&str, BTreeSet<&str>> = HashMap::new();
    for held in axioms {
        match &held.ax.component {
            Component::SubClassOf(ax) => {
                if let CE::Class(sub) = &ax.sub {
                    classes_of(&ax.sup, uses.entry(sub.0.as_ref()).or_default());
                }
            }
            Component::EquivalentClasses(ax) => {
                for (i, ce) in ax.0.iter().enumerate() {
                    if let CE::Class(c) = ce {
                        let named = uses.entry(c.0.as_ref()).or_default();
                        ax.0.iter().enumerate().filter(|(j, _)| *j != i).for_each(|(_, ce)| classes_of(ce, named));
                    }
                }
            }
            _ => {}
        }
    }
    // A depth-first walk that comes to a class it has not left yet has found one.
    let mut state: HashMap<&str, bool> = HashMap::new();
    for &start in uses.keys() {
        if state.contains_key(start) {
            continue;
        }
        state.insert(start, false);
        let mut path = vec![(start, uses[start].iter())];
        while let Some((class, next)) = path.last_mut() {
            match next.next() {
                Some(to) => match state.get(to) {
                    Some(false) => return true,
                    Some(true) => {}
                    None => {
                        if let Some(named) = uses.get(to) {
                            state.insert(to, false);
                            path.push((to, named.iter()));
                        }
                    }
                },
                None => {
                    state.insert(class, true);
                    path.pop();
                }
            }
        }
    }
    false
}

/// The classes `ce` names.
fn classes_of<'a>(ce: &'a CE<Str>, out: &mut BTreeSet<&'a str>) {
    let mut nested = BTreeSet::new();
    nested_in(ce, &mut nested);
    out.extend(nested.into_iter().filter_map(|ce| match ce {
        CE::Class(c) => Some(c.0.as_ref()),
        _ => None,
    }));
}

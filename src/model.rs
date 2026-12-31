//! Core ontology model for owlmake.
//!
//! We standardize on horned-owl's reference-counted concrete types (`RcStr`)
//! and use [`SetOntology`] as the canonical in-memory representation, since it
//! is a simple set of [`AnnotatedComponent`]s that every other horned-owl
//! ontology type converts to and from.

use horned_owl::curie::PrefixMapping;
use horned_owl::model::{AnnotatedComponent, Build, RcAnnotatedComponent, RcStr};
use horned_owl::ontology::component_mapped::ComponentMappedOntology;
use horned_owl::ontology::set::SetOntology;

/// `xsd:boolean`. The datatype that makes `owl:deprecated` mean deprecation:
/// a TYPED boolean marks it, while an untyped `"true"` — or one carrying a
/// language tag — is a string that happens to spell it and marks nothing.
/// Defined once because three separate readers ask the same question.
pub const XSD_BOOLEAN: &str = "http://www.w3.org/2001/XMLSchema#boolean";

/// The concrete IRI backing type used throughout owlmake.
pub type Str = RcStr;

/// Canonical in-memory ontology: a set of annotated components.
pub type Onto = SetOntology<RcStr>;

/// Component-mapped ontology, required by horned-owl's serializers.
pub type CmOnto = ComponentMappedOntology<RcStr, RcAnnotatedComponent>;

/// A loaded document as a functional write's banners see it, and as the names
/// of an OBO write's clauses do ([`ImportsClosure::names`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BannerDoc {
    pub iri: Option<String>,
    pub version: Option<String>,
    pub labels: DocLabels,
    /// The IRI it was imported under, where it was read as an import.
    pub imported_as: Option<String>,
    /// The IRIs it imports, in the order [`Model::imports`] gives them.
    pub imports: Vec<String>,
    /// The syntax it was read in ([`Model::syntax`]).
    pub syntax: Option<crate::io::Format>,
    /// The document that opened the pipeline, whose identity is the one it
    /// carries when written.
    pub root: bool,
}

type Labels = std::collections::HashMap<String, DocLabel>;

/// The label a document gives each entity. Where a rename has changed what they are,
/// they are worked out when they are first asked for ([`DocLabels::later`]): most
/// output names nothing by them.
#[derive(Clone)]
pub struct DocLabels(std::rc::Rc<std::cell::LazyCell<Labels, Box<dyn FnOnce() -> Labels>>>);

impl DocLabels {
    pub(crate) fn later(labels: impl FnOnce() -> Labels + 'static) -> DocLabels {
        DocLabels(std::rc::Rc::new(std::cell::LazyCell::new(Box::new(labels))))
    }
}

impl From<Labels> for DocLabels {
    fn from(labels: Labels) -> DocLabels {
        DocLabels::later(move || labels)
    }
}

impl Default for DocLabels {
    fn default() -> DocLabels {
        Labels::new().into()
    }
}

impl std::ops::Deref for DocLabels {
    type Target = Labels;
    fn deref(&self) -> &Labels {
        &self.0
    }
}

impl std::fmt::Debug for DocLabels {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        (**self).fmt(f)
    }
}

impl PartialEq for DocLabels {
    fn eq(&self, other: &DocLabels) -> bool {
        std::rc::Rc::ptr_eq(&self.0, &other.0) || **self == **other
    }
}

impl Eq for DocLabels {}

/// The text two ontologies' identities compare by, that of an IRI and a version
/// IRI: an ontology without an IRI is before every other.
pub(crate) fn identity_key(iri: Option<&str>, version: Option<&str>) -> Vec<u16> {
    iri.map(|iri| format!("<{iri}> <{}>", version.unwrap_or("null"))).unwrap_or_default().encode_utf16().collect()
}

/// The label a document gives an entity (see [`crate::io::entities::HeldLabel`]):
/// a literal's text, or an IRI value, which names the entity until a literal
/// does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DocLabel {
    Literal(String),
    Iri(String),
}

impl DocLabel {
    /// The label as a label provider shows it: a literal's text, or the short
    /// form of an IRI.
    pub fn short_form(&self) -> String {
        match self {
            DocLabel::Literal(text) => text.clone(),
            DocLabel::Iri(iri) => crate::owlapi_hash::iri_short_form(iri),
        }
    }
}

/// An import of the closure inlined into a model: its IRI, the document it was
/// read from (a file, or the address it was fetched from), and whether the root
/// imports it directly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportSource {
    pub iri: String,
    pub(crate) from: crate::io::imports::Origin,
    pub direct: bool,
}

impl ImportSource {
    /// The import read from the file `path`, whatever IRI names it.
    pub(crate) fn file(path: &std::path::Path) -> ImportSource {
        ImportSource { iri: String::new(), from: crate::io::imports::Origin::File(path.to_path_buf()), direct: false }
    }

    /// The file the document is, where it is one.
    pub(crate) fn path(&self) -> Option<&std::path::Path> {
        match &self.from {
            crate::io::imports::Origin::File(path) => Some(path),
            crate::io::imports::Origin::Web(_) => None,
        }
    }

    /// The ontology the document holds.
    pub(crate) fn read(&self) -> anyhow::Result<Model> {
        use crate::io::imports::Origin;
        match &self.from {
            Origin::File(path) => crate::io::load_import(path),
            Origin::Web(address) => crate::io::load_import_iri(address),
        }
    }

    /// Whether this is the document of `other`, however the two spell its path.
    pub(crate) fn is_of(&self, other: &ImportSource) -> bool {
        self.origin().is_some_and(|origin| other.origin() == Some(origin))
    }

    /// Where the document is, the same however its path is spelled.
    fn origin(&self) -> Option<crate::io::imports::Origin> {
        self.from.settled()
    }
}

/// What the commands of a chain have done to the ontologies a model imports, in order: each
/// change with the documents of the ontologies it was made to. The documents do not state
/// it, so whatever reads one again as an import of the model gives it its own.
#[derive(Clone, Debug, Default)]
pub struct ImportsChanged(Vec<(Vec<ImportSource>, ImportChange)>);

#[derive(Clone, Debug)]
enum ImportChange {
    /// The ontology has these axioms as well.
    Gained(Vec<AnnotatedComponent<RcStr>>),
    /// The entities of these IRIs have other IRIs, all changed at once.
    Renamed(std::collections::HashMap<String, String>),
}

impl ImportChange {
    fn make(&self, ontology: &mut Model) {
        use horned_owl::model::MutableOntology;
        match self {
            ImportChange::Gained(axioms) => {
                for axiom in axioms {
                    ontology.ont.insert(axiom.clone());
                }
            }
            ImportChange::Renamed(map) => crate::cmd::rename::rename_entities_at_once(ontology, map, |_| false),
        }
    }
}

impl ImportsChanged {
    /// The ontology read from `source` has `axioms` as well.
    pub(crate) fn add(&mut self, source: ImportSource, axioms: Vec<AnnotatedComponent<RcStr>>) {
        if !axioms.is_empty() {
            self.0.push((vec![source], ImportChange::Gained(axioms)));
        }
    }

    /// In the ontologies read from `sources`, the entities `map` maps are renamed.
    pub(crate) fn rename(&mut self, sources: Vec<ImportSource>, map: &std::collections::HashMap<String, String>) {
        if !map.is_empty() && !sources.is_empty() {
            self.0.push((sources, ImportChange::Renamed(map.clone())));
        }
    }

    /// Make to `ontology`, read from `source`, the changes that were made to it.
    pub(crate) fn give(&self, source: &ImportSource, ontology: &mut Model) {
        for (changed, change) in &self.0 {
            if changed.iter().any(|changed| changed.is_of(source)) {
                change.make(ontology);
            }
        }
    }

    /// Make to `closure`, which holds all the model imports, every change after the first
    /// `known`.
    pub(crate) fn give_closure(&self, known: usize, closure: &mut Model) {
        for (_, change) in self.0.iter().skip(known) {
            change.make(closure);
            if let ImportChange::Renamed(map) = change {
                let labels = crate::cmd::rename::labels_of(closure.ont.iter(), map);
                crate::cmd::rename::rename_what_imports_say(closure, map, &labels, self);
            }
        }
    }

    /// The documents whose ontologies have changed, each once.
    pub(crate) fn sources(&self) -> Vec<&ImportSource> {
        let mut sources: Vec<&ImportSource> = Vec::new();
        for source in self.0.iter().flat_map(|(changed, _)| changed) {
            if !sources.iter().any(|known| known.is_of(source)) {
                sources.push(source);
            }
        }
        sources
    }

    /// How many changes there have been.
    pub(crate) fn len(&self) -> usize {
        self.0.len()
    }
}

/// The entities of an ontology's imports closure: every ontology it imports,
/// directly or not, leaving out the ontology itself. A document is written
/// among them:
///
/// - RDF/XML and Turtle state the type of an entity the document names and
///   nothing declares, unless an imported ontology has the entity in its
///   signature and so declares it on the document's behalf ([`Model::imports_have`]);
/// - functional syntax and OWL/XML declare every entity of the document's
///   signature and the closure's that neither declares;
/// - RDF/XML binds a namespace prefix for every annotation property of the
///   closure's signature, as for the document's own, since a property is
///   written as an element name.
///
/// Entities are keyed `kind\0IRI` (`class`, `op`, `dp`, `ap`, `ni`, `dt`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImportsClosure {
    /// Every entity in the signature of an imported ontology, the datatype of
    /// each of its literals included.
    pub signature: std::collections::HashSet<String>,
    /// The entities an imported ontology declares.
    pub declared: std::collections::HashSet<String>,
    /// What each ontology of the closure names, by which a writer tells which of them
    /// names an entity first ([`ImportsClosure::first_named`]).
    pub(crate) naming: Vec<Naming>,
    /// Where each ontology of the closure was read from, in the order they were
    /// read — what a writer that renders every ontology of the closure on its
    /// own reads them back from.
    pub documents: Vec<ImportSource>,
    /// Whether the closure is still the ontology's although it imports nothing:
    /// its imports were taken out of it and the closure was kept, as `reason
    /// --create-new-ontology` takes them out. The ontology is written among it,
    /// and the commands after work on it, `merge` too, until one ends it
    /// (`crate::cmd::end_outliving_closure`). Otherwise functional syntax and
    /// OWL/XML write an ontology that imports nothing among no closure.
    pub outlives_imports: bool,
    /// The labels each imported ontology gives, which an OBO document names a
    /// clause's target by where it has no name for it itself. Empty for a
    /// document that names only what it labels itself, as those of a release
    /// `ontology-release-runner` writes do.
    pub labels: Vec<BannerDoc>,
}

/// The axioms the ontologies a model imports lend it, each with which of them the copy
/// is of. Several may state one axiom, and state it in different ways: a rule with its
/// atoms in another order, a label as `"x"` and as `"x"^^xsd:string`
/// ([`crate::identity`]). The copy lent is that of the first of them in the order of
/// their identities ([`identity_key`]), which decides where the axiom is written among
/// others.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lent {
    /// Each axiom, by the place of its ontology in `ontologies`, or by none
    /// ([`Lent::NO_COPY`]).
    axioms: std::collections::HashMap<AnnotatedComponent<RcStr>, u32>,
    ontologies: Vec<Vec<u16>>,
}

impl Lent {
    /// What stands for the ontology of an axiom that is no copy of one an ontology
    /// states.
    const NO_COPY: u32 = u32::MAX;

    pub fn contains(&self, ac: &AnnotatedComponent<RcStr>) -> bool {
        self.axioms.contains_key(ac)
    }

    pub fn is_empty(&self) -> bool {
        self.axioms.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = &AnnotatedComponent<RcStr>> {
        self.axioms.keys()
    }

    /// The axioms of each ontology, in the order of their identities, and then those that
    /// are no copy of one an ontology states.
    pub(crate) fn of_each(&self) -> impl Iterator<Item = Vec<&AnnotatedComponent<RcStr>>> {
        let mut order: Vec<usize> = (0..self.ontologies.len()).collect();
        order.sort_by_key(|&ontology| &self.ontologies[ontology]);
        let mut place = vec![0; order.len()];
        for (at, ontology) in order.into_iter().enumerate() {
            place[ontology] = at;
        }
        let mut each = vec![Vec::new(); place.len() + 1];
        for (ac, of) in &self.axioms {
            each[place.get(*of as usize).copied().unwrap_or(place.len())].push(ac);
        }
        each.into_iter()
    }

    /// The identity ([`identity_key`]) of the ontology that states `ac`, which is lent as a
    /// copy of what it states.
    pub(crate) fn stated_by(&self, ac: &AnnotatedComponent<RcStr>) -> Option<&[u16]> {
        self.ontologies.get(*self.axioms.get(ac)? as usize).map(Vec::as_slice)
    }

    /// Have `ac` lent as an axiom that is no copy of one an ontology states.
    pub fn insert(&mut self, ac: AnnotatedComponent<RcStr>) {
        self.axioms.entry(ac).or_insert(Self::NO_COPY);
    }

    pub fn remove(&mut self, ac: &AnnotatedComponent<RcStr>) -> bool {
        self.axioms.remove(ac).is_some()
    }

    pub fn clear(&mut self) {
        *self = Lent::default();
    }

    /// The ontology of `identity`, to lend axioms of.
    pub(crate) fn ontology(&mut self, identity: Vec<u16>) -> u32 {
        self.ontologies.push(identity);
        self.ontologies.len() as u32 - 1
    }

    /// Have `ac` lent as `ontology` states it.
    pub(crate) fn lend(&mut self, ac: AnnotatedComponent<RcStr>, ontology: u32) {
        self.axioms.insert(ac, ontology);
    }

    /// Whether `ac` is lent as an ontology states it that comes after `ontology`.
    pub(crate) fn is_of_one_after(&self, ac: &AnnotatedComponent<RcStr>, ontology: u32) -> bool {
        let of = self.axioms.get(ac).and_then(|of| self.ontologies.get(*of as usize));
        of.is_some_and(|of| self.ontologies[ontology as usize] < *of)
    }

    /// Have each axiom stated as `state` states it.
    pub(crate) fn restate(&mut self, state: impl Fn(&AnnotatedComponent<RcStr>) -> AnnotatedComponent<RcStr>) {
        self.axioms = self.axioms.drain().map(|(ac, of)| (state(&ac), of)).collect();
    }
}

impl IntoIterator for Lent {
    type Item = AnnotatedComponent<RcStr>;
    type IntoIter = std::collections::hash_map::IntoKeys<AnnotatedComponent<RcStr>, u32>;

    fn into_iter(self) -> Self::IntoIter {
        self.axioms.into_keys()
    }
}

impl<'l> IntoIterator for &'l Lent {
    type Item = &'l AnnotatedComponent<RcStr>;
    type IntoIter = std::collections::hash_map::Keys<'l, AnnotatedComponent<RcStr>, u32>;

    fn into_iter(self) -> Self::IntoIter {
        self.axioms.keys()
    }
}

/// What an ontology of an imports closure names.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Naming {
    /// The IRI it is imported by, and its own.
    iris: Vec<String>,
    /// What it stands by among the ontologies of a closure ([`identity_key`]).
    identity: Vec<u16>,
    imports: Vec<String>,
    /// The entities it names and does not declare itself, by the keys of
    /// [`ImportsClosure::signature`], in natural order. Those built in are left out.
    pub(crate) undeclared: Vec<String>,
}

impl ImportsClosure {
    /// Add an imported ontology, read from `source`.
    pub fn add(&mut self, source: ImportSource, imported: &Model) {
        self.add_entities(&source, imported);
        self.documents.push(source);
    }

    /// The place of each entity that an ontology of the closure names and does not
    /// declare, among the entities the ontologies name: the ontologies in the order of
    /// their identities, each ahead of those it imports itself, and the entities of each in
    /// natural order.
    pub(crate) fn first_named(&self) -> std::collections::HashMap<&str, usize> {
        let mut by_identity: Vec<&Naming> = self.naming.iter().collect();
        by_identity.sort_by(|a, b| a.identity.cmp(&b.identity));
        /// The ontologies `from` imports, directly or not.
        fn reached<'a>(from: &'a Naming, all: &[&'a Naming], into: &mut Vec<*const Naming>) {
            for of in all.iter().filter(|of| from.imports.iter().any(|iri| of.iris.contains(iri))) {
                if !into.contains(&(*of as *const Naming)) {
                    into.push(*of);
                    reached(of, all, into);
                }
            }
        }
        fn name<'a>(
            of: &'a Naming,
            all: &[&'a Naming],
            seen: &mut Vec<*const Naming>,
            places: &mut std::collections::HashMap<&'a str, usize>,
        ) {
            if seen.contains(&(of as *const Naming)) {
                return;
            }
            seen.push(of);
            for entity in &of.undeclared {
                let place = places.len();
                places.entry(entity.as_str()).or_insert(place);
            }
            let mut below = Vec::new();
            reached(of, all, &mut below);
            all.iter().filter(|of| below.contains(&(**of as *const Naming))).for_each(|of| name(of, all, seen, places));
        }
        let (mut seen, mut places) = (Vec::new(), std::collections::HashMap::new());
        by_identity.iter().for_each(|of| name(of, &by_identity, &mut seen, &mut places));
        places
    }

    /// The name each entity has among `root` and the ontologies of its closure:
    /// the literal label of the first that gives it one, the ontologies taken in
    /// the order of their identities, `root` among them.
    pub fn names(&self, root: &BannerDoc) -> std::collections::HashMap<String, String> {
        let mut docs: Vec<&BannerDoc> = self.labels.iter().chain([root]).collect();
        docs.sort_by_key(|doc| identity_key(doc.iri.as_deref(), doc.version.as_deref()));
        let mut names = std::collections::HashMap::new();
        for doc in docs {
            for (subject, label) in doc.labels.iter() {
                if let DocLabel::Literal(text) = label {
                    names.entry(subject.clone()).or_insert_with(|| text.clone());
                }
            }
        }
        names
    }

    /// The ontologies of the closure have lost axioms and are left with those of `left`:
    /// an entity none of these names is none of the closure's any more, and one that none
    /// declares is not declared there.
    pub(crate) fn are_left_with(&mut self, left: &Model) {
        use crate::io::entities::{closure_key, declared, is_builtin, natural_order_of, signature};
        let (named, declared) = (signature(left), declared(left));
        let undeclared = named.iter().filter(|entity| !is_builtin(entity.0, &entity.1) && !declared.contains(entity));
        let mut undeclared: Vec<_> = undeclared.collect();
        undeclared.sort_by(|a, b| natural_order_of(a, b));
        let mut undeclared: Vec<String> = undeclared.into_iter().map(|(kind, iri)| closure_key(*kind, iri)).collect();
        let was_declared = std::mem::take(&mut self.declared);
        self.declared = declared.iter().map(|(kind, iri)| closure_key(*kind, iri)).collect();
        self.signature = named.iter().map(|(kind, iri)| closure_key(*kind, iri)).collect();
        for naming in &mut self.naming {
            naming.undeclared.retain(|entity| self.signature.contains(entity));
        }
        // Where there is one ontology, what is named and not declared is its own.
        match &mut self.naming[..] {
            [only] => only.undeclared = undeclared,
            [first, ..] => {
                undeclared.retain(|entity| was_declared.contains(entity));
                first.undeclared.append(&mut undeclared);
            }
            [] => {}
        }
    }

    fn add_entities(&mut self, source: &ImportSource, imported: &Model) {
        use crate::io::entities::{closure_key, declared, is_builtin, natural_order_of, signature};
        let (named, declared) = (signature(imported), declared(imported));
        let undeclared = named.iter().filter(|entity| !is_builtin(entity.0, &entity.1) && !declared.contains(entity));
        let mut undeclared: Vec<_> = undeclared.collect();
        undeclared.sort_by(|a, b| natural_order_of(a, b));
        let id = imported.ont.iter().find_map(|ac| match &ac.component {
            horned_owl::model::Component::OntologyID(id) => Some(id),
            _ => None,
        });
        let [iri, version] =
            [id.and_then(|id| id.iri.as_ref()), id.and_then(|id| id.viri.as_ref())].map(|iri| iri.map(|iri| iri.to_string()));
        self.naming.push(Naming {
            identity: identity_key(iri.as_deref(), version.as_deref()),
            iris: [Some(source.iri.clone()), iri, version].into_iter().flatten().collect(),
            imports: imported.imports(),
            undeclared: undeclared.into_iter().map(|(kind, iri)| closure_key(*kind, iri)).collect(),
        });
        self.signature.extend(named.into_iter().map(|(kind, iri)| closure_key(kind, &iri)));
        self.declared.extend(declared.into_iter().map(|(kind, iri)| closure_key(kind, &iri)));
    }

    /// The annotation properties in the closure's signature.
    pub fn annotation_properties(&self) -> impl Iterator<Item = &str> {
        self.signature.iter().filter_map(|key| key.strip_prefix("ap\0"))
    }
}

/// One recorded node of an axiom (`Model::shared_occurrences`): an anonymous
/// expression in it that is one object with every other recorded occurrence
/// of the same node.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SharedNode {
    /// The node's structure: the `anon_sig_hash` of its signature.
    pub sig: u64,
    /// The shared object the node belongs to — the merged class whose
    /// defining expression it is, or lies inside.
    pub group: u64,
    /// Whether the node lies inside that object rather than being it.
    pub inside: bool,
}

impl SharedNode {
    /// The group the node itself is numbered under: the object's own group, or
    /// for a node inside it, that group mixed with the node's structure — the
    /// group every occurrence of that node inside that object shares.
    pub fn node_group(&self) -> u64 {
        if self.inside {
            descendant_group(self.group, self.sig)
        } else {
            self.group
        }
    }
}

/// The group of the node with structure `sig` inside the shared object of
/// group `group`.
pub fn descendant_group(group: u64, sig: u64) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (group, sig, "inside").hash(&mut h);
    h.finish()
}

/// An ontology together with the prefix/namespace mapping used to render it.
///
/// This is the value that flows between commands in a pipeline.
pub struct Model {
    pub ont: Onto,
    pub prefixes: PrefixMapping,
    pub build: Build<RcStr>,
    /// External `entity IRI → label` overrides for the functional-syntax
    /// `# Class: … (label)` banner comments — used when the ontology itself
    /// carries no `rdfs:label` for an entity (e.g. `mint`, which serialises the
    /// edit file but resolves banner labels from its import closure). Empty for
    /// ordinary models.
    pub banner_labels: std::collections::HashMap<String, DocLabel>,
    /// Every document this pipeline has loaded, as the banners of a functional
    /// write see them: the document that opened the pipeline, each one merged
    /// into it and each one its closure named, with the label each gives an
    /// entity. A write banners an entity with the label of the first document
    /// that has one, in the order the set of loaded documents is iterated in.
    /// Empty until a pipeline that writes functional syntax starts.
    pub banner_docs: Vec<BannerDoc>,
    /// Whether this stands for no ontology at all: what a pipeline that names
    /// no input starts from, until one is read or made ([`Model::unopened`]).
    pub unopened: bool,
    /// Where a pipeline read this ontology from, until a command works on it: a
    /// `merge` whose inputs name that document names the one reading of it that
    /// was made. Every other mention is a reading of its own, and so is one a
    /// later command makes.
    pub read_from: Option<ReadFrom>,
    /// How this ontology came to be open.
    pub opened: Opened,
    /// The default namespace an RDF/XML document declared as it was read.
    pub declared_default: Option<String>,
    /// The base of the OWL/XML document this was read from: its `xml:base` as
    /// written, or the IRI of the document itself where it states none.
    pub document_base: Option<String>,
    /// The default namespace the document is written with; `None` for the one its
    /// ontology IRI gives.
    pub default_namespace: Option<String>,
    /// The syntax the document was read in; `None` for an ontology a command made.
    pub syntax: Option<crate::io::Format>,
    /// Whether an OBO write of this model refuses a frame that carries a
    /// single-valued tag twice. On by default; `convert --check false` turns it
    /// off for the document it writes (see [`Model::begin_command`]).
    pub obo_structure_check: bool,
    /// Whether the comments an OBO write's `owl-axioms:` clause has over each
    /// entity name it by its label, as those of a functional-syntax document do,
    /// and not by its IRI.
    pub obo_axioms_labelled: bool,
    /// Per owning entity, the FNV-1a hashes of the anonymous class-expression
    /// signatures that shared ONE blank node in the RDF/XML this model came from.
    ///
    /// `rdf:nodeID` vs inline is decided by blank-node IDENTITY in the source, not
    /// by structural equality: reading `reasoned.owl` gives ONE expression object
    /// referenced by two axioms, which re-emits as one node — while the same axioms
    /// written as OFN text parse to two distinct objects and get two nodes. A build
    /// hands the model to a command it runs as an OFN file, which cannot express that
    /// identity, so this field carries it across.
    pub shared_anon: std::collections::HashMap<String, std::collections::HashSet<u64>>,
    /// Which anonymous expressions shared ONE blank node in the RDF/XML write
    /// this model most recently went through.
    ///
    /// OFN cannot express that two anonymous expressions were one node, and the
    /// `rdf:nodeID`-vs-inline choice depends on exactly that, so the fact has to
    /// travel from an RDF/XML write to an OFN file handed on right after it. Carried
    /// on the model it describes, it travels exactly as far as the model does —
    /// through a thread-local it would couple one write's output to whether an
    /// earlier write happened to run on the same thread, so the same plan could
    /// produce different bytes depending on execution order.
    pub rdf_shared_anon: std::collections::HashMap<String, std::collections::HashSet<u64>>,
    /// Whether what this ontology imports is in it: a command reasons, filters
    /// and queries over the whole closure, so the axioms of its imports are lent
    /// to it ([`imported_components`](Self::imported_components)).
    ///
    /// Its `Import` components are what it imports, whether this is so or not,
    /// and no other record says it. While it is so they stand for content the
    /// ontology holds, so a rendering of it states none; a save of the root
    /// (`crate::cmd::set_imports_apart`) takes the content back out, and the
    /// document it writes imports what the components say.
    pub closure_lent: bool,
    /// Where each inlined import was read from, in the order they were
    /// resolved — what a command that keeps every document of the closure as a
    /// graph of its own reads them back from.
    pub import_sources: Vec<ImportSource>,
    /// The components that inlining the closure CONTRIBUTED — every component an
    /// import added that the root did not already assert.
    ///
    /// A command works over the whole closure and writes the root ontology, so
    /// the axioms the closure lent it are removed again on save: written with
    /// them, a document that imports would freeze one version of an import into
    /// a file that also tells its consumer to load whatever the IRI resolves to
    /// later.
    ///
    /// A command whose product is a NEW ontology built out of the closure —
    /// `merge`, `extract`, `subset` — says so with
    /// [`Model::detach_import_closure`], and then what came from an import is its
    /// own content and is written.
    pub imported_components: Lent,
    /// The components an import states and the root asserts as well. They are the
    /// root's, and once the root drops one the closure still holds it.
    pub also_imported: std::collections::HashSet<AnnotatedComponent<RcStr>>,
    /// The axioms that say of one thing that it is the same as itself and that no document
    /// stated: a command made each, by giving the members of a set one name or for the entry
    /// what it names then has. Each holds its member once (see `io::lone_members`).
    pub made_of_one: std::collections::HashSet<AnnotatedComponent<RcStr>>,
    /// The content of the imports closure while it is held apart from the root:
    /// a command that works on the root alone, and a save, leave it here for the
    /// next command that works on the closure.
    pub imports_apart: Option<ImportsApart>,
    /// What the commands before have done to the ontologies this one imports.
    pub imports_changed: ImportsChanged,
    /// The labels the ontology has come to have since it was opened. An entity's set of
    /// assertions has them behind the ones it had ([`crate::io::entities::held_labels`]).
    pub labels_since: LabelsSince,
    /// Where the imports of this document are found, for a command that works on
    /// the closure of a document read without it.
    pub imports_from: Option<ImportsFrom>,
    /// The ontology says what it imports and none of that is read with it: it is a new
    /// ontology a command has built, and nothing has opened for it the documents its
    /// import declarations name ([`Model::leave_imports_unread`]). Whatever works on it,
    /// in the same chain or in the process of a build's next step, has the declarations
    /// and no content for them.
    pub imports_unread: bool,
    /// Entities whose axioms hold a blank node the source names from more than one
    /// place — positive evidence that two structurally-equal anonymous expressions
    /// really are ONE blank node. Absent that evidence, each occurrence is a node
    /// of its own. Each entity has the keys of the expressions it shares
    /// (`io::shared_key`), or `*` for one of a form that has none.
    pub owl_shared_owners:
        std::collections::HashMap<String, std::collections::HashSet<String>>,
    /// The edges of an RDF source, each by its subject and its property, of which
    /// several annotated axioms name one blank node as the target: those axioms state
    /// one edge between them. Of any other, each has a node of its own
    /// (`io::one_target`).
    pub one_target: std::collections::HashSet<(String, String)>,
    /// The import IRIs in document order. The in-memory ontology is an unordered
    /// set, so the source file's `Import(...)` order is recorded here, and the
    /// functional-syntax writer emits its `Import(...)` lines in this order. Empty
    /// when the order is unknown. It orders the `Import` components and is no
    /// record of them: an IRI here that no component holds is not written.
    pub import_order: Vec<String>,
    /// The IRIs the document this was read from names its imports by, in the order it
    /// names them, which [`Model::imports`] gives them in. It is no record of what the
    /// ontology imports: an IRI here that no component holds is not imported.
    pub imports_named: Vec<String>,
    /// `idspace:` declarations to emit in OBO output — the non-builtin prefixes
    /// (`prefix`, `namespace`) of the source document's prefix map, listed whether
    /// or not any id is shortened with them. Populated from the raw document at read
    /// time (RDF/XML has no formal prefix map so it is scanned). Empty when the
    /// source is not an OWL document (an obo→obo trip keeps its own).
    pub idspaces: Vec<(String, String)>,
    /// Prefixes an OBO rendering declares with an `idspace:` line whether or
    /// not an id is shortened with them: an OBO source's own `idspace:` lines,
    /// the prefixes the command line adds to a cleaned OBO write
    /// (`convert --clean-obo`), and a build's `convert --add-prefixes` context,
    /// so mondo's `config/prefixes.jsonld` yields `idspace: ICD11` even with
    /// zero ICD11 references. Recorded apart from the CURIE map, which also
    /// binds prefixes no document declared.
    pub explicit_prefixes: Vec<(String, String)>,
    /// Every `xmlns:PREFIX="NS"` declaration from an RDF/XML source, in document
    /// order, including built-in prefixes (owl, rdf, rdfs, xsd, xml, obo, …) that
    /// `idspaces` filters out. This is the full prefix map the RDF/XML writer
    /// re-declares on `rdf:RDF`. Empty otherwise.
    pub rdf_prefixes: Vec<(String, String)>,
    /// Prefix bindings this ontology's CONSTRUCTION brought, for an ontology built
    /// from something that is not an OWL document.
    ///
    /// A model built from a table inherits no xmlns block
    /// (`format_prefixes_cleared`), but it is not therefore a document with no
    /// prefixes: the table's own CURIEs are bindings, and the document declares
    /// them. `babelon convert` is the case — `HP:0000001` binds
    /// `HP` to `http://purl.obolibrary.org/obo/HP_`, and the translation ontologies
    /// open `xmlns:HP="http://purl.obolibrary.org/obo/HP_"`. Only bindings the
    /// built-in namespaces do not already cover are recorded; the writer sorts the
    /// whole block by prefix length, so where they land is not this field's
    /// business.
    pub built_prefixes: Vec<(String, String)>,
    /// Prefixes the command line adds to the document it writes
    /// (`--add-prefix`, `--add-prefixes`). Every prefix-format writer — RDF/XML,
    /// functional syntax, OWL/XML, Manchester, Turtle — declares each one, used
    /// or not, over the source document's own, and abbreviates with it.
    pub added_prefixes: Vec<(String, String)>,
    /// Per class IRI, the `genidN` blank-node ids referenced by `rdf:nodeID` in
    /// the class body, in document order. The RDF/XML writer assigns them
    /// positionally to the class's annotated anonymous superclasses
    /// (rendered `rdf:nodeID="genidN"`, defined separately, reified) — the source
    /// document's blank-node numbering isn't reconstructible from horned's model.
    pub owl_genid_refs: std::collections::HashMap<String, Vec<String>>,
    /// Per subject IRI, the `rdfs:label` values in the order the source document
    /// carried them. Where two labels land in the same slot of the subject's
    /// assertion set, the one read first is the one the `! …` comments name.
    pub owl_label_order: std::collections::HashMap<String, Vec<String>>,
    /// The entities of the ontologies this one imports, directly or not, which
    /// decide how this one is written (see [`ImportsClosure`]); `None` until
    /// they have been read.
    pub imports_closure: Option<ImportsClosure>,
    /// The digest of the ontology's own content as it was read
    /// ([`Model::root_digest`]), taken for a document that imports; `None` for
    /// one built rather than read, and once a command has changed it in the way
    /// that counts whatever its content ([`Model::mark_root_changed`]). A
    /// functional-syntax or OWL/XML write of an ontology whose content is no
    /// longer as read declares none of the entities only its imports name.
    pub root_as_read: Option<u64>,
    /// True when this model's untyped literals are `xsd:string` rather than
    /// `rdf:PlainLiteral` — which changes the RDF/XML writer's ordering.
    ///
    /// A literal with no datatype and no language carries one of two datatypes:
    /// `rdf:PlainLiteral` or `xsd:string`. Both render bare, but literals compare by
    /// DATATYPE IRI FIRST, then the lexical form, then the language — so which one
    /// is in play reorders a subject's triples. `rdf:PlainLiteral` is
    /// `…/1999/02/22-rdf-syntax-ns#PlainLiteral` and sorts before every `xsd:`
    /// datatype; `xsd:string` sorts after `xsd:anyURI`.
    ///
    /// On a class carrying `IAO_0000233 "…7189"` (untyped) and
    /// `IAO_0000233 "…9285"^^xsd:anyURI`: OFN, RDF/XML and the
    /// command chain (merge/reason/relax/reduce/filter) all keep `rdf:PlainLiteral`
    /// and emit `7189` first, while `query --update`, Turtle input and OBO input
    /// give `xsd:string` and emit `9285` first. `mondo-simple.owl`'s chain ends
    /// `… filter reduce query --update … annotate`, so its output takes the
    /// `xsd:string` ordering.
    pub plain_literals_typed: bool,
    /// RDF/XML write profile that renders every anonymous class expression
    /// inline at each place it is referenced — an annotated axiom's
    /// `owl:annotatedTarget` carries a full copy of the expression rather than a
    /// reference, and no `rdf:nodeID` appears anywhere in the document — and
    /// stamps the OWL API 4.5.6 banner. The owltools emulation
    /// ([`crate::cmd::owltools_ops`]) saves under this profile; every other save
    /// shares blank nodes between an annotated edge and its reification.
    pub owlapi_456: bool,
    /// The prefixes a CURIE the command line gives is read with
    /// ([`crate::context`]): never this document's own, which say only how it
    /// writes its IRIs.
    pub context: crate::context::Context,
    /// `owner\u{1}signature -> group` for superclass expressions that are ONE
    /// object asserted for several owners, rendered inline at each.
    ///
    /// Two steps produce that shape. `span_gaps` re-links the ontology's own
    /// expression object through a removed intermediate onto several retained
    /// subclasses; only signatures whose every occurrence traces to a single
    /// source expression are recorded, so two structurally-equal expressions from
    /// different sources stay distinct. `materialize` builds one `∃P.D` per
    /// (property, filler) and asserts it for every subclass that gets it.
    ///
    /// One object means ONE blank node however many classes carry it — and each
    /// entity references it once, so it still renders inline and only the
    /// numbering moves. That is what separates this from `cross_shared`, whose
    /// members render as `rdf:nodeID` references.
    pub span_shared: std::collections::HashMap<String, u64>,
    /// `owner\u{1}key -> group` for blank nodes the SOURCE shared between several
    /// entities (see `io::shared_key::sharing`), the key being the node's
    /// expression's (`io::shared_key`), marked where the entity holds the node
    /// inside another expression (`io::shared_key::inside`).
    ///
    /// Where the source shared a node with a general axiom, or an atom between rules, the
    /// owner is the axiom itself (`io::shared_key::axiom`), and there is an entry for each
    /// that holds it. The entry names all that the axiom says, so a command has nothing to
    /// keep in step: one that leaves the axiom as it is leaves it the node, and one that
    /// takes it out or rewrites it leaves an entry that no axiom answers to.
    pub cross_shared: std::collections::HashMap<String, u64>,
    /// The order the document states axioms in that no other order tells apart.
    pub stated_order: crate::io::stated_order::StatedOrder,
    /// Per axiom (`genid::axiom_identity`), the class expressions in it that
    /// are ONE object with the other recorded occurrences of the same group:
    /// `(signature hash, group)`, the hash being `io::anon_sig_hash` of
    /// `genid::ce_sig`. The species merge substitutes a merged class's defining
    /// expression itself — the object its own equivalence held — into every
    /// axiom that named the class, so one anonymous node stands for it across
    /// the whole document: a graph that reaches it again re-spends only its
    /// list cells, and a graph that holds it twice spends nothing the second
    /// time. The group is the merged class, because two merged classes can
    /// define themselves by the same structure (two mouse ontologies, one
    /// taxon) and still be two objects. An occurrence not recorded here is a
    /// fresh object, however equal its structure: a later pass that rebuilds an
    /// axiom copies it, and a rename rewrites it under a new identity that no
    /// record names.
    pub shared_occurrences: std::collections::HashMap<u64, Vec<SharedNode>>,
    /// True when this model came out of a step that built a BRAND-NEW ontology,
    /// so its document format carries no prefixes at all.
    ///
    /// `filter` collects the retained axioms into a fresh ontology, and a fresh
    /// ontology starts with an empty document format — so its `rdf:RDF` xmlns block
    /// is rebuilt from the built-in namespaces plus the entity-derived ones alone. On
    /// MONDO's mondo-simple chain that shows up sharply: every step through
    /// `remove --select object-properties relax` still declares `xmlns:doap` and
    /// `xmlns:protege` — inherited from `reasoned.owl`, where the import closure
    /// contributed them — and the output of `filter` declares neither while keeping
    /// every other prefix, each of which some retained entity uses.
    ///
    /// An empty `rdf_prefixes` cannot express this on its own: it also means "no
    /// xmlns was scanned", which makes the writer fall back to `idspaces` and then
    /// to the CURIE map — and the CURIE map still holds `doap`/`protege`.
    pub format_prefixes_cleared: bool,
    /// True while this model IS the brand-new ontology a step built, in the
    /// pipeline that built it: set with [`format_prefixes_cleared`] by
    /// [`Model::new_document_format`], and not restored when a document written
    /// from such an ontology is read back.
    ///
    /// The two differ for an OBO write. A new ontology has declared nothing, so
    /// written as OBO it carries no `idspace:` line and every id outside the OBO
    /// PURL space is spelled by the mechanical id rule or in full —
    /// `extract … convert --format obo` writes
    /// `property_value: https://w3id.org/chemrof/charge "0" xsd:integer` however
    /// many prefixes the document it was extracted from bound. Once that
    /// ontology has been written to a file and the file read, the document
    /// declares the prefixes its writer gave it, and they are idspaces like any
    /// other document's.
    ///
    /// [`format_prefixes_cleared`]: Model::format_prefixes_cleared
    pub format_is_new: bool,
    /// Whether this model was read from an OBO document. An OBO document's only
    /// prefix declarations are its `idspace:` lines, so the OBO writer must not
    /// fall back to the pipeline's prefix map when re-serializing one — a
    /// prefix the document never declared must not curie its ids or earn an
    /// `idspace:` line.
    pub obo_source: bool,
    /// `convert --clean-obo drop-untranslatable-axioms` was asked for, so
    /// the OBO writer emits no `owl-axioms:` header for the document that
    /// `convert` writes (see [`Model::begin_command`]).
    ///
    /// The axioms stay in the ontology. One that has no OBO spelling still
    /// decides which frames there are — `ro-base.obo` has a `[Term]` of nothing
    /// but an id for a class only such an axiom is about — and an n-ary
    /// `DisjointClasses` is PARTIALLY translatable: OBA's `oba.obo` carries its
    /// `disjoint_from:` clause while having no `owl-axioms:` line at all.
    pub obo_drop_untranslatable: bool,
    /// Written as OBO, this document is a cleaned one (`convert --clean-obo`).
    pub obo_cleaned: bool,
}

/// The content a document's imports closure holds, apart from the document (see
/// [`Model::imports_apart`]).
#[derive(Clone)]
pub struct ImportsApart {
    /// The ontologies the content is from; the direct ones are what the document
    /// imported when it was taken.
    pub sources: Vec<ImportSource>,
    pub components: std::collections::HashSet<AnnotatedComponent<RcStr>>,
}

/// Where the imports of a document are found: through the catalog a command
/// names, else through the one beside the document.
#[derive(Clone, Debug, Default)]
pub struct ImportsFrom {
    pub catalog: Option<std::path::PathBuf>,
    pub input: Option<std::path::PathBuf>,
}

/// Where a document was read from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReadFrom {
    File(std::path::PathBuf),
    Iri(String),
}

/// The labels an ontology has come to have, each with when.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LabelsSince {
    /// The number of axioms in each set it has been given, where that is known.
    given: Vec<Option<usize>>,
    /// How many ontologies those sets were of.
    of: usize,
    /// Each assertion of a label, by how many sets, and ontologies, there had been when it
    /// came.
    came: std::collections::HashMap<AnnotatedComponent<RcStr>, (usize, usize)>,
}

impl LabelsSince {
    /// When `label` came.
    pub(crate) fn came(&self, label: &AnnotatedComponent<RcStr>) -> Came {
        let (time, of) = self.came.get(label).copied().unwrap_or_default();
        Came { time, among: time.checked_sub(1).and_then(|set| self.given[set]), of }
    }
}

/// When an ontology came to have an assertion. Those of one set of axioms come in the
/// order the set holds them, and of those it holds in one place the ones of the ontology
/// put into it first are ahead.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Came {
    /// 0 for one it had from the first, and then 1 for each set of axioms it was given.
    pub time: usize,
    /// The number of axioms in the set it came in, where that is known.
    pub among: Option<usize>,
    /// Which ontology of those the sets are of it is from.
    pub of: usize,
}

/// How an ontology came to be open, as a comparison says of the ontology the command
/// before it hands on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Opened {
    /// Where its document was read from, or the IRI of one a command made. None where
    /// that is no name to give: a template's ontology has none.
    pub from: Option<ReadFrom>,
    /// The number in what it is called where it has no IRI, `Anonymous-N`.
    pub unnamed: u32,
    /// How many such names were given by then, to it and to what was opened before it.
    pub named: u32,
    /// Whether those of its imports are among them.
    pub imports_named: bool,
    /// How many times an ontology was read back from what an update wrote.
    pub read_back: u32,
}

impl Opened {
    /// One more document is read, from `from`: `model`.
    pub(crate) fn read(&mut self, from: ReadFrom, model: &Model) {
        use crate::cmd::diff::ids_read;
        self.unnamed = self.named + 2 + ids_read(model.syntax, true);
        self.named += 3 + ids_read(model.syntax, crate::build::model_ontology_id(model).0.is_none());
        self.from = Some(from);
    }

    /// The documents of its imports are read with it: `imports`, each by its syntax and
    /// whether it is of an ontology without an IRI.
    pub(crate) fn read_imports(&mut self, imports: impl Iterator<Item = (Option<crate::io::Format>, bool)>) {
        if !std::mem::replace(&mut self.imports_named, true) {
            let named = |(syntax, unnamed)| 2 + crate::cmd::diff::ids_read(syntax, unnamed);
            self.named += imports.map(named).sum::<u32>();
        }
    }

    /// A command names `count` more ontologies than the one it hands on: those it
    /// makes for its own work, and those of what else it reads.
    pub(crate) fn others_are_named(&mut self, count: u32) {
        self.named += count;
    }

    /// The ontology is read back from what an update wrote.
    pub(crate) fn read_back(&mut self) {
        self.unnamed = self.named + 2;
        self.named += 3;
        self.imports_named = false;
        self.read_back += 1;
        self.from = Some(ReadFrom::Iri(format!("inputstream:ontology{}", self.read_back)));
    }

    /// How a module of this ontology comes to be open, one that is made by climbing from
    /// terms, by descending from them or by both, and is said to be loaded from `iri`.
    /// What a climb reaches is an ontology of this one's identity, and what a descent
    /// reaches a new one without an IRI: the module is the first that is made.
    pub(crate) fn module(&self, climbs: bool, descends: bool, iri: Option<String>) -> Opened {
        let mut module = self.clone();
        if descends {
            module.make(None);
        }
        if climbs {
            module.unnamed = self.unnamed;
        }
        module.from = iri.map(ReadFrom::Iri);
        module
    }

    /// A command makes a new ontology, `iri`.
    fn make(&mut self, iri: Option<String>) {
        self.unnamed = self.named;
        self.named += 1;
        self.from = iri.map(ReadFrom::Iri);
    }
}

impl Model {
    /// Start another command of a chain on this model: what `convert` was told
    /// of the OBO document it writes holds for that document only.
    pub fn begin_command(&mut self) {
        self.obo_structure_check = true;
        self.obo_drop_untranslatable = false;
    }

    /// The natural order of this document's objects, in which its sets are
    /// stored: how its untyped literals key is [`Model::plain_literals_typed`], and
    /// whether a literal's text comes before its datatype [`Model::owlapi_456`].
    pub fn natural_order(&self) -> crate::io::natural_order::NaturalOrder {
        crate::io::natural_order::NaturalOrder::new(self.plain_literals_typed).with_text_first(self.owlapi_456)
    }

    pub fn new() -> Self {
        Model {
            ont: SetOntology::new(),
            prefixes: default_prefixes(),
            build: Build::new(),
            banner_labels: std::collections::HashMap::new(),
            banner_docs: Vec::new(),
            unopened: false,
            read_from: None,
            opened: Default::default(),
            declared_default: None,
            document_base: None,
            default_namespace: None,
            syntax: None,
            obo_structure_check: true,
            obo_axioms_labelled: false,
            shared_anon: std::collections::HashMap::new(),
            rdf_shared_anon: std::collections::HashMap::new(),
            closure_lent: false,
            import_sources: Vec::new(),
            imported_components: Default::default(),
            also_imported: Default::default(),
            made_of_one: Default::default(),
            imports_apart: None,
            imports_changed: Default::default(),
            labels_since: Default::default(),
            imports_from: None,
            imports_unread: false,
            owl_shared_owners: std::collections::HashMap::new(),
            one_target: std::collections::HashSet::new(),
            import_order: Vec::new(),
            imports_named: Vec::new(),
            idspaces: Vec::new(),
            explicit_prefixes: Vec::new(),
            rdf_prefixes: Vec::new(),
            built_prefixes: Vec::new(),
            added_prefixes: Vec::new(),
            owl_genid_refs: std::collections::HashMap::new(),
            owl_label_order: std::collections::HashMap::new(),
            imports_closure: None,
            root_as_read: None,
            plain_literals_typed: false,
            owlapi_456: false,
            context: Default::default(),
            span_shared: std::collections::HashMap::new(),
            cross_shared: std::collections::HashMap::new(),
            stated_order: Default::default(),
            shared_occurrences: std::collections::HashMap::new(),
            format_prefixes_cleared: false,
            format_is_new: false,
            obo_source: false,
            obo_drop_untranslatable: false,
            obo_cleaned: false,
        }
    }

    /// No ontology: what a pipeline that names no input starts from. A command
    /// that works on an ontology has none to work on.
    pub fn unopened() -> Self {
        Model { unopened: true, ..Model::new() }
    }

    /// An ontology of its own that holds `ont`, axioms of `source`: written with that
    /// one's prefixes, and its strings are of the datatype they have there.
    pub fn of_axioms(ont: Onto, source: &Model) -> Self {
        let mut model = Model::from_parts(ont, clone_prefixes(&source.prefixes));
        model.plain_literals_typed = source.plain_literals_typed;
        model.stated_order = source.stated_order.clone();
        model.made_of_one = source.made_of_one.clone();
        model
    }

    pub fn from_parts(ont: Onto, prefixes: PrefixMapping) -> Self {
        Model {
            ont,
            prefixes,
            build: Build::new(),
            banner_labels: std::collections::HashMap::new(),
            banner_docs: Vec::new(),
            unopened: false,
            read_from: None,
            opened: Default::default(),
            declared_default: None,
            document_base: None,
            default_namespace: None,
            syntax: None,
            obo_structure_check: true,
            obo_axioms_labelled: false,
            shared_anon: std::collections::HashMap::new(),
            rdf_shared_anon: std::collections::HashMap::new(),
            closure_lent: false,
            import_sources: Vec::new(),
            imported_components: Default::default(),
            also_imported: Default::default(),
            made_of_one: Default::default(),
            imports_apart: None,
            imports_changed: Default::default(),
            labels_since: Default::default(),
            imports_from: None,
            imports_unread: false,
            owl_shared_owners: std::collections::HashMap::new(),
            one_target: std::collections::HashSet::new(),
            import_order: Vec::new(),
            imports_named: Vec::new(),
            idspaces: Vec::new(),
            explicit_prefixes: Vec::new(),
            rdf_prefixes: Vec::new(),
            built_prefixes: Vec::new(),
            added_prefixes: Vec::new(),
            owl_genid_refs: std::collections::HashMap::new(),
            owl_label_order: std::collections::HashMap::new(),
            imports_closure: None,
            root_as_read: None,
            plain_literals_typed: false,
            owlapi_456: false,
            context: Default::default(),
            span_shared: std::collections::HashMap::new(),
            cross_shared: std::collections::HashMap::new(),
            stated_order: Default::default(),
            shared_occurrences: std::collections::HashMap::new(),
            format_prefixes_cleared: false,
            format_is_new: false,
            obo_source: false,
            obo_drop_untranslatable: false,
            obo_cleaned: false,
        }
    }

    /// Copy document-level metadata (prefix bindings, the RDF/XML xmlns
    /// `rdf_prefixes`, explicit `--add-prefixes` set, idspaces, banner labels,
    /// import order, scanned owl-render hints) from `other`. Ops that REBUILD the
    /// ontology via `Model::from_parts` (reason/reduce/materialize/merge, …) must
    /// call this so the metadata a downstream writer needs — e.g. `rdf_prefixes`
    /// for owlrdf's xmlns block, `explicit_prefixes` for OBO idspaces — is not
    /// silently dropped mid-pipeline.
    pub fn carry_meta_from(&mut self, other: &Model) {
        self.banner_labels = other.banner_labels.clone();
        self.banner_docs = other.banner_docs.clone();
        self.opened = other.opened.clone();
        self.syntax = other.syntax;
        self.declared_default = other.declared_default.clone();
        self.document_base = other.document_base.clone();
        self.obo_structure_check = other.obo_structure_check;
        self.obo_axioms_labelled = other.obo_axioms_labelled;
        self.shared_anon = other.shared_anon.clone();
        self.rdf_shared_anon = other.rdf_shared_anon.clone();
        self.closure_lent = other.closure_lent;
        self.import_sources = other.import_sources.clone();
        self.imported_components = other.imported_components.clone();
        self.also_imported = other.also_imported.clone();
        self.made_of_one = other.made_of_one.clone();
        self.imports_apart = other.imports_apart.clone();
        self.imports_changed = other.imports_changed.clone();
        self.labels_since = other.labels_since.clone();
        self.imports_from = other.imports_from.clone();
        self.imports_unread = other.imports_unread;
        self.owl_shared_owners = other.owl_shared_owners.clone();
        self.one_target = other.one_target.clone();
        self.import_order = other.import_order.clone();
        self.imports_named = other.imports_named.clone();
        self.idspaces = other.idspaces.clone();
        self.rdf_prefixes = other.rdf_prefixes.clone();
        self.built_prefixes = other.built_prefixes.clone();
        self.added_prefixes = other.added_prefixes.clone();
        self.explicit_prefixes = other.explicit_prefixes.clone();
        self.owl_genid_refs = other.owl_genid_refs.clone();
        self.owl_label_order = other.owl_label_order.clone();
        self.imports_closure = other.imports_closure.clone();
        self.root_as_read = other.root_as_read;
        self.plain_literals_typed = other.plain_literals_typed;
        self.owlapi_456 = other.owlapi_456;
        self.context = other.context.clone();
        self.span_shared = other.span_shared.clone();
        self.cross_shared = other.cross_shared.clone();
        self.stated_order = other.stated_order.clone();
        self.shared_occurrences = other.shared_occurrences.clone();
        self.format_prefixes_cleared = other.format_prefixes_cleared;
        self.format_is_new = other.format_is_new;
        self.obo_source = other.obo_source;
        self.obo_drop_untranslatable = other.obo_drop_untranslatable;
        self.obo_cleaned = other.obo_cleaned;
    }

    /// Take from `read`, the document this model's ontology was read back from, which
    /// expressions are one blank node.
    pub(crate) fn take_nodes_of(&mut self, read: Model) {
        self.owl_shared_owners = read.owl_shared_owners;
        self.cross_shared = read.cross_shared;
        self.span_shared = read.span_shared;
        self.shared_occurrences = read.shared_occurrences;
        self.shared_anon = read.shared_anon;
        self.rdf_shared_anon = read.rdf_shared_anon;
        self.owl_genid_refs = read.owl_genid_refs;
    }

    /// Declare that this model is a brand-new ontology, whose document format
    /// holds no prefix of any document it was built from
    /// ([`format_prefixes_cleared`](Model::format_prefixes_cleared),
    /// [`format_is_new`](Model::format_is_new)).
    pub fn new_document_format(&mut self) {
        self.format_prefixes_cleared = true;
        self.format_is_new = true;
        self.syntax = None;
    }

    /// Declare that this model is a NEW ontology in its own right, not the root
    /// of an import closure — so what the closure contributed is now its own
    /// content, written like everything else, and it imports none of it.
    ///
    /// This is what separates a module from a processed root. `merge`, `extract`
    /// and `subset` each build one document out of a closure and are complete
    /// without it; `reason` and its kind hand back the ontology they were given
    /// and are not.
    pub fn detach_import_closure(&mut self) {
        if std::mem::take(&mut self.closure_lent) {
            self.drop_imports();
        }
        self.imported_components.clear();
        self.also_imported.clear();
        self.import_sources.clear();
        self.imports_apart = None;
        self.imports_changed = Default::default();
        // The closure's entities described a document that still imported;
        // once the closure's axioms are the document's own, an entity the
        // closure declared is declared HERE, and suppressing its stub or its
        // annotations hides content the document now carries.
        self.imports_closure = None;
    }

    /// Declare that what this ontology imports is not read with it
    /// ([`imports_unread`](Model::imports_unread)): it is the whole of its closure.
    pub fn leave_imports_unread(&mut self) {
        self.imports_unread = true;
        self.imports_closure = Some(ImportsClosure::default());
    }

    /// The ontology is given a set of axioms, of `among` where their number is known, and
    /// what it [comes to have](Model::has_come_to_have) from here on is of that set.
    pub(crate) fn is_given_axioms(&mut self, among: Option<usize>) {
        self.labels_since.given.push(among);
    }

    /// The ontology has come to have `axioms`, some of which may be labels, from one
    /// ontology whose axioms are in the set it was given last.
    pub(crate) fn has_come_to_have<'a>(&mut self, axioms: impl Iterator<Item = &'a AnnotatedComponent<RcStr>>) {
        let since = &mut self.labels_since;
        since.of += 1;
        let labels = axioms.filter(|ac| crate::io::entities::label_subject(ac).is_some());
        since.came.extend(labels.map(|ac| (ac.clone(), (since.given.len(), since.of))));
    }

    /// This ontology was read from `from`, unless it is one that a step of a build hands
    /// on in a file, which says how that came to be open.
    pub(crate) fn opened_from(&mut self, from: ReadFrom) {
        if self.opened == Opened::default() {
            let mut opened = Opened::default();
            opened.read(from, self);
            self.opened = opened;
        }
    }

    /// The documents of the imports closure have been read with this ontology's own.
    pub(crate) fn imports_are_read(&mut self) {
        if let Some(closure) = &self.imports_closure {
            self.opened.read_imports(closure.labels.iter().map(|import| (import.syntax, import.iri.is_none())));
        }
    }

    /// This ontology is a new one, which a command has made.
    pub(crate) fn made_anew(&mut self) {
        let (iri, _) = crate::build::model_ontology_id(self);
        self.opened.make(iri);
    }

    /// The IRIs of the ontologies this one imports, in the order its document names them
    /// ([`Model::imports_named`]), and any it has come to import since after those, by
    /// their IRIs.
    pub fn imports(&self) -> Vec<String> {
        use horned_owl::model::Component;
        let iri = |ac: &AnnotatedComponent<RcStr>| match &ac.component {
            Component::Import(i) => Some(i.0.to_string()),
            _ => None,
        };
        let mut imports: Vec<String> = self.ont.iter().filter_map(iri).collect();
        let named = |iri: &String| self.imports_named.iter().position(|named| named == iri).unwrap_or(usize::MAX);
        imports.sort_by_cached_key(|iri| (named(iri), iri.clone()));
        imports
    }

    /// Whether this ontology has a closure although it says it imports nothing
    /// ([`ImportsClosure::outlives_imports`]).
    pub fn outlives_imports(&self) -> bool {
        self.imports_closure.as_ref().is_some_and(|closure| closure.outlives_imports)
    }

    /// Have the ontology itself state `ac`, which an import may state as well. False
    /// when it stated it already.
    pub fn assert_own(&mut self, ac: impl Into<AnnotatedComponent<RcStr>>) -> bool {
        use horned_owl::model::MutableOntology;
        let ac = ac.into();
        let imported = self.imported_components.remove(&ac);
        if imported {
            self.also_imported.insert(ac.clone());
        }
        self.ont.insert(ac) || imported
    }

    /// Take out what this ontology says it imports, and give it back.
    pub fn drop_imports(&mut self) -> Vec<AnnotatedComponent<RcStr>> {
        use horned_owl::model::{Component, MutableOntology};
        let dropped: Vec<_> =
            self.ont.iter().filter(|ac| matches!(ac.component, Component::Import(_))).cloned().collect();
        for ac in &dropped {
            self.ont.remove(ac);
        }
        dropped
    }

    /// A digest of the ontology's own content: every component but its document
    /// IRI and what its imports lent it. The components are taken in no order,
    /// and so are the members of a set within one
    /// ([`crate::io::canonical_component`]): the same content has the same digest
    /// however it was arrived at, whichever way round an axiom states its members,
    /// and under either typing of its strings ([`crate::strings`]).
    pub fn root_digest(&self) -> u64 {
        use horned_owl::model::Component;
        use std::hash::{Hash, Hasher};
        // Two spellings of one axiom are one axiom, so each digest is held once.
        let mut own: std::collections::HashSet<u64> = Default::default();
        let mut imports: std::collections::BTreeSet<String> = Default::default();
        for ac in self.ont.iter() {
            match &ac.component {
                Component::Import(i) => {
                    imports.insert(i.0.to_string());
                }
                Component::DocIRI(_) => {}
                _ if self.imported_components.contains(ac) => {}
                _ => {
                    let ac = crate::strings::untyped(ac);
                    let canonical = crate::io::canonical_component(&ac.component);
                    let mut h = std::collections::hash_map::DefaultHasher::new();
                    (canonical.as_ref().unwrap_or(&ac.component), &ac.ann).hash(&mut h);
                    own.insert(h.finish());
                }
            }
        }
        let sum = own.iter().fold(0u64, |sum, digest| sum.wrapping_add(*digest));
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (sum, own.len(), imports).hash(&mut h);
        h.finish()
    }

    /// Whether the ontology's own content is no longer as it was read: a
    /// command changed it, or it was never read.
    pub fn root_changed(&self) -> bool {
        self.root_as_read != Some(self.root_digest())
    }

    /// Take the ontology's content as read, as the document it was read from
    /// states it.
    pub fn mark_root_as_read(&mut self) {
        self.root_as_read = Some(self.root_digest());
    }

    /// Count the ontology as changed whatever its content: `merge` and
    /// `repair --merge-axiom-annotations true` do, even where they leave it as
    /// it was, and so does a command that changes it and changes it back, as
    /// `reason` does where it removes an axiom it asserted.
    pub fn mark_root_changed(&mut self) {
        self.root_as_read = None;
    }

    /// Whether the entity keyed `key` (`kind\0IRI`, see [`ImportsClosure`]) has its
    /// type from the ontology's closure: an ontology this one imports has it in its
    /// signature. A closure that outlives the imports gives a type to what it declares,
    /// and to nothing it only names.
    pub fn imports_have(&self, key: &str) -> bool {
        self.imports_closure.as_ref().is_some_and(|closure| match closure.outlives_imports {
            true => closure.declared.contains(key),
            false => closure.signature.contains(key),
        })
    }

    /// Number of components (axioms + metadata) in the ontology.
    pub fn len(&self) -> usize {
        self.ont.iter().count()
    }

    pub fn is_empty(&self) -> bool {
        self.ont.iter().next().is_none()
    }
}

impl Default for Model {
    fn default() -> Self {
        Self::new()
    }
}

impl Clone for Model {
    /// Deep-clones the ontology and prefix map. (A derived `Clone` is not
    /// possible because curie's `PrefixMapping` is not `Clone`; the `build`
    /// IRI interner is reconstructed — it is a cache, so this is semantically a
    /// no-op.)
    fn clone(&self) -> Self {
        let mut m = Model::from_parts(self.ont.clone(), clone_prefixes(&self.prefixes));
        m.carry_meta_from(self);
        m.unopened = self.unopened;
        m.read_from = self.read_from.clone();
        m
    }
}

impl std::fmt::Debug for Model {
    /// A summary (component and prefix counts); the full component set is far too
    /// large to print. Lets `Model` be used with `dbg!`, `assert_eq!` context,
    /// and `#[derive(Debug)]` on types that contain it.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Model")
            .field("components", &self.ont.iter().count())
            .field("prefixes", &self.prefixes.mappings().count())
            .finish_non_exhaustive()
    }
}

/// Deep-clone a prefix mapping (curie's `PrefixMapping` is not `Clone`).
pub fn clone_prefixes(p: &PrefixMapping) -> PrefixMapping {
    let mut out = PrefixMapping::default();
    for (k, v) in p.mappings() {
        let _ = out.add_prefix(k, v);
    }
    out
}

/// The standard prefix map shared by OBO-family ontologies.
pub fn default_prefixes() -> PrefixMapping {
    let mut p = PrefixMapping::default();
    let _ = p.add_prefix("rdf", "http://www.w3.org/1999/02/22-rdf-syntax-ns#");
    let _ = p.add_prefix("rdfs", "http://www.w3.org/2000/01/rdf-schema#");
    let _ = p.add_prefix("xsd", "http://www.w3.org/2001/XMLSchema#");
    let _ = p.add_prefix("owl", "http://www.w3.org/2002/07/owl#");
    // `dc` is dc/elements/1.1/ HERE, which is what documents declare and what the
    // OBO writer's `idspace:` table and the RDF/XML xmlns block need. A CURIE a
    // command is given is read with the command line's context, which binds `dc`
    // to dc/TERMS/ instead — see [`crate::context`].
    // The two are genuinely different maps: binding this one to dc/terms/ would
    // shadow the elements/1.1/ namespace, dropping MONDO's `idspace: dc` line and
    // every `dc:date`/`dc:title` abbreviation in `mondo.obo`.
    let _ = p.add_prefix("dc", "http://purl.org/dc/elements/1.1/");
    // `terms` is the name http://purl.org/dc/terms/ takes when the source declares
    // no prefix of its own: the namespace is in neither the OBO context map nor the
    // built-ins (owl/rdfs/rdf/xsd/dc/skos), so a prefix is *generated* from the
    // trailing NCName run, giving exactly `terms`.
    //
    // `dcterms` is deliberately NOT seeded. It is in play only when a document
    // declares it, and when a document does, it legitimately WINS: a file
    // declaring both renders `dcterms:license` and lists both idspaces. That is
    // what the (namespace len, prefix len, prefix) tie-break in `io::obo`
    // decides, and MONDO's own `config/prefixes.jsonld` relies on it for the
    // `ICD10CM`/`icd10cm` and `ICD11`/`icd11.foundation` aliases. Seeding
    // `dcterms` here would hand that tie-break a prefix no document supplied, so
    // MONDO — which declares only `terms`, via `imports/omo_import.owl` — would
    // render 4,473 `property_value:` lines as `dcterms:` and emit
    // `idspace: dcterms`. A document that declares `dcterms` still gets it from
    // its own prefix map.
    let _ = p.add_prefix("terms", "http://purl.org/dc/terms/");
    let _ = p.add_prefix("oboInOwl", "http://www.geneontology.org/formats/oboInOwl#");
    let _ = p.add_prefix("obo", "http://purl.obolibrary.org/obo/");
    p
}

/// The IRI of `owl:deprecated`.
pub const OWL_DEPRECATED: &str = "http://www.w3.org/2002/07/owl#deprecated";

/// Whether an annotation value asserts deprecation.
///
/// Deprecation is the typed boolean `true`. An untyped `"true"`, or one carrying
/// a language tag, is a string that happens to spell the word and marks nothing —
/// so a term annotated that way is live, and every code path that asks whether a
/// term is obsolete gets the same answer from this one predicate.
pub fn asserts_deprecated(av: &horned_owl::model::AnnotationValue<Str>) -> bool {
    use horned_owl::model::{AnnotationValue, Literal};
    matches!(
        av,
        AnnotationValue::Literal(Literal::Datatype { literal, datatype_iri })
            if literal == "true"
                && datatype_iri.as_ref() == "http://www.w3.org/2001/XMLSchema#boolean"
    )
}

/// An ontology or version IRI as an ontology's ID holds it. One that is not
/// absolute is made so by prefixing `urn:absolute:`, and logged as an error;
/// one that labels a blank node, `_:` with `genid` somewhere after it, names no
/// IRI.
pub(crate) fn ontology_iri_as_made(build: &Build<RcStr>, iri: &str) -> Option<horned_owl::model::IRI<RcStr>> {
    if iri.starts_with("_:") && iri.contains("genid") {
        return None;
    }
    if horned_owl::model::is_absolute_iri(iri) {
        return Some(build.iri(iri));
    }
    crate::cmd::reason::log_error(
        "org.semanticweb.owlapi.model.OWLOntologyID",
        &format!(
            "Ontology IRIs must be absolute; IRI {iri} is relative and will be made absolute by prefixing urn:absolute: to it"
        ),
    );
    Some(build.iri(format!("urn:absolute:{iri}")))
}

/// The ID of an ontology with the given IRI and version IRI, each as
/// [`ontology_iri_as_made`] makes it. A version IRI with no ontology IRI is
/// refused.
pub(crate) fn ontology_id(
    build: &Build<RcStr>,
    iri: Option<&str>,
    viri: Option<&str>,
) -> anyhow::Result<horned_owl::model::OntologyID<RcStr>> {
    let id = horned_owl::model::OntologyID {
        iri: iri.and_then(|iri| ontology_iri_as_made(build, iri)),
        viri: viri.and_then(|viri| ontology_iri_as_made(build, viri)),
    };
    if id.iri.is_none() && id.viri.is_some() {
        anyhow::bail!("If the ontology IRI is null then it is not possible to specify a version IRI");
    }
    Ok(id)
}

/// A literal as an ontology holds it once made: `l` itself, or what
/// [`remade_literal`] makes of it.
pub fn literal_as_made(l: horned_owl::model::Literal<Str>) -> horned_owl::model::Literal<Str> {
    remade_literal(&l).unwrap_or(l)
}

/// What making `l` turns it into, where that is another literal.
///
/// A language tag is trimmed and lower-cased, and a literal whose tag is then
/// empty is plain. `rdf:PlainLiteral` text names its language after its last
/// `@`, kept as written, and is plain where nothing follows the `@` or there is
/// none. An `xsd:boolean` is `true` for `1` or `true`, trimmed, and `false`
/// for anything else. An `xsd:float` or `xsd:double` is its value as Java
/// prints it, a float that trims to `-0.0` being `-0.0`. An `xsd:integer` is
/// its value printed, unless it is blank or starts with `0` once trimmed. Text
/// a number type cannot read keeps its form, as does every other literal.
pub fn remade_literal(l: &horned_owl::model::Literal<Str>) -> Option<horned_owl::model::Literal<Str>> {
    use crate::java_number as java;
    use horned_owl::model::Literal;
    const XSD: &str = "http://www.w3.org/2001/XMLSchema#";
    const RDF_PLAIN_LITERAL: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#PlainLiteral";
    match l {
        Literal::Simple { .. } => None,
        Literal::Language { literal, lang } => {
            let made = java::trim(lang).to_lowercase();
            if made == *lang {
                None
            } else if made.is_empty() {
                Some(Literal::Simple { literal: literal.clone() })
            } else {
                Some(Literal::Language { literal: literal.clone(), lang: made })
            }
        }
        Literal::Datatype { literal, datatype_iri } => {
            let datatype: &str = datatype_iri.as_ref();
            if datatype == RDF_PLAIN_LITERAL {
                return Some(match literal.rfind('@') {
                    Some(at) if at + 1 < literal.len() => {
                        Literal::Language { literal: literal[..at].to_string(), lang: literal[at + 1..].to_string() }
                    }
                    Some(at) => Literal::Simple { literal: literal[..at].to_string() },
                    None => Literal::Simple { literal: literal.clone() },
                });
            }
            let made = match datatype.strip_prefix(XSD)? {
                "boolean" => Some((if matches!(java::trim(literal), "1" | "true") { "true" } else { "false" }).to_string()),
                "float" if java::trim(literal) == "-0.0" => Some("-0.0".to_string()),
                "float" => java::parse_float(literal).map(java::float_to_string),
                "double" => java::parse_double(literal).map(java::double_to_string),
                "integer" => {
                    let t = java::trim(literal);
                    if t.is_empty() || t.starts_with('0') {
                        None
                    } else {
                        java::parse_int(literal).map(|i| i.to_string())
                    }
                }
                _ => None,
            }?;
            (made != *literal).then(|| Literal::Datatype { literal: made, datatype_iri: datatype_iri.clone() })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use horned_owl::model::Literal;

    /// Every case `scripts/gen_owlapi_literals.sh` recorded in
    /// tests/fixtures/owlapi-literals/cases.tsv: a lexical form, the datatype or
    /// language tag it is made with, and the lexical form, language and
    /// datatype of the literal made.
    #[test]
    fn literals_are_made_as_recorded() {
        const PLAIN: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#PlainLiteral";
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/owlapi-literals/cases.tsv");
        let text = std::fs::read_to_string(path).unwrap();
        // The fixture writes a character as `\u` and four hex digits of UTF-16.
        let unescape = |s: &str| -> String {
            let mut units = Vec::new();
            let mut rest = s;
            while let Some(i) = rest.find("\\u") {
                units.extend(rest[..i].encode_utf16());
                units.push(u16::from_str_radix(&rest[i + 2..i + 6], 16).unwrap());
                rest = &rest[i + 6..];
            }
            units.extend(rest.encode_utf16());
            String::from_utf16(&units).unwrap()
        };
        let b = Build::new_rc();
        let mut cases = 0;
        let mut wrong = Vec::new();
        for line in text.lines().filter(|l| !l.starts_with('#')) {
            let f: Vec<&str> = line.split('\t').collect();
            let (lex, with, want) = (unescape(f[0]), unescape(f[1]), (unescape(f[2]), unescape(f[3]), f[4].to_string()));
            let made = literal_as_made(match with.strip_prefix('@') {
                Some(lang) => Literal::Language { literal: lex.clone(), lang: lang.to_string() },
                None => Literal::Datatype { literal: lex.clone(), datatype_iri: b.iri(with.clone()) },
            });
            let got = match made {
                Literal::Simple { literal } => (literal, String::new(), PLAIN.to_string()),
                Literal::Language { literal, lang } => (literal, lang, PLAIN.to_string()),
                Literal::Datatype { literal, datatype_iri } => (literal, String::new(), datatype_iri.to_string()),
            };
            cases += 1;
            if got != want {
                wrong.push(format!("{lex:?} {with}: made {got:?}, recorded {want:?}"));
            }
        }
        assert!(cases > 2000, "{cases} cases");
        assert!(wrong.is_empty(), "{} of {cases} differ:\n{}", wrong.len(), wrong.join("\n"));
    }
}

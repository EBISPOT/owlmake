//! Where an imported document is read, and what its importer learns of it.
//!
//! A document and the documents it imports are numbered from one count, and an
//! import is numbered where its importer names it. The nodes the importer
//! states before its `owl:imports` statement come before the import's; the
//! ones it states after come after the whole of the import, and of what that
//! imports in turn. A document named more than once among the imports of one
//! document is numbered where it is first named.
//!
//! What an import takes an IRI for, its importer does too from there on: a
//! property only the import declares is an object, a data or an annotation
//! property in the statements an RDF document makes with it ([`Kinds`]). Once a
//! document is read, what it says of a property that it and its imports declare
//! once is made to fit that ([`Open::settle`]), and so is what its imports say.
//!
//! Naming an import ([`named`]) reads it, sets its numbers aside and holds what
//! was read for the first read of the document as an import
//! ([`crate::io::load_import`]). Every read of it as an import is made under
//! those numbers, whenever it comes. They are set aside whether or not anything
//! goes on to read the import: the importer's own later nodes stand after them
//! either way, and the name an anonymous individual takes depends on the number
//! its node has.
//!
//! An import is found where the run finds it ([`Places`]). One that only the
//! network has is fetched where a document names it: by a command, whose
//! document has all its imports read next, and by a build, which keeps the file
//! for whatever reads the import after that. One that cannot be fetched is not
//! numbered and tells its importer nothing, and what goes on to read it says so.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use super::catalog::Catalog;
use super::entities::{self, Kind};
use super::property_kinds::{self, Declared};
use crate::model::Model;

/// The catalog a document's imports are found through when the run names none.
const CATALOG_BESIDE: &str = "catalog-v001.xml";

/// The kinds an ontology's signature has an IRI under, and those it declares it
/// as.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(crate) struct KindSet {
    used: u8,
    declared: u8,
}

impl KindSet {
    fn bit(kind: Kind) -> u8 {
        match kind {
            Kind::Class => 1,
            Kind::ObjectProperty => 2,
            Kind::DataProperty => 4,
            Kind::AnnotationProperty => 8,
            Kind::Datatype => 16,
            Kind::NamedIndividual => 32,
        }
    }

    pub(crate) fn add(&mut self, kind: Kind) {
        self.used |= Self::bit(kind);
    }

    fn declare(&mut self, kind: Kind) {
        self.add(kind);
        self.declared |= Self::bit(kind);
    }

    pub(crate) fn join(&mut self, other: KindSet) {
        self.used |= other.used;
        self.declared |= other.declared;
    }

    pub(crate) fn has(self, kind: Kind) -> bool {
        self.used & Self::bit(kind) != 0
    }

    pub(crate) fn declares(self, kind: Kind) -> bool {
        self.declared & Self::bit(kind) != 0
    }

    /// The kind of a property that is declared as one kind only, an object or a
    /// data property.
    fn property(self) -> Option<Kind> {
        [Kind::ObjectProperty, Kind::DataProperty].into_iter().find(|kind| self.declared == Self::bit(*kind))
    }
}

/// What one ontology takes each IRI of its signature for.
#[derive(Default)]
pub(crate) struct Kinds {
    of: HashMap<String, KindSet>,
    /// The IRIs its axioms use as annotation properties.
    annotation: Vec<String>,
}

impl Kinds {
    /// What the ontology in `model` takes each IRI for.
    pub(crate) fn of(model: &Model) -> Kinds {
        let mut of: HashMap<String, KindSet> = HashMap::new();
        for (kind, iri) in super::entities::signature(model) {
            of.entry(iri).or_default().add(kind);
        }
        for (kind, iri) in super::entities::declared(model) {
            of.entry(iri).or_default().declare(kind);
        }
        let annotation = property_kinds::used_as_annotation(model).into_iter().map(str::to_string).collect();
        Kinds { of, annotation }
    }

    pub(crate) fn get(&self, iri: &str) -> Option<KindSet> {
        self.of.get(iri).copied()
    }
}

/// What naming an import did.
#[derive(Clone, Default)]
pub(crate) struct Named {
    /// How many numbers went to it.
    pub(crate) taken: u64,
    /// What it and every ontology it imports take each IRI for, one ontology
    /// after another.
    pub(crate) kinds: Vec<Arc<Kinds>>,
}

/// The numbers set aside for a document named as an import.
pub(crate) struct Block {
    /// The first of them.
    pub(crate) first: u64,
    /// How many there are: the document's own and those of what it imports.
    pub(crate) count: u64,
    /// What each import the document names itself did, in the order it names
    /// them.
    imports: Vec<Named>,
    /// The kind of each property that the outermost document and all it imports
    /// declare once and use as an annotation property.
    pub(crate) declared: Rc<Declared>,
    /// A read has been made under them.
    used: bool,
    /// The document as it was read to be numbered, until something reads it as
    /// an import, and its file's size and time then.
    pub(crate) read: Option<Held>,
}

/// A document read to be numbered, held for its first read as an import.
pub(crate) struct Held {
    pub(crate) document: Model,
    pub(crate) stamp: Option<Stamp>,
}

/// The size and time of a file.
pub(crate) type Stamp = (u64, std::time::SystemTime);

/// Where a document is read from: a file, or the address it is fetched from.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Origin {
    File(PathBuf),
    Web(String),
}

impl std::fmt::Display for Origin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Origin::File(path) => write!(f, "{}", path.display()),
            Origin::Web(address) => write!(f, "<{address}>"),
        }
    }
}

impl Origin {
    /// Where the document `iri` names is where no catalog says: the file a `file:` IRI
    /// names, else the IRI itself.
    pub(crate) fn of_iri(iri: &str) -> Origin {
        super::file_iri_path(iri).map_or_else(|| Origin::Web(iri.to_string()), Origin::File)
    }

    /// The document, read as an import of one read before it.
    pub(crate) fn read_import(&self) -> anyhow::Result<Model> {
        match self {
            Origin::File(path) => super::load_import(path),
            Origin::Web(address) => super::load_import_iri(address),
        }
    }

    /// The file, where it is one.
    pub(crate) fn file(&self) -> Option<&Path> {
        match self {
            Origin::File(path) => Some(path),
            Origin::Web(_) => None,
        }
    }

    /// The origin every way to name the document comes to; none for a file that
    /// is not there.
    pub(crate) fn settled(&self) -> Option<Origin> {
        match self {
            Origin::File(path) => path.canonicalize().ok().map(Origin::File),
            Origin::Web(_) => Some(self.clone()),
        }
    }

    /// The size and time of the file, where it is one.
    pub(crate) fn stamp(&self) -> Option<Stamp> {
        let Origin::File(path) = self else { return None };
        let meta = std::fs::metadata(path).ok()?;
        Some((meta.len(), meta.modified().ok()?))
    }

    /// What the document is called while it is read.
    fn place(&self) -> &Path {
        match self {
            Origin::File(path) => path,
            Origin::Web(iri) => Path::new(iri),
        }
    }
}

/// How a document comes to be read.
enum Role {
    /// By itself, or to be numbered: each import it names is numbered there,
    /// and `imports` is what each did.
    Numbering { imports: Vec<Named> },
    /// Under numbers set aside for it: each import it names does what it did
    /// when they were set aside, the first `next` of them already.
    Repeating { imports: Vec<Named>, next: usize },
    /// As an import nothing was set aside for: what it imports is numbered
    /// when that is read.
    Following,
}

/// Where the imports of the documents a run reads are found.
#[derive(Default)]
pub(crate) struct Places {
    pub(crate) catalog: Catalog,
    pub(crate) web: Web,
}

/// What becomes of an import that is no file: the catalog maps it to an address of the
/// web, or says nothing of it and its IRI names none.
#[derive(Default)]
pub(crate) enum Web {
    /// It is found nowhere.
    #[default]
    Never,
    /// It is fetched from its address where a document names it. Every import of the
    /// document is to be read after it.
    Fetched,
    /// It is the file this gives for its address, if it can be had.
    Kept(Box<dyn Fn(&str) -> Option<PathBuf>>),
}

#[derive(Default)]
struct State {
    /// Where the run finds imports, when it says so ([`through`]).
    given: Option<Rc<Places>>,
    /// Where those of the outermost document being read are found when the run
    /// does not, once an import of it was named: through the catalog beside
    /// that document.
    beside: Option<Rc<Places>>,
    /// The documents being read, outermost first.
    reading: Vec<(PathBuf, Role)>,
    /// The documents numbered since the outermost one began to be read, and
    /// that one.
    numbered: HashSet<Origin>,
    /// What the ontologies of each document numbered since then take each IRI
    /// for.
    known: HashMap<Origin, Vec<Arc<Kinds>>>,
    /// The numbers set aside for each document, oldest first.
    set_aside: HashMap<Origin, VecDeque<Block>>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

thread_local! {
    /// The imports named so far by each document being read, outermost first.
    static NAMING: RefCell<Vec<Vec<String>>> = const { RefCell::new(Vec::new()) };
}

/// Run `read`, which reads one document. Returns the IRIs the document names its
/// imports by as well, in the order it names them.
pub(crate) fn in_order<T>(read: impl FnOnce() -> T) -> (T, Vec<String>) {
    let depth = NAMING.with(|n| {
        let mut n = n.borrow_mut();
        n.push(Vec::new());
        n.len()
    });
    let read = read();
    let named = NAMING.with(|n| {
        let mut n = n.borrow_mut();
        n.truncate(depth);
        n.pop()
    });
    (read, named.unwrap_or_default())
}

/// A document being read, until this is dropped.
pub(crate) struct Open(());

impl Open {
    /// What each import the document names did.
    pub(crate) fn imports(&self) -> Vec<Named> {
        STATE.with(|s| match s.borrow().reading.last() {
            Some((_, Role::Numbering { imports } | Role::Repeating { imports, .. })) => imports.clone(),
            _ => Vec::new(),
        })
    }

    /// Make what `model`, the document as it was read, says of each property fit
    /// what it and its imports declare the property as
    /// ([`property_kinds::correct`]). What the imports of the outermost document
    /// say is made to fit that as each is read ([`Block::declared`]).
    pub(crate) fn settle(&self, model: &mut Model) {
        let imported: Vec<Arc<Kinds>> = self.imports().into_iter().flat_map(|import| import.kinds).collect();
        let declared = declared_once(model, &imported);
        if property_kinds::correct(model, &declared) {
            model.mark_root_changed();
        }
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            if s.reading.len() == 1 && matches!(s.reading[0].1, Role::Numbering { .. }) {
                let declared = Rc::new(declared);
                let State { numbered, set_aside, .. } = &mut *s;
                for origin in numbered.iter() {
                    if let Some(block) = set_aside.get_mut(origin).and_then(VecDeque::back_mut) {
                        block.declared = declared.clone();
                    }
                }
            }
        });
    }
}

/// The kind of each property that `model` and the ontologies it imports declare
/// as one kind only, and that one of them uses as an annotation property.
fn declared_once(model: &Model, imported: &[Arc<Kinds>]) -> Declared {
    let mut used: HashSet<&str> = property_kinds::used_as_annotation(model);
    used.extend(imported.iter().flat_map(|kinds| kinds.annotation.iter().map(String::as_str)));
    let mut kinds: HashMap<&str, KindSet> = HashMap::new();
    for ac in model.ont.iter() {
        if let Some((kind, iri)) = entities::declaration(&ac.component) {
            if used.contains(iri) {
                kinds.entry(iri).or_default().declare(kind);
            }
        }
    }
    for &iri in &used {
        for known in imported.iter().filter_map(|imported| imported.get(iri)) {
            kinds.entry(iri).or_default().join(known);
        }
    }
    kinds.into_iter().filter_map(|(iri, kinds)| Some((iri.to_string(), kinds.property()?))).collect()
}

impl Drop for Open {
    fn drop(&mut self) {
        STATE.with(|s| {
            s.borrow_mut().reading.pop();
        });
    }
}

fn open(path: &Path, role: Role) -> Open {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        if s.reading.is_empty() {
            s.numbered.clear();
            s.known.clear();
            s.beside = None;
            // What was read to number the imports of the document before this
            // one, and nothing has read since, is let go.
            if matches!(role, Role::Numbering { .. }) {
                s.set_aside.values_mut().flatten().for_each(|block| block.read = None);
            }
            s.numbered.extend(Origin::File(path.to_path_buf()).settled());
        }
        s.reading.push((path.to_path_buf(), role));
    });
    Open(())
}

/// The document at `path` is read by itself from here.
pub(crate) fn alone(path: &Path) -> Open {
    open(path, Role::Numbering { imports: Vec::new() })
}

/// The document of `origin` is read to be numbered from here.
pub(crate) fn numbering(origin: &Origin) -> Open {
    alone(origin.place())
}

/// The document of `origin` is read under `block`, set aside for it.
pub(crate) fn under(origin: &Origin, block: &Block) -> Open {
    open(origin.place(), Role::Repeating { imports: block.imports.clone(), next: 0 })
}

/// The document of `origin` is read as an import nothing was set aside for.
pub(crate) fn following(origin: &Origin) -> Open {
    open(origin.place(), Role::Following)
}

/// What naming the import `iri` does to the document that names it, which has
/// reached the number `next`: the document goes on after the numbers the import
/// takes, and knows what the import's ontologies take each IRI for.
pub(crate) fn named(iri: &str, next: u64) -> Named {
    NAMING.with(|n| {
        if let Some(naming) = n.borrow_mut().last_mut() {
            naming.push(iri.to_string());
        }
    });
    let numbers = STATE.with(|s| match s.borrow_mut().reading.last_mut() {
        None | Some((_, Role::Following)) => Some(Named::default()),
        Some((_, Role::Repeating { imports, next })) => {
            *next += 1;
            Some(imports.get(*next - 1).cloned().unwrap_or_default())
        }
        Some((_, Role::Numbering { .. })) => None,
    });
    if let Some(named) = numbers {
        return named;
    }
    let named = number(iri, next).unwrap_or_default();
    STATE.with(|s| {
        if let Some((_, Role::Numbering { imports })) = s.borrow_mut().reading.last_mut() {
            imports.push(named.clone());
        }
    });
    named
}

/// Name each of `iris` in turn, as a document does that names its imports ahead
/// of everything else it states: the run's count goes on after them. Returns what
/// naming each did.
pub(crate) fn named_first(iris: impl IntoIterator<Item = String>) -> Vec<Named> {
    iris.into_iter()
        .map(|iri| {
            let next = super::anon_counter();
            let named = named(&iri, next);
            super::set_anon_counter(next + named.taken);
            named
        })
        .collect()
}

/// Name each of `iris` for a document that holds an ontology the run has read before, as a
/// file one command of a build hands another does. An import that has numbers set aside
/// keeps them, and any other is given some that are none of the run's
/// ([`super::numbered_aside`]).
pub(crate) fn named_again(iris: impl IntoIterator<Item = String>) {
    for iri in iris {
        let has_numbers = origin_of(&iri)
            .and_then(|origin| origin.settled())
            .is_some_and(|key| STATE.with(|s| s.borrow().set_aside.contains_key(&key)));
        if !has_numbers {
            super::numbered_aside(|| named_first([iri]));
        }
    }
}

/// Read the import `iri` and set its numbers aside from `first` on. One that is
/// numbered already takes none, and one that is found nowhere is not numbered.
fn number(iri: &str, first: u64) -> Option<Named> {
    let origin = origin_of(iri)?;
    let key = origin.settled()?;
    if !STATE.with(|s| s.borrow_mut().numbered.insert(key.clone())) {
        let kinds = STATE.with(|s| s.borrow().known.get(&key).cloned()).unwrap_or_default();
        return Some(Named { taken: 0, kinds });
    }
    let super::Numbered { count, imports, own, read } = super::number_import(&origin, first)?;
    let mut kinds = vec![own];
    for import in &imports {
        for known in &import.kinds {
            if !kinds.iter().any(|k| Arc::ptr_eq(k, known)) {
                kinds.push(known.clone());
            }
        }
    }
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.known.insert(key.clone(), kinds.clone());
        let blocks = s.set_aside.entry(key).or_default();
        // A document read again from the same number sets the same ones aside.
        blocks.retain(|b| b.first != first);
        blocks.push_back(Block { first, count, imports, declared: Rc::default(), used: false, read });
    });
    Some(Named { taken: count, kinds })
}

/// Where the import `iri` is read from: the file or the address the catalog maps it to,
/// else the file a `file:` IRI names, else the IRI itself, where imports are fetched.
fn origin_of(iri: &str) -> Option<Origin> {
    let places = STATE.with(|s| {
        let mut s = s.borrow_mut();
        if let Some(given) = &s.given {
            return Some(given.clone());
        }
        if s.beside.is_none() {
            let (outermost, _) = s.reading.first()?;
            let folder = outermost.parent().unwrap_or(Path::new("")).to_path_buf();
            let beside = folder.join(CATALOG_BESIDE);
            s.beside = Some(Rc::new(Places { catalog: Catalog::at(&beside), web: Web::Never }));
        }
        s.beside.clone()
    })?;
    // A catalog that cannot be read is reported where the import is read through it.
    let origin = places.catalog.find(iri).ok()?.unwrap_or_else(|| Origin::of_iri(iri));
    match (&origin, &places.web) {
        (Origin::File(path), _) => path.is_file().then_some(origin),
        (Origin::Web(_), Web::Never) => None,
        (Origin::Web(_), Web::Fetched) => Some(origin),
        (Origin::Web(address), Web::Kept(file)) => file(address).map(Origin::File),
    }
}

/// The numbers the document of `origin` is read under as an import: the oldest
/// set aside for it. They stay set aside for every later read of it as an
/// import, until a document read after them has set its own aside for the
/// same document. What was read to number it goes to the first of those reads.
pub(crate) fn set_aside_for(origin: &Origin) -> Option<Block> {
    let key = origin.settled()?;
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        let blocks = s.set_aside.get_mut(&key)?;
        if blocks.len() > 1 && blocks.front().is_some_and(|b| b.used) {
            blocks.pop_front();
        }
        let block = blocks.front_mut()?;
        block.used = true;
        let read = block.read.take().filter(|held| origin.stamp() == held.stamp);
        Some(Block {
            first: block.first,
            count: block.count,
            imports: block.imports.clone(),
            declared: block.declared.clone(),
            used: true,
            read,
        })
    })
}

/// Set nothing aside any longer: the count starts over.
pub(crate) fn forget() {
    STATE.with(|s| s.borrow_mut().set_aside.clear());
}

/// Where the run found imports before it was said to be another place, which it
/// goes back to when this is dropped.
pub(crate) struct Given(Option<Rc<Places>>);

impl Drop for Given {
    fn drop(&mut self) {
        STATE.with(|s| s.borrow_mut().given = self.0.take());
    }
}

/// Run `f` with imports found in `places`, in place of the catalog beside
/// each document.
pub(crate) fn through<T>(places: Places, f: impl FnOnce() -> T) -> T {
    let _before = read_through(places);
    f()
}

/// Find imports in `places`, in place of the catalog beside each document,
/// until what this gives is dropped.
pub(crate) fn read_through(places: Places) -> Given {
    Given(STATE.with(|s| s.borrow_mut().given.replace(Rc::new(places))))
}

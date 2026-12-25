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
//! property in the statements an RDF document makes with it ([`Kinds`]).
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
//! network has is fetched for a document whose imports are all read next, as a
//! command's are. A build fetches nothing to number it: there such an import is
//! numbered when it is read, after its importer, and tells its importer nothing.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use super::entities::Kind;
use crate::model::Model;

/// Where import IRIs are read from, as a catalog file states it.
type Catalog = BTreeMap<String, PathBuf>;

/// The catalog a document's imports are found through when the run names none.
const CATALOG_BESIDE: &str = "catalog-v001.xml";

/// The kinds an ontology's signature has an IRI under.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(crate) struct KindSet(u8);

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
        self.0 |= Self::bit(kind);
    }

    pub(crate) fn join(&mut self, other: KindSet) {
        self.0 |= other.0;
    }

    pub(crate) fn has(self, kind: Kind) -> bool {
        self.0 & Self::bit(kind) != 0
    }
}

/// What one ontology takes each IRI of its signature for.
pub(crate) type Kinds = HashMap<String, KindSet>;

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

/// Where an import is read from: a file, or the IRI it is fetched from.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) enum Origin {
    File(PathBuf),
    Web(String),
}

impl Origin {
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
    /// when they were set aside.
    Repeating { imports: VecDeque<Named> },
    /// As an import nothing was set aside for: what it imports is numbered
    /// when that is read.
    Following,
}

/// Where the imports of the documents a run reads are found.
#[derive(Default)]
pub(crate) struct Places {
    pub(crate) catalog: Catalog,
    /// The folder that has an import no catalog maps, under the last part of
    /// its IRI.
    pub(crate) folder: Option<PathBuf>,
    /// An import found in neither is fetched from its IRI where a document
    /// names it. Every import of the document is to be read after it.
    pub(crate) web: bool,
}

#[derive(Default)]
struct State {
    /// Where the run finds imports, when it says so ([`through`]).
    given: Option<Rc<Places>>,
    /// Where those of the outermost document being read are found when the run
    /// does not, once an import of it was named: through the catalog beside
    /// that document, or beside it.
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

/// A document being read, until this is dropped.
pub(crate) struct Open(());

impl Open {
    /// What each import the document has named did.
    pub(crate) fn imports(&self) -> Vec<Named> {
        STATE.with(|s| match s.borrow().reading.last() {
            Some((_, Role::Numbering { imports })) => imports.clone(),
            _ => Vec::new(),
        })
    }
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
    open(origin.place(), Role::Repeating { imports: block.imports.iter().cloned().collect() })
}

/// The document of `origin` is read as an import nothing was set aside for.
pub(crate) fn following(origin: &Origin) -> Open {
    open(origin.place(), Role::Following)
}

/// What naming the import `iri` does to the document that names it, which has
/// reached the number `next`: the document goes on after the numbers the import
/// takes, and knows what the import's ontologies take each IRI for.
pub(crate) fn named(iri: &str, next: u64) -> Named {
    let numbers = STATE.with(|s| match s.borrow_mut().reading.last_mut() {
        None | Some((_, Role::Following)) => Some(Named::default()),
        Some((_, Role::Repeating { imports })) => Some(imports.pop_front().unwrap_or_default()),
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
/// of everything else it states: the run's count goes on after them.
pub(crate) fn named_first(iris: impl IntoIterator<Item = String>) {
    for iri in iris {
        let next = super::anon_counter();
        super::set_anon_counter(next + named(&iri, next).taken);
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
        blocks.push_back(Block { first, count, imports, used: false, read });
    });
    Some(Named { taken: count, kinds })
}

/// Where the import `iri` is read from: the file the catalog maps it to, else
/// the file a `file:` IRI names, else the file of its name in the folder imports
/// are found in, else the IRI itself where imports are fetched.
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
            let catalog = match beside.is_file() {
                true => crate::cmd::parse_catalog(&beside).ok()?,
                false => Catalog::new(),
            };
            s.beside = Some(Rc::new(Places { catalog, folder: Some(folder), web: false }));
        }
        s.beside.clone()
    })?;
    let path = crate::cmd::catalog_resolve(&places.catalog, iri)
        .or_else(|| super::file_iri_path(iri))
        .or_else(|| crate::cmd::default_local(iri, places.folder.as_deref()?));
    match path {
        Some(path) => path.is_file().then_some(Origin::File(path)),
        None => places.web.then(|| Origin::Web(iri.to_string())),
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
        Some(Block { first: block.first, count: block.count, imports: block.imports.clone(), used: true, read })
    })
}

/// Set nothing aside any longer: the count starts over.
pub(crate) fn forget() {
    STATE.with(|s| s.borrow_mut().set_aside.clear());
}

/// Where the run found imports before [`through`] said another place.
struct Given(Option<Rc<Places>>);

impl Drop for Given {
    fn drop(&mut self) {
        STATE.with(|s| s.borrow_mut().given = self.0.take());
    }
}

/// Run `f` with imports found in `places`, in place of the catalog and the
/// folder beside each document.
pub(crate) fn through<T>(places: Places, f: impl FnOnce() -> T) -> T {
    let _before = Given(STATE.with(|s| s.borrow_mut().given.replace(Rc::new(places))));
    f()
}

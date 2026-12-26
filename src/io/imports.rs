//! Where the blank nodes of an imported document are numbered.
//!
//! A document and the documents it imports are numbered from one count, and an
//! import is numbered where its importer names it. The nodes the importer
//! states before its `owl:imports` statement come before the import's; the
//! ones it states after come after the whole of the import, and of what that
//! imports in turn. A document named more than once among the imports of one
//! document is numbered where it is first named.
//!
//! Naming an import does not read it into a model. It sets the import's
//! numbers aside ([`named`]), and each read of the document as an import
//! ([`crate::io::load_import`]) is made under them, whenever it comes. The
//! numbers are set aside whether or not anything goes on to read the import:
//! the importer's own later nodes stand after them either way, and the name an
//! anonymous individual takes depends on the number its node has.
//!
//! This holds for a document read by itself whose statements are taken one at
//! a time as it is parsed, which RDF/XML and Turtle are. An import of a
//! document of any other syntax is numbered when it is read, after its
//! importer, and so is every document that one imports.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// Where import IRIs are read from, as a catalog file states it.
type Catalog = BTreeMap<String, PathBuf>;

/// The catalog a document's imports are found through when the run names none.
const CATALOG_BESIDE: &str = "catalog-v001.xml";

/// The numbers set aside for a document named as an import.
pub(crate) struct Block {
    /// The first of them.
    pub(crate) first: u64,
    /// How many there are: the document's own and those of what it imports.
    pub(crate) count: u64,
    /// How far the count moves at each import the document names itself, in
    /// the order it names them.
    moves: Vec<u64>,
    /// A read has been made under them.
    used: bool,
}

/// How a document comes to be read.
enum Role {
    /// By itself, or to be counted: each import it names is numbered there,
    /// and `moved` is how far the count went at each.
    Numbering { moved: Vec<u64> },
    /// Under numbers set aside for it: the count moves at each import it names
    /// as it did when they were set aside.
    Repeating { moves: VecDeque<u64> },
    /// As an import nothing was set aside for: what it imports is numbered
    /// when that is read.
    Following,
}

#[derive(Default)]
struct State {
    /// The catalog the run reads imports through, where it names one.
    given: Option<Rc<Catalog>>,
    /// The catalog beside the outermost document being read, once an import
    /// of it was named.
    beside: Option<Rc<Catalog>>,
    /// The documents being read, outermost first.
    reading: Vec<(PathBuf, Role)>,
    /// The documents numbered since the outermost one began to be read, and
    /// that one.
    numbered: HashSet<PathBuf>,
    /// The numbers set aside for each document, oldest first.
    set_aside: HashMap<PathBuf, VecDeque<Block>>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

/// A document being read, until this is dropped.
pub(crate) struct Open(());

impl Open {
    /// How far the count moved at each import the document has named.
    pub(crate) fn moves(&self) -> Vec<u64> {
        STATE.with(|s| match s.borrow().reading.last() {
            Some((_, Role::Numbering { moved })) => moved.clone(),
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
            s.beside = None;
            if let Ok(key) = path.canonicalize() {
                s.numbered.insert(key);
            }
        }
        s.reading.push((path.to_path_buf(), role));
    });
    Open(())
}

/// The document at `path` is read by itself from here.
pub(crate) fn alone(path: &Path) -> Open {
    open(path, Role::Numbering { moved: Vec::new() })
}

/// The document at `path` is read under `block`, set aside for it.
pub(crate) fn under(path: &Path, block: &Block) -> Open {
    open(path, Role::Repeating { moves: block.moves.iter().copied().collect() })
}

/// The document at `path` is read as an import nothing was set aside for.
pub(crate) fn following(path: &Path) -> Open {
    open(path, Role::Following)
}

/// The number a document goes on from once it has named the import `iri`,
/// having reached `next`.
pub(crate) fn named(iri: &str, next: u64) -> u64 {
    enum Then {
        GoOn,
        Repeat(u64),
        Number,
    }
    let then = STATE.with(|s| match s.borrow_mut().reading.last_mut() {
        None | Some((_, Role::Following)) => Then::GoOn,
        Some((_, Role::Repeating { moves })) => Then::Repeat(moves.pop_front().unwrap_or(0)),
        Some((_, Role::Numbering { .. })) => Then::Number,
    });
    match then {
        Then::GoOn => next,
        Then::Repeat(moved) => next + moved,
        Then::Number => {
            let moved = number(iri, next).unwrap_or(0);
            STATE.with(|s| {
                if let Some((_, Role::Numbering { moved: all })) = s.borrow_mut().reading.last_mut() {
                    all.push(moved);
                }
            });
            next + moved
        }
    }
}

/// Set aside the numbers of the import `iri` from `first` on, and say how
/// many there are. None for an import that is numbered already, or that no
/// file here is read for.
fn number(iri: &str, first: u64) -> Option<u64> {
    let path = file_of(iri)?;
    let key = path.canonicalize().ok()?;
    if !STATE.with(|s| s.borrow_mut().numbered.insert(key.clone())) {
        return None;
    }
    let (count, moves) = super::numbers_taken(&path, first)?;
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        let blocks = s.set_aside.entry(key).or_default();
        // A document read again from the same number sets the same ones aside.
        blocks.retain(|b| b.first != first);
        blocks.push_back(Block { first, count, moves, used: false });
    });
    Some(count)
}

/// The file the import `iri` is read from: where the run's catalog maps it,
/// else where the catalog beside the outermost document being read does, else
/// the file a `file:` IRI names.
fn file_of(iri: &str) -> Option<PathBuf> {
    let catalog = STATE.with(|s| {
        let mut s = s.borrow_mut();
        if let Some(given) = &s.given {
            return Some(given.clone());
        }
        if s.beside.is_none() {
            let (outermost, _) = s.reading.first()?;
            let beside = outermost.parent().unwrap_or(Path::new("")).join(CATALOG_BESIDE);
            let catalog = match beside.is_file() {
                true => crate::cmd::parse_catalog(&beside).ok()?,
                false => Catalog::new(),
            };
            s.beside = Some(Rc::new(catalog));
        }
        s.beside.clone()
    })?;
    let path = crate::cmd::catalog_resolve(&catalog, iri).or_else(|| super::file_iri_path(iri))?;
    path.is_file().then_some(path)
}

/// The entities the ontology of the import `iri` declares itself. None where no
/// file here is read for it.
pub(crate) fn declared_by(iri: &str) -> Option<HashSet<(super::entities::Kind, String)>> {
    let imported = super::read_apart(&file_of(iri)?)?;
    Some(super::entities::declared(&imported))
}

/// The numbers the document at `path` is read under as an import: the oldest
/// set aside for it. They stay set aside for every later read of it as an
/// import, until a document read after them has set its own aside for the
/// same file.
pub(crate) fn set_aside_for(path: &Path) -> Option<Block> {
    let key = path.canonicalize().ok()?;
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        let blocks = s.set_aside.get_mut(&key)?;
        if blocks.len() > 1 && blocks.front().is_some_and(|b| b.used) {
            blocks.pop_front();
        }
        let block = blocks.front_mut()?;
        block.used = true;
        Some(Block { first: block.first, count: block.count, moves: block.moves.clone(), used: true })
    })
}

/// Set nothing aside any longer: the count starts over.
pub(crate) fn forget() {
    STATE.with(|s| s.borrow_mut().set_aside.clear());
}

/// The catalog the run read imports through before [`through`] named another.
struct Given(Option<Rc<Catalog>>);

impl Drop for Given {
    fn drop(&mut self) {
        STATE.with(|s| s.borrow_mut().given = self.0.take());
    }
}

/// Run `f` with `catalog` as the one imports are read through, in place of
/// the catalog beside each document.
pub(crate) fn through<T>(catalog: &Catalog, f: impl FnOnce() -> T) -> T {
    let _before = Given(STATE.with(|s| s.borrow_mut().given.replace(Rc::new(catalog.clone()))));
    f()
}

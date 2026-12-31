//! owlmake — a self-contained OWL/OBO toolkit: ontology builds, conversion, QC
//! and OWL reasoning in a single Rust binary, with no Docker, Java, or Python
//! runtime dependency.
//!
//! The crate is split into a library (this module tree) holding all the
//! ontology logic, and a thin binary (`src/main.rs`) that wires the CLI.

/// Print a status line to stderr, decorated with a `[HH:MM:SS]` timestamp and a
/// colourised `label:` prefix (see [`progress::status_emit`]). Drop-in for
/// `eprintln!` for owlmake's own diagnostics; the `sssom`, `jq` and `dosdp` CLIs
/// keep plain `eprintln!`, so their diagnostics carry no timestamp or label
/// prefix.
#[macro_export]
macro_rules! status {
    ($($arg:tt)*) => {
        $crate::progress::status_emit(::std::format_args!($($arg)*))
    };
}

/// `Instant`/`SystemTime`/`UNIX_EPOCH` that also work on wasm (where the std
/// clock would trap), via `web-time`; plain `std::time` everywhere else. Use
/// these instead of `std::time::{Instant, SystemTime}` so timing and timestamps
/// work in the wasm build.
pub mod time {
    #[cfg(target_arch = "wasm32")]
    pub use web_time::{Instant, SystemTime, UNIX_EPOCH};
    #[cfg(not(target_arch = "wasm32"))]
    pub use std::time::{Instant, SystemTime, UNIX_EPOCH};
}

/// How this program's allocator gives freed memory back ([`gives_memory_back_by`]).
static GIVES_MEMORY_BACK: std::sync::OnceLock<fn()> = std::sync::OnceLock::new();

/// Say how the allocator of this program gives the memory it has freed back to the
/// system. The program chooses its allocator and the library does not: the Python
/// extension uses Python's process's, and one with mimalloc in it cannot be loaded.
pub fn gives_memory_back_by(call: fn()) {
    let _ = GIVES_MEMORY_BACK.set(call);
}

/// Give the memory this process has freed back to the system, for the process it
/// starts next. An allocator may keep most of what an ontology took, to use again.
pub(crate) fn give_memory_back() {
    if let Some(call) = GIVES_MEMORY_BACK.get() {
        call();
    }
}

/// `a` and `b`, run on two threads, `b` on this one.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn side_by_side<A: Send, B>(a: impl FnOnce() -> A + Send, b: impl FnOnce() -> B) -> (A, B) {
    std::thread::scope(|scope| {
        let a = scope.spawn(a);
        let b = b();
        (a.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic)), b)
    })
}

/// `a` and `b`, run one after the other: this platform has no threads.
#[cfg(target_arch = "wasm32")]
pub(crate) fn side_by_side<A: Send, B>(a: impl FnOnce() -> A + Send, b: impl FnOnce() -> B) -> (A, B) {
    (a(), b())
}

/// What `take` makes of the items `give` hands on, and what `give` returns.
/// `take` runs on a thread of its own, a few thousand items behind.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn handed_over<T: Send, A: Send, B>(
    take: impl FnOnce(&mut dyn Iterator<Item = T>) -> A + Send,
    give: impl FnOnce(&mut dyn FnMut(T)) -> B,
) -> (A, B) {
    const AT_ONCE: usize = 4096;
    const AHEAD: usize = 8;
    let (tx, rx) = std::sync::mpsc::sync_channel::<Vec<T>>(AHEAD);
    std::thread::scope(|scope| {
        let taking = scope.spawn(move || take(&mut rx.into_iter().flatten()));
        let mut items = Vec::with_capacity(AT_ONCE);
        // What `take` leaves unread goes nowhere.
        let given = give(&mut |item| {
            items.push(item);
            if items.len() == AT_ONCE {
                let _ = tx.send(std::mem::replace(&mut items, Vec::with_capacity(AT_ONCE)));
            }
        });
        let _ = tx.send(items);
        drop(tx);
        (taking.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic)), given)
    })
}

/// The same on a platform without threads: `take` runs once `give` is done.
#[cfg(target_arch = "wasm32")]
pub(crate) fn handed_over<T: Send, A: Send, B>(
    take: impl FnOnce(&mut dyn Iterator<Item = T>) -> A + Send,
    give: impl FnOnce(&mut dyn FnMut(T)) -> B,
) -> (A, B) {
    let mut items = Vec::new();
    let given = give(&mut |item| items.push(item));
    (take(&mut items.into_iter()), given)
}

/// What `take` makes of the items `give` hands on, and what `give` returns: the
/// [`handed_over`] of a `give` that is the one to run on a thread of its own. `give` is
/// told, as it hands on an item, whether `take` is still there to read it.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn read_ahead<T: Send, A, B: Send>(
    give: impl FnOnce(&mut dyn FnMut(T) -> bool) -> B + Send,
    take: impl FnOnce(&mut dyn Iterator<Item = T>) -> A,
) -> (A, B) {
    const AT_ONCE: usize = 4096;
    const AHEAD: usize = 8;
    let (tx, rx) = std::sync::mpsc::sync_channel::<Vec<T>>(AHEAD);
    std::thread::scope(|scope| {
        let giving = scope.spawn(move || {
            let mut items = Vec::with_capacity(AT_ONCE);
            let given = give(&mut |item| {
                items.push(item);
                items.len() < AT_ONCE || tx.send(std::mem::replace(&mut items, Vec::with_capacity(AT_ONCE))).is_ok()
            });
            let _ = tx.send(items);
            given
        });
        let mut items = rx.into_iter().flatten();
        let taken = take(&mut items);
        // A `give` that waits to hand on what nothing reads any more goes on.
        drop(items);
        (taken, giving.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic)))
    })
}

/// The same on a platform without threads: `take` runs once `give` is done.
#[cfg(target_arch = "wasm32")]
pub(crate) fn read_ahead<T: Send, A, B: Send>(
    give: impl FnOnce(&mut dyn FnMut(T) -> bool) -> B + Send,
    take: impl FnOnce(&mut dyn Iterator<Item = T>) -> A,
) -> (A, B) {
    let mut items = Vec::new();
    let given = give(&mut |item| {
        items.push(item);
        true
    });
    (take(&mut items.into_iter()), given)
}

/// A value of very many parts. It is taken apart on a thread of its own once nothing needs
/// it, so that no work, and no process that has done its own, waits for that.
pub(crate) struct Behind<T: Send + 'static>(Option<T>);

impl<T: Send> Behind<T> {
    pub(crate) fn new(value: T) -> Behind<T> {
        Behind(Some(value))
    }
}

impl<T: Send> std::ops::Deref for Behind<T> {
    type Target = T;

    fn deref(&self) -> &T {
        self.0.as_ref().expect("held until it is dropped")
    }
}

impl<T: Send> Drop for Behind<T> {
    fn drop(&mut self) {
        let value = self.0.take();
        #[cfg(not(target_arch = "wasm32"))]
        let _ = std::thread::Builder::new().spawn(move || drop(value));
        #[cfg(target_arch = "wasm32")]
        drop(value);
    }
}

/// The stable function API every frontend (CLI, Python, JS) wraps.
pub mod api;
/// The bundled SPARQL CLI (`om arq`): a query evaluated over RDF files.
pub mod arq;
/// Execute a plan. The build itself, independent of where the plan came from.
pub mod build;
/// The bundled `jq` engine.
pub mod jq;
pub(crate) mod kgcl;
/// The build plan: what owlmake executes.
pub mod plan;
/// `owlmake.yaml`/`owlmake.json` — the on-disk plan, the build's contract.
pub mod spec;
pub mod table;
pub(crate) mod changes;
pub mod cmd;
/// The prefixes a command reads the CURIEs it is given with.
pub mod context;
// The command-chaining CLI dispatch — the `Cli`/`Command` clap tree and
// `run_argv`, the in-process entry point both the binary (`src/main.rs`) and
// the Python extension call. Native-only: it reaches the embedded text
// utilities and network commands that are excluded from the wasm core.
#[cfg(not(target_arch = "wasm32"))]
pub mod cli;
pub mod diff;
pub mod dosdp;
pub mod emulation;
pub mod extract;
pub(crate) mod mireot;
pub(crate) mod hash_table;
pub mod hash_trie;
pub mod html_escape;
/// OBO ID-policy files (`<ont>-idranges.owl`) — parsing and checking, behind
/// `om validate-id-ranges`.
pub mod idpolicy;
pub(crate) mod identity;
pub mod io;
pub(crate) mod iri_syntax;
pub mod java_number;
pub(crate) mod locality;
pub mod metrics;
pub mod model;
pub mod odk;
pub(crate) mod opened;
// The ontology annotations an ontology holds of those it is given.
pub mod owlapi_annotations;
// OWLAPI-compatible content hashes and set iteration order. Pure std +
// object model, so it builds everywhere the model does, wasm included.
pub mod owlapi_hash;
pub mod profile;
pub mod progress;
pub mod reason;
pub mod report;
#[cfg(test)]
#[path = "../tests/scratch/mod.rs"]
mod scratch;
// The ontology SQL database (`semsql make`). Native-only: the database is
// SQLite, whose C amalgamation is statically linked and has no wasm target.
#[cfg(not(target_arch = "wasm32"))]
pub mod semsql;
pub mod sig;
pub mod sssom;
pub mod sparql;
pub(crate) mod strings;
// Dictionary recognition of ontology terms in free text (Aho-Corasick + flat DB).
// Pure std + serde, so it builds for wasm too — the automaton, DB read/write, TSV
// build, and tagging all run in the browser. (The `text-tagger` *command* that does
// file/stdin I/O + gzip stays native; this is just the reusable library.)
pub mod tag;
pub mod tree_sort;
pub mod ubergraph;
// The embedded text-utility CLIs (sed/comm/grep) are a binary-only concern and
// pull unix-only crates; excluded from the wasm core.
#[cfg(not(target_arch = "wasm32"))]
pub mod util;
pub mod xlsx;

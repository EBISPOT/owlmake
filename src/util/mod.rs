//! Bundled GNU-compatible text utilities (`sed`, `comm`, `grep`).
//!
//! Ontology build recipes routinely shell out to `sed` and `comm` — EFO's and
//! OBA's alone use each of them in dozens of steps. `grep` is bundled alongside
//! them so a recipe that reaches for it is not a wall either. Satisfying them
//! from inside the single static binary — exactly as the embedded `jq` engine
//! does — removes the dependency on system coreutils, which is both a
//! portability win (no `sed`/`comm` on a bare Windows box) and a *correctness*
//! win (macOS ships BSD `sed`/`comm`, whose behaviour differs from the GNU
//! tools the recipes were written against).
//!
//! Every backend here is pure Rust, preserving the no-C-toolchain,
//! single-static-binary property the crate is built around:
//!
//!   * `sed` and `grep` — owlmake's own (see [`sed`] and [`grep`]), over the pure-Rust
//!     `regex` engine.
//!   * `comm` — uutils' `comm` (`uu_comm` crate). It exposes a
//!     `uumain(args: impl uucore::Args) -> i32` entry point (the `#[uucore::main]`
//!     proc-macro wraps its `UResult`-returning body into an exit-code-returning
//!     function), so driving it is just a matter of handing over an argv whose first
//!     element is the program name.

use std::ffi::OsString;

pub(crate) mod bunzip2;
pub mod grep;
mod gzip;
pub use gzip::gzip_main;
mod options;
mod pattern;
pub mod sed;
pub(crate) mod terminal;

/// Run the bundled `sed`. `args` are the arguments after `sed`. Returns the process exit
/// code.
pub fn sed_main(args: &[String]) -> i32 {
    sed::main(args)
}

/// Run the bundled `comm` (uutils). `args` are the arguments after `comm`.
pub fn comm_main(args: &[String]) -> i32 {
    // uutils 0.9 localizes help/diagnostic text via embedded Fluent resources;
    // the `bin!` macro normally initializes this. We bypass `bin!`, so set it up
    // best-effort — functionality does not depend on it, only message wording.
    let _ = uucore::locale::setup_localization("comm");
    uu_comm::uumain(argv("comm", args))
}

/// Run the bundled `grep`. `args` are the arguments after `grep`.
pub fn grep_main(args: &[String]) -> i32 {
    grep::main(args)
}

/// Build a uutils-style argv iterator: the program `name` followed by `args`.
fn argv(name: &str, args: &[String]) -> std::vec::IntoIter<OsString> {
    std::iter::once(OsString::from(name))
        .chain(args.iter().map(OsString::from))
        .collect::<Vec<_>>()
        .into_iter()
}

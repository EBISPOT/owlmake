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
//!   * `sed`  — uutils' POSIX/GNU `sed` (`sed` crate). BRE-compatible, which
//!     matters: the `sed` scripts in build recipes use basic regular expressions.
//!   * `comm` — uutils' `comm` (`uu_comm` crate).
//!   * `grep` — a thin CLI (see [`grep`]) over ripgrep's pure-Rust matcher /
//!     searcher / printer libraries. We deliberately avoid uutils' `uu_grep`,
//!     which links the Oniguruma C library and would break the static binary.
//!
//! The uutils backends expose a `uumain(args: impl uucore::Args) -> i32` entry
//! point (the `#[uucore::main]` proc-macro wraps their `UResult`-returning body
//! into an exit-code-returning function), so driving them is just a matter of
//! handing over an argv whose first element is the program name.

use std::ffi::OsString;

pub(crate) mod bunzip2;
pub mod grep;
mod gzip;
pub use gzip::gzip_main;

/// Run the bundled `sed` (uutils' POSIX/GNU sed). `args` are the arguments
/// *after* the `sed` word. Returns the process exit code.
pub fn sed_main(args: &[String]) -> i32 {
    // (The published `sed` 0.1.1 carries its own older `uucore`, separate from
    // the `uucore` this crate depends on, and does not need the localization
    // setup `comm` does below — driving its `uumain` directly is enough.)
    sed::sed::uumain(argv("sed", &normalize_in_place(args)))
}

/// GNU `sed`'s `-i` takes an OPTIONAL suffix, and only when ATTACHED (`-i.bak`);
/// a following token is the script. The bundled sed 0.1.1 instead wants the
/// suffix as a separate value, so `sed -i 's/x//' f` would swallow the script as
/// the suffix and then read stdin, failing with "Reading metadata of '-' for
/// in-place edit". Give the parser the empty suffix it is looking for.
fn normalize_in_place(args: &[String]) -> Vec<String> {
    let mut out = Vec::with_capacity(args.len() + 1);
    let mut past_options = false;
    for a in args {
        // Only rewrite while still in the option section; a literal `-i` operand
        // after `--` (or after the script) is a filename, not a flag.
        if !past_options && (a == "-i" || a == "--in-place") {
            out.push(a.clone());
            out.push(String::new());
            continue;
        }
        if a == "--" || !a.starts_with('-') {
            past_options = true;
        }
        out.push(a.clone());
    }
    out
}

#[cfg(test)]
mod sed_tests {
    #[test]
    fn bare_in_place_gains_an_empty_suffix() {
        let a: Vec<String> = ["-i", "s/x//", "f.txt"].iter().map(|s| s.to_string()).collect();
        assert_eq!(super::normalize_in_place(&a), vec!["-i", "", "s/x//", "f.txt"]);
    }
    /// An ATTACHED suffix is already the form the parser wants.
    #[test]
    fn attached_suffix_is_untouched() {
        let a: Vec<String> = ["-i.bak", "s/x//", "f.txt"].iter().map(|s| s.to_string()).collect();
        assert_eq!(super::normalize_in_place(&a), a);
    }
    /// A file literally named `-i` (after the script) is an operand.
    #[test]
    fn operand_named_dash_i_is_untouched() {
        let a: Vec<String> = ["s/x//", "-i"].iter().map(|s| s.to_string()).collect();
        assert_eq!(super::normalize_in_place(&a), a);
    }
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

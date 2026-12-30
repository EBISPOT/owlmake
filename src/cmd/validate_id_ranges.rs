//! `om validate-id-ranges <FILE>` — check an OBO ID-policy file
//! (`<ont>-idranges.owl`), and the `dicer-cli policy` spelling a repository's QC
//! recipes reach it by.
//!
//! Repositories run the check from their `test` target as
//!
//! ```text
//! dicer-cli policy --assume-manchester --show-owlapi-error <ont>-idranges.owl
//! ```
//!
//! and [`dicer_main`] takes that argv. Others hand a script of theirs to a runner,
//!
//! ```text
//! amm ../scripts/validate_id_ranges.sc <ont>-idranges.owl
//! ```
//!
//! and [`script_main`] is that script. [`crate::idpolicy`] reads the file and says
//! what is wrong with it.

use std::path::PathBuf;

use anyhow::{bail, Result};
use clap::Args as ClapArgs;

use crate::model::Model;

#[derive(ClapArgs)]
pub struct Args {
    /// The ID-policy file(s) to check (`<ont>-idranges.owl`).
    #[arg(value_name = "FILE")]
    pub files: Vec<PathBuf>,

    /// Same, spelled as an option (`-i`), so the command reads like every other
    /// owlmake command in a recipe.
    #[arg(short = 'i', long = "input", value_name = "FILE")]
    pub input: Vec<PathBuf>,

    /// Read each file as OWL Manchester syntax, whatever its name and first lines
    /// say it is.
    #[arg(long = "assume-manchester")]
    pub assume_manchester: bool,

    /// Accepted and changes nothing: why a file cannot be read is always said.
    #[arg(long = "show-owlapi-error", hide = true)]
    pub show_owlapi_error: bool,

    /// Print each policy that passes as one line of JSON on standard output:
    /// `file`, what it allocates for (`idsfor`), the IRI stem (`idprefix`), the
    /// digit width (`iddigits`) and its `ranges`, each with its `id`, its
    /// `owner` (the `allocatedto:` name) and its inclusive `low` and `high`.
    /// For a program that hands out IDs and must know where a range ends.
    #[arg(long = "json")]
    pub json: bool,
}

impl Args {
    fn targets(&self) -> Vec<PathBuf> {
        self.input.iter().chain(self.files.iter()).cloned().collect()
    }
}

/// A side-output command: it reports and never rewrites the ontology, so a
/// chained model passes straight through.
pub fn step(model: Option<Model>, a: &Args) -> Result<Option<Model>> {
    run(a)?;
    Ok(model)
}

pub fn run(a: &Args) -> Result<()> {
    let files = a.targets();
    if files.is_empty() {
        bail!("validate-id-ranges: no ID-ranges file given");
    }
    let mut failed = 0usize;
    for path in &files {
        // A file that is missing or cannot be read fails the check as a policy
        // that breaks a rule does.
        let policy = match crate::idpolicy::read(path, a.assume_manchester) {
            Ok(policy) => policy,
            Err(e) => {
                eprintln!("validate-id-ranges: {e:#}");
                failed += 1;
                continue;
            }
        };
        for note in &policy.notes {
            eprintln!("warning: {}", note.render(path));
        }
        if policy.violations.is_empty() {
            status!("validate-id-ranges: {} — {} range(s), policy OK", path.display(), policy.ranges.len());
            if a.json {
                println!("{}", as_json(path, &policy));
            }
            continue;
        }
        failed += 1;
        for v in &policy.violations {
            eprintln!("{}", v.render(path));
        }
        eprintln!("validate-id-ranges: {} — {} policy violation(s)", path.display(), policy.violations.len());
    }
    if failed > 0 {
        bail!("{failed} ID-policy file(s) failed validation");
    }
    Ok(())
}

/// A policy as `--json` prints it: the ranges in file order, their bounds
/// inclusive.
fn as_json(path: &std::path::Path, policy: &crate::idpolicy::IdPolicy) -> serde_json::Value {
    let ranges: Vec<serde_json::Value> = policy
        .ranges
        .iter()
        .map(|r| {
            serde_json::json!({
                "id": r.id,
                "owner": r.owner,
                "low": r.low,
                "high": r.high,
            })
        })
        .collect();
    serde_json::json!({
        "file": path.display().to_string(),
        "idsfor": policy.idsfor,
        "idprefix": policy.idprefix,
        "iddigits": policy.iddigits,
        "ranges": ranges,
    })
}

/// Entry point for the `dicer-cli` command name: `dicer-cli policy [flags] <FILE>`.
///
/// Only `policy` is implemented — it is the sole subcommand a repository's QC
/// asks for under this name. Anything else fails loudly rather than pretending to
/// have run: a check that cannot run must fail, never pass silently.
pub fn dicer_main(args: &[String]) -> i32 {
    match dicer_run(args) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("dicer-cli: {e:#}");
            1
        }
    }
}

/// The name of the script [`script_main`] is.
pub const SCRIPT: &str = "validate_id_ranges.sc";

/// Entry point for `amm <DIR>/validate_id_ranges.sc <FILE>`: whether two ranges of the
/// file overlap, which is all the script asks ([`crate::idpolicy::overlap`]). A range it
/// tests is a line of standard output, and an overlap ends it with status 1.
pub fn script_main(args: &[String]) -> i32 {
    let checked = match args {
        [file] if !file.starts_with('-') => {
            crate::idpolicy::overlap(std::path::Path::new(file), &mut |line| println!("{line}"))
        }
        _ => Err(anyhow::anyhow!("usage: amm {SCRIPT} <FILE>")),
    };
    match checked {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{SCRIPT}: {e:#}");
            1
        }
    }
}

/// The command of `dicer-cli` that is run.
pub(crate) const DICER_COMMAND: &str = "policy";

fn dicer_run(args: &[String]) -> Result<()> {
    let Some((sub, rest)) = args.split_first() else {
        bail!("usage: dicer-cli policy [--assume-manchester] [--show-owlapi-error] <FILE>");
    };
    match sub.as_str() {
        "--version" | "-V" => {
            println!(
                "owlmake {} (native dicer-cli-compatible ID-policy checker)",
                env!("CARGO_PKG_VERSION")
            );
            return Ok(());
        }
        "--help" | "-h" | "help" => {
            println!(
                "dicer-cli (owlmake {}) — OBO ID-policy checking\n\n\
                 Usage: dicer-cli policy [options] <idranges.owl>...\n\n\
                 Options:\n\
                 \x20 --assume-manchester    read the file as OWL Manchester syntax\n\
                 \x20 --show-owlapi-error    accepted: why a file cannot be read is always said\n",
                env!("CARGO_PKG_VERSION")
            );
            return Ok(());
        }
        DICER_COMMAND => {}
        other => bail!(
            "unsupported subcommand `{other}` — owlmake implements `dicer-cli policy` \
             (the one the ODK Makefiles use); see `om validate-id-ranges --help`"
        ),
    }

    let mut files: Vec<PathBuf> = Vec::new();
    let mut assume_manchester = false;
    for tok in rest {
        match tok.as_str() {
            "--assume-manchester" => assume_manchester = true,
            "--show-owlapi-error" => {}
            t if t.starts_with('-') => bail!("unrecognised dicer-cli policy option `{t}`"),
            t => files.push(PathBuf::from(t)),
        }
    }
    run(&Args {
        files,
        input: Vec::new(),
        assume_manchester,
        show_owlapi_error: false,
        json: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(files: Vec<&str>) -> Args {
        Args {
            files: files.into_iter().map(PathBuf::from).collect(),
            input: Vec::new(),
            assume_manchester: false,
            show_owlapi_error: false,
            json: false,
        }
    }

    const GOOD: &str = "\
Prefix: idrange: <http://x/idrange/>
Prefix: allocatedto: <http://purl.obolibrary.org/obo/IAO_0000597>
Prefix: iddigits: <http://purl.obolibrary.org/obo/IAO_0000596>
Prefix: idprefix: <http://purl.obolibrary.org/obo/IAO_0000599>
Prefix: idsfor: <http://purl.obolibrary.org/obo/IAO_0000598>
Ontology: <http://x/x-idranges.owl>
Annotations:
    idprefix: \"http://x/X_\",
    iddigits: 7,
    idsfor: \"X\"
AnnotationProperty: allocatedto:
AnnotationProperty: iddigits:
AnnotationProperty: idprefix:
AnnotationProperty: idsfor:
Datatype: idrange:1
    Annotations:
        allocatedto: \"Alice\"
    EquivalentTo:
        xsd:integer[>= 1, < 2000]
";

    fn write(name: &str, body: &str) -> PathBuf {
        let p = crate::scratch::dir().join(name);
        std::fs::write(&p, body).unwrap();
        p
    }

    #[test]
    fn valid_file_passes() {
        let p = write("good.owl", GOOD);
        assert!(run(&args(vec![p.to_str().unwrap()])).is_ok());
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn broken_file_fails() {
        // Two ranges allocating the same numbers to different people.
        let body = format!(
            "{GOOD}Datatype: idrange:2\n    Annotations:\n        allocatedto: \"Bob\"\n    \
             EquivalentTo:\n        xsd:integer[>= 500, <= 2500]\n"
        );
        let p = write("overlap.owl", &body);
        assert!(run(&args(vec![p.to_str().unwrap()])).is_err());
        let _ = std::fs::remove_file(p);
    }

    /// The exact invocation a QC recipe uses: the two flags must be swallowed,
    /// not mistaken for file names.
    #[test]
    fn dicer_shim_accepts_the_odk_invocation() {
        let p = write("shim.owl", GOOD);
        let argv: Vec<String> = ["policy", "--assume-manchester", "--show-owlapi-error"]
            .iter()
            .map(|s| s.to_string())
            .chain(std::iter::once(p.display().to_string()))
            .collect();
        assert_eq!(dicer_main(&argv), 0);
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn dicer_shim_rejects_unknown_subcommands() {
        assert_eq!(dicer_main(&["mint".to_string()]), 1);
    }
}

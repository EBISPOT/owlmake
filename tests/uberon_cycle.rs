//! `scripts/uberon_cycle.sh affects <op>`: which targets of a build a change to one
//! operation could reach.

mod scratch;

use std::path::{Path, PathBuf};
use std::process::Output;

fn repository(name: &str, plan: &str) -> PathBuf {
    let root = scratch::dir().join(name);
    std::fs::create_dir_all(root.join("src/ontology")).unwrap();
    std::fs::write(root.join("owlmake.yaml"), plan).unwrap();
    std::fs::write(root.join("src/ontology/x-edit.owl"), "Ontology(<http://purl.obolibrary.org/obo/x.owl>)\n").unwrap();
    root
}

fn affects(root: &Path, op: &str) -> Output {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/uberon_cycle.sh");
    let mut command = std::process::Command::new("bash");
    command.arg(script).args(["affects", op]).env("OM_TREE", root).env("OM_BIN", env!("CARGO_BIN_EXE_om"));
    command.output().unwrap()
}

/// The targets of the standard build are among them, which the file does not state, and so
/// are an import, a target on the way to another, one stated for any name of a form, a step
/// that a recipe tests something for, and a command in a line that a shell runs.
#[test]
fn a_change_is_bounded_by_the_whole_plan() {
    let plan = "standard_build: odk-1.7
id: x
release_artefacts: [base]
export_formats: [owl, obo]
import_group:
  products: [{id: go}]
targets:
- target: tmp/way.owl
  needs: [x-edit.owl]
  steps:
  - {op: relax}
  - {op: write, output: tmp/way.owl}
- target: tested.owl
  needs: [tmp/way.owl]
  steps:
  - op: branch
    if: {condition: shell, command: test -s tmp/way.owl}
    then:
    - {op: collapse}
    - {op: write, output: tested.owl}
- target: in-a-shell.txt
  steps:
  - for i in 1; do robot unmerge -i x-edit.owl; done > in-a-shell.txt
";
    let root = repository("affects_whole_plan", plan);
    let of = |op: &str| {
        let out = affects(&root, op);
        assert!(out.status.success(), "{op}: {}", String::from_utf8_lossy(&out.stderr));
        let said = String::from_utf8(out.stdout).unwrap();
        let (targets, count) = said.trim_end().rsplit_once('\n').unwrap_or(("", said.trim_end()));
        let targets: Vec<String> = targets.lines().map(|line| line.trim().to_string()).collect();
        assert!(count.starts_with(&format!("{} of ", targets.len())), "{said}");
        targets
    };
    for (op, target) in [
        ("convert", "x.obo"),
        ("convert", "tmp/x-preprocess.owl"),
        ("extract", "go"),
        ("relax", "tmp/way.owl"),
        ("unmerge", "in-a-shell.txt"),
        ("rm", "refresh-{stem}"),
    ] {
        assert!(of(op).iter().any(|of| of == target), "{op} is a step of {target}, and not of {:?}", of(op));
    }
    assert_eq!(of("collapse"), ["tested.owl"], "a step of a branch");
    assert!(of("no-such-op").is_empty());
}

/// A plan with nothing in it to look through answers nothing, and says so.
#[test]
fn a_plan_with_no_targets_is_no_answer() {
    let root = repository("affects_no_targets", "use_builtin_rules: false\nversion: '1.0'\n");
    let out = affects(&root, "convert");
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success() && out.stdout.is_empty() && said.contains("no targets"), "{out:?}");
}

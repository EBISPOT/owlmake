//! **The acceptance test for owlmake's whole purpose.**
//!
//! owlmake exists so that an ontology repository can delete its `Makefile` and
//! its ODK files and still build. A green test suite does not demonstrate that;
//! only this does: plan the repo, MOVE THE BUILD FILES OUT OF THE TREE, and run
//! the same things again.
//!
//! The fixture deliberately carries the shapes a plan is likeliest to lose,
//! because a fixture that exercises none of them proves nothing:
//!
//!   * a default goal that is MORE than the release (`all: … release qc`), so a
//!     bare build that stops at the release artefacts leaves the QC unrun while
//!     still reporting success;
//!   * an `include`d second Makefile that EXTENDS a target: its prerequisites
//!     must MERGE with the main file's, since replacing them drops a whole
//!     multi-member QC pipeline (OBA's `test` has seven members);
//!   * a recipe body wrapped in `ifneq … endif`, which a line-wise reader drops
//!     whole;
//!   * a non-default `SPARQLDIR` and a multi-value `--queries`, which a
//!     single-value flag parser records as one query;
//!   * an `<id>-edit.ofn` (not `.owl`), so the extension-order probe cannot be
//!     what finds it;
//!   * a `catalog-v001.xml`.

mod scratch;

use std::path::{Path, PathBuf};
use std::process::Command;

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_om"))
}

fn scratch(name: &str) -> PathBuf {
    let p = scratch::dir().join(name);
    let _ = std::fs::remove_dir_all(&p);
    p
}

/// Copy the files under `from` to `to`.
fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        match entry.file_type().unwrap().is_dir() {
            true => copy_tree(&entry.path(), &target),
            false => {
                std::fs::copy(entry.path(), &target).unwrap();
            }
        }
    }
}

/// The entry a plan file has for the target `name`, whichever way it is laid out.
fn entry<'a>(plan: &'a str, name: &str) -> &'a str {
    let is_of_it = |entry: &&str| {
        let entry = entry.trim_start_matches('{').strip_prefix("target: ").and_then(|entry| entry.strip_prefix(name));
        entry.is_some_and(|rest| rest.starts_with(['\n', ',', '}']))
    };
    plan.split("\n- ").find(is_of_it).unwrap_or_else(|| panic!("`{name}` is not a target of the plan:\n{plan}"))
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// Build the fixture repo and return its root.
fn fixture(root: &Path) {
    let ont = root.join("src/ontology");

    // A tiny edit ontology, in OFN — NOT `.owl`, so nothing can find it by
    // probing extensions in ODK's conventional order.
    write(
        &ont.join("tiny-edit.ofn"),
        "Prefix(:=<http://example.org/tiny/>)\n\
         Ontology(<http://example.org/tiny.owl>\n\
         Declaration(Class(<http://example.org/tiny/TINY_0000001>))\n\
         Declaration(Class(<http://example.org/tiny/TINY_0000002>))\n\
         SubClassOf(<http://example.org/tiny/TINY_0000002> <http://example.org/tiny/TINY_0000001>)\n\
         )\n",
    );

    // A bridge that the main line depends on UNCONDITIONALLY while only its own
    // rule is guarded — UBERON's shape, where `$(POSTPROCESS_SRC)` names
    // `bridge/uberon-bridge-to-bfo.owl` whether or not the bridges are refreshed.
    // Keeping the group must leave this file alone, not drop it from the graph.
    write(
        &ont.join("bridge/tiny-bridge.owl"),
        "Prefix(:=<http://example.org/bridge/>)\n\
         Ontology(<http://example.org/tiny-bridge.owl>\n\
         Declaration(Class(<http://example.org/bridge/COMMITTED>))\n\
         )\n",
    );

    write(&ont.join("catalog-v001.xml"),
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n\
         <catalog prefer=\"public\" xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n\
         </catalog>\n");

    // A violation query that must return no rows, in a NON-default directory.
    write(
        &root.join("src/sparql/dangling-violation.sparql"),
        "SELECT ?entity ?property ?value WHERE {\n\
         ?entity <http://www.w3.org/2000/01/rdf-schema#subClassOf> ?value .\n\
         FILTER(?entity = <http://example.org/nope>)\n\
         BIND(\"x\" AS ?property)\n}\n",
    );
    write(
        &root.join("src/sparql/orphan-violation.sparql"),
        "SELECT ?entity ?property ?value WHERE {\n\
         ?entity <http://www.w3.org/2000/01/rdf-schema#label> ?value .\n\
         FILTER(?entity = <http://example.org/nope>)\n\
         BIND(\"x\" AS ?property)\n}\n",
    );

    // The main Makefile. `all` is MORE than the release.
    write(
        &ont.join("Makefile"),
        "ONT = tiny\n\
         SRC = tiny-edit.ofn\n\
         SPARQLDIR = ../sparql\n\
         VCHECKS = dangling orphan\n\
         VQUERIES = $(foreach V,$(VCHECKS),$(SPARQLDIR)/$V-violation.sparql)\n\
         ROBOT = robot\n\
         TODAY ?= $(shell date +%Y-%m-%d)\n\
         VERSION = $(TODAY)\n\
         BRI = true\n\
         DEBUG = false\n\
         \n\
         all: release qc\n\
         \n\
         .PHONY: all qc release sparql_test greet\n\
         \n\
         release: tiny.owl\n\
         \n\
         tiny.owl: $(SRC) bridge/tiny-bridge.owl stamp-bridges\n\
         \t$(ROBOT) annotate -i $< --version-iri http://example.org/tiny/releases/$(VERSION)/tiny.owl -o $@\n\
         \n\
         ifeq ($(BRI),true)\n\
         bridge/tiny-bridge.owl: $(SRC)\n\
         \t$(ROBOT) convert -i $< -o $@\n\
         stamp-bridges: bridge/tiny-bridge.owl\n\
         \techo regenerated > $@\n\
         else\n\
         stamp-bridges:\n\
         \ttouch $@\n\
         endif\n\
         \n\
         ifeq ($(DEBUG),true)\n\
         EXTRA = --debug\n\
         else\n\
         EXTRA =\n\
         endif\n\
         \n\
         qc: sparql_test\n\
         \n\
         sparql_test: $(SRC)\n\
         ifneq ($(VQUERIES),)\n\
         \t$(ROBOT) verify -i $< --queries $(VQUERIES) -O reports/\n\
         endif\n\
         \n\
         include tiny.Makefile\n",
    );

    // The override file EXTENDS `qc`: its prerequisites must merge with the
    // main Makefile's, not replace them.
    write(
        &ont.join("tiny.Makefile"),
        "qc: greet\n\
         \n\
         greet:\n\
         \t@echo hello from the override makefile\n",
    );
}

/// Snapshot every target the plan can name, as the build sees them.
fn list_targets(dir: &Path) -> String {
    let out = bin().args(["make", "--list-targets", "-C"]).arg(dir).output().unwrap();
    assert!(
        out.status.success(),
        "--list-targets failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).to_string()
}

#[test]
fn a_repo_can_delete_its_makefile_and_still_build() {
    let root = scratch("repo");
    fixture(&root);
    let ont = root.join("src/ontology");

    // ---- A: with the build files present -------------------------------
    let plan_out = bin().args(["make", "--plan-only", "--regenerate", "-C"]).arg(&ont).output().unwrap();
    assert!(
        plan_out.status.success(),
        "planning failed:\n{}",
        String::from_utf8_lossy(&plan_out.stderr)
    );
    let plan_file = root.join("owlmake.yaml");
    assert!(plan_file.is_file(), "expected a generated {}", plan_file.display());
    let plan_text = std::fs::read_to_string(&plan_file).unwrap();

    // The plan must record what the Makefile SAID, not a subset of it.
    assert!(
        plan_text.contains("dangling-violation.sparql")
            && plan_text.contains("orphan-violation.sparql"),
        "both --queries values must survive ingest (a list-valued ROBOT flag used to keep one):\n{plan_text}"
    );
    assert!(
        plan_text.contains("greet"),
        "an included Makefile that extends a target must MERGE, not replace it:\n{plan_text}"
    );
    assert!(
        plan_text.contains("tiny-edit.ofn"),
        "the edit file must be named by the plan, not found by probing extensions:\n{plan_text}"
    );
    assert!(
        plan_text.contains("default_targets"),
        "the resolved default goal must be recorded — after the Makefile is gone \
         nothing else knows `all` meant `release qc`:\n{plan_text}"
    );

    let targets_a = list_targets(&ont);
    for want in ["qc", "sparql_test", "greet", "tiny.owl"] {
        assert!(targets_a.contains(want), "target `{want}` missing from:\n{targets_a}");
    }

    // ---- move the build files OUT OF THE TREE --------------------------
    let stash = scratch("stash");
    std::fs::create_dir_all(&stash).unwrap();
    std::fs::rename(ont.join("Makefile"), stash.join("Makefile")).unwrap();
    std::fs::rename(ont.join("tiny.Makefile"), stash.join("tiny.Makefile")).unwrap();
    assert!(!ont.join("Makefile").exists());

    // ---- B: from the plan alone ----------------------------------------
    let targets_b = list_targets(&ont);
    assert_eq!(
        targets_a, targets_b,
        "the runnable target surface changed when the Makefile was removed"
    );

    // A named target still runs.
    let greet = bin().args(["make", "greet", "-C"]).arg(&ont).output().unwrap();
    assert!(
        greet.status.success(),
        "`om make greet` failed with no Makefile:\n{}",
        String::from_utf8_lossy(&greet.stderr)
    );

    // The repo's own QC target still runs — and it is `qc`, not a built-in.
    let qc = bin().args(["make", "qc", "-C"]).arg(&ont).output().unwrap();
    assert!(
        qc.status.success(),
        "`om make qc` failed with no Makefile:\n{}",
        String::from_utf8_lossy(&qc.stderr)
    );

    // A bare build runs the DEFAULT GOAL, which is the release *and* the QC.
    let bare = bin().args(["make", "-C"]).arg(&ont).output().unwrap();
    assert!(
        bare.status.success(),
        "a bare build failed with no Makefile:\n{}",
        String::from_utf8_lossy(&bare.stderr)
    );
    assert!(ont.join("tiny.owl").is_file(), "the bare build produced no release artefact");
    // …and leaves it there: no recipe the goal reaches copies it anywhere else.
    assert!(!root.join("tiny.owl").exists(), "the bare build copied the release artefact to the repository root");

    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&stash);
}

/// A plan is a pure function of the repo's committed files. It must NOT depend
/// on the invocation: a caller can pass `IMP=false PAT=false MIR=false` for one
/// run, and those variables gate whole rule sets — so seeding them into the
/// parse would decide which rules exist, and the plan, being written to
/// `owlmake.yaml`, would carry one run's switches as repository
/// configuration.
#[test]
fn command_line_switches_do_not_change_the_generated_plan() {
    let root = scratch("modes");
    fixture(&root);
    let ont = root.join("src/ontology");

    assert!(bin().args(["make", "--plan-only", "--regenerate", "-C"]).arg(&ont).output().unwrap().status.success());
    let plain = std::fs::read_to_string(root.join("owlmake.yaml")).unwrap();

    assert!(bin()
        .args(["make", "--plan-only", "--regenerate", "IMP=false", "PAT=false", "MIR=false", "-C"])
        .arg(&ont)
        .output()
        .unwrap()
        .status
        .success());
    let switched = std::fs::read_to_string(root.join("owlmake.yaml")).unwrap();

    assert_eq!(
        plain, switched,
        "`IMP=false PAT=false MIR=false` changed the generated plan. Those flags gate whole rule \
         sets, so seeding them into the parse makes the plan a function of the invocation — and \
         the plan is then written to disk."
    );

    // Nor does a switch of the repo's OWN invention. `BRI` gates a rule block
    // here exactly as `IMP` gates one in a generated build configuration, and it
    // is the plan that says which value it was resolved under.
    assert!(bin()
        .args(["make", "--plan-only", "--regenerate", "BRI=true", "-C"])
        .arg(&ont)
        .output()
        .unwrap()
        .status
        .success());
    let repo_switch = std::fs::read_to_string(root.join("owlmake.yaml")).unwrap();
    assert_eq!(
        plain, repo_switch,
        "a repo's own conditional variable reached the parse and changed the generated plan"
    );
    assert!(
        plain.contains("gating_flags") && plain.contains("BRI"),
        "the plan must declare the switches it CANNOT vary, or a repo with no build \
         configuration cannot tell `BRI=false` from a typo:\n{plain}"
    );

    let _ = std::fs::remove_dir_all(&root);
}

/// A repository built from its Makefile gets a plan file only when it asks for
/// one. A run that prints the plan or builds from it leaves nothing behind, so
/// the next run after an edit to the Makefile has no earlier run's output to be
/// compared with. The file `--regenerate` writes is one the repository decided
/// to keep: it is checked from then on, rewritten by `--regenerate` alone, and
/// is the whole build once the Makefile is gone.
#[test]
fn a_plan_file_exists_only_where_one_was_asked_for() {
    let root = scratch("asked_for");
    fixture(&root);
    let ont = root.join("src/ontology");
    let plan_file = root.join("owlmake.yaml");
    let om = |args: &[&str]| bin().arg("make").args(args).arg("-C").arg(&ont).output().unwrap();
    let err = |out: &std::process::Output| String::from_utf8_lossy(&out.stderr).to_string();
    let no_plan_file = || !plan_file.exists() && !root.join("owlmake.json").exists();
    let add_rule = |name: &str| {
        let makefile = ont.join("Makefile");
        let text = std::fs::read_to_string(&makefile).unwrap();
        write(&makefile, &format!("{text}\n{name}:\n\techo {name} > $@\n"));
    };

    for args in [&["--plan-only"][..], &["--list-targets"], &["tiny.owl"]] {
        let out = om(args);
        assert!(out.status.success(), "{args:?} failed:\n{}", err(&out));
        assert!(no_plan_file(), "`om make {args:?}` wrote a plan file nobody asked for");
    }

    // The Makefile is the build here, so a run after it changes is a run of the
    // changed build.
    add_rule("first.txt");
    let out = om(&["--plan-only"]);
    assert!(out.status.success(), "the run after a Makefile edit failed:\n{}", err(&out));
    let out = om(&["first.txt"]);
    assert!(
        out.status.success() && ont.join("first.txt").is_file(),
        "the rule added to the Makefile did not build:\n{}",
        err(&out)
    );
    assert!(no_plan_file(), "a plan file was written without being asked for");

    // Asked for, the file is written, and an ordinary run leaves it as it is.
    let out = om(&["--plan-only", "--regenerate"]);
    assert!(out.status.success(), "`--regenerate` failed:\n{}", err(&out));
    let kept = std::fs::read_to_string(&plan_file).expect("`--regenerate` wrote no owlmake.yaml");
    assert!(kept.contains("first.txt"), "the plan file lacks the Makefile's rule:\n{kept}");
    let out = om(&["--plan-only"]);
    assert!(out.status.success(), "a plan file in step failed the build:\n{}", err(&out));
    assert_eq!(std::fs::read_to_string(&plan_file).unwrap(), kept, "an ordinary run rewrote the plan file");

    // A kept file the Makefile has moved away from fails the build, and is
    // described as what it is.
    add_rule("second.txt");
    let out = om(&["--plan-only"]);
    let said = err(&out);
    assert!(!out.status.success(), "a plan file behind the Makefile must fail the build");
    assert!(
        said.contains("targets: 9 entries in the plan file, 10 from the build config")
            && said.contains("--regenerate"),
        "the error must name what moved and how to rewrite the file:\n{said}"
    );
    assert!(!said.contains("committed"), "nothing says the plan file was committed:\n{said}");
    assert_eq!(std::fs::read_to_string(&plan_file).unwrap(), kept, "a failing check rewrote the plan file");

    // Rewritten, it is the whole build once the Makefile is out of the tree.
    let out = om(&["--plan-only", "--regenerate"]);
    assert!(out.status.success(), "`--regenerate` did not rewrite the plan file:\n{}", err(&out));
    let stash = scratch("asked_for_stash");
    std::fs::create_dir_all(&stash).unwrap();
    for f in ["Makefile", "tiny.Makefile"] {
        std::fs::rename(ont.join(f), stash.join(f)).unwrap();
    }
    let out = om(&["second.txt"]);
    assert!(
        out.status.success() && ont.join("second.txt").is_file(),
        "the plan file alone did not build the rule it records:\n{}",
        err(&out)
    );

    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&stash);
}

/// `--regenerate` writes the plan file from the build configuration. A
/// repository built from its plan file alone has none, so the request fails and
/// says so, builds nothing, and leaves the file as it is.
#[test]
fn regenerating_without_a_build_configuration_is_refused() {
    let root = scratch("regenerate_plan_only");
    fixture(&root);
    let ont = root.join("src/ontology");
    let om = |args: &[&str]| bin().arg("make").args(args).arg("-C").arg(&ont).output().unwrap();
    assert!(om(&["--plan-only", "--regenerate"]).status.success());
    std::fs::rename(ont.join("Makefile"), root.join("Makefile.gone")).unwrap();
    let plan_file = root.join("owlmake.yaml");
    let kept = format!("{}# edited by hand\n", std::fs::read_to_string(&plan_file).unwrap());
    write(&plan_file, &kept);

    for args in [&["--plan-only", "--regenerate"][..], &["--regenerate", "tiny.owl"]] {
        let out = om(args);
        let said = String::from_utf8_lossy(&out.stderr).to_string();
        assert!(!out.status.success(), "{args:?} succeeded:\n{said}");
        assert!(
            said.contains("`--regenerate` writes the plan file from the build configuration") && said.contains("has none"),
            "{args:?}:\n{said}"
        );
    }
    assert_eq!(std::fs::read_to_string(&plan_file).unwrap(), kept);
    assert!(!ont.join("tiny.owl").exists());
    // Without the flag the file builds as it stands.
    let out = om(&["tiny.owl"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
}

/// **A repository that keeps a plan file is built from it, with its Makefile in
/// the tree and without it.** The file is checked against the build
/// configuration, and the build that follows runs the plan the file resolves
/// to, which is the plan it runs once the Makefile is deleted, not the plan read
/// from the Makefile.
///
/// On the standard build the file's plan is resolved from owlmake's built-in
/// rules and the Makefile's from the file ODK generated, and the two are one
/// plan, so each run here shows the same either way, a custom mapping set's
/// rule sending its reader to the key of `owlmake.yaml` that states it; what
/// tells the routes apart is the run saying which file it builds from.
#[test]
fn a_kept_plan_file_is_the_build_with_the_makefile_in_the_tree() {
    let root = scratch("file_is_the_build");
    let ont = root.join("src/ontology");
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/odk-1.6.1/mappings-all");
    std::fs::create_dir_all(&ont).unwrap();
    std::fs::copy(fixture.join("config.yaml"), ont.join("maps-odk.yaml")).unwrap();
    std::fs::copy(fixture.join("Makefile"), ont.join("Makefile")).unwrap();
    // The generated Makefile includes the repository's own rules; it has none.
    write(&ont.join("maps.Makefile"), "");
    let om = |args: &[&str]| bin().arg("make").args(args).arg("-C").arg(&ont).output().unwrap();
    let out = om(&["--plan-only", "--regenerate"]);
    assert!(out.status.success(), "planning failed:\n{}", String::from_utf8_lossy(&out.stderr));

    // What a run shows of the plan it was given: whether it succeeded, and
    // what it printed once it said which plan it builds from, without the time
    // it printed each line at. What comes before is the reading of the build
    // configuration and the check, which only a run that has one prints.
    let runs: [&[&str]; 3] = [
        &["../mappings/maps-custom.sssom.tsv"],
        &["--plan-only", "SPARQL_VALIDATION_QUERIES=x"],
        &["--plan-only"],
    ];
    let shown = |out: &std::process::Output| -> String {
        let lines: Vec<String> = String::from_utf8_lossy(&out.stderr)
            .lines()
            .map(|l| l.split_once("] ").filter(|_| l.starts_with('[')).map_or(l, |(_, rest)| rest).to_string())
            .collect();
        let from = lines.iter().position(|l| l.contains("building from the plan file")).map_or(0, |at| at + 1);
        let after: Vec<&str> =
            lines[from..].iter().map(String::as_str).filter(|l| !l.contains("while writing the plan")).collect();
        format!("exit {:?}\n{}{}", out.status.code(), String::from_utf8_lossy(&out.stdout), after.join("\n"))
    };
    let with: Vec<(String, String)> = runs
        .iter()
        .map(|args| {
            let out = om(args);
            (shown(&out), String::from_utf8_lossy(&out.stderr).to_string())
        })
        .collect();

    let stash = scratch("file_is_the_build_stash");
    std::fs::create_dir_all(&stash).unwrap();
    for f in ["Makefile", "maps.Makefile", "maps-odk.yaml"] {
        std::fs::rename(ont.join(f), stash.join(f)).unwrap();
    }
    for (args, (with, _)) in runs.iter().zip(&with) {
        let alone = shown(&om(args));
        assert_eq!(
            with,
            &alone,
            "with its Makefile in the tree, `om make {}` ran another plan than the owlmake.yaml it \
             checked: the build ran the plan read from the Makefile, not the one its plan file \
             resolves to (left: with the Makefile, right: from owlmake.yaml alone)",
            args.join(" ")
        );
    }
    // The file's own words, which is what a repository that keeps one acts on.
    assert!(
        with[0].0.contains("under targets: in owlmake.yaml") && !with[0].0.contains("maps.Makefile"),
        "the custom mapping set's rule does not name the key of owlmake.yaml that states it:\n{}",
        with[0].0
    );
    // And each run said which file it was built from.
    for (args, (_, stderr)) in runs.iter().zip(&with) {
        assert!(
            stderr.contains("building from the plan file") && stderr.contains("owlmake.yaml"),
            "`om make {}` with the Makefile in the tree did not say it builds from the plan file it \
             checked:\n{stderr}",
            args.join(" ")
        );
    }

    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&stash);
}

/// **The acceptance test applied to run inputs.**
///
/// The release date is a per-run choice, so the same plan has to release under
/// any date — with the build configuration gone, and without being regenerated,
/// because there would be nothing left to regenerate it from.
#[test]
fn a_plan_only_repo_takes_its_release_date_from_the_run() {
    let root = scratch("dated");
    fixture(&root);
    let ont = root.join("src/ontology");

    assert!(bin().args(["make", "--plan-only", "--regenerate", "-C"]).arg(&ont).output().unwrap().status.success());
    let plan_text = std::fs::read_to_string(root.join("owlmake.yaml")).unwrap();
    assert!(
        plan_text.contains("version: '{today}'"),
        "a repo whose version is the build date must record that, not one day's date:\n{plan_text}"
    );
    assert!(
        plan_text.contains("releases/{version}/tiny.owl"),
        "the version must appear as a reference to the plan's one field, never expanded \
         into the strings built from it:\n{plan_text}"
    );

    let stash = scratch("dated_stash");
    std::fs::create_dir_all(&stash).unwrap();
    std::fs::rename(ont.join("Makefile"), stash.join("Makefile")).unwrap();
    std::fs::rename(ont.join("tiny.Makefile"), stash.join("tiny.Makefile")).unwrap();

    let out = bin()
        .args(["make", "tiny.owl", "TODAY=2001-02-03", "-C"])
        .arg(&ont)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "`TODAY=2001-02-03` failed with no build configuration:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let built = std::fs::read_to_string(ont.join("tiny.owl"))
        .or_else(|_| std::fs::read_to_string(root.join("tiny.owl")))
        .expect("the build produced no tiny.owl");
    assert!(
        built.contains("releases/2001-02-03/tiny.owl"),
        "the run's release date did not reach the artefact:\n{built}"
    );
    assert_eq!(
        std::fs::read_to_string(root.join("owlmake.yaml")).unwrap(),
        plan_text,
        "asking for a different release date rewrote the plan"
    );

    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&stash);
}

/// **The acceptance test applied to a repository's own switch.**
///
/// `BRI` guards the rules that REGENERATE the bridges. Under `BRI=false` those
/// rules do not exist and the committed bridge files are used as they stand —
/// the same question `mirrors`, `imports` and `patterns` answer, so the plan
/// declares it as the same kind of group and a run pins it without the plan
/// being regenerated.
///
/// The bridge is a prerequisite of the main line whether or not it is refreshed,
/// so keeping the group has to leave the file alone rather than drop it from the
/// graph — the build still has to produce `tiny.owl` from it.
#[test]
fn a_plan_only_repo_can_keep_a_switched_group() {
    let root = scratch("bridges");
    fixture(&root);
    let ont = root.join("src/ontology");

    assert!(bin().args(["make", "--plan-only", "--regenerate", "-C"]).arg(&ont).output().unwrap().status.success());
    let plan_text = std::fs::read_to_string(root.join("owlmake.yaml")).unwrap();
    assert!(
        plan_text.contains("when: [bridges]") && plan_text.contains("gating_flags: {BRI: \"true\""),
        "a switch of the repo's own invention must be declared, with the targets that exist \
         under it, or a repo with no build configuration cannot be told to keep it:\n{plan_text}"
    );

    let stash = scratch("bridges_stash");
    std::fs::create_dir_all(&stash).unwrap();
    std::fs::rename(ont.join("Makefile"), stash.join("Makefile")).unwrap();
    std::fs::rename(ont.join("tiny.Makefile"), stash.join("tiny.Makefile")).unwrap();

    let bridge = ont.join("bridge/tiny-bridge.owl");
    let committed = std::fs::read(&bridge).unwrap();

    // Make the bridge genuinely OUT OF DATE before anything is asked to keep it.
    // Left up to date, every assertion below passes on a build that simply had
    // nothing to do, and the pin would never be what was tested.
    let edit = ont.join("tiny-edit.ofn");
    let edit_text = std::fs::read(&edit).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1100));
    std::fs::write(&edit, &edit_text).unwrap();

    let out = bin().args(["make", "tiny.owl", "BRI=false", "-C"]).arg(&ont).output().unwrap();
    assert!(
        out.status.success(),
        "`BRI=false` failed with no build configuration:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        std::fs::read(&bridge).unwrap(),
        committed,
        "`BRI=false` regenerated the bridge it was told to keep"
    );
    assert!(
        ont.join("tiny.owl").is_file() || root.join("tiny.owl").is_file(),
        "keeping the bridges dropped the main line: `tiny.owl` depends on the bridge \
         whether or not it is refreshed"
    );

    // …and `--keep bridges` is the same request under the plan's own spelling.
    std::fs::write(&bridge, &committed).unwrap();
    let by_name =
        bin().args(["make", "tiny.owl", "--keep", "bridges", "-C"]).arg(&ont).output().unwrap();
    assert!(
        by_name.status.success(),
        "`--keep bridges` failed:\n{}",
        String::from_utf8_lossy(&by_name.stderr)
    );
    assert_eq!(
        std::fs::read(&bridge).unwrap(),
        committed,
        "`--keep bridges` regenerated the bridge"
    );

    // The other direction: the configuration sets `BRI = true`, so the group's
    // recorded default is to refresh, and a run that says nothing regenerates.
    // Without this the test would pass on a build that never refreshes anything.
    //
    // The bridge is still the stale committed one; `tiny.owl` is not, having been
    // built twice above, so the edit file is touched again to give this run the
    // same work the two pinned runs declined to do.
    std::thread::sleep(std::time::Duration::from_millis(1100));
    std::fs::write(&edit, &edit_text).unwrap();
    let refreshed = bin().args(["make", "tiny.owl", "-C"]).arg(&ont).output().unwrap();
    assert!(
        refreshed.status.success(),
        "a default build failed:\n{}",
        String::from_utf8_lossy(&refreshed.stderr)
    );
    assert_ne!(
        std::fs::read(&bridge).unwrap(),
        committed,
        "the plan records `bridges: rebuild`, so a run that says nothing must refresh them"
    );

    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&stash);
}

/// **Both branches of a flag-guarded conditional are executable plan content.**
///
/// A conditional is resolved once, so the plan holds the rules of the branch
/// taken. Where the branch NOT taken defines its own recipe for the same target,
/// recording only the taken one leaves a run input deciding which recipe exists —
/// the original fault, in a smaller place. `stamp-bridges` is built by a
/// conversion under `BRI=true` and by `touch` under `BRI=false`, and the plan has
/// to carry both.
#[test]
fn a_plan_only_repo_runs_the_other_branch_of_a_conditional() {
    let root = scratch("branches");
    fixture(&root);
    let ont = root.join("src/ontology");

    assert!(bin().args(["make", "--plan-only", "--regenerate", "-C"]).arg(&ont).output().unwrap().status.success());
    let plan_text = std::fs::read_to_string(root.join("owlmake.yaml")).unwrap();
    assert!(
        plan_text.contains("branches:") && plan_text.contains("group: bridges"),
        "the recipe the other branch defines must be recorded, or flipping the switch \
         leaves the target with no rule at all:\n{plan_text}"
    );

    let stash = scratch("branches_stash");
    std::fs::create_dir_all(&stash).unwrap();
    std::fs::rename(ont.join("Makefile"), stash.join("Makefile")).unwrap();
    std::fs::rename(ont.join("tiny.Makefile"), stash.join("tiny.Makefile")).unwrap();

    // Delete what the FALSE branch would create, so only that branch's recipe
    // running can put it back.
    let stamp = ont.join("stamp-bridges");
    let _ = std::fs::remove_file(&stamp);
    assert!(!stamp.exists());

    let off = bin().args(["make", "tiny.owl", "BRI=false", "-C"]).arg(&ont).output().unwrap();
    assert!(
        off.status.success(),
        "`BRI=false` failed with no build configuration:\n{}",
        String::from_utf8_lossy(&off.stderr)
    );
    assert!(
        stamp.exists(),
        "the `BRI=false` branch defines `touch $@` for this target; owlmake pinned it \
         instead of running it, so a build that ODK completes cannot start"
    );
    assert!(
        std::fs::read(&stamp).unwrap().is_empty(),
        "`touch` is the FALSE branch's recipe; a non-empty file means the true branch ran"
    );

    // …and the branch that WAS taken still works, from the same plan. `tiny.owl`
    // goes too: a prerequisite is built when something that needs it is missing,
    // and leaving the product in place would leave this run with nothing to do.
    std::fs::remove_file(&stamp).unwrap();
    let _ = std::fs::remove_file(ont.join("tiny.owl"));
    let _ = std::fs::remove_file(root.join("tiny.owl"));
    let on = bin().args(["make", "tiny.owl", "BRI=true", "-C"]).arg(&ont).output().unwrap();
    assert!(
        on.status.success(),
        "`BRI=true` failed:\n{}",
        String::from_utf8_lossy(&on.stderr)
    );
    let rebuilt = std::fs::read_to_string(&stamp).expect("the BRI=true recipe produced nothing");
    assert_eq!(
        rebuilt.trim(),
        "regenerated",
        "under `BRI=true` this target has its own recipe, not the other branch's `touch`"
    );

    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&stash);
}

/// A target is written with a branch only where the switch changes how it is
/// made. `all_tables` is made from every table of a folder and stands outside
/// the conditional, so it is one target under either value, though the folder
/// is listed inside the conditional too; `checks` is given a prerequisite
/// there, so it has one the other value leaves out.
#[test]
fn a_target_a_switch_does_not_change_has_no_branch() {
    let root = scratch("unchanged_by_a_switch");
    write(&root.join("tables/a.tsv"), "a\n");
    write(
        &root.join("Makefile"),
        "PAT = true\n\
         \n\
         checks: all_tables\n\
         \n\
         ifeq ($(PAT),true)\n\
         checks: products.txt\n\
         \n\
         products.txt: $(wildcard tables/*.tsv)\n\
         \tcat $^ > $@\n\
         endif\n\
         \n\
         all_tables: $(wildcard tables/*.tsv)\n\
         \tcat $^ > all_tables.txt\n",
    );
    let out = bin().args(["make", "--plan-only", "--regenerate", "-C"]).arg(&root).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let text = std::fs::read_to_string(root.join("owlmake.yaml")).unwrap();
    let plan: serde_yaml::Value = serde_yaml::from_str(&text).unwrap();
    let branched: Vec<&str> = plan["targets"]
        .as_sequence()
        .unwrap()
        .iter()
        .filter(|t| t.get("branches").is_some())
        .map(|t| t["target"].as_str().unwrap())
        .collect();
    assert_eq!(branched, ["checks"], "{text}");

    let _ = std::fs::remove_dir_all(&root);
}

/// A switch nothing of the build depends on is given either value.
///
/// `DEBUG` selects between two values of a variable that no rule reads, so the
/// build is the same under both. The plan was written after reading the
/// configuration under each, and a run that gives either is built.
#[test]
fn a_switch_nothing_depends_on_is_given_either_value() {
    let root = scratch("switches");
    fixture(&root);
    let ont = root.join("src/ontology");

    assert!(bin().args(["make", "--plan-only", "--regenerate", "-C"]).arg(&ont).output().unwrap().status.success());
    let stash = scratch("switches_stash");
    std::fs::create_dir_all(&stash).unwrap();
    std::fs::rename(ont.join("Makefile"), stash.join("Makefile")).unwrap();
    std::fs::rename(ont.join("tiny.Makefile"), stash.join("tiny.Makefile")).unwrap();

    for given in ["DEBUG=true", "DEBUG=false"] {
        let built = bin().args(["make", "tiny.owl", given, "-C"]).arg(&ont).output().unwrap();
        assert!(built.status.success(), "`{given}`:\n{}", String::from_utf8_lossy(&built.stderr));
        std::fs::remove_file(ont.join("tiny.owl")).unwrap();
    }

    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&stash);
}

/// A declared input that is GONE is an error, and it is an error on the plan-only
/// side too.
///
/// This is the failure the plan is meant to make impossible, in the one
/// configuration where nothing else can catch it. `tiny.owl` is built from
/// `tiny-edit.ofn`; delete the source and leave the old product standing, and
/// every mtime comparison has nothing to compare against — an absent file is not
/// newer than anything — so the build reads a rule that cannot run as a rule that
/// need not run, reports success, and ships a stale artefact.
///
/// The missing-input check that catches this is derived from the repo at ingest.
/// Deriving it only there is what leaves this gap: with the Makefile deleted the
/// plan is all there is, so the check has to be re-derived when the plan is
/// LOADED — over the same target set, including the paths owlmake builds from its
/// own engines rather than from a recorded rule (`native_targets`), or a mirror
/// would read as an input nothing can produce.
#[test]
fn a_deleted_source_fails_the_build_that_has_only_the_plan() {
    let root = scratch("missing-input");
    fixture(&root);
    let ont = root.join("src/ontology");

    let plan_out = bin().args(["make", "--plan-only", "--regenerate", "-C"]).arg(&ont).output().unwrap();
    assert!(
        plan_out.status.success(),
        "planning failed:\n{}",
        String::from_utf8_lossy(&plan_out.stderr)
    );

    // Build once with everything present, so the product exists and is NEWER
    // than anything left in the tree.
    let first = bin().args(["make", "tiny.owl", "-C"]).arg(&ont).output().unwrap();
    assert!(
        first.status.success(),
        "the initial build failed:\n{}",
        String::from_utf8_lossy(&first.stderr)
    );

    // Now the repo is plan-only, and the edit file the plan names is gone.
    let stash = scratch("missing-input-stash");
    std::fs::create_dir_all(&stash).unwrap();
    std::fs::rename(ont.join("Makefile"), stash.join("Makefile")).unwrap();
    std::fs::rename(ont.join("tiny.Makefile"), stash.join("tiny.Makefile")).unwrap();
    std::fs::remove_file(ont.join("tiny-edit.ofn")).unwrap();

    let out = bin().args(["make", "tiny.owl", "-C"]).arg(&ont).output().unwrap();
    let err = String::from_utf8_lossy(&out.stderr).to_string();
    assert!(
        !out.status.success(),
        "a build whose declared source is missing reported success:\n{err}"
    );
    assert!(
        err.contains("tiny-edit.ofn"),
        "the error must NAME the missing input:\n{err}"
    );

    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&stash);
}

/// The plan file records an import module twice: once as the import
/// product's own pipeline (`imports: - id: x … steps:`), which is what
/// `--plan-only` shows and what a curator edits, and once as the replayed
/// Makefile rule for the same file (`targets: - target: …/x_import.owl`). The two
/// agree on the day the plan is generated and diverge the moment someone edits
/// the product's steps — EFO flipped the OBA filter's `trim: false` and the
/// rebuilt module came out byte-identical, because both `om make
/// imports/oba_import.owl` and the `imports` refresh group replayed the recorded
/// rule and never ran the product's pipeline. The product's recorded steps are
/// the plan; they must be what runs.
#[test]
fn an_edited_import_pipeline_is_what_a_rebuild_runs() {
    let root = scratch("importfix");
    let ont = root.join("src/ontology");
    let mirror = ont.join("mirror/x.owl");

    // The source: X_1 is seeded; F_1 is the filler of a relation on X_1 and is NOT
    // seeded, so `filter --trim true` drops the relation and `--trim false` keeps it.
    write(
        &mirror,
        "Prefix(:=<http://example.org/x/>)\n\
         Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\n\
         Ontology(<http://example.org/x.owl>\n\
         Declaration(Class(<http://example.org/x/X_1>))\n\
         Declaration(Class(<http://example.org/x/X_2>))\n\
         Declaration(Class(<http://example.org/f/F_1>))\n\
         Declaration(ObjectProperty(<http://purl.obolibrary.org/obo/BFO_0000050>))\n\
         SubClassOf(<http://example.org/x/X_1> <http://example.org/x/X_2>)\n\
         SubClassOf(<http://example.org/x/X_1> ObjectSomeValuesFrom(<http://purl.obolibrary.org/obo/BFO_0000050> <http://example.org/f/F_1>))\n\
         AnnotationAssertion(rdfs:label <http://example.org/x/X_1> \"x one\")\n\
         AnnotationAssertion(rdfs:label <http://example.org/x/X_2> \"x two\")\n\
         AnnotationAssertion(rdfs:label <http://example.org/f/F_1> \"filler\")\n\
         )\n",
    );
    write(&ont.join("iri_dependencies/x_terms.txt"), "http://example.org/x/X_1\n");
    write(
        &ont.join("x-edit.ofn"),
        "Prefix(:=<http://example.org/x/>)\n\
         Ontology(<http://example.org/x-edit.owl>\n\
         Declaration(Class(<http://example.org/x/X_9>))\n\
         )\n",
    );
    write(
        &ont.join("catalog-v001.xml"),
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n\
         <catalog prefer=\"public\" xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n\
         </catalog>\n",
    );
    // EFO's import rules, verbatim in shape: a BOT module, then a filter that
    // trims to the seed signature.
    write(
        &ont.join("Makefile"),
        "ONT = x\n\
         SRC = x-edit.ofn\n\
         ROBOT = robot\n\
         BASE = http://example.org/x\n\
         IMPORTS_OWL = imports/x_import.owl\n\
         \n\
         all: x.owl\n\
         .PHONY: all all_imports refresh-imports\n\
         \n\
         x.owl: $(SRC) imports/x_import.owl\n\
         \t$(ROBOT) merge -i $< -i imports/x_import.owl annotate --ontology-iri http://example.org/x.owl -o $@\n\
         \n\
         all_imports: $(IMPORTS_OWL)\n\
         \n\
         refresh-imports:\n\
         \t$(MAKE) IMP=true PAT=false IMP_LARGE=true all_imports -B\n\
         \n\
         imports/%_terms.txt: iri_dependencies/%_terms.txt\n\
         \tcat $^ | sort | uniq > $@\n\
         \n\
         imports/%_bot.owl: mirror/%.owl imports/%_terms.txt\n\
         \t$(ROBOT) extract -i $< -T imports/$*_terms.txt --method BOT -O $(BASE)/$@ -o $@\n\
         \n\
         imports/%_import.owl: imports/%_bot.owl imports/%_terms.txt $(SRC)\n\
         \t$(ROBOT) filter -i $< --term-file imports/$*_terms.txt --select \"annotations ontology anonymous self\" --trim true --signature true -O $(BASE)/$@ -o $@\n\
         .PRECIOUS: imports/%_import.owl\n",
    );
    write(
        &ont.join("x-odk.yaml"),
        &format!(
            "id: x\n\
             import_group:\n\
             \x20 products:\n\
             \x20   - id: x\n\
             \x20     mirror_from: file://{}\n",
            mirror.display()
        ),
    );

    let plan_out = bin().args(["make", "--plan-only", "--regenerate", "-C"]).arg(&ont).output().unwrap();
    assert!(plan_out.status.success(), "planning failed:\n{}", String::from_utf8_lossy(&plan_out.stderr));
    let plan_file = root.join("owlmake.yaml");
    let plan_text = std::fs::read_to_string(&plan_file).unwrap();
    let product_at = plan_text.find("- id: x\n").expect("the plan records the import product");
    let trim_at = plan_text[product_at..].find("trim: true").map(|i| i + product_at).expect(
        "the product's recorded filter step carries the rule's `--trim true`",
    );
    assert!(
        plan_text.contains("target: imports/x_import.owl"),
        "the plan also replays the Makefile rule for the module — the shadowing this test is about:\n{plan_text}"
    );

    // EFO's situation: the build configuration is gone and the plan file is
    // the only statement of the build. (With the Makefile present, om rightly
    // refuses a plan that disagrees with it.)
    let stash = scratch("importfix_stash");
    std::fs::create_dir_all(&stash).unwrap();
    std::fs::rename(ont.join("Makefile"), stash.join("Makefile")).unwrap();
    std::fs::rename(ont.join("x-odk.yaml"), stash.join("x-odk.yaml")).unwrap();

    let module = ont.join("imports/x_import.owl");
    let build = |what: &str| {
        let out = bin().args(["make", what, "--rebuild", "imports", "-C"]).arg(&ont).output().unwrap();
        assert!(out.status.success(), "`om make {what}` failed:\n{}", String::from_utf8_lossy(&out.stderr));
        std::fs::read_to_string(&module).unwrap()
    };

    // As recorded, the filter trims: the unseeded filler is dropped.
    let trimmed = build("imports/x_import.owl");
    assert!(trimmed.contains("X_1") && !trimmed.contains("F_1"), "trim: true must drop the unseeded filler:\n{trimmed}");

    // Edit the PRODUCT's step, as a curator would, and leave the replayed rule alone.
    let edited = format!("{}trim: false{}", &plan_text[..trim_at], &plan_text[trim_at + "trim: true".len()..]);
    std::fs::write(&plan_file, edited).unwrap();

    // Both spellings of "rebuild this module" must run the edited pipeline.
    let by_name = build("imports/x_import.owl");
    assert!(by_name.contains("F_1"), "`om make imports/x_import.owl` ran the replayed rule, not the product's edited pipeline:\n{by_name}");
    std::fs::remove_file(&module).unwrap();
    let by_group = build("all_imports");
    assert!(by_group.contains("F_1"), "`om make all_imports` ran the replayed rule, not the product's edited pipeline:\n{by_group}");

    // The plan with the replayed rules REMOVED — one source of truth, which is
    // where a repo ends up once it notices the duplication — must build the same
    // module from the product pipelines alone, whichever way it is asked.
    let plan_text = std::fs::read_to_string(&plan_file).unwrap();
    let mut kept = String::new();
    let mut skipping = false;
    for line in plan_text.lines() {
        if line.starts_with("- target: ") {
            let t = &line["- target: ".len()..];
            skipping = t.starts_with("imports/x_") && !t.ends_with("_terms.txt");
        } else if !line.starts_with(' ') && !line.starts_with('-') {
            skipping = false;
        }
        if !skipping {
            kept.push_str(line);
            kept.push('\n');
        }
    }
    assert!(
        !kept.contains("target: imports/x_import.owl") && kept.contains("- id: x\n"),
        "the replayed module rules should be gone and the product kept:\n{kept}"
    );
    std::fs::write(&plan_file, kept).unwrap();
    // `refresh-imports` re-mirrors by definition, and the fixture's mirror is a
    // local file — so the run pins the mirrors, a switch the recipe leaves to it.
    for what in [
        vec!["imports/x_import.owl"],
        vec!["all_imports"],
        vec!["refresh-imports", "MIR=false"],
        // `MIR=false` pins the mirrors only; the module named alongside
        // `--rebuild imports` is still rebuilt.
        vec!["imports/x_import.owl", "--rebuild", "imports", "MIR=false"],
    ] {
        let _ = std::fs::remove_file(&module);
        let out = bin().arg("make").args(&what).arg("-C").arg(&ont).output().unwrap();
        let what = what[0];
        assert!(out.status.success(), "`om make {what}` failed on the de-duplicated plan:\n{}", String::from_utf8_lossy(&out.stderr));
        let built = std::fs::read_to_string(&module).unwrap_or_default();
        assert!(built.contains("F_1"), "`om make {what}` on the de-duplicated plan did not run the product's pipeline:\n{built}");
    }

    // A fresh checkout: the module is absent (EFO gitignores its MONDO module) and
    // the release needs it. With no rule of its own for the file, the product's
    // pipeline must build it on the way — not "no rule to make target".
    let _ = std::fs::remove_file(&module);
    let _ = std::fs::remove_file(ont.join("x.owl"));
    let out = bin().args(["make", "x.owl", "-C"]).arg(&ont).output().unwrap();
    assert!(out.status.success(), "`om make x.owl` failed with the module absent:\n{}", String::from_utf8_lossy(&out.stderr));
    assert!(module.is_file(), "the release did not build the import module it needs");
    let release = std::fs::read_to_string(ont.join("x.owl")).unwrap();
    assert!(release.contains("X_1") && release.contains("F_1"), "the release should merge the module built from the product's edited pipeline:\n{release}");

    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&stash);
}

/// Under base merging, a custom product's cached module is what its own recipe
/// chose to keep, and the merged ⊥-extraction must not shrink it. It did: the
/// merged seed is the recipe's `*_terms.txt`, so a class the recipe's own
/// extraction kept only because an axiom (an equivalence with a seed term, say)
/// tied it to a seed term — an axiom a later recipe step then removed — is
/// dropped by the second BOT pass. EFO's MONDO module lost 1,077 gene-defined
/// disease subtypes that way. A normal product is still extracted over its
/// seed, so an unseeded leaf in a plain mirror stays out.
#[test]
fn a_cached_custom_module_is_kept_whole_by_the_merged_import() {
    let root = scratch("cachedcustom");
    let ont = root.join("src/ontology");
    let mirror = ont.join("mirror/a.owl");

    // A plain mirror: A_1 is seeded, A_2 is its parent, A_3 an UNSEEDED leaf.
    write(
        &mirror,
        "Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\n\
         Ontology(<http://example.org/a.owl>\n\
         Declaration(Class(<http://example.org/a/A_1>))\n\
         Declaration(Class(<http://example.org/a/A_2>))\n\
         Declaration(Class(<http://example.org/a/A_3>))\n\
         SubClassOf(<http://example.org/a/A_1> <http://example.org/a/A_2>)\n\
         SubClassOf(<http://example.org/a/A_3> <http://example.org/a/A_1>)\n\
         AnnotationAssertion(rdfs:label <http://example.org/a/A_1> \"a one\")\n\
         AnnotationAssertion(rdfs:label <http://example.org/a/A_2> \"a two\")\n\
         AnnotationAssertion(rdfs:label <http://example.org/a/A_3> \"a three\")\n\
         )\n",
    );
    write(&ont.join("iri_dependencies/a_terms.txt"), "http://example.org/a/A_1\n");

    // The custom product's cached module, as its recipe left it: C_1 is seeded;
    // C_2 is a leaf under it that the recipe kept and the seed does not name.
    write(
        &ont.join("imports/c_import.owl"),
        "Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\n\
         Ontology(<http://example.org/x/imports/c_import.owl>\n\
         Declaration(Class(<http://example.org/c/C_1>))\n\
         Declaration(Class(<http://example.org/c/C_2>))\n\
         SubClassOf(<http://example.org/c/C_2> <http://example.org/c/C_1>)\n\
         AnnotationAssertion(rdfs:label <http://example.org/c/C_1> \"c one\")\n\
         AnnotationAssertion(rdfs:label <http://example.org/c/C_2> \"c two\")\n\
         )\n",
    );
    write(&ont.join("iri_dependencies/c_terms.txt"), "http://example.org/c/C_1\n");
    write(
        &ont.join("x-edit.ofn"),
        "Ontology(<http://example.org/x-edit.owl>\n\
         Declaration(Class(<http://example.org/x/X_9>))\n\
         )\n",
    );
    write(
        &ont.join("catalog-v001.xml"),
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n\
         <catalog prefer=\"public\" xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n\
         </catalog>\n",
    );
    // A plan file, EFO's shape: a build of the repository's own, base
    // merging into one merged module, one plain product and one custom product
    // with a cached module.
    write(
        &root.join("owlmake.yaml"),
        &format!(
            "use_builtin_rules: false\n\
             id: x\n\
             version: '1'\n\
             ontology_iri: http://example.org/x.owl\n\
             use_base_merging: true\n\
             merged_import: imports/merged_import.owl\n\
             merged_import_iri: http://example.org/x/imports/merged_import.owl\n\
             edit_file: x-edit.ofn\n\
             catalog_file: catalog-v001.xml\n\
             imports:\n\
             - id: a\n\
             \x20 source: file://{mirror}\n\
             \x20 output: imports/a_import.owl\n\
             \x20 steps:\n\
             \x20 - op: extract\n\
             \x20   method: BOT\n\
             \x20   term_files:\n\
             \x20   - iri_dependencies/a_terms.txt\n\
             \x20 product:\n\
             \x20   id: a\n\
             \x20   mirror_from: file://{mirror}\n\
             - id: c\n\
             \x20 source: file://{root}/nowhere/c.owl\n\
             \x20 output: imports/c_import.owl\n\
             \x20 steps:\n\
             \x20 - op: extract\n\
             \x20   method: BOT\n\
             \x20   term_files:\n\
             \x20   - iri_dependencies/c_terms.txt\n\
             \x20 product:\n\
             \x20   id: c\n\
             \x20   mirror_type: custom\n\
             refresh_groups:\n\
             - name: mirrors\n\
             \x20 flag: MIR\n\
             \x20 targets:\n\
             \x20 - mirror/a.owl\n\
             \x20 default: keep\n\
             - name: imports\n\
             \x20 flag: IMP\n\
             \x20 targets:\n\
             \x20 - imports/merged_import.owl\n\
             \x20 default: keep\n",
            mirror = mirror.display(),
            root = root.display(),
        ),
    );

    let out = bin()
        .args(["make", "imports/merged_import.owl", "--rebuild", "imports", "--keep", "mirrors", "-C"])
        .arg(&ont)
        .output()
        .unwrap();
    assert!(out.status.success(), "merged import build failed:\n{}", String::from_utf8_lossy(&out.stderr));
    let merged = std::fs::read_to_string(ont.join("imports/merged_import.owl")).unwrap();
    assert!(merged.contains("A_1") && merged.contains("A_2"), "the plain product's seed and its ancestor are in:\n{merged}");
    assert!(!merged.contains("A_3"), "an unseeded leaf of a plain mirror is still extracted away:\n{merged}");
    assert!(merged.contains("C_1"), "the cached module's seed term is in:\n{merged}");
    assert!(
        merged.contains("C_2"),
        "the cached custom module's unseeded leaf was dropped by the merged extraction:\n{merged}"
    );
}

/// The merged import reads a seed list the plan makes by a rule of its own as
/// that rule writes it, and makes it first, as a module's own pipeline does:
/// EFO's `imports/<id>_terms.txt` is a `cat` of lists under
/// `iri_dependencies/`, and the plan names the list the extraction reads, not
/// the lists it is made from. A list read before it is made is not there, and
/// the merged module would have nothing of it.
#[test]
fn the_merged_import_makes_a_seed_list_before_it_reads_it() {
    let root = scratch("madeseed");
    let ont = root.join("src/ontology");
    let mirror = ont.join("mirror/a.owl");

    // A_1 is seeded through the list the plan makes, A_2 is its parent, and
    // A_3 is a leaf nothing seeds.
    write(
        &mirror,
        "Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\n\
         Ontology(<http://example.org/a.owl>\n\
         Declaration(Class(<http://example.org/a/A_1>))\n\
         Declaration(Class(<http://example.org/a/A_2>))\n\
         Declaration(Class(<http://example.org/a/A_3>))\n\
         SubClassOf(<http://example.org/a/A_1> <http://example.org/a/A_2>)\n\
         AnnotationAssertion(rdfs:label <http://example.org/a/A_1> \"a one\")\n\
         AnnotationAssertion(rdfs:label <http://example.org/a/A_2> \"a two\")\n\
         AnnotationAssertion(rdfs:label <http://example.org/a/A_3> \"a three\")\n\
         )\n",
    );
    write(&ont.join("iri_dependencies/a_terms.txt"), "http://example.org/a/A_1\n");
    write(&ont.join("iri_dependencies/relations.txt"), "http://example.org/a/A_9\n");
    write(
        &ont.join("x-edit.ofn"),
        "Ontology(<http://example.org/x-edit.owl>\n\
         Declaration(Class(<http://example.org/x/X_9>))\n\
         )\n",
    );
    write(
        &ont.join("catalog-v001.xml"),
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n\
         <catalog prefer=\"public\" xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n\
         </catalog>\n",
    );
    write(
        &root.join("owlmake.yaml"),
        &format!(
            "use_builtin_rules: false\n\
             id: x\n\
             version: '1'\n\
             ontology_iri: http://example.org/x.owl\n\
             use_base_merging: true\n\
             merged_import: imports/merged_import.owl\n\
             merged_import_iri: http://example.org/x/imports/merged_import.owl\n\
             edit_file: x-edit.ofn\n\
             catalog_file: catalog-v001.xml\n\
             imports:\n\
             - id: a\n\
             \x20 source: file://{mirror}\n\
             \x20 output: imports/a_import.owl\n\
             \x20 steps:\n\
             \x20 - op: extract\n\
             \x20   method: BOT\n\
             \x20   term_files:\n\
             \x20   - imports/a_terms.txt\n\
             \x20 product:\n\
             \x20   id: a\n\
             \x20   mirror_from: file://{mirror}\n\
             targets:\n\
             - target: imports/a_terms.txt\n\
             \x20 needs: [iri_dependencies/a_terms.txt, iri_dependencies/relations.txt]\n\
             \x20 steps:\n\
             \x20 - op: shell\n\
             \x20   command: cat iri_dependencies/a_terms.txt iri_dependencies/relations.txt | sort | uniq > imports/a_terms.txt\n\
             refresh_groups:\n\
             - name: mirrors\n\
             \x20 flag: MIR\n\
             \x20 targets:\n\
             \x20 - mirror/a.owl\n\
             \x20 default: keep\n\
             - name: imports\n\
             \x20 flag: IMP\n\
             \x20 targets:\n\
             \x20 - imports/merged_import.owl\n\
             \x20 default: keep\n",
            mirror = mirror.display(),
        ),
    );
    std::fs::create_dir_all(ont.join("imports")).unwrap();

    let out = bin()
        .args(["make", "imports/merged_import.owl", "--rebuild", "imports", "--keep", "mirrors", "-C"])
        .arg(&ont)
        .output()
        .unwrap();
    assert!(out.status.success(), "merged import build failed:\n{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(
        std::fs::read_to_string(ont.join("imports/a_terms.txt")).ok().as_deref(),
        Some("http://example.org/a/A_1\nhttp://example.org/a/A_9\n"),
        "the seed list is not as its rule writes it:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let merged = std::fs::read_to_string(ont.join("imports/merged_import.owl")).unwrap();
    assert!(
        merged.contains("A_1") && merged.contains("A_2"),
        "the term the made list seeds, and its parent, are not in the merged import:\n{merged}"
    );
    assert!(!merged.contains("A_3"), "a leaf nothing seeds is in the merged import:\n{merged}");
    let _ = std::fs::remove_dir_all(&root);
}

/// `no-mirror-refresh-imports` makes every import module again from the mirrors
/// on disk: its recipe is a build of `all_imports` with `MIR=false`, where no rule
/// for a mirror exists. So nothing is fetched, the mirrors stay as they are, and a
/// module that is already current is made again. The same with a module for each
/// product and with one merged module, whose mirror is the merged one.
#[test]
fn the_imports_are_refreshed_without_their_mirrors() {
    for merging in [false, true] {
        let root = scratch(if merging { "nomirror_merged" } else { "nomirror_each" });
        let ont = root.join("src/ontology");
        // Nothing listens on the port: a run that fetches a mirror fails.
        write(
            &root.join("owlmake.yaml"),
            &format!(
                "emulate_odk_version: 1.6.1\n\
                 id: tiny\n\
                 uribase: http://example.org\n\
                 edit_format: ofn\n\
                 release_artefacts:\n- full\n\
                 export_formats:\n- owl\n\
                 import_group:\n  use_base_merging: {merging}\n  products:\n  - id: x\n\
                 \x20   mirror_from: http://127.0.0.1:9/x.owl\n"
            ),
        );
        write(
            &ont.join("tiny-edit.ofn"),
            "Ontology(<http://example.org/tiny.owl>\n\
             Declaration(Class(<http://example.org/tiny/TINY_0000001>))\n\
             )\n",
        );
        write(
            &root.join("src/sparql/terms.sparql"),
            "SELECT DISTINCT ?term WHERE { { ?s ?p ?term . } UNION { ?term ?p2 ?o . } FILTER(isIRI(?term)) }\n",
        );
        let mirror = "Ontology(<http://example.org/x.owl>\n\
             Declaration(Class(<http://example.org/x/X_1>))\n\
             Declaration(Class(<http://example.org/x/X_2>))\n\
             Declaration(Class(<http://example.org/x/X_3>))\n\
             SubClassOf(<http://example.org/x/X_1> <http://example.org/x/X_2>)\n\
             )\n";
        let mirrors: &[&str] = if merging { &["mirror/x.owl", "mirror/merged.owl"] } else { &["mirror/x.owl"] };
        for name in mirrors {
            write(&ont.join(name), mirror);
        }
        write(&ont.join("imports/x_terms.txt"), "http://example.org/x/X_1\n");
        let module = ont.join(if merging { "imports/merged_import.owl" } else { "imports/x_import.owl" });
        // Newer than all it is made from, and not what is made from it.
        std::thread::sleep(std::time::Duration::from_millis(1100));
        write(&module, "Ontology(<http://example.org/stale.owl>)\n");

        let out = bin().args(["make", "no-mirror-refresh-imports", "-C"]).arg(&root).output().unwrap();
        let said = String::from_utf8_lossy(&out.stderr).to_string();
        assert!(out.status.success(), "base merging {merging}: the imports were not refreshed:\n{said}");
        let made = std::fs::read_to_string(&module).unwrap();
        assert!(
            made.contains("X_1") && made.contains("X_2") && !made.contains("X_3"),
            "base merging {merging}: the module was not made again from its mirror:\n{made}\n{said}"
        );
        for name in mirrors {
            assert_eq!(std::fs::read_to_string(ont.join(name)).unwrap(), mirror, "`{name}` was written:\n{said}");
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// `refresh-imports` fetches the mirrors and makes the modules whatever the run
/// says of `MIR` and `IMP`: its recipe is a make that is given `IMP=true MIR=true`,
/// and the command line of a make outranks what the one that started it was
/// given. So does the first goal it names, `clean`, and so does everything the
/// modules are made from: a component the edit file imports is fetched for the seed.
#[test]
fn a_refresh_target_is_under_the_switches_its_recipe_gives() {
    let root = scratch("refresh_switches");
    let ont = root.join("src/ontology");
    let (port, asked) = serve_mirrors();
    write(
        &root.join("owlmake.yaml"),
        &format!(
            "emulate_odk_version: 1.6.1\n\
             id: tiny\n\
             uribase: http://example.org\n\
             edit_format: ofn\n\
             release_artefacts:\n- full\n\
             export_formats:\n- owl\n\
             import_group:\n  products:\n  - id: up\n\
             \x20   mirror_from: http://127.0.0.1:{port}/up.owl\n\
             components:\n  products:\n  - filename: part.owl\n\
             \x20   source: http://127.0.0.1:{port}/part.owl\n"
        ),
    );
    write(
        &ont.join("tiny-edit.ofn"),
        "Ontology(<http://example.org/tiny.owl>\n\
         Declaration(Class(<http://example.org/tiny/TINY_0000001>))\n\
         )\n",
    );
    write(
        &root.join("src/sparql/terms.sparql"),
        "SELECT DISTINCT ?term WHERE { { ?s ?p ?term . } UNION { ?term ?p2 ?o . } FILTER(isIRI(?term)) }\n",
    );
    write(&ont.join("imports/up_terms.txt"), "http://example.org/up/UP_0000001\n");
    let (mirror, module, left) =
        (ont.join("mirror/up.owl"), ont.join("imports/up_import.owl"), ont.join("tmp/left.txt"));
    let part = ont.join("components/part.owl");
    for (target, given) in [
        ("refresh-imports", &[][..]),
        ("refresh-imports", &["MIR=false"]),
        ("refresh-imports", &["IMP=false"]),
        ("refresh-imports", &["IMP=false", "MIR=false", "PAT=false"]),
        ("refresh-imports-excluding-large", &["MIR=false"]),
    ] {
        write(&mirror, "Ontology(<http://example.org/on_disk.owl>)\n");
        write(&module, "Ontology(<http://example.org/stale.owl>)\n");
        write(&part, "Ontology(<http://example.org/stale.owl>)\n");
        write(&left, "an earlier build's\n");
        asked.lock().unwrap().clear();
        let out = bin().args(["make", target]).args(given).arg("-C").arg(&root).output().unwrap();
        let said = String::from_utf8_lossy(&out.stderr).to_string();
        assert!(out.status.success(), "`om make {target}` {given:?} failed:\n{said}");
        assert_eq!(*asked.lock().unwrap(), ["/up.owl", "/part.owl"], "what `om make {target}` {given:?} fetched:\n{said}");
        for (made, from) in [(&mirror, "/up.owl"), (&module, "/up.owl"), (&part, "/part.owl")] {
            let text = std::fs::read_to_string(made).unwrap_or_default();
            assert!(
                text.contains(&format!("fetched from {from}")),
                "`om make {target}` {given:?} left {} as it was:\n{text}\n{said}",
                made.display()
            );
        }
        assert!(!left.exists(), "`om make {target}` {given:?} did not clean first:\n{said}");
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// While `IMP_LARGE` is off no rule fetches the mirror of an import marked `is_large`: a
/// module is cut from the mirror there is, and where there is none the run fails, as
/// GNU Make 4.3 and ROBOT fail on the generated Makefile. The other mirrors are fetched
/// all the same, and `mirror-<id>` is a name with nothing to be done for it.
#[test]
fn the_mirror_of_a_large_import_stands_while_its_switch_is_off() {
    let (port, asked) = serve_mirrors();
    for merging in [false, true] {
        let root = scratch(&format!("large_import_{merging}"));
        let ont = root.join("src/ontology");
        write(
            &root.join("owlmake.yaml"),
            &format!(
                "emulate_odk_version: 1.6.1\n\
                 id: tiny\n\
                 uribase: http://example.org\n\
                 edit_format: ofn\n\
                 import_group:\n  use_base_merging: {merging}\n  products:\n\
                 \x20 - id: up\n    mirror_from: http://127.0.0.1:{port}/up.owl\n\
                 \x20 - id: big\n    is_large: true\n    mirror_from: http://127.0.0.1:{port}/big.owl\n"
            ),
        );
        write(&ont.join("tiny-edit.ofn"), "Ontology(<http://example.org/tiny.owl>)\n");
        write(
            &root.join("src/sparql/terms.sparql"),
            "SELECT DISTINCT ?term WHERE { { ?s ?p ?term . } UNION { ?term ?p2 ?o . } FILTER(isIRI(?term)) }\n",
        );
        write(&ont.join("imports/up_terms.txt"), "http://example.org/up/UP_0000001\n");
        write(&ont.join("imports/big_terms.txt"), "http://example.org/big/BIG_0000001\n");
        let run = |args: &[&str]| {
            asked.lock().unwrap().clear();
            let out = bin().arg("make").args(args).arg("-C").arg(&root).output().unwrap();
            let fetched = asked.lock().unwrap().clone();
            (out.status.success(), fetched, String::from_utf8_lossy(&out.stderr).to_string())
        };
        let mirror = ont.join("mirror/big.owl");
        let module = ont.join(if merging { "imports/merged_import.owl" } else { "imports/big_import.owl" });

        // Also of a module that is there, which make has a rule for all the same.
        write(&module, "Ontology(<http://example.org/stale.owl>)\n");
        age(&module, 60);
        let (ok, fetched, said) = run(&["all_imports", "IMP_LARGE=false"]);
        assert!(!ok && said.contains("big is not there, and nothing fetches it (IMP_LARGE=false)"), "a mirror nothing fetches was made up for:\n{said}");
        assert_eq!(fetched, ["/up.owl"], "merging {merging}:\n{said}");

        let kept = "Ontology(<http://example.org/big.owl>\n\
                    Declaration(Class(<http://example.org/big/BIG_0000001>))\n\
                    AnnotationAssertion(<http://www.w3.org/2000/01/rdf-schema#label> <http://example.org/big/BIG_0000001> \"on disk\")\n)\n";
        write(&mirror, kept);
        let (ok, fetched, said) = run(&["mirror-big", "IMP_LARGE=false"]);
        assert!(ok && fetched.is_empty(), "`mirror-big` has no rule under IMP_LARGE=false, and fetched {fetched:?}:\n{said}");
        let (ok, fetched, said) = run(&["all_imports", "IMP_LARGE=false"]);
        assert!(ok, "merging {merging}:\n{said}");
        assert_eq!(fetched, ["/up.owl"], "merging {merging}:\n{said}");
        assert_eq!(std::fs::read_to_string(&mirror).unwrap(), kept, "the mirror was written:\n{said}");
        let made = std::fs::read_to_string(&module).unwrap();
        assert!(made.contains("on disk"), "the module is not cut from the mirror there is:\n{made}");

        // With the switch on, as the build has it, both are fetched.
        let (ok, fetched, said) = run(&["all_imports"]);
        assert!(ok, "merging {merging}:\n{said}");
        assert_eq!(fetched, ["/up.owl", "/big.owl"], "merging {merging}:\n{said}");
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// An import module holds what its recipe asks for, and nothing the edit file
/// adds: the terms of an `extract` or a `filter` are the ones its options name,
/// whether by `--term`, by a term file or by a `--select` alone, and an `extract`
/// that names none is refused. The expected classes are those of the modules
/// ROBOT 1.9.10 writes under GNU Make 4.3.
#[test]
fn an_import_is_seeded_by_its_recipe_alone() {
    let term = "http://purl.obolibrary.org/obo/F_2";
    let cases: [(&str, String, Result<&[&str], &str>); 6] = [
        ("bot", format!("extract -i $< --method BOT --term {term} -o $@"), Ok(&["F_0", "F_1", "F_2"])),
        ("subset", format!("extract -i $< --method subset --term {term} -o $@"), Ok(&["F_2"])),
        ("mireot", format!("extract -i $< --method MIREOT --lower-term {term} -o $@"), Ok(&["F_0", "F_1", "F_2"])),
        (
            "filter",
            format!("filter -i $< --term {term} --select \"self ancestors annotations\" -o $@"),
            Ok(&["F_0", "F_1", "F_2"]),
        ),
        ("select", "filter -i $< --select classes -o $@".to_string(), Ok(&["F_0", "F_1", "F_2", "F_3"])),
        ("no_terms", "extract -i $< --method BOT -o $@".to_string(), Err("MISSING TERMS ERROR")),
    ];
    for (name, command, expected) in cases {
        let root = scratch(&format!("import_seed_{name}"));
        write(
            &root.join("Makefile"),
            &format!(
                "ONT = x\nSRC = x-edit.ofn\nIMPORTS = f\nROBOT = robot\n\n\
                 all_imports: imports/f_import.owl\n\n\
                 imports/f_import.owl: mirror/f.owl\n\
                 \t$(ROBOT) {command}\n\n\
                 x.owl: $(SRC)\n\
                 \t$(ROBOT) convert -i $< -o $@\n"
            ),
        );
        // The edit file uses `F_3`, which no recipe names.
        write(
            &root.join("x-edit.ofn"),
            "Prefix(:=<http://purl.obolibrary.org/obo/>)\n\
             Ontology(<http://purl.obolibrary.org/obo/x.owl>\n\
             Declaration(Class(:X_1))\n\
             SubClassOf(:X_1 :F_3)\n\
             )\n",
        );
        write(
            &root.join("mirror/f.owl"),
            "Prefix(:=<http://purl.obolibrary.org/obo/>)\n\
             Ontology(<http://purl.obolibrary.org/obo/f.owl>\n\
             Declaration(Class(:F_0))\n\
             Declaration(Class(:F_1))\n\
             Declaration(Class(:F_2))\n\
             Declaration(Class(:F_3))\n\
             SubClassOf(:F_1 :F_0)\n\
             SubClassOf(:F_2 :F_1)\n\
             SubClassOf(:F_3 :F_1)\n\
             )\n",
        );
        let out = bin().args(["make", "imports/f_import.owl", "-C"]).arg(&root).output().unwrap();
        let said = String::from_utf8_lossy(&out.stderr).to_string();
        let module = std::fs::read_to_string(root.join("imports/f_import.owl"));
        match expected {
            Ok(classes) => {
                assert!(out.status.success(), "`{command}` failed:\n{said}");
                let module = module.unwrap();
                let held: Vec<&str> =
                    ["F_0", "F_1", "F_2", "F_3"].into_iter().filter(|c| module.contains(c)).collect();
                assert_eq!(held, classes, "`{command}` made another module:\n{module}");
            }
            Err(text) => {
                assert!(!out.status.success() && said.contains(text), "`{command}` was not refused:\n{said}");
                assert!(module.is_err(), "`{command}` wrote a module:\n{said}");
            }
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// Under base merging no product's module has a rule of its own, and each
/// product is extracted over its term list, `imports/<id>_terms.txt`. The plan
/// names the list whether or not the tree holds it, so the plan resolved
/// before the list is written is the plan resolved after it. The build reads
/// the list when it runs: with it, the merged import holds what it seeds;
/// without it, the build stops, naming the list and the merged import that
/// needs it, and writes no merged import. So does GNU Make with the Makefile
/// ODK 1.6.1 generates for this configuration, whose merged import lists every
/// product's term list among its prerequisites.
#[test]
fn a_merged_import_reads_its_term_lists_when_it_is_built() {
    let root = scratch("mergedterms");
    let ont = root.join("src/ontology");
    write(
        &root.join("owlmake.yaml"),
        "emulate_odk_version: 1.6.1\n\
         id: tiny\n\
         uribase: http://example.org\n\
         edit_format: ofn\n\
         release_artefacts:\n- full\n\
         export_formats:\n- owl\n\
         import_group:\n  use_base_merging: true\n  products:\n  - id: x\n\
         report:\n  custom_sparql_checks: []\n  custom_sparql_exports: []\n",
    );
    write(
        &ont.join("tiny-edit.ofn"),
        "Ontology(<http://example.org/tiny.owl>\n\
         Declaration(Class(<http://example.org/tiny/TINY_0000001>))\n\
         )\n",
    );
    // X_1 is what the list seeds, X_2 its parent and X_3 a leaf nothing seeds.
    // The mirrors are on disk and every run pins them, so nothing is fetched.
    let mirror = "Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\n\
         Ontology(<http://example.org/x.owl>\n\
         Declaration(Class(<http://example.org/x/X_1>))\n\
         Declaration(Class(<http://example.org/x/X_2>))\n\
         Declaration(Class(<http://example.org/x/X_3>))\n\
         SubClassOf(<http://example.org/x/X_1> <http://example.org/x/X_2>)\n\
         AnnotationAssertion(rdfs:label <http://example.org/x/X_1> \"x one\")\n\
         AnnotationAssertion(rdfs:label <http://example.org/x/X_2> \"x two\")\n\
         AnnotationAssertion(rdfs:label <http://example.org/x/X_3> \"x three\")\n\
         )\n";
    write(&ont.join("mirror/x.owl"), mirror);
    write(&ont.join("mirror/merged.owl"), mirror);
    write(
        &root.join("src/sparql/terms.sparql"),
        "SELECT DISTINCT ?term WHERE { { ?s ?p ?term . } UNION { ?term ?p2 ?o . } FILTER(isIRI(?term)) }\n",
    );
    let om = |args: &[&str]| bin().arg("make").args(args).args(["MIR=false", "-C"]).arg(&root).output().unwrap();
    let err = |out: &std::process::Output| String::from_utf8_lossy(&out.stderr).to_string();
    let plan = || {
        let out = om(&["--plan-only", "TODAY=2020-01-01"]);
        assert!(out.status.success(), "the build did not plan:\n{}", err(&out));
        String::from_utf8_lossy(&out.stdout).to_string()
    };
    let terms = ont.join("imports/x_terms.txt");
    let merged = ont.join("imports/merged_import.owl");

    let without = plan();
    write(&terms, "http://example.org/x/X_1\n");
    let with = plan();
    assert_eq!(without, with, "the plan changed with the term list");
    assert!(with.contains("seed: imports/x_terms.txt"), "the product is not seeded from its term list:\n{with}");

    let out = om(&["imports/merged_import.owl", "--rebuild", "imports"]);
    assert!(out.status.success(), "the merged import did not build with its term list:\n{}", err(&out));
    let module = std::fs::read_to_string(&merged).unwrap();
    assert!(
        module.contains("X_1") && module.contains("X_2") && !module.contains("X_3"),
        "the merged import is not the module the term list seeds:\n{module}"
    );

    std::fs::remove_file(&merged).unwrap();
    std::fs::remove_file(&terms).unwrap();
    let out = om(&["imports/merged_import.owl", "--rebuild", "imports"]);
    assert!(
        !out.status.success()
            && err(&out).contains("no rule to make target `imports/x_terms.txt`, needed by `imports/merged_import.owl`"),
        "the merged import built without its term list:\n{}",
        err(&out)
    );
    assert!(!merged.exists(), "a merged import was written without its term list");
    let _ = std::fs::remove_dir_all(&root);
}

/// A merged import is made from every term list the plan names, and reads
/// them as it is built, whatever route reaches it. One that is not there, and
/// that nothing in the plan makes, stops the build, naming the list and the
/// merged import: it is not read as a list with nothing in it.
#[test]
fn a_merged_import_stops_at_a_term_list_that_is_not_there() {
    let root = scratch("mergedmissing");
    let ont = root.join("src/ontology");
    let mirror = ont.join("mirror/a.owl");
    write(
        &mirror,
        "Ontology(<http://example.org/a.owl>\n\
         Declaration(Class(<http://example.org/a/A_1>))\n\
         )\n",
    );
    write(
        &ont.join("x-edit.ofn"),
        "Ontology(<http://example.org/x-edit.owl>\n\
         Declaration(Class(<http://example.org/x/X_9>))\n\
         )\n",
    );
    write(
        &root.join("owlmake.yaml"),
        &format!(
            "use_builtin_rules: false\n\
             id: x\n\
             version: '1'\n\
             ontology_iri: http://example.org/x.owl\n\
             use_base_merging: true\n\
             merged_import: imports/merged_import.owl\n\
             edit_file: x-edit.ofn\n\
             imports:\n\
             - id: a\n\
             \x20 source: file://{mirror}\n\
             \x20 output: imports/a_import.owl\n\
             \x20 steps:\n\
             \x20 - op: extract\n\
             \x20   method: BOT\n\
             \x20   term_files:\n\
             \x20   - imports/a_terms.txt\n\
             \x20 product:\n\
             \x20   id: a\n\
             \x20   mirror_from: file://{mirror}\n",
            mirror = mirror.display(),
        ),
    );
    let out = bin()
        .args(["make", "imports/merged_import.owl", "--rebuild", "imports", "--keep", "mirrors", "-C"])
        .arg(&ont)
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success()
            && err.contains("no rule to make target `imports/a_terms.txt`, needed by `imports/merged_import.owl`"),
        "the merged import built without a term list its plan names:\n{err}"
    );
    assert!(!ont.join("imports/merged_import.owl").exists(), "a merged import was written without its term list");
    let _ = std::fs::remove_dir_all(&root);
}

/// With `merged_import_shards`, the merged import is one functional-syntax
/// document per source ontology plus an index that `owl:imports` them, and a
/// single `rewriteURI` catalog line resolves the lot. Ontology-level components
/// stay with the index; entities shard by the prefix of their local name.
#[test]
fn a_sharded_merged_import_is_one_document_per_source_behind_an_index() {
    let root = scratch("shards");
    let ont = root.join("src/ontology");
    let mirror = ont.join("mirror/a.owl");
    write(
        &mirror,
        "Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\n\
         Ontology(<http://example.org/a.owl>\n\
         Declaration(Class(<http://purl.obolibrary.org/obo/A_1>))\n\
         Declaration(Class(<http://purl.obolibrary.org/obo/A_2>))\n\
         Declaration(Class(<http://purl.obolibrary.org/obo/B_1>))\n\
         Declaration(Class(<http://dbpedia.org/resource/Western_Sahara>))\n\
         Declaration(ObjectProperty(<http://purl.obolibrary.org/obo/BFO_0000050>))\n\
         SubClassOf(<http://purl.obolibrary.org/obo/A_1> <http://purl.obolibrary.org/obo/A_2>)\n\
         SubClassOf(<http://purl.obolibrary.org/obo/A_1> ObjectSomeValuesFrom(<http://purl.obolibrary.org/obo/BFO_0000050> <http://purl.obolibrary.org/obo/B_1>))\n\
         AnnotationAssertion(rdfs:label <http://purl.obolibrary.org/obo/A_1> \"a one\")\n\
         AnnotationAssertion(rdfs:label <http://purl.obolibrary.org/obo/A_2> \"a two\")\n\
         AnnotationAssertion(rdfs:label <http://purl.obolibrary.org/obo/B_1> \"b one\")\n\
         AnnotationAssertion(rdfs:label <http://dbpedia.org/resource/Western_Sahara> \"Western Sahara\")\n\
         )\n",
    );
    write(&ont.join("iri_dependencies/a_terms.txt"), "http://purl.obolibrary.org/obo/A_1\nhttp://dbpedia.org/resource/Western_Sahara\n");
    write(
        &ont.join("x-edit.ofn"),
        "Ontology(<http://example.org/x-edit.owl>\n\
         Import(<http://example.org/x/imports/merged_import.owl>)\n\
         Declaration(Class(<http://example.org/x/X_9>))\n\
         )\n",
    );
    write(
        &ont.join("catalog-v001.xml"),
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n\
         <catalog prefer=\"public\" xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n\
         <uri name=\"http://example.org/x/imports/merged_import.owl\" uri=\"imports/merged_import.owl\"/>\n\
         </catalog>\n",
    );
    write(
        &root.join("owlmake.yaml"),
        &format!(
            "use_builtin_rules: false\n\
             id: x\n\
             version: '1'\n\
             ontology_iri: http://example.org/x.owl\n\
             use_base_merging: true\n\
             merged_import: imports/merged_import.owl\n\
             merged_import_iri: http://example.org/x/imports/merged_import.owl\n\
             merged_import_shards: imports/merged\n\
             merged_import_shard_bytes: 150\n\
             edit_file: x-edit.ofn\n\
             catalog_file: catalog-v001.xml\n\
             imports:\n\
             - id: a\n\
             \x20 source: file://{mirror}\n\
             \x20 output: imports/a_import.owl\n\
             \x20 steps:\n\
             \x20 - op: extract\n\
             \x20   method: BOT\n\
             \x20   term_files:\n\
             \x20   - iri_dependencies/a_terms.txt\n\
             \x20 product:\n\
             \x20   id: a\n\
             \x20   mirror_from: file://{mirror}\n\
             refresh_groups:\n\
             - name: mirrors\n\
             \x20 flag: MIR\n\
             \x20 targets:\n\
             \x20 - mirror/a.owl\n\
             \x20 default: keep\n\
             - name: imports\n\
             \x20 flag: IMP\n\
             \x20 targets:\n\
             \x20 - imports/merged_import.owl\n\
             \x20 default: keep\n",
            mirror = mirror.display(),
        ),
    );
    // A stale shard from an earlier layout must not survive the rebuild.
    write(&ont.join("imports/merged/stale.owl"), "Ontology(<http://example.org/x/imports/merged/stale.owl>)\n");

    let out = bin()
        .args(["make", "imports/merged_import.owl", "--rebuild", "imports", "--keep", "mirrors", "-C"])
        .arg(&ont)
        .output()
        .unwrap();
    assert!(out.status.success(), "merged import build failed:\n{}", String::from_utf8_lossy(&out.stderr));

    let index = std::fs::read_to_string(ont.join("imports/merged_import.owl")).unwrap();
    // The A shard is over the 150-byte cap, so it splits on the local id: A_1's
    // axioms in `a-1.owl`, A_2's in `a-2.owl`. B fits in one file.
    let a1 = std::fs::read_to_string(ont.join("imports/merged/a-1.owl")).unwrap();
    let a2 = std::fs::read_to_string(ont.join("imports/merged/a-2.owl")).unwrap();
    let b = std::fs::read_to_string(ont.join("imports/merged/b.owl")).unwrap();
    assert!(!ont.join("imports/merged/a.owl").exists(), "a split shard leaves no unsplit file");
    for f in ["a-1", "a-2", "b"] {
        assert!(index.contains(&format!("Import(<http://example.org/x/imports/merged/{f}.owl>)")), "index imports {f}:\n{index}");
    }
    assert!(!index.contains("A_1"), "axioms live in the shards, not the index:\n{index}");
    assert!(a1.contains("Ontology(<http://example.org/x/imports/merged/a-1.owl>"), "a shard has its own IRI:\n{a1}");
    assert!(a1.contains("SubClassOf(<http://purl.obolibrary.org/obo/A_1> <http://purl.obolibrary.org/obo/A_2>)"), "A_1's axioms shard with A_1:\n{a1}");
    assert!(a2.contains("A_2> \"a two\"") && !a1.contains("A_2> \"a two\""), "A_2's label is in a-2 only:\n{a1}\n{a2}");
    assert!(b.contains("\"b one\""), "B_1 shards by its own prefix:\n{b}");
    assert!(!ont.join("imports/merged/stale.owl").exists(), "the stale shard was not removed");
    // A local name that is not `PREFIX_NNNN` is not a prefix of its own.
    let other = std::fs::read_to_string(ont.join("imports/merged/other.owl")).unwrap();
    assert!(other.contains("Western_Sahara"), "a non-OBO local name shards to `other`:\n{other}");
    assert!(!ont.join("imports/merged/western.owl").exists(), "`Western_Sahara` must not become a `western` shard");

    // Splits are sticky: with the cap raised so A would fit in one file, the
    // rebuild keeps `a-1`/`a-2` rather than merging them back into `a.owl` —
    // which would rename every file under a bucket whenever an import shrank.
    let plan = root.join("owlmake.yaml");
    let text = std::fs::read_to_string(&plan).unwrap().replace("merged_import_shard_bytes: 150", "merged_import_shard_bytes: 1000000");
    std::fs::write(&plan, text).unwrap();
    let out = bin()
        .args(["make", "imports/merged_import.owl", "--rebuild", "imports", "--keep", "mirrors", "-C"])
        .arg(&ont)
        .output()
        .unwrap();
    assert!(out.status.success(), "rebuild with a larger cap failed:\n{}", String::from_utf8_lossy(&out.stderr));
    assert!(ont.join("imports/merged/a-1.owl").exists() && ont.join("imports/merged/a-2.owl").exists(), "a split bucket merged back");
    assert!(!ont.join("imports/merged/a.owl").exists(), "a split bucket was rewritten as one file");

    // The build wrote one `<uri>` per shard into a group of its own in the
    // catalog (Protégé resolves those, not `rewriteURI`), and left the curators'
    // entry alone. The stale shard's entry is gone with the file.
    let catalog = std::fs::read_to_string(ont.join("catalog-v001.xml")).unwrap();
    assert!(catalog.contains("<group id=\"merged import shards\""), "no shard group in the catalog:\n{catalog}");
    for f in ["a-1", "a-2", "b", "other"] {
        assert!(
            catalog.contains(&format!("<uri name=\"http://example.org/x/imports/merged/{f}.owl\" uri=\"imports/merged/{f}.owl\"/>")),
            "no catalog entry for shard {f}:\n{catalog}"
        );
    }
    assert!(!catalog.contains("stale.owl"), "the stale shard kept a catalog entry:\n{catalog}");
    assert!(catalog.contains("uri=\"imports/merged_import.owl\""), "the curators' index entry was lost:\n{catalog}");
    assert_eq!(catalog.matches("<group id=\"merged import shards\"").count(), 1, "the shard group was written twice:\n{catalog}");

    // The closure loads through the catalog: merging the edit file resolves the
    // index by the curators' entry, then every shard by the generated group.
    let merged = ont.join("merged.ofn");
    let out = bin()
        .args(["merge", "-i"])
        .arg(ont.join("x-edit.ofn"))
        .args(["--catalog"])
        .arg(ont.join("catalog-v001.xml"))
        .arg("-o")
        .arg(&merged)
        .output()
        .unwrap();
    assert!(out.status.success(), "merge through the catalog failed:\n{}", String::from_utf8_lossy(&out.stderr));
    let text = std::fs::read_to_string(&merged).unwrap();
    for want in ["X_9", "A_1", "A_2", "B_1"] {
        assert!(text.contains(want), "`{want}` did not arrive through the sharded closure:\n{text}");
    }
}

/// Snapshot every file the plan can build.
fn list_files(dir: &Path) -> Vec<String> {
    let out = bin().args(["make", "--list-files", "-C"]).arg(dir).output().unwrap();
    assert!(out.status.success(), "--list-files failed: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).lines().map(str::to_string).collect()
}

/// `--list-files` names the files the plan builds. A checking rule that reads
/// its prerequisite and writes nothing, and a phony target, are runnable targets
/// but not files. The answer comes from the plan, so it is the same once the
/// Makefile is gone. A stamped rule, `test -f $@ || touch $@`, creates its file
/// empty when it is missing — the ontology its prerequisite brings is not put
/// there for the test to find — and leaves it alone when it is not.
#[test]
fn list_files_names_only_targets_whose_rule_writes_them() {
    let root = scratch("files");
    fixture(&root);
    let ont = root.join("src/ontology");
    let own = std::fs::read_to_string(ont.join("tiny.Makefile")).unwrap();
    write(
        &ont.join("tiny.Makefile"),
        &format!(
            "{own}\n\
             check_tiny.owl: tiny.owl\n\
             \t@echo checked $<\n\
             \n\
             .PHONY: fetch-x.owl\n\
             fetch-x.owl:\n\
             \techo fetched > fetched.txt\n\
             \n\
             stamped.owl: tiny-edit.ofn\n\
             \ttest -f $@ || touch $@\n"
        ),
    );
    let planned = bin().args(["make", "--plan-only", "--regenerate", "-C"]).arg(&ont).output().unwrap();
    assert!(planned.status.success(), "{}", String::from_utf8_lossy(&planned.stderr));

    let targets = list_targets(&ont);
    for t in ["check_tiny.owl", "fetch-x.owl", "stamped.owl", "tiny.owl"] {
        assert!(targets.lines().any(|l| l == t), "`{t}` missing from --list-targets:\n{targets}");
    }
    let files = list_files(&ont);
    for t in ["stamped.owl", "tiny.owl"] {
        assert!(files.iter().any(|l| l == t), "`{t}` missing from --list-files: {files:?}");
    }
    for t in ["check_tiny.owl", "fetch-x.owl", "qc", "greet"] {
        assert!(!files.iter().any(|l| l == t), "`{t}` names no file but is listed: {files:?}");
    }

    let stash = scratch("files-stash");
    std::fs::create_dir_all(&stash).unwrap();
    std::fs::rename(ont.join("Makefile"), stash.join("Makefile")).unwrap();
    std::fs::rename(ont.join("tiny.Makefile"), stash.join("tiny.Makefile")).unwrap();
    assert_eq!(list_files(&ont), files, "the file surface changed when the Makefile was removed");

    let stamped = ont.join("stamped.owl");
    let run = bin().args(["make", "stamped.owl", "-C"]).arg(&ont).output().unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(std::fs::read(&stamped).unwrap(), b"", "a missing stamped file is created empty");
    std::fs::write(&stamped, "kept").unwrap();
    let run = bin().args(["make", "stamped.owl", "-C"]).arg(&ont).output().unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(std::fs::read_to_string(&stamped).unwrap(), "kept", "a present stamped file is left alone");
}

/// A repository whose one fetched mirror is pinned by a file, as EFO pins the
/// MONDO release its import is cut from: `mirror/up.owl` is made from
/// `up_version.txt`, which holds one address, by `curl -sfL `cat $<` -o $@`.
/// Its release reads its version out of a second file, `version.txt`. One
/// import module is committed and its mirror is fetched by no rule; the other is
/// cut from the pinned mirror and is not committed. `check_up` reads the mirror
/// and writes nothing.
fn pinned_mirror_fixture(root: &Path, address: &str) {
    let ont = root.join("src/ontology");
    write(
        &ont.join("pin-edit.ofn"),
        "Prefix(:=<http://example.org/pin/>)\n\
         Ontology(<http://example.org/pin.owl>\n\
         Import(<http://example.org/pin/imports/up_import.owl>)\n\
         Import(<http://example.org/pin/imports/kept_import.owl>)\n\
         Declaration(Class(<http://example.org/pin/PIN_0000001>))\n\
         )\n",
    );
    write(
        &ont.join("catalog-v001.xml"),
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n\
         <catalog prefer=\"public\" xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n\
         <uri name=\"http://example.org/pin/imports/up_import.owl\" uri=\"imports/up_import.owl\"/>\n\
         <uri name=\"http://example.org/pin/imports/kept_import.owl\" uri=\"imports/kept_import.owl\"/>\n\
         </catalog>\n",
    );
    write(&ont.join("imports/up_terms.txt"), "http://example.org/up/UP_0000001\n");
    write(&ont.join("imports/kept_terms.txt"), "http://example.org/kept/KEPT_0000001\n");
    write(
        &ont.join("imports/kept_import.owl"),
        "Prefix(:=<http://example.org/kept/>)\n\
         Ontology(<http://example.org/pin/imports/kept_import.owl>\n\
         Declaration(Class(<http://example.org/kept/KEPT_0000001>))\n\
         )\n",
    );
    write(&ont.join("version.txt"), "1.2.3\n");
    write(&ont.join("up_version.txt"), &format!("{address}\n"));
    write(
        &ont.join("Makefile"),
        "ONT = pin\n\
         SRC = pin-edit.ofn\n\
         ROBOT = robot\n\
         BASE = http://example.org/pin\n\
         IMPORTS = up kept\n\
         \n\
         all: gh\n\
         qc: check_up\n\
         gh: qc pin.owl\n\
         \n\
         mirror/up.owl: up_version.txt\n\
         \tmkdir -p mirror\n\
         \tcurl -sfL `cat $<` -o $@\n\
         \n\
         imports/%_import.owl: mirror/%.owl imports/%_terms.txt\n\
         \t$(ROBOT) extract -i $< -T imports/$*_terms.txt --method BOT -O $(BASE)/$@ -o $@\n\
         \n\
         pin.owl: $(SRC) imports/up_import.owl\n\
         \t$(ROBOT) merge -i $(SRC) annotate -a owl:versionInfo `cat version.txt` -V $(BASE)/releases/v`cat version.txt`/pin.owl -o $@\n\
         \n\
         check_up: mirror/up.owl\n\
         \tgrep -c UP_0000001 $<\n",
    );
}

/// A mirror whose rule is made from what another phony target downloads
/// (`mirror/up.owl: download-mirror-up`) has the source that target's rule
/// names, and not the address the configuration gives the import: here the
/// configuration says one thing and the rule fetches another, as a rule that
/// takes an import's `-base` product does. The plan names that target as what
/// the mirror is made from and states no source of its own, and a build runs
/// the target, makes the mirror from the file it wrote and asks the
/// configured address for nothing.
#[test]
fn a_mirror_downloaded_by_a_target_of_another_name_is_made_from_what_that_target_writes() {
    let root = scratch("mirror_download_target");
    let ont = root.join("src/ontology");
    let (port, asked) = serve_mirrors();
    let configured = format!("http://127.0.0.1:{port}/configured.owl");
    let upstream = "Prefix(:=<http://example.org/up/>)\n\
                    Ontology(<http://example.org/up-base.owl>\n\
                    Declaration(Class(<http://example.org/up/UP_0000001>))\n\
                    )\n";
    write(&root.join("upstream/up-base.owl"), upstream);
    write(
        &ont.join("dl-odk.yaml"),
        &format!("id: dl\nimport_group:\n  products:\n    - id: up\n      mirror_from: {configured}\n"),
    );
    write(&ont.join("dl-edit.ofn"), "Ontology(<http://example.org/dl.owl>)\n");
    write(&ont.join("imports/up_terms.txt"), "http://example.org/up/UP_0000001\n");
    write(
        &ont.join("Makefile"),
        "ONT = dl\n\
         SRC = dl-edit.ofn\n\
         ROBOT = robot\n\
         MIR = true\n\
         \n\
         ifeq ($(MIR),true)\n\
         .PHONY: download-mirror-up\n\
         download-mirror-up:\n\
         \tmkdir -p tmp && cp ../../upstream/up-base.owl tmp/$@.owl\n\
         \n\
         mirror/up.owl: download-mirror-up\n\
         \tmkdir -p mirror && cp tmp/download-mirror-up.owl $@\n\
         endif\n\
         \n\
         imports/%_import.owl: mirror/%.owl imports/%_terms.txt\n\
         \t$(ROBOT) extract -i $< -T imports/$*_terms.txt --method BOT -o $@\n",
    );
    let om = |args: &[&str]| bin().args(["make"]).args(args).arg("-C").arg(&root).output().unwrap();
    let err = |out: &std::process::Output| String::from_utf8_lossy(&out.stderr).to_string();

    let out = om(&["--plan-only", "--regenerate"]);
    assert!(out.status.success(), "the build did not plan:\n{}", err(&out));
    let plan = std::fs::read_to_string(root.join("owlmake.yaml")).unwrap();
    let import = plan.split("\nimports:").nth(1).unwrap_or_default();
    assert!(import.contains("mirror_inputs: [download-mirror-up]"), "the download is no part of the mirror:\n{plan}");
    assert!(
        !import.contains(&format!("\n  source: {configured}")),
        "the plan states a source no rule downloads:\n{plan}"
    );

    for name in ["Makefile", "dl-odk.yaml"] {
        std::fs::rename(ont.join(name), root.join(format!("{name}.stash"))).unwrap();
    }
    let out = om(&["mirror/up.owl"]);
    assert!(out.status.success(), "the mirror was not made from the plan alone:\n{}", err(&out));
    assert_eq!(std::fs::read_to_string(ont.join("mirror/up.owl")).unwrap(), upstream);
    assert!(asked.lock().unwrap().is_empty(), "the configured address was asked for: {:?}", asked.lock().unwrap());

    let _ = std::fs::remove_dir_all(&root);
}

/// A mirror rule may convert, in an `if`, a file that another target downloads
/// (`if [ -f tmp/up.owl ]; then robot convert -i tmp/up.owl …; fi`, as ODK 1.7
/// writes its mirrors). The command opens the file its `-i` names, so the rule
/// needs no download or source of its own. Where the test fails the mirror is
/// left as it was. From the Makefile and from the plan alone.
#[test]
fn a_mirror_converted_in_an_if_is_made_from_the_file_the_command_names() {
    let root = scratch("mirror_in_an_if");
    let ont = root.join("src/ontology");
    let class = "http://example.org/up/UP_0000001";
    write(
        &root.join("upstream/up.owl"),
        &format!("Ontology(<http://example.org/up.owl>\nDeclaration(Class(<{class}>))\n)\n"),
    );
    write(&ont.join("dl-odk.yaml"), "id: dl\nimport_group:\n  products:\n    - id: up\n      mirror_type: custom\n");
    write(&ont.join("dl-edit.ofn"), "Ontology(<http://example.org/dl.owl>)\n");
    write(&ont.join("imports/up_terms.txt"), &format!("{class}\n"));
    write(&ont.join("tmp/.keep"), "");
    write(&ont.join("mirror/.keep"), "");
    write(
        &ont.join("Makefile"),
        "ONT = dl\nSRC = dl-edit.ofn\nROBOT = robot\nMIR = true\n\n\
         all: imports/up_import.owl\n\n\
         .PHONY: download-mirror-up\n\
         download-mirror-up:\n\
         \tif [ -f ../../upstream/up.owl ]; then cp ../../upstream/up.owl tmp/$@.owl; fi\n\n\
         mirror/up.owl: download-mirror-up\n\
         \t@if [ -f tmp/download-mirror-up.owl ]; then \\\n\
         \t        $(ROBOT) convert --input tmp/download-mirror-up.owl --format ofn --output $@ ; \\\n\
         \tfi\n\n\
         imports/%_import.owl: mirror/%.owl imports/%_terms.txt\n\
         \t$(ROBOT) extract -i $< -T imports/$*_terms.txt --method BOT -o $@\n",
    );
    let om = |args: &[&str]| bin().args(["make"]).args(args).arg("-C").arg(&root).output().unwrap();
    let err = |out: &std::process::Output| String::from_utf8_lossy(&out.stderr).to_string();
    let mirror = ont.join("mirror/up.owl");
    for from in ["the Makefile", "the plan alone"] {
        if from == "the plan alone" {
            let out = om(&["--plan-only", "--regenerate"]);
            assert!(out.status.success(), "the build did not plan:\n{}", err(&out));
            for name in ["Makefile", "dl-odk.yaml"] {
                std::fs::rename(ont.join(name), root.join(format!("{name}.stash"))).unwrap();
            }
        }
        let _ = std::fs::remove_file(&mirror);
        let out = om(&["mirror/up.owl"]);
        assert!(out.status.success(), "from {from}: the mirror was not made:\n{}", err(&out));
        let made = std::fs::read_to_string(&mirror).unwrap();
        assert!(made.contains(class) && made.contains("Declaration("), "from {from}: the mirror is not the file:\n{made}");

        // Nothing downloaded: the mirror there is stands.
        std::fs::rename(root.join("upstream/up.owl"), root.join("up.away")).unwrap();
        std::fs::remove_file(ont.join("tmp/download-mirror-up.owl")).unwrap();
        let out = om(&["mirror/up.owl"]);
        assert!(out.status.success(), "from {from}: a mirror with no download failed:\n{}", err(&out));
        assert_eq!(std::fs::read_to_string(&mirror).unwrap(), made, "from {from}: the mirror did not stand");
        std::fs::rename(root.join("up.away"), root.join("upstream/up.owl")).unwrap();
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// **The acceptance test applied to a mirror its rule only converts.**
///
/// The ontology a mirror is made from is the one its command names, whether the
/// repository holds the file or another target downloads it, and whether the
/// rule is the mirror's own or a pattern rule, and the plan says which. A rule that asks whether the download is there makes nothing where it
/// is not: the mirror stays as it is, its date with it. What an earlier build
/// staged for a mirror is not taken for one that is written in place. All of it
/// holds whether the rules are under the mirrors' switch or under none.
#[test]
fn a_mirror_is_made_from_the_file_its_command_names() {
    for (name, switch, end) in [("switched", "MIR = true\nifeq ($(MIR),true)", "endif"), ("unswitched", "", "")] {
        let root = scratch(&format!("mirror_converted_{name}"));
        let ont = root.join("src/ontology");
        let ontology = |id: &str, term: &str| {
            format!(
                "Ontology(<http://example.org/{id}.owl>\n\
                 Declaration(Class(<http://example.org/{id}/{term}>))\n\
                 )\n"
            )
        };
        write(&root.join("upstream/up.ofn"), &ontology("up", "UP_1"));
        write(&ont.join("held/local.ofn"), &ontology("loc", "LOC_1"));
        write(&ont.join("held/first.ofn"), &ontology("two", "TWO_1"));
        write(&ont.join("held/second.ofn"), &ontology("two", "TWO_2"));
        write(&ont.join("pat.ofn"), &ontology("pat", "PAT_1"));
        write(
            &ont.join("mc-odk.yaml"),
            "id: mc\n\
             import_group:\n\
             \x20 products:\n\
             \x20   - {id: loc, mirror_type: custom}\n\
             \x20   - {id: two, mirror_type: custom}\n\
             \x20   - {id: pat, mirror_type: custom}\n\
             \x20   - {id: up}\n",
        );
        write(&ont.join("mc-edit.ofn"), "Ontology(<http://example.org/mc.owl>)\n");
        write(
            &ont.join("Makefile"),
            &format!(
                "ONT = mc\n\
                 SRC = mc-edit.ofn\n\
                 ROBOT = robot\n\
                 KEEP = true\n\
                 {switch}\n\
                 mirror/loc.owl: held/local.ofn\n\
                 \tmkdir -p mirror\n\
                 \t$(ROBOT) convert -i $< -f ofn -o $@\n\
                 \n\
                 mirror/two.owl: held/first.ofn held/second.ofn\n\
                 \tmkdir -p mirror tmp\n\
                 \t$(ROBOT) convert -i held/first.ofn -f ofn -o tmp/two-first.owl\n\
                 \tif [ $(KEEP) = true ]; then $(ROBOT) convert -i held/second.ofn -f ofn -o $@; fi\n\
                 \n\
                 mirror/%.owl: %.ofn\n\
                 \tmkdir -p mirror\n\
                 \t$(ROBOT) convert -i $< -f ofn -o $@\n\
                 \n\
                 .PHONY: download-mirror-up\n\
                 download-mirror-up:\n\
                 \tmkdir -p tmp mirror && rm -f tmp/$@.owl\n\
                 \tif [ -f ../../upstream/up.ofn ]; then cp ../../upstream/up.ofn tmp/$@.owl; fi\n\
                 \n\
                 mirror/up.owl: download-mirror-up\n\
                 \t@if [ -f tmp/download-mirror-up.owl ]; then \\\n\
                 \t        $(ROBOT) convert --input tmp/download-mirror-up.owl \\\n\
                 \t                         --format ofn --output $@ ; \\\n\
                 \tfi\n\
                 {end}\n\
                 seen.txt: mirror/up.owl\n\
                 \tgrep -c UP_2 $< > $@ || true\n\
                 \n\
                 imports/%_import.owl: mirror/%.owl\n\
                 \t$(ROBOT) convert -i $< -o $@\n"
            ),
        );
        let ok = |args: &[&str]| {
            let out = bin().arg("make").args(args).arg("-C").arg(&root).output().unwrap();
            let log = String::from_utf8_lossy(&out.stderr).to_string();
            assert!(out.status.success(), "{name}: `om make {}` failed:\n{log}", args.join(" "));
        };
        ok(&["--plan-only", "--regenerate"]);
        for file in ["Makefile", "mc-odk.yaml"] {
            std::fs::rename(ont.join(file), root.join(format!("{file}.stash"))).unwrap();
        }
        write(&ont.join("tmp/mirror-loc.owl"), &ontology("stale", "STALE_1"));

        ok(&["mirror/loc.owl", "mirror/two.owl", "mirror/pat.owl", "mirror/up.owl"]);
        let read = |file: &str| std::fs::read_to_string(ont.join(file)).unwrap();
        let written = |file: &str| std::fs::metadata(ont.join(file)).unwrap().modified().unwrap();
        for (mirror, term, not) in [
            ("loc", "loc/LOC_1", "STALE_1"),
            ("two", "two/TWO_2", "TWO_1"),
            ("pat", "pat/PAT_1", "LOC_1"),
            ("up", "up/UP_1", "LOC_1"),
        ] {
            let text = read(&format!("mirror/{mirror}.owl"));
            assert!(
                text.contains(&format!("<http://example.org/{term}>")) && !text.contains(not),
                "{name}: mirror/{mirror}.owl is not what its command converts:\n{text}"
            );
        }

        // Another download, for what is made from the mirror, and then none.
        write(&root.join("upstream/up.ofn"), &ontology("up", "UP_2"));
        ok(&["seen.txt"]);
        assert!(read("mirror/up.owl").contains("up/UP_2"), "{name}: the mirror does not follow the download");
        assert_eq!(read("seen.txt"), "1\n", "{name}: what is made from the mirror does not follow it");
        std::fs::remove_file(root.join("upstream/up.ofn")).unwrap();
        age(&ont.join("mirror/up.owl"), 3600);
        let (before, dated) = (read("mirror/up.owl"), written("mirror/up.owl"));
        ok(&["mirror/up.owl"]);
        assert!(!ont.join("tmp/download-mirror-up.owl").exists(), "{name}: the download was not asked for again");
        assert_eq!(read("mirror/up.owl"), before, "{name}: a mirror with nothing newer upstream was written over");
        assert_eq!(written("mirror/up.owl"), dated, "{name}: a mirror with nothing newer upstream was dated anew");
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// **The acceptance test applied to what is made from the mirrors.**
///
/// A run that fetches the mirrors again merges them again only where one of them
/// is newer than the merged file, whether a rule leaves a mirror as it is
/// because nothing was downloaded or because the download is the same document.
/// `--rebuild mirrors` merges them again whatever their age. Each step is what
/// GNU Make 4.3 does with the same files, but the last, which is an option of
/// owlmake's own.
#[test]
fn mirrors_with_nothing_newer_are_not_merged_again() {
    let root = scratch("mirrors_merged_once");
    let ont = root.join("src/ontology");
    let upstream = |id: &str, term: &str| {
        write(
            &ont.join(format!("up/{id}.ofn")),
            &format!("Ontology(<http://example.org/{id}.owl>\nDeclaration(Class(<http://example.org/{id}/{term}>))\n)\n"),
        );
    };
    upstream("a", "A_1");
    upstream("b", "B_1");
    write(
        &ont.join("mm-odk.yaml"),
        "id: mm\nimport_group:\n  products:\n    - {id: a}\n    - {id: b, mirror_type: custom}\n",
    );
    write(&ont.join("mm-edit.ofn"), "Ontology(<http://example.org/mm.owl>)\n");
    write(
        &ont.join("Makefile"),
        "ONT = mm\n\
         SRC = mm-edit.ofn\n\
         ROBOT = robot\n\
         MIR = true\n\
         \n\
         ifeq ($(MIR),true)\n\
         .PHONY: download-mirror-a mirror-b\n\
         download-mirror-a:\n\
         \tmkdir -p tmp mirror && rm -f tmp/$@.ofn\n\
         \tif [ ! -f mirror/a.owl ] || [ up/a.ofn -nt mirror/a.owl ]; then cp up/a.ofn tmp/$@.ofn; fi\n\
         \n\
         mirror/a.owl: download-mirror-a\n\
         \tif [ -f tmp/download-mirror-a.ofn ]; then $(ROBOT) convert -i tmp/download-mirror-a.ofn -f ofn -o $@; fi\n\
         \n\
         mirror-b:\n\
         \tmkdir -p tmp mirror\n\
         \t$(ROBOT) convert -i up/b.ofn -f ofn -o tmp/$@.owl\n\
         \n\
         mirror/b.owl: mirror-b\n\
         \tif [ -f tmp/mirror-b.owl ]; then if cmp -s tmp/mirror-b.owl $@ ; then echo same; else cp tmp/mirror-b.owl $@; fi; fi\n\
         \n\
         mirror/merged.owl: mirror/a.owl mirror/b.owl\n\
         \t$(ROBOT) merge -i mirror/a.owl -i mirror/b.owl -o $@\n\
         \techo merged >> log.txt\n\
         endif\n\
         \n\
         imports/%_import.owl: mirror/%.owl\n\
         \t$(ROBOT) convert -i $< -o $@\n\
         \n\
         mm.owl: $(SRC) mirror/merged.owl\n\
         \t$(ROBOT) merge -i $(SRC) -i mirror/merged.owl -o $@\n\
         \techo product >> log.txt\n",
    );
    let om = |args: &[&str]| {
        let out = bin().arg("make").args(args).arg("-C").arg(&root).output().unwrap();
        let log = String::from_utf8_lossy(&out.stderr).to_string();
        assert!(out.status.success(), "`om make {}` failed:\n{log}", args.join(" "));
    };
    om(&["--plan-only", "--regenerate"]);
    for file in ["Makefile", "mm-odk.yaml"] {
        std::fs::rename(ont.join(file), root.join(format!("{file}.stash"))).unwrap();
    }
    // Every file there is, made older by an hour and still in the order it was
    // made in, so that a file written now is newer than all of them.
    let earlier = || {
        for dir in ["up", "mirror", "tmp", "."] {
            for entry in std::fs::read_dir(ont.join(dir)).into_iter().flatten().flatten() {
                if let Some(at) = entry.metadata().ok().filter(|m| m.is_file()).and_then(|m| m.modified().ok()) {
                    let file = std::fs::OpenOptions::new().write(true).open(entry.path()).unwrap();
                    file.set_modified(at - std::time::Duration::from_secs(3600)).unwrap();
                }
            }
        }
    };
    let runs = || std::fs::read_to_string(ont.join("log.txt")).unwrap_or_default().replace('\n', " ");
    for (how, change, args, ran) in [
        ("first", None, &["mm.owl"][..], "merged product "),
        ("nothing newer", None, &["mm.owl"][..], ""),
        ("nothing newer", None, &["mm.owl", "MIR=true", "IMP=true"][..], ""),
        ("nothing newer", None, &["mirror/merged.owl"][..], ""),
        ("nothing newer", None, &["mirror/merged.owl", "MIR=true"][..], ""),
        ("a is newer", Some(("a", "A_2")), &["mm.owl"][..], "merged product "),
        ("b is another document", Some(("b", "B_2")), &["mirror/merged.owl", "MIR=true"][..], "merged "),
        ("the product follows", None, &["mm.owl"][..], "product "),
        ("asked to", None, &["mirror/merged.owl", "--rebuild", "mirrors"][..], "merged "),
        ("asked to for a product", None, &["mm.owl", "--rebuild", "mirrors"][..], "merged product "),
    ] {
        earlier();
        let _ = std::fs::remove_file(ont.join("log.txt"));
        if let Some((id, term)) = change {
            upstream(id, term);
        }
        om(args);
        assert_eq!(runs(), ran, "{how}: `om make {}`", args.join(" "));
    }
    let product = std::fs::read_to_string(ont.join("mm.owl")).unwrap();
    assert!(product.contains("a/A_2") && product.contains("b/B_2"), "the product does not hold the last mirrors:\n{product}");
    let _ = std::fs::remove_dir_all(&root);
}

/// `--rebuild GROUP` makes each target of the group again that a goal of the run
/// needs, however new it is, and what is made from it: a release product and any
/// other target, one that needs it by way of a file that is not kept, one that needs a
/// target of the group which is not kept itself, and the target itself. It makes nothing of the group for a goal that needs none of it, and nothing
/// under the switch that takes the group's rules away. A group of the repository's
/// own (`BRI`) is one like the imports.
#[test]
fn a_group_asked_to_be_rebuilt_is_made_again_for_any_goal_that_needs_it() {
    let root = scratch("rebuild_a_group");
    write(&root.join("src.txt"), "a source\n");
    write(&root.join("e.ofn"), "Ontology(<http://example.org/e.owl>)\n");
    write(
        &root.join("Makefile"),
        "BRI = true\n\
         IMP = true\n\
         ASSETS = x.owl bridge/base.owl\n\
         SRC = e.ofn\n\
         \n\
         all: x.owl y.txt z.txt v.txt bridge/base.owl other.txt\n\
         \n\
         ifeq ($(BRI),true)\n\
         bridge/b.txt: src.txt\n\
         \tmkdir -p bridge && cp src.txt $@\n\
         \techo bridge >> log.txt\n\
         \n\
         bridge/base.owl: e.ofn\n\
         \tmkdir -p bridge && robot merge -i e.ofn -o $@\n\
         \techo base of $? >> log.txt\n\
         \n\
         bridge/part.txt: src.txt\n\
         \tmkdir -p bridge && cp src.txt $@\n\
         \techo part >> log.txt\n\
         endif\n\
         \n\
         ifeq ($(IMP),true)\n\
         imports/local.txt: src.txt\n\
         \tmkdir -p imports && cp src.txt $@\n\
         \techo local >> log.txt\n\
         endif\n\
         \n\
         x.owl: e.ofn bridge/b.txt imports/local.txt\n\
         \trobot merge -i e.ofn -o $@\n\
         \techo x >> log.txt\n\
         \n\
         y.txt: bridge/b.txt\n\
         \tcp bridge/b.txt $@\n\
         \techo y >> log.txt\n\
         \n\
         .INTERMEDIATE: mid.txt bridge/part.txt\n\
         mid.txt: bridge/b.txt\n\
         \tcp bridge/b.txt $@\n\
         \techo mid >> log.txt\n\
         \n\
         z.txt: mid.txt\n\
         \tcp mid.txt $@\n\
         \techo z >> log.txt\n\
         \n\
         v.txt: bridge/part.txt\n\
         \tcp bridge/part.txt $@\n\
         \techo v >> log.txt\n\
         \n\
         other.txt: src.txt\n\
         \tcp src.txt $@\n\
         \techo other >> log.txt\n",
    );
    let om = |args: &[&str]| {
        let _ = std::fs::remove_file(root.join("log.txt"));
        let out = bin().arg("make").args(args).arg("-C").arg(&root).output().unwrap();
        let said = String::from_utf8_lossy(&out.stderr).to_string();
        assert!(out.status.success(), "`om make {}` failed:\n{said}", args.join(" "));
        (std::fs::read_to_string(root.join("log.txt")).unwrap_or_default().replace('\n', " "), said)
    };
    om(&["--plan-only", "--regenerate"]);
    std::fs::remove_file(root.join("Makefile")).unwrap();
    assert_eq!(om(&["all"]).0, "bridge local x y mid z part v base of e.ofn other ");
    for (args, ran) in [
        (&["all"][..], ""),
        (&["x.owl", "--rebuild", "bridges"][..], "bridge x "),
        (&["y.txt", "--rebuild", "bridges"][..], "bridge y "),
        (&["z.txt", "--rebuild", "bridges"][..], "bridge mid z "),
        (&["v.txt", "--rebuild", "bridges"][..], "part v "),
        (&["bridge/b.txt", "--rebuild", "bridges"][..], "bridge "),
        (&["bridge/base.owl", "--rebuild", "bridges"][..], "base of e.ofn "),
        (&["other.txt", "--rebuild", "bridges"][..], ""),
        (&["all", "--rebuild", "bridges"][..], "bridge x y mid z part v base of e.ofn "),
        (&["all"][..], ""),
        (&["x.owl", "--rebuild", "imports"][..], "local x "),
        (&["all", "--rebuild", "bridges,imports"][..], "bridge local x y mid z part v base of e.ofn "),
        (&["all", "--rebuild", "bridges", "BRI=false"][..], ""),
        (&["all"][..], ""),
    ] {
        // A file made now is newer than any made before.
        std::thread::sleep(std::time::Duration::from_millis(20));
        let (made, said) = om(args);
        assert_eq!(made, ran, "made by `om make {}`:\n{said}", args.join(" "));
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// **The acceptance test applied to a mirror `odk-helper` downloads.**
///
/// ODK 1.7's rules for a mirror: one target downloads what is newer than the
/// mirror, and the mirror is converted from the download where there is one.
/// From the plan alone, with nothing on the machine called `odk-helper`: the
/// mirror is fetched and converted; asked for again it is not written, since
/// the server says the document is the same; it follows the document when that
/// changes; and `check-rdfxml`, inside a loop of a shell line as much as alone,
/// passes a product that is RDF/XML and fails one that is not.
#[test]
fn a_plan_only_repo_refreshes_the_mirrors_odk_helper_downloads() {
    use std::io::{BufRead as _, BufReader, Write as _};
    let release = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(1));
    let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (served, record) = (release.clone(), asked.clone());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut request = String::new();
            let _ = reader.read_line(&mut request);
            let mut has = String::new();
            loop {
                let mut header = String::new();
                if reader.read_line(&mut header).unwrap_or(0) == 0 || header.trim().is_empty() {
                    break;
                }
                if let Some((name, value)) = header.trim().split_once(": ") {
                    if name.eq_ignore_ascii_case("If-None-Match") {
                        has = value.to_string();
                    }
                }
            }
            let path = request.split_whitespace().nth(1).unwrap_or("/").to_string();
            let tag = format!("\"r{}\"", served.load(std::sync::atomic::Ordering::SeqCst));
            let body = format!(
                "<rdf:RDF xmlns:owl=\"http://www.w3.org/2002/07/owl#\" xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\
                 <owl:Ontology rdf:about=\"http://example.org/up.owl\"/><owl:Class rdf:about=\"http://example.org/up/UP_0\"/>\
                 <owl:Class rdf:about=\"http://example.org/up/UP_{}\"/></rdf:RDF>\n",
                tag.trim_matches('"')
            );
            let (status, body) = match () {
                () if path != "/up/up-base.owl" => ("404 Not Found", ""),
                () if has == tag => ("304 Not Modified", ""),
                () => ("200 OK", body.as_str()),
            };
            record.lock().unwrap().push(format!("{path} {}", &status[..3]));
            let _ = write!(
                stream,
                "HTTP/1.1 {status}\r\nETag: {tag}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });

    let root = scratch("odk_helper_mirror");
    let ont = root.join("src/ontology");
    write(&ont.join("oh-odk.yaml"), "id: oh\nimport_group:\n  products:\n    - {id: up}\n");
    write(&ont.join("oh-edit.ofn"), "Ontology(<http://example.org/oh.owl>)\n");
    write(&ont.join("imports/up_terms.txt"), "http://example.org/up/UP_0\n");
    write(
        &ont.join("Makefile"),
        &format!(
            "ONT = oh\n\
             SRC = oh-edit.ofn\n\
             ROBOT = robot\n\
             TMPDIR = tmp\n\
             MIRRORDIR = mirror\n\
             OBOBASE = http://127.0.0.1:{port}\n\
             MIR = true\n\
             \n\
             $(TMPDIR) $(MIRRORDIR):\n\
             \tmkdir -p $@\n\
             \n\
             ifeq ($(MIR),true)\n\
             .PHONY: download-mirror-up\n\
             download-mirror-up: | $(TMPDIR)\n\
             \todk-helper download --output $(TMPDIR)/$@.owl \\\n\
             \t                    --reference $(MIRRORDIR)/up.owl \\\n\
             \t                    --max-retry 4 \\\n\
             \t                    $(OBOBASE)/up/up-base.owl\n\
             \n\
             $(MIRRORDIR)/up.owl: download-mirror-up\n\
             \t@if [ -f $(TMPDIR)/download-mirror-up.owl ]; then \\\n\
             \t        $(ROBOT) convert --input $(TMPDIR)/download-mirror-up.owl \\\n\
             \t                         --format ofn --output $@ ; \\\n\
             \tfi\n\
             .PRECIOUS: $(MIRRORDIR)/up.owl\n\
             endif\n\
             \n\
             check_rdfxml_%: %\n\
             \t@odk-helper check-rdfxml $<\n\
             \n\
             check_all:\n\
             \t@status=0 ; for f in good.owl bad.owl ; do odk-helper check-rdfxml $$f || status=1 ; done ; exit $$status\n\
             .PHONY: check_all\n\
             \n\
             imports/%_import.owl: $(MIRRORDIR)/%.owl imports/%_terms.txt\n\
             \t$(ROBOT) extract -i $< -T imports/$*_terms.txt --method BOT -o $@\n\
             \n\
             oh.owl: $(SRC) $(MIRRORDIR)/up.owl\n\
             \t$(ROBOT) merge -i $(SRC) -i $(MIRRORDIR)/up.owl -o $@\n"
        ),
    );
    let om = |args: &[&str]| {
        let out = bin().arg("make").args(args).arg("-C").arg(&root).output().unwrap();
        (out.status.success(), String::from_utf8_lossy(&out.stderr).to_string())
    };
    let ok = |args: &[&str]| {
        asked.lock().unwrap().clear();
        let (built, log) = om(args);
        assert!(built, "`om make {}` failed:\n{log}", args.join(" "));
        asked.lock().unwrap().join(", ")
    };
    ok(&["--plan-only", "--regenerate"]);
    let plan = std::fs::read_to_string(root.join("owlmake.yaml")).unwrap();
    assert!(!plan.contains("requires: [odk-helper]"), "the plan asks for a tool owlmake has:\n{plan}");
    for name in ["Makefile", "oh-odk.yaml"] {
        std::fs::rename(ont.join(name), root.join(format!("{name}.stash"))).unwrap();
    }

    let mirror = ont.join("mirror/up.owl");
    let read = || std::fs::read_to_string(&mirror).unwrap();
    assert_eq!(ok(&["mirror/up.owl"]), "/up/up-base.owl.gz 404, /up/up-base.owl 200");
    assert!(read().contains("Ontology(<http://example.org/up.owl>") && read().contains("UP_r1"), "{}", read());

    age(&mirror, 3600);
    let dated = || std::fs::metadata(&mirror).unwrap().modified().unwrap();
    let (before, at) = (read(), dated());
    assert_eq!(ok(&["mirror/up.owl"]), "/up/up-base.owl.gz 404, /up/up-base.owl 304");
    assert_eq!((read(), dated()), (before, at), "a mirror that is current was written again");
    assert!(!ont.join("tmp/download-mirror-up.owl").exists());

    release.store(2, std::sync::atomic::Ordering::SeqCst);
    ok(&["oh.owl"]);
    assert!(read().contains("UP_r2") && !read().contains("UP_r1"), "{}", read());
    let product = std::fs::read_to_string(ont.join("oh.owl")).unwrap();
    assert!(product.contains("UP_r2"), "the product is not made from the refreshed mirror:\n{product}");

    // A mirror the run pins is asked nothing about.
    assert_eq!(ok(&["mirror/up.owl", "MIR=false"]), "");

    ok(&["check_rdfxml_oh.owl"]);
    assert!(!ont.join("check_rdfxml_oh.owl").exists());
    std::fs::copy(ont.join("oh.owl"), ont.join("good.owl")).unwrap();
    write(&ont.join("bad.owl"), "Ontology(<http://example.org/bad.owl>)\n");
    let (built, log) = om(&["check_all"]);
    assert!(!built && log.contains("bad.owl is not valid RDF/XML"), "{log}");
    assert!(!om(&["check_rdfxml_bad.owl"]).0, "a file that is not RDF/XML passed");

    let _ = std::fs::remove_dir_all(&root);
}

/// A mirror rule may have another command answer for its download (`curl … ||
/// cp …`). The mirror is made from the file the download wrote where it
/// succeeds, and from what the other command put there where it does not, as
/// GNU Make 4.3 makes it: from the Makefile and from the plan alone.
#[test]
fn a_mirror_whose_download_another_command_answers_for_is_made_either_way() {
    let (port, _) = serve_mirrors();
    let gone = serve_there_or_404();
    for (case, address, label) in [
        ("downloaded", format!("http://127.0.0.1:{port}/up.owl"), "fetched from /up.owl"),
        ("answered", format!("http://127.0.0.1:{gone}/gone"), "kept"),
    ] {
        let root = scratch(&format!("mirror_answered_{case}"));
        let ont = root.join("src/ontology");
        write(
            &root.join("upstream/kept.owl"),
            "Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\n\
             Ontology(<http://example.org/up.owl>\n\
             Declaration(Class(<http://example.org/up/UP_0000001>))\n\
             AnnotationAssertion(rdfs:label <http://example.org/up/UP_0000001> \"kept\")\n\
             )\n",
        );
        write(&ont.join("dl-odk.yaml"), "id: dl\nimport_group:\n  products:\n    - id: up\n      mirror_type: custom\n");
        write(&ont.join("dl-edit.ofn"), "Ontology(<http://example.org/dl.owl>)\n");
        write(&ont.join("imports/up_terms.txt"), "http://example.org/up/UP_0000001\n");
        write(
            &ont.join("Makefile"),
            &format!(
                "ONT = dl\nSRC = dl-edit.ofn\nROBOT = robot\nMIR = true\n\n\
                 all: imports/up_import.owl\n\n\
                 .PHONY: mirror-up\n\
                 mirror-up:\n\
                 \tcurl -fL {address} -o tmp/up-download.owl || cp ../../upstream/kept.owl tmp/up-download.owl\n\
                 \t$(ROBOT) convert -i tmp/up-download.owl -o tmp/mirror-up.owl\n\n\
                 mirror/up.owl: mirror-up\n\
                 \tcp tmp/mirror-up.owl $@\n\n\
                 imports/%_import.owl: mirror/%.owl imports/%_terms.txt\n\
                 \t$(ROBOT) extract -i $< -T imports/$*_terms.txt --method BOT -o $@\n"
            ),
        );
        write(&ont.join("tmp/.keep"), "");
        write(&ont.join("mirror/.keep"), "");
        let om = |args: &[&str]| bin().args(["make"]).args(args).arg("-C").arg(&root).output().unwrap();
        let err = |out: &std::process::Output| String::from_utf8_lossy(&out.stderr).to_string();
        for from in ["the Makefile", "the plan alone"] {
            if from == "the plan alone" {
                let out = om(&["--plan-only", "--regenerate"]);
                assert!(out.status.success(), "{case}: the build did not plan:\n{}", err(&out));
                for name in ["Makefile", "dl-odk.yaml"] {
                    std::fs::rename(ont.join(name), root.join(format!("{name}.stash"))).unwrap();
                }
                for made in ["mirror/up.owl", "tmp/up-download.owl", "tmp/mirror-up.owl", "imports/up_import.owl"] {
                    let _ = std::fs::remove_file(ont.join(made));
                }
            }
            let out = om(&["imports/up_import.owl"]);
            assert!(out.status.success(), "{case} from {from}: the module was not built:\n{}", err(&out));
            for made in ["mirror/up.owl", "imports/up_import.owl"] {
                let text = std::fs::read_to_string(ont.join(made)).unwrap_or_default();
                assert!(text.contains(label), "{case} from {from}: {made} does not hold `{label}`:\n{text}\n{}", err(&out));
            }
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// Serve `GET /<name>` on a local port, each a small ontology whose one class
/// is labelled with the name it was asked for by, dated years ago as a release
/// long published is, and record every path asked for. The port, and the
/// record.
fn serve_mirrors() -> (u16, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    use std::io::{BufRead as _, BufReader, Write as _};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let record = asked.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut request = String::new();
            let _ = reader.read_line(&mut request);
            loop {
                let mut header = String::new();
                if reader.read_line(&mut header).unwrap_or(0) == 0 || header.trim().is_empty() {
                    break;
                }
            }
            let path = request.split_whitespace().nth(1).unwrap_or("/").to_string();
            let body = format!(
                "<?xml version=\"1.0\"?>\n\
                 <rdf:RDF xmlns:owl=\"http://www.w3.org/2002/07/owl#\"\n\
                 \x20    xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"\n\
                 \x20    xmlns:rdfs=\"http://www.w3.org/2000/01/rdf-schema#\">\n\
                 \x20   <owl:Ontology rdf:about=\"http://example.org/up.owl\"/>\n\
                 \x20   <owl:Class rdf:about=\"http://example.org/up/UP_0000001\">\n\
                 \x20       <rdfs:label>fetched from {path}</rdfs:label>\n\
                 \x20   </owl:Class>\n\
                 </rdf:RDF>\n"
            );
            record.lock().unwrap().push(path);
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/rdf+xml\r\nLast-Modified: Thu, 01 Jan 2015 00:00:00 GMT\r\n\
                 Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    (port, asked)
}

/// Date a file `seconds` before now, so that what the test writes next is newer.
fn age(path: &Path, seconds: u64) {
    let then = std::time::SystemTime::now() - std::time::Duration::from_secs(seconds);
    let file = std::fs::OpenOptions::new().write(true).open(path).unwrap();
    file.set_times(std::fs::FileTimes::new().set_modified(then)).unwrap();
}

/// **The acceptance test applied to what a repository file holds.**
///
/// A recipe that reads a file reads what the file holds on the day it runs. So
/// the plan names the file and refers to its contents, and a run binds the
/// reference: the mirror is fetched from the address `up_version.txt` holds,
/// and the release is stamped with the version `version.txt` holds — two files,
/// each its own. Editing either changes the next build without the plan
/// changing, with the build configuration gone.
///
/// And the build does what its rules say, with no switch given: the one mirror
/// a rule fetches is fetched when it is absent or older than the file it is
/// made from, and not otherwise; the module cut from it follows it; the
/// committed module, whose mirror no rule fetches, stands; and a check that
/// only reads the mirror runs whether or not the imports are kept.
#[test]
fn a_plan_only_repo_reads_what_its_files_hold_when_it_runs() {
    let root = scratch("pinned");
    let (port, asked) = serve_mirrors();
    pinned_mirror_fixture(&root, &format!("http://127.0.0.1:{port}/first.owl"));
    let ont = root.join("src/ontology");
    let asked_for = || asked.lock().unwrap().clone();
    let run = |args: &[&str]| -> std::process::Output {
        bin().arg("make").args(args).arg("-C").arg(&ont).output().unwrap()
    };
    let ok = |args: &[&str]| -> String {
        let out = run(args);
        let log = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        assert!(out.status.success(), "`om make {}` failed:\n{log}", args.join(" "));
        log
    };

    // ---- the plan refers to the files, and holds nothing they said --------
    ok(&["--plan-only", "--regenerate"]);
    let plan_text = std::fs::read_to_string(root.join("owlmake.yaml")).unwrap();
    assert!(
        plan_text.contains("url: \"{file:up_version.txt}\""),
        "the mirror is fetched from what its file holds, by reference:\n{plan_text}"
    );
    assert!(
        !plan_text.contains("first.owl"),
        "the address the file held when the plan was written is in the plan:\n{plan_text}"
    );
    assert!(
        plan_text.contains("version_file: version.txt") && !plan_text.contains("1.2.3"),
        "the plan names the file the release is stamped from, and nothing of what it holds:\n{plan_text}"
    );
    assert!(
        plan_text.contains("version_iri: \"http://example.org/pin/releases/v{version}/pin.owl\"")
            && !plan_text.contains("{file:version.txt}"),
        "what the version file holds is the release version, referred to as one:\n{plan_text}"
    );
    assert!(
        plan_text.contains("mirror_inputs: [up_version.txt]"),
        "the file the mirror's rule is made from dates the mirror:\n{plan_text}"
    );
    let check = entry(&plan_text, "check_up");
    assert!(!check.contains("when:"), "a check that reads a mirror is not one of the imports:\n{check}");
    // Editing either file does not make the plan another plan.
    write(&ont.join("up_version.txt"), &format!("http://127.0.0.1:{port}/edited.owl\n"));
    write(&ont.join("version.txt"), "9.9.9\n");
    list_targets(&ont);
    assert_eq!(std::fs::read_to_string(root.join("owlmake.yaml")).unwrap(), plan_text);
    write(&ont.join("up_version.txt"), &format!("http://127.0.0.1:{port}/first.owl\n"));
    write(&ont.join("version.txt"), "1.2.3\n");

    // ---- move the build file OUT OF THE TREE ------------------------------
    let stash = scratch("pinned_stash");
    std::fs::create_dir_all(&stash).unwrap();
    std::fs::rename(ont.join("Makefile"), stash.join("Makefile")).unwrap();
    for file in ["up_version.txt", "version.txt", "pin-edit.ofn", "imports/up_terms.txt", "imports/kept_import.owl"] {
        age(&ont.join(file), 600);
    }
    let kept = std::fs::metadata(ont.join("imports/kept_import.owl")).unwrap().modified().unwrap();

    // ---- the mirror, from the address its file holds -----------------------
    ok(&["mirror/up.owl"]);
    assert_eq!(asked_for(), ["/first.owl"]);
    assert!(std::fs::read_to_string(ont.join("mirror/up.owl")).unwrap().contains("fetched from /first.owl"));
    // In place and no older than its file: not fetched again.
    ok(&["mirror/up.owl"]);
    assert_eq!(asked_for(), ["/first.owl"]);

    // ---- the checks and the release, with no switch given ------------------
    ok(&["gh"]);
    assert_eq!(asked_for(), ["/first.owl"], "a build with its mirror in place fetches nothing");
    let released = std::fs::read_to_string(ont.join("pin.owl")).unwrap();
    assert!(released.contains("fetched from /first.owl"), "the module cut from the mirror is in the release:\n{released}");
    assert!(
        released.contains("http://example.org/pin/releases/v1.2.3/pin.owl") && released.contains(">1.2.3<"),
        "the release is stamped with what version.txt holds:\n{released}"
    );
    assert_eq!(
        std::fs::metadata(ont.join("imports/kept_import.owl")).unwrap().modified().unwrap(),
        kept,
        "a committed module whose mirror no rule fetches was rebuilt"
    );
    assert!(!ont.join("mirror/kept.owl").exists());
    // The check reads the mirror; keeping the imports does not keep it from running.
    let log = ok(&["--keep", "imports", "check_up"]);
    assert!(log.contains("running target `check_up`"), "{log}");

    // ---- both files edited: the next build is another build ----------------
    for (file, seconds) in [("mirror/up.owl", 300), ("imports/up_import.owl", 200), ("pin.owl", 100)] {
        age(&ont.join(file), seconds);
    }
    write(&ont.join("up_version.txt"), &format!("http://127.0.0.1:{port}/second.owl\n"));
    write(&ont.join("version.txt"), "1.2.4\n");
    ok(&["gh"]);
    assert_eq!(asked_for(), ["/first.owl", "/second.owl"], "the mirror follows the file it is made from");
    let released = std::fs::read_to_string(ont.join("pin.owl")).unwrap();
    assert!(
        released.contains("fetched from /second.owl") && !released.contains("fetched from /first.owl"),
        "the module follows its mirror, and the release the module:\n{released}"
    );
    assert!(released.contains("http://example.org/pin/releases/v1.2.4/pin.owl"), "{released}");
    assert_eq!(
        std::fs::read_to_string(root.join("owlmake.yaml")).unwrap(),
        plan_text,
        "editing what a file holds rewrote the plan"
    );
    // A mirror the caller keeps stands, whatever its file says now.
    age(&ont.join("mirror/up.owl"), 300);
    ok(&["--keep", "mirrors", "mirror/up.owl"]);
    assert_eq!(asked_for(), ["/first.owl", "/second.owl"]);

    // ---- a file the plan reads, gone ---------------------------------------
    std::fs::remove_file(ont.join("up_version.txt")).unwrap();
    let out = run(&["check_up"]);
    let err = String::from_utf8_lossy(&out.stderr).to_string();
    assert!(
        !out.status.success()
            && err.contains("no rule to make target `up_version.txt`, needed by `mirror/up.owl`"),
        "a file the plan reads that is not there fails the build, by name:\n{err}"
    );

    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&stash);
}

/// A plan names the file its release version is read from and holds nothing it
/// said. So where the file is missing, or holds nothing, a target that uses the
/// version fails and names the file; every other target is built, the plan is
/// shown and its targets are listed; and a run may name the version itself. A
/// plan file that states a version beside the file is refused, since no run
/// would read it.
#[test]
fn a_version_file_that_gives_no_version_fails_the_targets_that_use_it() {
    let root = scratch("version_file");
    write(&root.join("version.txt"), "1.0\n");
    write(
        &root.join("Makefile"),
        "VERSION := $(shell cat version.txt)\n\
         out.txt:\n\techo \"v$(VERSION)\" > $@\n\
         note.txt:\n\techo noted > $@\n",
    );
    let run = |args: &[&str]| {
        let out = bin().arg("make").args(args).arg("-C").arg(&root).output().unwrap();
        (out.status.success(), format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)))
    };
    assert!(run(&["--plan-only", "--regenerate"]).0);
    std::fs::remove_file(root.join("Makefile")).unwrap();
    let plan = std::fs::read_to_string(root.join("owlmake.yaml")).unwrap();
    assert!(plan.contains("version_file: version.txt") && !plan.contains("1.0"), "{plan}");

    for held in [None, Some("\n")] {
        match held {
            None => std::fs::remove_file(root.join("version.txt")).unwrap(),
            Some(text) => write(&root.join("version.txt"), text),
        }
        let (ok, log) = run(&["out.txt"]);
        assert!(!ok && log.contains("target `out.txt` uses the release version"), "version.txt holds {held:?}:\n{log}");
        assert!(log.contains("version.txt") && log.contains("VERSION="), "version.txt holds {held:?}:\n{log}");
        assert!(!root.join("out.txt").exists(), "a target was written without its version:\n{log}");
        for args in [["note.txt"], ["--plan-only"], ["--list-targets"]] {
            let (ok, log) = run(&args);
            assert!(ok, "{args:?}, which uses no version, with version.txt holding {held:?}:\n{log}");
        }
        std::fs::remove_file(root.join("note.txt")).unwrap();
        let (ok, log) = run(&["out.txt", "VERSION=2.0"]);
        assert!(ok, "{log}");
        assert_eq!(std::fs::read_to_string(root.join("out.txt")).unwrap(), "v2.0\n");
        std::fs::remove_file(root.join("out.txt")).unwrap();
    }

    write(&root.join("version.txt"), "1.0\n");
    write(&root.join("owlmake.yaml"), &format!("{plan}version: \"1.0\"\n"));
    let (ok, log) = run(&["out.txt"]);
    assert!(!ok && log.contains("both a `version` and a `version_file`"), "{log}");
    let _ = std::fs::remove_dir_all(&root);
}

/// A target the configuration names with the release version is asked for by the name it
/// has in the run, and one plan builds it under each version a run names.
#[test]
fn a_target_named_with_the_release_version_is_asked_for_by_the_runs() {
    let root = scratch("version_in_a_name");
    write(
        &root.join("Makefile"),
        "VERSION ?= 3\nFOLDER := rel/$(VERSION)\n\
         $(FOLDER)/a.txt:\n\tmkdir -p $(dir $@) && echo $@ > $@\n",
    );
    let run = |args: &[&str]| {
        let out = bin().arg("make").args(args).arg("-C").arg(&root).output().unwrap();
        (out.status.success(), format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)))
    };
    let (ok, log) = run(&["rel/1.1/a.txt", "VERSION=1.1"]);
    assert!(ok, "with the build configuration in the tree:\n{log}");
    assert!(run(&["--plan-only", "--regenerate"]).0);
    std::fs::remove_file(root.join("Makefile")).unwrap();
    for (goal, args) in [("rel/3/a.txt", vec![]), ("rel/1.2/a.txt", vec!["VERSION=1.2"])] {
        let (ok, log) = run(&[&[goal], &args[..]].concat());
        assert!(ok, "{goal} {args:?}:\n{log}");
    }
    for version in ["1.1", "1.2", "3"] {
        let name = format!("rel/{version}/a.txt");
        assert_eq!(std::fs::read_to_string(root.join(&name)).unwrap(), format!("{name}\n"));
    }
    let (ok, log) = run(&["rel/4/a.txt", "VERSION=1.2"]);
    assert!(!ok && log.contains("no rule to make target `rel/4/a.txt`"), "{log}");
    let _ = std::fs::remove_dir_all(&root);
}

/// The file of a build that is all the repository's own holds what its
/// configuration says. No IRI of the ontology is made up for it, since only a
/// merged import is named after one, and the reasoner is stated by the step
/// that runs it.
#[test]
fn a_file_states_no_iri_and_no_reasoner_beside_its_steps() {
    let root = scratch("own_identity");
    write(
        &root.join("Makefile"),
        "ONT = t\nREASONER = ELK\n\
         $(ONT).owl: $(ONT)-edit.ofn\n\
         \trobot reason -i $< --reasoner $(REASONER) annotate -O http://example.org/$(ONT).owl -o $@\n",
    );
    write(
        &root.join("t-edit.ofn"),
        "Ontology(<http://example.org/t-edit.owl>\nDeclaration(Class(<http://example.org/t#A>))\n)\n",
    );
    let om = |args: &[&str]| {
        let out = bin().arg("make").args(args).arg("-C").arg(&root).output().unwrap();
        assert!(out.status.success(), "om make {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    };
    om(&["--plan-only", "--regenerate"]);
    std::fs::remove_file(root.join("Makefile")).unwrap();
    let text = std::fs::read_to_string(root.join("owlmake.yaml")).unwrap();
    let file: serde_yaml::Value = serde_yaml::from_str(&text).unwrap();
    for key in ["ontology_iri", "reasoner"] {
        assert!(file.get(key).is_none(), "the file states `{key}`:\n{text}");
    }
    assert!(text.contains("ELK") && text.contains("http://example.org/t.owl"), "{text}");
    om(&["t.owl"]);
    assert!(std::fs::read_to_string(root.join("t.owl")).unwrap().contains("http://example.org/t.owl"));
    let _ = std::fs::remove_dir_all(&root);
}

/// A repository with an edit file and no build configuration releases every
/// component file it holds. Its plan file states the folder and not the files
/// there were, so a component added after it was written is in the release and
/// one that is gone is not missed.
#[test]
fn a_component_file_added_after_the_plan_is_in_the_release() {
    let root = scratch("components");
    let ont = root.join("src/ontology");
    let ontology = |file: &str, class: &str| {
        write(
            &ont.join(file),
            &format!(
                "Ontology(<http://purl.obolibrary.org/obo/tiny/{file}>\n\
                 Declaration(Class(<http://purl.obolibrary.org/obo/{class}>))\n\
                 )\n"
            ),
        );
    };
    ontology("tiny-edit.ofn", "TINY_0000001");
    ontology("components/first.ofn", "TINY_0000002");
    let om = |args: &[&str]| {
        let out = bin().args(args).arg("-C").arg(&root).output().unwrap();
        assert!(out.status.success(), "om {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    };
    om(&["make", "--regenerate", "--plan-only"]);
    let plan = std::fs::read_to_string(root.join("owlmake.yaml")).unwrap();
    assert!(!plan.contains("first.ofn"), "the plan file names a component there was:\n{plan}");

    std::fs::remove_file(ont.join("components/first.ofn")).unwrap();
    ontology("components/second.owl", "TINY_0000003");
    om(&["make", "tiny.owl"]);
    let released = std::fs::read_to_string(ont.join("tiny.owl")).unwrap();
    assert!(released.contains("TINY_0000003"), "the component added after the plan is not released:\n{released}");
    assert!(!released.contains("TINY_0000002"), "a component that is gone is released:\n{released}");
    assert_eq!(plan, std::fs::read_to_string(root.join("owlmake.yaml")).unwrap(), "the build rewrote the plan file");
    let _ = std::fs::remove_dir_all(&root);
}

/// What an edit file imports, and where the catalog says each import is, are a
/// curator's to edit. A repository with an edit file and no build configuration
/// has neither in its plan file: an import added after it was written is in the
/// release, and one whose file is not there fails the build by its name.
#[test]
fn an_import_added_to_the_edit_file_after_the_plan_is_in_the_release() {
    let root = scratch("edit_imports");
    let ont = root.join("src/ontology");
    let holding = |modules: &[&str]| {
        let iri = |m: &str| format!("http://purl.obolibrary.org/obo/tiny/{m}.owl");
        let class = |id: &str| format!("Declaration(Class(<http://purl.obolibrary.org/obo/{id}_0000001>))");
        let imports: String = modules.iter().map(|m| format!("Import(<{}>)\n", iri(m))).collect();
        write(
            &ont.join("tiny-edit.ofn"),
            &format!("Ontology(<http://purl.obolibrary.org/obo/tiny.owl>\n{imports}{}\n)\n", class("TINY")),
        );
        let entries: String =
            modules.iter().map(|m| format!("  <uri name=\"{}\" uri=\"modules/{m}.ofn\"/>\n", iri(m))).collect();
        write(
            &ont.join("catalog-v001.xml"),
            &format!("<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n{entries}</catalog>\n"),
        );
        for m in modules {
            write(&ont.join(format!("modules/{m}.ofn")), &format!("Ontology(<{}>\n{}\n)\n", iri(m), class(m)));
        }
    };
    let om = |args: &[&str]| {
        let out = bin().args(args).arg("-C").arg(&root).output().unwrap();
        (out.status.success(), String::from_utf8_lossy(&out.stderr).into_owned())
    };
    holding(&["ONE"]);
    let (ok, said) = om(&["make", "--regenerate", "--plan-only"]);
    assert!(ok, "{said}");
    let plan = std::fs::read_to_string(root.join("owlmake.yaml")).unwrap();
    assert!(!plan.contains("ONE") && !plan.contains("imports:"), "the plan names what the edit file imports:\n{plan}");

    holding(&["ONE", "TWO"]);
    let (ok, said) = om(&["make", "tiny.owl"]);
    assert!(ok, "{said}");
    let released = std::fs::read_to_string(ont.join("tiny.owl")).unwrap();
    for class in ["TINY_0000001", "ONE_0000001", "TWO_0000001"] {
        assert!(released.contains(class), "the release lacks {class}:\n{released}");
    }

    std::fs::remove_file(ont.join("tiny.owl")).unwrap();
    std::fs::remove_file(ont.join("modules/TWO.ofn")).unwrap();
    let (ok, said) = om(&["make", "tiny.owl"]);
    assert!(!ok && said.contains("tiny/TWO.owl") && !ont.join("tiny.owl").exists(), "{said}");
    let _ = std::fs::remove_dir_all(&root);
}

/// A configuration names a component by its file name, and the file is the one
/// in `components/`. The plan names it there whether or not it is there yet,
/// and whatever file of that name stands elsewhere.
#[test]
fn a_declared_component_is_named_whatever_files_there_are() {
    let root = scratch("declared-component");
    let ont = root.join("src/ontology");
    write(&ont.join("tiny-edit.ofn"), "Ontology(<http://purl.obolibrary.org/obo/tiny.owl>)\n");
    write(&ont.join("tiny-odk.yaml"), "id: tiny\ncomponents:\n  products:\n    - filename: made.owl\n");
    let plan = || {
        let out = bin().args(["make", "--regenerate", "--plan-only", "-C"]).arg(&root).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        std::fs::read_to_string(root.join("owlmake.yaml")).unwrap()
    };
    let absent = plan();
    assert!(absent.contains("components/made.owl"), "{absent}");
    let component = "Ontology(<http://purl.obolibrary.org/obo/tiny/made.owl>)\n";
    write(&ont.join("made.owl"), component);
    assert_eq!(plan(), absent, "the plan changed with a file beside the edit file");
    write(&ont.join("components/made.owl"), component);
    assert_eq!(plan(), absent, "the plan changed with the component");
    let _ = std::fs::remove_dir_all(&root);
}

/// A `mint` command that names no ID-range file draws from the one file named
/// `*-idranges.owl` beside the edit file, whatever there was when the plan was
/// written: the plan states the pattern, and a run where it names no file, or
/// more than one, fails and says so.
#[test]
fn mint_draws_from_the_id_range_file_there_is_when_it_runs() {
    let root = scratch("id-ranges");
    let ranges = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/plan-time/id-range-file-added-after-the-plan");
    let ont = root.join("src/ontology");
    std::fs::create_dir_all(&ont).unwrap();
    std::fs::copy(ranges.join("tree/Makefile"), ont.join("Makefile")).unwrap();
    std::fs::copy(ranges.join("tree/t-edit.ofn"), ont.join("t-edit.ofn")).unwrap();
    std::fs::copy(ranges.join("world/t-idranges.owl"), ont.join("before-idranges.owl")).unwrap();
    let om = |args: &[&str]| {
        let out = bin().args(args).arg("-C").arg(&root).output().unwrap();
        (out.status.success(), String::from_utf8_lossy(&out.stderr).into_owned())
    };
    let (ok, said) = om(&["make", "--regenerate", "--plan-only"]);
    assert!(ok, "{said}");
    std::fs::remove_file(ont.join("Makefile")).unwrap();

    std::fs::remove_file(ont.join("before-idranges.owl")).unwrap();
    let (ok, said) = om(&["make", "out.ofn"]);
    assert!(!ok && said.contains("no ID-range file to draw from"), "minted with no ID-range file:\n{said}");

    std::fs::copy(ranges.join("world/t-idranges.owl"), ont.join("t-idranges.owl")).unwrap();
    std::fs::copy(ranges.join("world/t-idranges.owl"), ont.join("other-idranges.owl")).unwrap();
    let (ok, said) = om(&["make", "out.ofn"]);
    assert!(
        !ok && said.contains("more than one ID-range file") && said.contains("other-idranges.owl, t-idranges.owl"),
        "minted from one of two ID-range files:\n{said}"
    );

    std::fs::remove_file(ont.join("other-idranges.owl")).unwrap();
    let (ok, said) = om(&["make", "out.ofn"]);
    assert!(ok, "{said}");
    let minted = std::fs::read_to_string(ont.join("out.ofn")).unwrap();
    assert!(minted.contains("T_0000100") && !minted.contains("T_9990001"), "{minted}");
    let _ = std::fs::remove_dir_all(&root);
}

/// A Makefile that sets no `ONT`, in a repository with no ODK configuration,
/// builds without an ontology id, and so does its plan: the plan records no `id`,
/// names no product after one, and builds what the Makefile's rules and default
/// goal build. A target the Makefile does not define is refused as unknown. With
/// the Makefile gone, the file alone lists, plans and builds the same. The
/// built-in rules name the ontology's products after its id, so a file that uses
/// them and names no `id` is refused, naming the file's `id`.
#[test]
fn a_build_with_no_ontology_id_plans_and_runs_without_one() {
    let root = scratch("no_ont");
    write(
        &root.join("source.ofn"),
        "Prefix(:=<http://example.org/slim/>)\n\
         Ontology(<http://example.org/source.owl>\n\
         Declaration(Class(<http://example.org/slim/SLIM_0000001>))\n\
         )\n",
    );
    write(
        &root.join("Makefile"),
        "ROBOT = robot\n\
         \n\
         slim.owl: source.ofn\n\
         \t$(ROBOT) convert -i $< -o $@\n\
         \n\
         slim.ofn: slim.owl\n\
         \t$(ROBOT) convert -i $< -o $@\n\
         \n\
         all: slim.owl slim.ofn\n",
    );
    let om = |args: &[&str]| bin().args(["make"]).args(args).arg("-C").arg(&root).output().unwrap();
    let err = |out: &std::process::Output| String::from_utf8_lossy(&out.stderr).to_string();

    let out = om(&["--plan-only", "--regenerate"]);
    assert!(out.status.success(), "a build with no ontology id did not plan:\n{}", err(&out));
    let plan = std::fs::read_to_string(root.join("owlmake.yaml")).unwrap();
    assert!(!plan.lines().any(|l| l.starts_with("id:")), "the plan invents an ontology id:\n{plan}");
    assert!(plan.contains("use_builtin_rules: false"), "the plan is not the repository's own build:\n{plan}");
    assert!(!plan.contains("artefact: true"), "the plan names a release product with no id to name it:\n{plan}");

    // A target the Makefile does not define is unknown, with or without an id.
    let out = om(&["obo"]);
    assert!(
        !out.status.success() && err(&out).contains("no rule to make target `obo`"),
        "`obo` names no rule of this build:\n{}",
        err(&out)
    );

    // So are the names that refresh and build the imports of a standard
    // build: this build defines none of them.
    for name in ["refresh-imports", "no-mirror-refresh-imports", "refresh-imports-excluding-large", "all_imports"] {
        let out = om(&[name]);
        assert!(
            !out.status.success() && err(&out).contains(&format!("no rule to make target `{name}`")),
            "`{name}` names no rule of this build:\n{}",
            err(&out)
        );
    }

    // With the Makefile gone, the file alone lists, plans and builds the same:
    // the default goal, then `all`.
    let stash = scratch("no_ont_stash");
    std::fs::create_dir_all(&stash).unwrap();
    std::fs::rename(root.join("Makefile"), stash.join("Makefile")).unwrap();
    let out = om(&["--list-targets"]);
    let listed = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(out.status.success(), "the file alone did not list its targets:\n{}", err(&out));
    for t in ["all", "slim.owl", "slim.ofn"] {
        assert!(listed.lines().any(|l| l.trim() == t), "`{t}` is not listed:\n{listed}");
    }
    let out = om(&["--plan-only"]);
    assert!(out.status.success(), "the file alone did not plan:\n{}", err(&out));
    assert_eq!(std::fs::read_to_string(root.join("owlmake.yaml")).unwrap(), plan, "the file planned differently");
    let out = om(&[]);
    assert!(
        out.status.success() && root.join("slim.owl").is_file() && !root.join("slim.ofn").exists(),
        "the bare build did not build the default goal alone:\n{}",
        err(&out)
    );
    let out = om(&["all"]);
    assert!(
        out.status.success() && root.join("slim.ofn").is_file(),
        "`all` did not build its prerequisites:\n{}",
        err(&out)
    );

    // A file that uses the built-in rules and names no `id` is refused by name.
    let builtin = scratch("no_ont_builtin");
    write(&builtin.join("owlmake.yaml"), "export_formats: [owl]\n");
    let out = bin().args(["make", "--plan-only", "-C"]).arg(&builtin).output().unwrap();
    assert!(
        !out.status.success() && err(&out).contains("owlmake.yaml") && err(&out).contains("the file names no `id`"),
        "a file using the built-in rules without `id` must be refused:\n{}",
        err(&out)
    );

    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&stash);
    let _ = std::fs::remove_dir_all(&builtin);
}

/// A build with one job runs its targets in the sequence GNU make runs them
/// in: the goals in the order given, each after what it needs, in the order it
/// lists them. `zeta` and `alpha` both append to one log and share a
/// prerequisite, so the sequence is what the log holds. It is the same with
/// the Makefile, from the file alone, and from the file with its targets
/// listed in the opposite order: where a target stands in the file decides
/// nothing.
#[test]
fn a_build_runs_in_the_sequence_of_its_goals_and_needs() {
    // What `make all` runs for this Makefile (GNU Make 4.3), one recipe a line.
    const SEQUENCE: [&str; 6] = ["late", "mid", "shared", "zeta", "beta", "alpha"];
    let root = scratch("sequence");
    let said = |name: &str| format!("\techo {name} >> log.txt\n");
    write(
        &root.join("Makefile"),
        &format!(
            "all: zeta alpha report.txt\n\n\
             zeta: mid shared\n{}\n\
             alpha: shared beta\n{}\n\
             beta:\n{}\n\
             mid: late\n{}\n\
             late:\n{}\n\
             shared:\n{}\n\
             report.txt: alpha\n\tcp log.txt report.txt\n\n\
             extra: beta\n{}\n\
             .PHONY: all zeta alpha beta mid late shared extra\n",
            said("zeta"),
            said("alpha"),
            said("beta"),
            said("mid"),
            said("late"),
            said("shared"),
            said("extra"),
        ),
    );
    // Where GNU make is installed, it is asked: the sequence above is its own.
    if let Ok(out) = Command::new("make").args(["-n", "all", "-C"]).arg(&root).output() {
        if out.status.success() {
            let ran: Vec<String> = String::from_utf8_lossy(&out.stdout)
                .lines()
                .filter_map(|l| l.strip_prefix("echo ").and_then(|l| l.split_whitespace().next()).map(str::to_string))
                .collect();
            assert_eq!(ran, SEQUENCE, "GNU make runs another sequence than the one recorded here");
        }
    }
    let om = |args: &[&str]| bin().args(["make"]).args(args).arg("-C").arg(&root).output().unwrap();
    let err = |out: &std::process::Output| String::from_utf8_lossy(&out.stderr).to_string();
    let ran = |how: &str| {
        let _ = std::fs::remove_file(root.join("log.txt"));
        let _ = std::fs::remove_file(root.join("report.txt"));
        let out = om(&[]);
        assert!(out.status.success(), "{how}: the build failed:\n{}", err(&out));
        let log = std::fs::read_to_string(root.join("log.txt")).unwrap();
        assert_eq!(log.lines().collect::<Vec<_>>(), SEQUENCE, "{how}: the build ran in another sequence");
        assert_eq!(std::fs::read_to_string(root.join("report.txt")).unwrap(), log, "{how}: the report was not last");
    };

    let out = om(&["--plan-only", "--regenerate"]);
    assert!(out.status.success(), "the build did not plan:\n{}", err(&out));
    ran("with the Makefile");

    let stash = scratch("sequence_stash");
    std::fs::create_dir_all(&stash).unwrap();
    std::fs::rename(root.join("Makefile"), stash.join("Makefile")).unwrap();
    ran("from the file alone");

    // The same file with its targets listed the other way round.
    let file = root.join("owlmake.yaml");
    let mut stated: serde_yaml::Value = serde_yaml::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    let targets = stated.get_mut("targets").and_then(|t| t.as_sequence_mut()).expect("the file states its targets");
    assert!(targets.len() > 1, "the file states too few targets to reorder");
    targets.reverse();
    std::fs::write(&file, serde_yaml::to_string(&stated).unwrap()).unwrap();
    ran("from the file with its targets reversed");

    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&stash);
}

/// Give every file under `dir` the modification time `at`.
fn dated(dir: &Path, at: std::time::SystemTime) {
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            dated(&path, at);
        } else {
            let file = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
            file.set_times(std::fs::FileTimes::new().set_modified(at)).unwrap();
        }
    }
}

/// EFO's import chain in small, laid out afresh at `root`, with `plan` as its
/// `owlmake.yaml` where one is given.
///
/// Each module is filtered from a ⊥-module (`imports/<id>_bot.owl`) extracted
/// from its mirror, over a term list made from two sources. `b`'s module and
/// term list are committed, as most of EFO's are; `a`'s are not, and a rule
/// fetches `a`'s mirror, as EFO's for MONDO does. The edit file declares its
/// imports in another order than `IMPORTS` lists them. `qc/b_terms.txt` is made
/// from a mirror, and only `foreign` asks for it. Every recipe adds the name of
/// its target to `log.txt`, and every file has one modification time, so
/// nothing is out of date but what a run asks to be rebuilt.
fn efo_imports_fixture(root: &Path, plan: Option<&str>) {
    let _ = std::fs::remove_dir_all(root);
    let ont = root.join("src/ontology");
    write(
        &ont.join("Makefile"),
        "ONT = x\n\
         SRC = x-edit.ofn\n\
         ROBOT = robot\n\
         BASE = http://example.org/x\n\
         IMPORTS = b a\n\
         IMPORTS_OWL = $(patsubst %, imports/%_import.owl,$(IMPORTS)) $(patsubst %, imports/%_terms.txt,$(IMPORTS))\n\
         \n\
         all: all_imports comp.owl release\n\
         \n\
         release: x.owl\n\
         \n\
         foreign: qc/b_terms.txt\n\
         \n\
         all_imports: $(IMPORTS_OWL)\n\
         \n\
         mirror/a.owl: a_mirror_version.txt\n\
         \tmkdir -p mirror\n\
         \tcurl -sfL `cat $<` -o $@\n\
         \n\
         imports/%_terms.txt: iri_dependencies/%_terms.txt iri_dependencies/relations.txt\n\
         \tcat $^ | sort | uniq > $@\n\
         \tsed -n '1s|.*|$@|p' $@ >> log.txt\n\
         \n\
         imports/%_bot.owl: mirror/%.owl imports/%_terms.txt\n\
         \t$(ROBOT) extract -i $< -T imports/$*_terms.txt --method BOT -O $(BASE)/$@ -o $@\n\
         \techo $@ >> log.txt\n\
         \n\
         imports/%_import.owl: imports/%_bot.owl imports/%_terms.txt $(SRC)\n\
         \t$(ROBOT) filter -i $< --term-file imports/$*_terms.txt --select \"annotations ontology anonymous self\" --trim true --signature true -O $(BASE)/$@ -o $@\n\
         \techo $@ >> log.txt\n\
         .PRECIOUS: imports/%_import.owl\n\
         \n\
         qc/%_terms.txt: mirror/%.owl\n\
         \tmkdir -p qc\n\
         \t$(ROBOT) query --input $< --select terms.sparql $@\n\
         \techo $@ >> log.txt\n\
         \n\
         comp.owl: $(SRC)\n\
         \t$(ROBOT) merge -i $< annotate --ontology-iri $(BASE)/comp.owl -o $@\n\
         \techo $@ >> log.txt\n\
         \n\
         x.owl: $(SRC)\n\
         \t$(ROBOT) merge -i $< annotate --ontology-iri $(BASE)/x.owl -o $@\n\
         \techo $@ >> log.txt\n",
    );
    for id in ["a", "b"] {
        write(
            &ont.join(format!("mirror/{id}.owl")),
            &format!(
                "Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\n\
                 Ontology(<http://example.org/{id}.owl>\n\
                 Declaration(Class(<http://example.org/{id}/1>))\n\
                 AnnotationAssertion(rdfs:label <http://example.org/{id}/1> \"{id} one\")\n\
                 )\n"
            ),
        );
        write(&ont.join(format!("iri_dependencies/{id}_terms.txt")), &format!("http://example.org/{id}/1\n"));
    }
    write(&ont.join("iri_dependencies/relations.txt"), "http://purl.obolibrary.org/obo/BFO_0000050\n");
    write(&ont.join("a_mirror_version.txt"), "http://example.org/a.owl\n");
    write(&ont.join("imports/b_terms.txt"), "http://example.org/b/1\nhttp://purl.obolibrary.org/obo/BFO_0000050\n");
    write(
        &ont.join("imports/b_import.owl"),
        "Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\n\
         Ontology(<http://example.org/x/imports/b_import.owl>\n\
         Declaration(Class(<http://example.org/b/1>))\n\
         )\n",
    );
    write(
        &ont.join("x-edit.ofn"),
        "Prefix(:=<http://example.org/x/>)\n\
         Ontology(<http://example.org/x-edit.owl>\n\
         Import(<http://example.org/x/imports/a_import.owl>)\n\
         Import(<http://example.org/x/imports/b_import.owl>)\n\
         Declaration(Class(<http://example.org/x/9>))\n\
         )\n",
    );
    write(
        &ont.join("catalog-v001.xml"),
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n\
         <catalog prefer=\"public\" xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n\
         \x20 <uri name=\"http://example.org/x/imports/a_import.owl\" uri=\"imports/a_import.owl\"/>\n\
         \x20 <uri name=\"http://example.org/x/imports/b_import.owl\" uri=\"imports/b_import.owl\"/>\n\
         </catalog>\n",
    );
    write(&ont.join("terms.sparql"), "SELECT ?s WHERE { ?s a <http://www.w3.org/2002/07/owl#Class> }\n");
    if let Some(plan) = plan {
        write(&root.join("owlmake.yaml"), plan);
    }
    dated(root, std::time::SystemTime::now() - std::time::Duration::from_secs(3600));
}

/// `--rebuild imports` makes what GNU make makes once the imports' mirrors are
/// new, in the sequence make makes it in, with the Makefile and from the file
/// alone (EFO, #171): each import module after what it is made from, in the
/// order the configuration lists the imports; each ⊥-module once, by the
/// module's own pipeline, just before its module; a term list made from files
/// nothing changed left as it is, though a file of the same name in another
/// directory is made from a mirror; and no member of the imports group that
/// nothing the run builds needs, nor a module that only the edit file's imports name. A
/// file that states each module once, by its pipeline alone, rebuilds the same way.
#[test]
fn a_rebuild_of_the_imports_makes_what_make_makes_in_its_sequence() {
    // What GNU Make 4.3 makes for each goal with both mirrors new (`make -W
    // mirror/a.owl -W mirror/b.owl GOAL`), one target a line.
    const ALL: [&str; 7] = [
        "imports/b_bot.owl",
        "imports/b_import.owl",
        "imports/a_terms.txt",
        "imports/a_bot.owl",
        "imports/a_import.owl",
        "comp.owl",
        "x.owl",
    ];
    const ALL_IMPORTS: [&str; 5] =
        ["imports/b_bot.owl", "imports/b_import.owl", "imports/a_terms.txt", "imports/a_bot.owl", "imports/a_import.owl"];
    const FOREIGN: [&str; 1] = ["qc/b_terms.txt"];
    let cases: [(&[&str], &[&str]); 4] =
        [(&[], &ALL), (&["all_imports"], &ALL_IMPORTS), (&["foreign"], &FOREIGN), (&["release"], &["x.owl"])];
    let root = scratch("efo_imports");
    let ont = root.join("src/ontology");

    // Where GNU make is installed, it is asked: the sequences above are its own.
    let logged_name = |line: &str| -> Option<String> {
        let command = line.strip_suffix(" >> log.txt")?;
        if let Some(name) = command.strip_prefix("echo ") {
            return Some(name.to_string());
        }
        command.strip_prefix("sed -n '1s|.*|")?.split('|').next().map(str::to_string)
    };
    for (goals, expected) in cases {
        efo_imports_fixture(&root, None);
        let asked = Command::new("make")
            .args(["-n", "-W", "mirror/a.owl", "-W", "mirror/b.owl"])
            .args(goals)
            .arg("-C")
            .arg(&ont)
            .output();
        if let Ok(out) = asked {
            if out.status.success() {
                let made: Vec<String> = String::from_utf8_lossy(&out.stdout).lines().filter_map(logged_name).collect();
                assert_eq!(made, expected, "GNU make makes another sequence for {goals:?} than the one recorded here");
            }
        }
    }

    efo_imports_fixture(&root, None);
    let out = bin().args(["make", "--plan-only", "--regenerate", "-C"]).arg(&ont).output().unwrap();
    assert!(out.status.success(), "the build did not plan:\n{}", String::from_utf8_lossy(&out.stderr));
    let plan = std::fs::read_to_string(root.join("owlmake.yaml")).unwrap();

    let rebuilt = |how: &str, plan: &str, goals: &[&str]| -> Vec<String> {
        efo_imports_fixture(&root, Some(plan));
        if how != "with the Makefile" {
            std::fs::remove_file(ont.join("Makefile")).unwrap();
        }
        // What no rule names the edit file reads as it stands, so it has to be there.
        if goals == ["release"] {
            write(&ont.join("imports/a_import.owl"), "Ontology(<http://example.org/x/imports/a_import.owl>)\n");
        }
        let out = bin().args(["make", "--rebuild", "imports"]).args(goals).arg("-C").arg(&ont).output().unwrap();
        let asked = format!("{how}, `om make --rebuild imports {}`", goals.join(" "));
        assert!(out.status.success(), "{asked} failed:\n{}", String::from_utf8_lossy(&out.stderr));
        let made: Vec<String> =
            std::fs::read_to_string(ont.join("log.txt")).unwrap_or_default().lines().map(str::to_string).collect();
        for name in &made {
            let times = made.iter().filter(|m| *m == name).count();
            assert_eq!(times, 1, "{asked} made `{name}` {times} times, where make makes it once: {made:?}");
        }
        assert!(
            !made.iter().any(|m| m == "imports/b_terms.txt"),
            "{asked} made `imports/b_terms.txt` again, from lists nothing changed: it is not \
             `qc/b_terms.txt`, the file of that name the imports group holds: {made:?}"
        );
        if goals.is_empty() {
            assert!(
                !made.iter().any(|m| m == "qc/b_terms.txt"),
                "{asked} made `qc/b_terms.txt`, a member of the imports group nothing the build needs: {made:?}"
            );
        }
        made
    };
    for how in ["with the Makefile", "from the file alone"] {
        for (goals, expected) in cases {
            let made = rebuilt(how, &plan, goals);
            assert_eq!(made, expected, "{how}, `om make --rebuild imports {}` makes another sequence than make", goals.join(" "));
        }
    }

    // The file with the modules' rules taken out: each module is made by its
    // product's pipeline alone, which names the term list it reads, and that
    // list is made before it is read: the sequence is make's.
    let mut stated: serde_yaml::Value = serde_yaml::from_str(&plan).unwrap();
    let targets = stated.get_mut("targets").and_then(|t| t.as_sequence_mut()).expect("the file states its targets");
    let stated_targets = targets.len();
    targets.retain(|t| {
        let name = t.get("target").or_else(|| t.get("as").and_then(|a| a.get("target"))).and_then(|n| n.as_str());
        !name.unwrap_or_default().ends_with("_import.owl")
    });
    assert!(targets.len() < stated_targets, "the file states no rule for the modules to take out:\n{plan}");
    let by_pipelines = serde_yaml::to_string(&stated).unwrap();
    let made = rebuilt("from the file with the modules' rules taken out", &by_pipelines, &[]);
    assert_eq!(made, ALL, "from the file with the modules' rules taken out, `om make --rebuild imports` makes another sequence");

    let _ = std::fs::remove_dir_all(&root);
}

/// The files a run of `efo_imports_fixture` made, by the log its recipes keep,
/// for one goal: what GNU make makes where it is installed, or `None` where it
/// stops or is not there.
fn made_by_gnu_make(ont: &Path, goal: &str) -> Option<Vec<String>> {
    let out = Command::new("make").arg("-n").args(goal.split(' ')).arg("-C").arg(ont).output().ok()?;
    let name = |line: &str| -> Option<String> {
        let command = line.strip_suffix(" >> log.txt")?;
        if let Some(name) = command.strip_prefix("echo ") {
            return Some(name.to_string());
        }
        command.strip_prefix("sed -n '1s|.*|")?.split('|').next().map(str::to_string)
    };
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).lines().filter_map(name).collect())
}

/// A target that opens the edit file reads the import modules that are on
/// disk as they stand, however old they are: it is made from what its rule
/// names, which is the edit file alone, so nothing rebuilds a module or fetches
/// a mirror on its behalf (EFO's `allocate-definitive-ids`, #189). `comp.owl` is
/// that target here, and `a`'s module is older than the lists its term list is
/// made from, with no mirror on disk to make it again from.
#[test]
fn a_target_that_reads_the_edit_file_leaves_the_import_modules_on_disk_alone() {
    let root = scratch("closure_reads");
    let ont = root.join("src/ontology");
    let module = "Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\n\
                  Ontology(<http://example.org/x/imports/a_import.owl>\n\
                  Declaration(Class(<http://example.org/a/committed>))\n\
                  )\n";
    let laid_out = |plan: Option<&str>| {
        efo_imports_fixture(&root, plan);
        std::fs::remove_file(ont.join("mirror/a.owl")).unwrap();
        write(&ont.join("imports/a_import.owl"), module);
        dated(&root, std::time::SystemTime::now() - std::time::Duration::from_secs(3600));
        write(&ont.join("iri_dependencies/a_terms.txt"), "http://example.org/a/1\n");
    };
    laid_out(None);
    let out = bin().args(["make", "--plan-only", "--regenerate", "-C"]).arg(&ont).output().unwrap();
    assert!(out.status.success(), "the build did not plan:\n{}", String::from_utf8_lossy(&out.stderr));
    let plan = std::fs::read_to_string(root.join("owlmake.yaml")).unwrap();
    if let Some(made) = made_by_gnu_make(&ont, "comp.owl") {
        assert_eq!(made, ["comp.owl"], "GNU make makes something else for `comp.owl` than the one target");
    }
    for how in ["with the Makefile", "from the file alone"] {
        for jobs in ["1", "2"] {
            laid_out(Some(&plan));
            if how != "with the Makefile" {
                std::fs::remove_file(ont.join("Makefile")).unwrap();
            }
            let out = bin().args(["make", "comp.owl", "-j", jobs, "-C"]).arg(&ont).output().unwrap();
            let said = String::from_utf8_lossy(&out.stderr);
            assert!(out.status.success(), "{how}, -j {jobs}: `om make comp.owl` failed:\n{said}");
            let made = std::fs::read_to_string(ont.join("log.txt")).unwrap_or_default();
            assert_eq!(made, "comp.owl\n", "{how}, -j {jobs}: `om make comp.owl` made more than its target:\n{said}");
            assert_eq!(std::fs::read_to_string(ont.join("imports/a_import.owl")).unwrap(), module, "{how}");
            assert!(!ont.join("mirror/a.owl").exists(), "{how}: `om make comp.owl` fetched a mirror");
            let built = std::fs::read_to_string(ont.join("comp.owl")).unwrap();
            assert!(built.contains("http://example.org/a/committed"), "{how}: the module on disk was not read:\n{built}");
        }
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// An import module, named or reached through `all_imports`, is made again
/// when it is out of date, as any file target is, and never from a mirror
/// that is not on disk and that no rule of the build makes. EFO's
/// `get_mirrors.sh` fetches thirteen such mirrors and no target runs it, so a
/// checkout has their modules and not the mirrors: GNU make finds nothing to do
/// for the modules, and they stand. A table made from such a mirror stands the
/// same way. `--rebuild imports` is what asks for them.
#[test]
fn a_module_is_not_made_again_from_a_mirror_no_rule_fetches() {
    let root = scratch("ruleless_mirror");
    let ont = root.join("src/ontology");
    let hour = std::time::Duration::from_secs(3600);
    // What the tree holds of `b`: its mirror absent, older than the module or
    // newer than it.
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Mirror {
        Absent,
        Older,
        Newer,
    }
    let laid_out = |plan: Option<&str>, mirror: Mirror| {
        efo_imports_fixture(&root, plan);
        // An address nothing answers at: a run that fetches the mirror fails.
        write(&ont.join("get_mirrors.sh"), "#!/bin/bash\ncurl -L http://127.0.0.1:9/b.owl > mirror/b.owl\n");
        write(&ont.join("qc/b_terms.txt"), "committed\n");
        dated(&root, std::time::SystemTime::now() - hour);
        let path = ont.join("mirror/b.owl");
        match mirror {
            Mirror::Absent => std::fs::remove_file(&path).unwrap(),
            Mirror::Older => {}
            // Written again as it was, and so newer than everything else.
            Mirror::Newer => std::fs::write(&path, std::fs::read(&path).unwrap()).unwrap(),
        }
    };
    laid_out(None, Mirror::Absent);
    let out = bin().args(["make", "--plan-only", "--regenerate", "-C"]).arg(&ont).output().unwrap();
    assert!(out.status.success(), "the build did not plan:\n{}", String::from_utf8_lossy(&out.stderr));
    let plan = std::fs::read_to_string(root.join("owlmake.yaml")).unwrap();

    const A: [&str; 3] = ["imports/a_terms.txt", "imports/a_bot.owl", "imports/a_import.owl"];
    const B: [&str; 2] = ["imports/b_bot.owl", "imports/b_import.owl"];
    let cases: [(&str, Mirror, Vec<&str>); 8] = [
        ("imports/b_import.owl", Mirror::Absent, vec![]),
        ("imports/b_import.owl", Mirror::Older, vec![]),
        ("imports/b_import.owl", Mirror::Newer, B.to_vec()),
        ("all_imports", Mirror::Absent, A.to_vec()),
        ("all_imports", Mirror::Older, A.to_vec()),
        ("all_imports", Mirror::Newer, [&B[..], &A[..]].concat()),
        ("qc/b_terms.txt", Mirror::Absent, vec![]),
        ("qc/b_terms.txt", Mirror::Newer, vec!["qc/b_terms.txt"]),
    ];
    for (goal, mirror, expected) in &cases {
        laid_out(None, *mirror);
        if let Some(made) = made_by_gnu_make(&ont, goal) {
            assert_eq!(&made, expected, "GNU make makes something else for `{goal}` with the mirror {mirror:?}");
        }
        for how in ["with the Makefile", "from the file alone"] {
            laid_out(Some(&plan), *mirror);
            if how != "with the Makefile" {
                std::fs::remove_file(ont.join("Makefile")).unwrap();
            }
            let out = bin().args(["make", goal, "-C"]).arg(&ont).output().unwrap();
            let said = String::from_utf8_lossy(&out.stderr);
            assert!(out.status.success(), "{how}, mirror {mirror:?}: `om make {goal}` failed:\n{said}");
            let made = std::fs::read_to_string(ont.join("log.txt")).unwrap_or_default();
            assert_eq!(&made.lines().collect::<Vec<_>>(), expected, "{how}, mirror {mirror:?}: `om make {goal}`\n{said}");
        }
    }

    // Asked to rebuild the group, a module that is up to date is made again.
    laid_out(Some(&plan), Mirror::Older);
    let out = bin().args(["make", "imports/b_import.owl", "--rebuild", "imports", "-C"]).arg(&ont).output().unwrap();
    assert!(out.status.success(), "`--rebuild imports` failed:\n{}", String::from_utf8_lossy(&out.stderr));
    let made = std::fs::read_to_string(ont.join("log.txt")).unwrap_or_default();
    assert_eq!(made.lines().collect::<Vec<_>>(), B, "`--rebuild imports` did not make the module again");
    let _ = std::fs::remove_dir_all(&root);
}

/// EFO's imports in small, laid out afresh at `root`: every way its Makefile
/// makes a module, a ⊥-module or a table from a mirror that no rule makes.
///
/// A script no target runs (`get_mirrors.sh`) fetches every mirror but
/// `pinned`'s, whose rule fetches it. `pat` and `new` are made by the pattern
/// rules alone, and only `pat`'s module is committed; `own` has a rule of its own
/// that names its mirror, and `bot` one that names its ⊥-module; `used` is made
/// by the pattern rules, and another rule names its ⊥-module. `there` lists what
/// is on disk besides: files newer than everything else.
fn ruleless_mirrors_fixture(root: &Path, plan: Option<&str>, there: &[&str]) {
    let _ = std::fs::remove_dir_all(root);
    let ont = root.join("src/ontology");
    write(
        &ont.join("Makefile"),
        "ONT = x\n\
         SRC = x-edit.ofn\n\
         ROBOT = robot\n\
         BASE = http://example.org/x\n\
         IMPORTS = pat new own bot used pinned\n\
         \n\
         all: all_imports after.txt\n\
         \n\
         tables: qc/own_terms.txt after.txt\n\
         \n\
         after.txt: $(SRC)\n\
         \tcp $< $@\n\
         \techo $@ >> log.txt\n\
         \n\
         all_imports: $(patsubst %, imports/%_import.owl,$(IMPORTS))\n\
         \n\
         mirror/pinned.owl: pinned_version.txt\n\
         \tmkdir -p mirror\n\
         \tcurl -sfL `cat $<` -o $@\n\
         \n\
         imports/%_terms.txt: lists/%.txt\n\
         \tcat $^ | sort | uniq > $@\n\
         \tsed -n '1s|.*|$@|p' $@ >> log.txt\n\
         \n\
         imports/%_bot.owl: mirror/%.owl imports/%_terms.txt\n\
         \t$(ROBOT) extract -i $< -T imports/$*_terms.txt --method BOT -O $(BASE)/$@ -o $@\n\
         \techo $@ >> log.txt\n\
         \n\
         imports/%_import.owl: imports/%_bot.owl imports/%_terms.txt $(SRC)\n\
         \t$(ROBOT) filter -i $< --term-file imports/$*_terms.txt --select \"annotations self\" -O $(BASE)/$@ -o $@\n\
         \techo $@ >> log.txt\n\
         .PRECIOUS: imports/%_import.owl\n\
         \n\
         imports/own_import.owl: mirror/own.owl imports/own_terms.txt $(SRC)\n\
         \t$(ROBOT) extract -i $< -T imports/own_terms.txt --method BOT -O $(BASE)/$@ -o $@\n\
         \techo $@ >> log.txt\n\
         \n\
         imports/bot_import.owl: imports/bot_bot.owl imports/bot_terms.txt $(SRC)\n\
         \t$(ROBOT) filter -i $< --term-file imports/bot_terms.txt --term RO:0000052 --select \"annotations self\" -O $(BASE)/$@ -o $@\n\
         \techo $@ >> log.txt\n\
         \n\
         used.txt: imports/used_bot.owl\n\
         \t$(ROBOT) query --input $< --select terms.sparql $@\n\
         \techo $@ >> log.txt\n\
         \n\
         qc/%_terms.txt: mirror/%.owl\n\
         \t$(ROBOT) query --input $< --select terms.sparql $@\n\
         \techo $@ >> log.txt\n",
    );
    let ontology = |iri: &str, id: &str| {
        format!(
            "Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\n\
             Ontology(<http://example.org/{iri}>\n\
             Declaration(Class(<http://example.org/{id}/1>))\n\
             AnnotationAssertion(rdfs:label <http://example.org/{id}/1> \"{id} one\")\n\
             )\n"
        )
    };
    let mut script = String::from("#!/bin/bash\nmkdir -p mirror\n");
    for id in ["pat", "new", "own", "bot", "used", "pinned"] {
        write(&ont.join(format!("lists/{id}.txt")), &format!("http://example.org/{id}/1\n"));
        if id != "new" {
            write(&ont.join(format!("imports/{id}_import.owl")), &ontology(&format!("x/imports/{id}_import.owl"), id));
        }
        if id != "own" {
            write(&ont.join(format!("imports/{id}_terms.txt")), &format!("http://example.org/{id}/1\n"));
        }
        if id != "pinned" {
            // An address nothing answers at: a run that fetches from it fails.
            script.push_str(&format!("curl -L http://127.0.0.1:9/{id}.owl > mirror/{id}.owl\n"));
        }
    }
    write(&ont.join("get_mirrors.sh"), &script);
    write(&ont.join("pinned_version.txt"), "http://127.0.0.1:9/pinned.owl\n");
    for table in ["qc/pat_terms.txt", "qc/own_terms.txt"] {
        write(&ont.join(table), "committed\n");
    }
    write(&ont.join("terms.sparql"), "SELECT ?term WHERE { ?term a ?type }\n");
    write(&ont.join("x-edit.ofn"), "Ontology(<http://example.org/x-edit.owl>)\n");
    if let Some(plan) = plan {
        write(&root.join("owlmake.yaml"), plan);
    }
    dated(root, std::time::SystemTime::now() - std::time::Duration::from_secs(3600));
    for file in there {
        let id = Path::new(file).file_stem().unwrap().to_str().unwrap().trim_end_matches("_bot");
        write(&ont.join(file), &ontology(file, id));
    }
}

/// Every file under `dir` with what it holds.
fn files_under(dir: &Path) -> std::collections::BTreeMap<PathBuf, Vec<u8>> {
    let mut out = std::collections::BTreeMap::new();
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if !path.is_dir() {
            out.insert(path.clone(), std::fs::read(&path).unwrap());
        } else {
            out.extend(files_under(&path));
        }
    }
    out
}

/// What came of a goal: what was made for it, in the order it was made, or the
/// target there is no rule for and the target that needs it.
#[derive(Debug, PartialEq, Clone)]
enum Came {
    Made(Vec<String>),
    NoRule(String, Option<String>),
}

/// What comes of `goal` under GNU make in `ont`, where it is installed: what its
/// recipes would log, or the rule it lacks.
fn came_of_make(ont: &Path, goal: &str) -> Option<Came> {
    let goals = goal.split(' ');
    let out = Command::new("make").arg("-n").args(goals).arg("-C").arg(ont).env("LC_ALL", "C").output().ok()?;
    let said = String::from_utf8_lossy(&out.stderr).to_string();
    Some(match said.split_once("No rule to make target '") {
        Some((_, rest)) => {
            let (name, rest) = rest.split_once('\'').unwrap();
            let by = rest.strip_prefix(", needed by '").and_then(|r| r.split_once('\''));
            Came::NoRule(name.to_string(), by.map(|(by, _)| by.to_string()))
        }
        None => Came::Made(made_by_gnu_make(ont, goal).unwrap_or_else(|| panic!("make -n {goal}: {said}"))),
    })
}

/// What comes of `om make goal` in `ont`, by the log the recipes keep, and what
/// it said.
fn came_of_om(ont: &Path, goal: &str) -> (Came, String) {
    let out = bin().arg("make").args(goal.split(' ')).arg("-C").arg(ont).output().unwrap();
    let said = String::from_utf8_lossy(&out.stderr).to_string();
    let came = match said.split_once("no rule to make target `") {
        Some((_, rest)) => {
            let (name, rest) = rest.split_once('`').unwrap();
            let by = rest.strip_prefix(", needed by `").and_then(|r| r.split_once('`'));
            assert!(!out.status.success(), "`om make {goal}` succeeded:\n{said}");
            Came::NoRule(name.to_string(), by.map(|(by, _)| by.to_string()))
        }
        None => {
            assert!(out.status.success(), "`om make {goal}` failed:\n{said}");
            let log = std::fs::read_to_string(ont.join("log.txt")).unwrap_or_default();
            Came::Made(log.lines().map(str::to_string).collect())
        }
    };
    (came, said)
}

/// An import module whose rule names no mirror is made by that rule and nothing
/// is fetched for it: RO's `other`, `mirror_type: no_mirror`, whose rule prints a
/// line and touches the module (#419). It is so where a file of the mirror's name
/// happens to be there, which is not read. The mirror itself is a target where the
/// build has a rule for it (`kept`), and none where it has not (`other`).
#[test]
fn a_module_whose_rule_names_no_mirror_is_made_by_that_rule() {
    let root = scratch("module_without_a_mirror");
    let ont = root.join("src/ontology");
    let ontology = |id: &str| {
        format!("Ontology(<http://example.org/{id}.owl>\nDeclaration(Class(<http://example.org/{id}/1>))\n)\n")
    };
    let laid_out = |plan: Option<&str>, module: bool, mirror: bool| {
        let _ = std::fs::remove_dir_all(&root);
        write(
            &ont.join("Makefile"),
            "ONT = x\n\
             MIR = true\n\
             IMP = true\n\
             IMPORTS = other kept\n\
             \n\
             all: all_imports\n\
             \n\
             .PHONY: all_imports mirror-kept\n\
             all_imports: $(patsubst %, imports/%_import.owl, $(IMPORTS))\n\
             \n\
             ifeq ($(MIR),true)\n\
             mirror-kept:\n\
             \tmkdir -p tmp && cp kept.ofn tmp/mirror-kept.owl\n\
             \n\
             mirror/kept.owl: mirror-kept\n\
             \tmkdir -p mirror && cp tmp/mirror-kept.owl $@\n\
             \n\
             endif\n\
             \n\
             ifeq ($(IMP),true)\n\
             imports/%_import.owl:\n\
             \t@echo \"$@ is manually maintained.\" && touch $@\n\
             \techo $@ >> log.txt\n\
             \n\
             imports/other_import.owl:\n\
             \t@echo \"$@ is manually maintained.\" && touch $@\n\
             \techo $@ >> log.txt\n\
             endif\n",
        );
        write(
            &ont.join("x-odk.yaml"),
            "id: x\nimport_group:\n  products:\n    - id: other\n      module_type: custom\n      \
             mirror_type: no_mirror\n    - id: kept\n      module_type: custom\n",
        );
        write(&ont.join("x-edit.ofn"), &ontology("x"));
        write(&ont.join("kept.ofn"), &ontology("kept"));
        if module {
            write(&ont.join("imports/other_import.owl"), &ontology("committed"));
            write(&ont.join("imports/kept_import.owl"), &ontology("committed"));
        } else {
            std::fs::create_dir_all(ont.join("imports")).unwrap();
        }
        if mirror {
            write(&ont.join("mirror/other.owl"), &ontology("mirror"));
        }
        if let Some(plan) = plan {
            write(&root.join("owlmake.yaml"), plan);
        }
    };
    let (other, kept) = ("imports/other_import.owl", "imports/kept_import.owl");
    let made = |names: &[&str]| Came::Made(names.iter().map(|n| n.to_string()).collect());
    let none = |name: &str| Came::NoRule(name.to_string(), None);
    // Whether the modules are there, whether `mirror/other.owl` is, the goal, and
    // what comes of it.
    let cases = [
        (true, false, other, made(&[])),
        (true, false, "-B imports/other_import.owl", made(&[other])),
        (true, true, "-B imports/other_import.owl", made(&[other])),
        (false, false, other, made(&[other])),
        (true, false, "all_imports", made(&[])),
        (true, false, "-B all_imports", made(&[other, kept])),
        (false, true, "all_imports", made(&[other, kept])),
        (true, false, "-B imports/other_import.owl IMP=false", made(&[])),
        (true, false, "mirror/other.owl", none("mirror/other.owl")),
        (true, false, "mirror-other", none("mirror-other")),
        (true, true, "mirror/other.owl", made(&[])),
        (true, false, "mirror/kept.owl", made(&[])),
    ];
    for (module, mirror, goal, expected) in &cases {
        laid_out(None, *module, *mirror);
        if let Some(came) = came_of_make(&ont, goal) {
            assert_eq!(&came, expected, "GNU make has something else for `{goal}`");
        }
    }
    laid_out(None, true, false);
    let out = bin().args(["make", "--plan-only", "--regenerate", "-C"]).arg(&ont).output().unwrap();
    assert!(out.status.success(), "the build did not plan:\n{}", String::from_utf8_lossy(&out.stderr));
    let plan = std::fs::read_to_string(root.join("owlmake.yaml")).unwrap();
    assert!(!plan.contains("purl.obolibrary.org/obo/other.owl"), "an address was made up for `other`:\n{plan}");
    for how in ["with the Makefile", "from the file alone"] {
        for (module, mirror, goal, expected) in &cases {
            laid_out(Some(&plan), *module, *mirror);
            if how != "with the Makefile" {
                std::fs::remove_file(ont.join("Makefile")).unwrap();
                std::fs::remove_file(ont.join("x-odk.yaml")).unwrap();
            }
            let (came, said) = came_of_om(&ont, goal);
            assert_eq!(&came, expected, "{how}, modules there: {module}, mirror there: {mirror}: `om make {goal}`\n{said}");
            // The recipe touches the module: it is as it was, or empty.
            for (name, is_made) in [(other, "other"), (kept, "kept")] {
                let holds = std::fs::read_to_string(ont.join(name)).ok();
                let expected = match (module, expected) {
                    (true, _) => Some(ontology("committed")),
                    (false, Came::Made(names)) if names.iter().any(|n| n == name) => Some(String::new()),
                    _ => None,
                };
                assert_eq!(holds, expected, "{how}: `om make {goal}` left another module of `{is_made}`\n{said}");
            }
            assert_eq!(ont.join("mirror/kept.owl").exists(), *goal == "mirror/kept.owl", "{how}: `om make {goal}`\n{said}");
        }
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// Naming a file that is there and that no rule makes is no error: there is
/// nothing to be done for it, and the run goes on to the goals after it, as GNU
/// make does. A name that is neither a target nor a file has no rule (#396).
#[test]
fn a_file_that_is_there_and_no_rule_makes_has_nothing_to_be_done() {
    let root = scratch("file_without_a_rule");
    let ont = root.join("src/ontology");
    let laid_out = |plan: Option<&str>| {
        let _ = std::fs::remove_dir_all(&root);
        write(
            &ont.join("Makefile"),
            "ONT = x\n\nall: out.txt\n\nout.txt: data.txt\n\tcp $< $@\n\techo $@ >> log.txt\n",
        );
        write(&ont.join("x-edit.ofn"), "Ontology(<http://example.org/x.owl>)\n");
        write(&ont.join("data.txt"), "data\n");
        write(&ont.join("notes.txt"), "notes\n");
        write(&ont.join("held/kept.txt"), "kept\n");
        write(&root.join("README.md"), "read me\n");
        if let Some(plan) = plan {
            write(&root.join("owlmake.yaml"), plan);
        }
    };
    let cases = [
        // Read by a rule, read by none, spelled another way, a directory, and a
        // file outside the build's own directory.
        ("data.txt", Came::Made(vec![])),
        ("notes.txt", Came::Made(vec![])),
        ("./notes.txt", Came::Made(vec![])),
        ("held", Came::Made(vec![])),
        ("../../README.md", Came::Made(vec![])),
        ("none.txt", Came::NoRule("none.txt".to_string(), None)),
    ];
    for (goal, expected) in &cases {
        laid_out(None);
        if let Some(came) = came_of_make(&ont, goal) {
            assert_eq!(&came, expected, "GNU make has something else for `{goal}`");
        }
    }
    laid_out(None);
    let out = bin().args(["make", "--plan-only", "--regenerate", "-C"]).arg(&ont).output().unwrap();
    assert!(out.status.success(), "the build did not plan:\n{}", String::from_utf8_lossy(&out.stderr));
    let plan = std::fs::read_to_string(root.join("owlmake.yaml")).unwrap();
    for how in ["with the Makefile", "from the file alone"] {
        let laid_out = || {
            laid_out(Some(&plan));
            if how != "with the Makefile" {
                std::fs::remove_file(ont.join("Makefile")).unwrap();
            }
        };
        for (goal, expected) in &cases {
            laid_out();
            let before = files_under(&root);
            let (came, said) = came_of_om(&ont, goal);
            assert_eq!(&came, expected, "{how}: `om make {goal}`\n{said}");
            assert_eq!(files_under(&root), before, "{how}: `om make {goal}` wrote something");
        }
        laid_out();
        let out = bin().args(["make", "notes.txt", "out.txt", "-C"]).arg(&ont).output().unwrap();
        assert!(out.status.success(), "{how}: {}", String::from_utf8_lossy(&out.stderr));
        assert!(ont.join("out.txt").exists(), "{how}: the goal after the file was not made");
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// A target that is no file stands for no file: a grouping of other targets, which
/// has no recipe, or a check whose recipe writes none of its name. A recipe that
/// needs one and does not read it leaves what its own commands write and nothing
/// else, whatever the target is called. One that reads it fails, and so does one
/// that reads a file that is not there beside another of the same stem (#700).
#[test]
fn a_prerequisite_that_is_no_file_is_neither_written_nor_read() {
    let dir = scratch("prerequisite_no_file");
    let laid_out = |makefile: &str| {
        let _ = std::fs::remove_dir_all(&dir);
        write(&dir.join("Makefile"), makefile);
        write(&dir.join("tiny.ofn"), "Ontology(<http://x.org/tiny.owl>\nDeclaration(Class(<http://x.org/A>))\n)\n");
        write(&dir.join("t.tsv"), "ID\tLabel\nID\tLABEL\nhttp://x.org/C\tc\n");
    };
    let held = || -> Vec<String> {
        let names = files_under(&dir).into_keys().map(|p| p.strip_prefix(&dir).unwrap().to_str().unwrap().to_string());
        names.filter(|n| !["Makefile", "owlmake.yaml", "tiny.ofn", "t.tsv"].contains(&n.as_str())).collect()
    };
    // The goal, the build, and the files the goal leaves, or `None` where it fails
    // and leaves none.
    let cases: [(&str, &str, Option<&[&str]>); 8] = [
        ("prepare_release", "prepare_release: all_assets\n\ttouch released.txt\nall_assets: tiny.ofn\n", Some(&["released.txt"])),
        ("release", "release: all.owl\n\ttouch released.txt\nall.owl: tiny.ofn\n", Some(&["released.txt"])),
        (
            "release",
            "release: check.owl\n\ttouch released.txt\ncheck.owl: tiny.ofn\n\trobot convert -i $< -o other.owl\n",
            Some(&["other.owl", "released.txt"]),
        ),
        ("out.owl", "out.owl: all.owl t.tsv\n\trobot template -t t.tsv -o $@\nall.owl: tiny.ofn\n", Some(&["out.owl"])),
        (
            "release",
            "release: all.owl\n\trobot convert -i $< -o out.owl || true\n\ttouch released.txt\nall.owl: tiny.ofn\n",
            Some(&["released.txt"]),
        ),
        ("out.owl", "out.owl: all.owl\n\trobot convert -i $< -o $@\nall.owl: tiny.ofn\n", None),
        ("out.owl", ".PHONY: all\nout.owl: all\n\trobot annotate -i $< -a rdfs:label x -o $@\nall: tiny.ofn\n", None),
        ("out.owl", "out.owl: tiny.ofn\n\trobot merge -i $< -i other/tiny.owl -o $@\n", None),
    ];
    for (goal, makefile, expected) in cases {
        let files: Vec<String> = expected.unwrap_or_default().iter().map(|f| f.to_string()).collect();
        laid_out(makefile);
        // GNU make has no `robot` to run here.
        if !makefile.contains("robot") {
            if let Ok(out) = Command::new("make").arg(goal).arg("-C").arg(&dir).output() {
                assert_eq!((out.status.success(), held()), (expected.is_some(), files.clone()), "GNU make:\n{makefile}");
            }
        }
        for how in ["with the Makefile", "from the file alone"] {
            laid_out(makefile);
            if how != "with the Makefile" {
                let out = bin().args(["make", "--plan-only", "--regenerate", "-C"]).arg(&dir).output().unwrap();
                assert!(out.status.success(), "the build did not plan:\n{}", String::from_utf8_lossy(&out.stderr));
                std::fs::remove_file(dir.join("Makefile")).unwrap();
            }
            let out = bin().args(["make", goal, "-C"]).arg(&dir).output().unwrap();
            let said = String::from_utf8_lossy(&out.stderr);
            assert_eq!((out.status.success(), held()), (expected.is_some(), files.clone()), "{how}:\n{makefile}\n{said}");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A key of an `owlmake.yaml` that nothing reads is refused wherever it stands, by its
/// name, its line and what holds it, and nothing is built: a step that ran without it
/// would do something else than the file says (#739).
#[test]
fn a_misspelled_key_of_a_step_is_refused() {
    let dir = scratch("misspelled_key");
    let file = |target_key: &str, step: &str| {
        format!(
            "use_builtin_rules: false\nversion: \"1\"\ntargets:\n- target: y\n  {target_key}: [b]\n  steps:\n  - {step}\n"
        )
    };
    let copy = "{op: copy-file, src: [b], dst: y}";
    // The file, and what is said of it: nothing where it is one owlmake reads.
    let cases = [
        (file("needs", copy), None),
        (
            file("needs", "{op: copy-file, src: [b], dst: y, recursve: true}"),
            Some("line 7: unknown key `recursve` in the `copy-file` step of target `y`"),
        ),
        (
            file("needs", "{op: rule, need: [b]}\n  - {op: touch, paths: [y]}"),
            Some("line 7: unknown key `need` in the `rule` step of target `y`"),
        ),
        (
            file("needs", "{op: boundary, input: {file: b, catalg: c.xml}}\n  - {op: write, output: y}"),
            Some("line 7: unknown key `catalg` in `input` of the `boundary` step of target `y`"),
        ),
        (file("need", copy), Some("line 5: unknown key `need` in target `y`")),
    ];
    for (text, refused) in cases {
        let _ = std::fs::remove_dir_all(&dir);
        write(&dir.join("owlmake.yaml"), &text);
        write(&dir.join("b"), "b\n");
        let out = bin().args(["make", "y", "-C"]).arg(&dir).output().unwrap();
        let said = String::from_utf8_lossy(&out.stderr);
        assert_eq!((out.status.success(), dir.join("y").exists()), (refused.is_none(), refused.is_none()), "{text}\n{said}");
        assert!(refused.is_none_or(|refused| said.contains(refused)), "{text}\n{said}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The target of a recipe whose commands write their ontology elsewhere, or nowhere, is
/// what another step makes of it, whatever its name says it holds: an empty marker, a line
/// of text, or no file. Only a command's own `-o $@` writes an ontology there (#794).
#[test]
fn a_target_no_command_writes_its_ontology_to_is_what_another_step_makes_of_it() {
    let dir = scratch("marked_done");
    let annotate = "robot annotate -i $< -a rdfs:comment x";
    // The recipe, what the target holds then — an ontology, this text, or `None` for no
    // file — and whether it was there and out of date before.
    enum Holds {
        AnOntology,
        Text(&'static str),
        Nothing,
    }
    use Holds::*;
    let cases = [
        (format!("{annotate} verify --queries none.rq && touch $@"), Text(""), false),
        (format!("{annotate} verify --queries none.rq\n\ttouch $@"), Text(""), false),
        (format!("{annotate} verify --queries none.rq\n\ttouch $@"), Text("as it was\n"), true),
        (format!("{annotate} -o kept.owl\n\ttest -f $@ || touch $@"), Text(""), false),
        (format!("{annotate} report --fail-on none -o r.tsv\n\trm -f $@ && touch $@"), Text(""), true),
        (format!("{annotate} -o kept.owl && echo done >> $@"), Text("done\n"), false),
        (
            format!("{annotate} -o kept.owl\n\trobot verify -i kept.owl --queries none.rq\n\ttest -f $@ || touch $@"),
            Text("as it was\n"),
            true,
        ),
        (format!("{annotate} verify --queries none.rq > $@"), Text("PASS Rule none.rq: 0 violation(s)\n"), false),
        (format!("{annotate} export --header ID --format csv --export $@"), Text("ID\nhttp://x.org/A\n"), false),
        (format!("{annotate} -o kept.owl && echo made $@"), Nothing, false),
        (format!("if [ -f $< ]; then {annotate} -o kept.owl; fi\n\ttouch $@"), Text(""), false),
        (format!("{annotate} -o $@ && touch $@"), AnOntology, false),
        (format!("{annotate} -o $@.tmp.owl && mv $@.tmp.owl $@\n\ttouch $@"), AnOntology, false),
    ];
    for (recipe, holds, was_there) in &cases {
        for target in ["mark.owl", "mark.txt"] {
            // `-o mark.txt` names no format an ontology is written in.
            if target == "mark.txt" && matches!(holds, AnOntology) {
                continue;
            }
            for alone in [false, true] {
                let _ = std::fs::remove_dir_all(&dir);
                write(&dir.join("Makefile"), &format!("{target}: edit.ofn\n\t{recipe}\n"));
                if *was_there {
                    write(&dir.join(target), "as it was\n");
                    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
                    std::fs::File::options().write(true).open(dir.join(target)).unwrap().set_modified(old).unwrap();
                }
                write(&dir.join("none.rq"), "SELECT ?s WHERE { ?s a <http://x.org/None> }\n");
                write(&dir.join("edit.ofn"), "Ontology(<http://x.org/edit.owl>\nDeclaration(Class(<http://x.org/A>))\n)\n");
                if alone {
                    let out = bin().args(["make", "--plan-only", "--regenerate", "-C"]).arg(&dir).output().unwrap();
                    assert!(out.status.success(), "the build did not plan:\n{}", String::from_utf8_lossy(&out.stderr));
                    std::fs::remove_file(dir.join("Makefile")).unwrap();
                }
                let run = bin().args(["make", target, "-C"]).arg(&dir).output().unwrap();
                let what = format!("{target}, from the file alone: {alone}: {recipe}\n{}", String::from_utf8_lossy(&run.stderr));
                assert!(run.status.success(), "{what}");
                let made = std::fs::read_to_string(dir.join(target)).ok();
                match holds {
                    AnOntology => assert!(made.is_some_and(|m| m.contains("x.org/A")), "{what}"),
                    Text(text) => assert_eq!(made.as_deref(), Some(*text), "{what}"),
                    Nothing => assert_eq!(made, None, "{what}"),
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A recipe may write its target on one way through it and not on another, or write it
/// and go on to another file. The target is then what the commands the run came to left
/// there, and the ontology in hand at the end is not written over it (#842).
#[test]
fn a_target_is_what_the_commands_a_run_comes_to_leave_there() {
    let dir = scratch("written_on_the_way");
    let add = |from: &str, comment: &str, to: &str| format!("robot annotate -i {from} -a rdfs:comment {comment} -o {to}");
    let (kept, two) = (add("$<", "one", "kept.owl"), add("$<", "two", "$@"));
    // The recipe, what the target holds then — the ontology with these comments, this
    // text, or no file — and whether it was there and out of date before.
    enum Holds {
        Commented(&'static [&'static str]),
        Text(&'static str),
        Nothing,
    }
    use Holds::*;
    let cases = [
        (format!("{kept}\n\tif [ ! -f $@ ]; then {two}; fi"), Text("as it was\n"), true),
        (format!("{kept}\n\tif [ ! -f $@ ]; then {two}; fi"), Commented(&["two"]), false),
        (format!("{kept}\n\tif [ -f absent ]; then {two}; fi"), Nothing, false),
        (format!("{kept}\n\tif [ -f absent ]; then {two}; else touch $@; fi"), Text(""), false),
        (format!("{kept}\n\tif [ -f absent ]; then {two}; else {}; fi", add("$<", "three", "$@")), Commented(&["three"]), false),
        (format!("{kept}\n\t{} || touch $@", add("absent.owl", "two", "$@")), Text(""), false),
        (format!("{two}\n\t{}", add("$@", "one", "kept.owl")), Commented(&["two"]), false),
        (format!("{two} && {}", add("$@", "one", "kept.owl")), Commented(&["two"]), true),
        (format!("{two}\n\tif [ -f $@ ]; then {}; fi", add("$@", "one", "kept.owl")), Commented(&["two"]), false),
        (format!("{two}\n\t{}", add("$@", "three", "$@")), Commented(&["two", "three"]), false),
    ];
    for (recipe, holds, was_there) in &cases {
        for target in ["mark.owl", "mark.ofn"] {
            for alone in [false, true] {
                let _ = std::fs::remove_dir_all(&dir);
                write(&dir.join("Makefile"), &format!("{target}: edit.ofn\n\t{recipe}\n"));
                if *was_there {
                    write(&dir.join(target), "as it was\n");
                    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
                    std::fs::File::options().write(true).open(dir.join(target)).unwrap().set_modified(old).unwrap();
                }
                write(&dir.join("edit.ofn"), "Ontology(<http://x.org/edit.owl>\nDeclaration(Class(<http://x.org/A>))\n)\n");
                if alone {
                    let out = bin().args(["make", "--plan-only", "--regenerate", "-C"]).arg(&dir).output().unwrap();
                    assert!(out.status.success(), "the build did not plan:\n{}", String::from_utf8_lossy(&out.stderr));
                    std::fs::remove_file(dir.join("Makefile")).unwrap();
                }
                let run = bin().args(["make", target, "-C"]).arg(&dir).output().unwrap();
                let what = format!("{target}, from the file alone: {alone}: {recipe}\n{}", String::from_utf8_lossy(&run.stderr));
                assert!(run.status.success(), "{what}");
                let made = std::fs::read_to_string(dir.join(target)).ok();
                match holds {
                    Commented(comments) => {
                        let made = made.unwrap_or_default();
                        let held: Vec<&str> = ["one", "two", "three"].into_iter().filter(|c| made.contains(c)).collect();
                        assert_eq!(held, *comments, "{what}");
                    }
                    Text(text) => assert_eq!(made.as_deref(), Some(*text), "{what}"),
                    Nothing => assert_eq!(made, None, "{what}"),
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A prefix option ahead of the first command of a line is given to every command of it,
/// and so to one that reads and writes files of its own: an `export`, a `report`, an
/// `explain` (#795).
#[test]
fn a_prefix_ahead_of_the_first_command_reaches_every_command_of_the_line() {
    let dir = scratch("prefix_ahead");
    let ex = "--prefix \"ex: http://x.org/\"";
    let why = "explain --axiom \"ex:A SubClassOf ex:B\" --reasoner ELK --explanation";
    // The target, its recipe, and what it then holds and does not.
    let cases = [
        ("alone.csv", format!("robot {ex} export -i $< --header ID --export $@"), "ex:A", "x.org"),
        ("after.csv", format!("robot {ex} annotate -i $< -a rdfs:comment x export --header ID --export $@"), "ex:A", "x.org"),
        ("file.csv", "robot --add-prefixes p.json export -i $< --header ID --export $@".to_string(), "ex:A", "x.org"),
        (
            "both.csv",
            format!("robot {ex} export -i $< --prefix \"ey: http://y.org/\" --header ID --export $@"),
            "ex:B\ney:C",
            "http",
        ),
        ("report.tsv", format!("robot {ex} report -i $< --fail-on none -o $@"), "ex:A", "x.org/A"),
        ("why.md", format!("robot {ex} {why} $@ -i $<"), "http://x.org/A", "No explanations"),
        // What `explain` hands on is worked on with the prefix too.
        ("noted.ofn", format!("robot {ex} {why} w.md -i $< annotate --annotation ex:p v -o $@"), "<http://x.org/p>", "ex:p"),
        // One command's own prefix is not the next one's.
        ("own.csv", format!("robot annotate {ex} -i $< --annotation ex:p v export --header ID --export $@"), "http://x.org/A", "ex:A"),
    ];
    let names: Vec<&str> = cases.iter().map(|(target, ..)| *target).collect();
    for alone in [false, true] {
        let _ = std::fs::remove_dir_all(&dir);
        let rules: String = cases.iter().map(|(target, recipe, ..)| format!("{target}: edit.ofn\n\t{recipe}\n")).collect();
        write(&dir.join("Makefile"), &format!("all: {}\n{rules}", names.join(" ")));
        write(&dir.join("p.json"), "{\"@context\": {\"ex\": \"http://x.org/\"}}\n");
        write(
            &dir.join("edit.ofn"),
            "Ontology(<http://x.org/edit.owl>\nDeclaration(Class(<http://x.org/A>))\nDeclaration(Class(<http://x.org/B>))\n\
             Declaration(Class(<http://y.org/C>))\nSubClassOf(<http://x.org/A> <http://x.org/B>)\n)\n",
        );
        if alone {
            let out = bin().args(["make", "--plan-only", "--regenerate", "-C"]).arg(&dir).output().unwrap();
            assert!(out.status.success(), "the build did not plan:\n{}", String::from_utf8_lossy(&out.stderr));
            std::fs::remove_file(dir.join("Makefile")).unwrap();
        }
        let run = bin().args(["make", "all", "-k", "-C"]).arg(&dir).output().unwrap();
        for (target, recipe, holds, lacks) in &cases {
            let made = std::fs::read_to_string(dir.join(target)).unwrap_or_default();
            let what = format!("from the file alone: {alone}: {recipe}\n{made}\n{}", String::from_utf8_lossy(&run.stderr));
            assert!(made.contains(holds) && !made.contains(lacks), "{what}");
        }
        assert!(run.status.success());
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// `filter --select "self imports"` makes a new ontology that says what it imports, and
/// nothing is read for that: a command after it finds no label, no axiom and no entity of
/// an import, however the chain is run. An update reads its result back as a document is
/// read, its imports with it (#703).
#[test]
fn what_a_filter_says_it_imports_is_not_read() {
    let dir = scratch("filtered_imports");
    let head = "Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\nPrefix(x:=<http://x.org/>)\n";
    let laid_out = |makefile: &str| {
        let _ = std::fs::remove_dir_all(&dir);
        write(&dir.join("Makefile"), makefile);
        write(
            &dir.join("root.ofn"),
            &format!(
                "{head}Ontology(<http://x.org/root.owl>\nImport(<http://x.org/imp.owl>)\nDeclaration(Class(x:A))\n\
                 AnnotationAssertion(rdfs:label x:A \"a root\")\nSubClassOf(x:A x:C)\n\
                 AnnotationAssertion(<http://purl.obolibrary.org/obo/IAO_0000115> x:C \" c \")\n)\n"
            ),
        );
        write(
            &dir.join("imp.ofn"),
            &format!(
                "{head}Ontology(<http://x.org/imp.owl>\nDeclaration(Class(x:C))\nDeclaration(Class(x:D))\n\
                 AnnotationAssertion(rdfs:label x:C \"c imported\")\nSubClassOf(x:C x:D)\n)\n"
            ),
        );
        write(
            &dir.join("catalog-v001.xml"),
            "<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\"><uri name=\"http://x.org/imp.owl\" uri=\"imp.ofn\"/></catalog>\n",
        );
        write(&dir.join("labels.rq"), "SELECT ?l WHERE { ?s <http://www.w3.org/2000/01/rdf-schema#label> ?l }\n");
        write(&dir.join("up.ru"), "INSERT DATA { <http://x.org/A> <http://www.w3.org/2000/01/rdf-schema#comment> \"up\" }\n");
    };
    let filter = "filter -i root.ofn --select \"self imports\"";
    let annotate = "annotate -i root.ofn -a rdfs:comment x";
    let export = "export --header \"ID|LABEL|SubClass Of\" --export out.csv";
    // The commands, the file they write, a text of the import's it holds where the import
    // is read, and whether it is.
    let cases = [
        (format!("{annotate} {export}"), "out.csv", "c imported", true),
        (format!("{filter} {export}"), "out.csv", "c imported", false),
        (format!("{filter} annotate -a rdfs:comment x {export}"), "out.csv", "c imported", false),
        (format!("{filter} reason -r ELK {export}"), "out.csv", "x.org/D", false),
        (format!("{filter} -o mid.owl {export}"), "out.csv", "c imported", false),
        (format!("{annotate} report --labels true --fail-on none -o out.tsv"), "out.tsv", "c imported", true),
        (format!("{filter} report --labels true --fail-on none -o out.tsv"), "out.tsv", "c imported", false),
        (format!("{filter} query --use-graphs true --query labels.rq out.csv"), "out.csv", "c imported", false),
        (format!("{filter} convert --check false -o out.obo"), "out.obo", "c imported", false),
        (format!("{filter} convert -o out.json"), "out.json", "c imported", false),
        (format!("{filter} query --update up.ru {export}"), "out.csv", "c imported", true),
        (format!("{filter} query --update up.ru -o out.ofn"), "out.ofn", "c imported", true),
        (format!("{filter} -o out.ofn"), "out.ofn", "c imported", false),
    ];
    for (commands, file, imported, read) in &cases {
        for how in ["as a command", "with the Makefile", "from the file alone"] {
            laid_out(&format!("{file}: root.ofn\n\trobot {commands}\n"));
            let run = if how == "as a command" {
                let om = env!("CARGO_BIN_EXE_om");
                std::process::Command::new("sh").arg("-c").arg(format!("\"{om}\" {commands}")).current_dir(&dir).output().unwrap()
            } else {
                if how == "from the file alone" {
                    let out = bin().args(["make", "--plan-only", "--regenerate", "-C"]).arg(&dir).output().unwrap();
                    assert!(out.status.success(), "the build did not plan:\n{}", String::from_utf8_lossy(&out.stderr));
                    std::fs::remove_file(dir.join("Makefile")).unwrap();
                }
                bin().args(["make", file, "-C"]).arg(&dir).output().unwrap()
            };
            let said = String::from_utf8_lossy(&run.stderr);
            assert!(run.status.success(), "{how}: {commands}\n{said}");
            let made = std::fs::read_to_string(dir.join(file)).unwrap();
            assert!(made.contains("a root"), "{how}: {commands}\n{made}");
            assert_eq!(made.contains(imported), *read, "{how}: {commands}\n{made}");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A recipe reads the file it names or none. Where that is not there the command
/// fails and says which file it wanted, whatever another folder holds under the same
/// name: as what the recipe opens with, what it merges or takes away, and what a later
/// line or a command of an `if` opens. One the build has a rule for is made first, and
/// one that is named from the directory the build runs in is found there (#766).
#[test]
fn a_missing_file_is_not_read_from_another_folder() {
    let dir = scratch("missing_file");
    let ontology = |class: &str| format!("Ontology(<http://x.org/{class}.owl>\nDeclaration(Class(<http://x.org/{class}>))\n)\n");
    let laid_out = |makefile: &str, there: bool| {
        let _ = std::fs::remove_dir_all(&dir);
        write(&dir.join("Makefile"), makefile);
        write(&dir.join("tiny.ofn"), &ontology("Here"));
        write(&dir.join("plain.ofn"), &ontology("Plain"));
        if there {
            write(&dir.join("other/tiny.ofn"), &ontology("Other"));
        }
    };
    let made = || {
        let text = std::fs::read_to_string(dir.join("out.ofn")).ok()?;
        Some(["Here", "Plain", "Other"].into_iter().filter(|c| text.contains(&format!("Class(<http://x.org/{c}>)"))).collect())
    };
    // The rules, and the classes the goal holds with `other/tiny.ofn` in the tree and
    // without it: `None` where the goal fails and is not made.
    type Classes = Option<&'static [&'static str]>;
    let cases: [(&str, Classes, Classes); 10] = [
        ("out.ofn: tiny.ofn\n\trobot convert -i other/tiny.ofn -o $@\n", Some(&["Other"]), None),
        ("out.ofn: tiny.ofn\n\trobot merge -i $< -i other/tiny.ofn -o $@\n", Some(&["Here", "Other"]), None),
        ("out.ofn: plain.ofn\n\trobot unmerge -i $< -i other/tiny.ofn -o $@\n", Some(&["Plain"]), None),
        (
            "out.ofn: plain.ofn\n\trobot annotate -i $< -a rdfs:comment x merge -i other/tiny.ofn -o $@\n",
            Some(&["Plain", "Other"]),
            None,
        ),
        (
            "out.ofn: plain.ofn\n\trobot merge -i $< -o side.ofn\n\trobot convert -i other/tiny.ofn -o $@\n",
            Some(&["Other"]),
            None,
        ),
        ("out.ofn: tiny.ofn\n\tif [ -f $< ]; then robot convert -i other/tiny.ofn -o $@; fi\n", Some(&["Other"]), None),
        (
            "out.ofn: plain.ofn\n\trobot convert -i other/tiny.ofn -o $@ || robot convert -i $< -o $@\n",
            Some(&["Other"]),
            Some(&["Plain"]),
        ),
        (
            "out.ofn: other/tiny.ofn\n\trobot convert -i $< -o $@\nother/tiny.ofn:\n\tmkdir -p other\n\trobot convert -i plain.ofn -o $@\n",
            Some(&["Other"]),
            Some(&["Plain"]),
        ),
        ("out.ofn: tiny.ofn\n\trobot convert -i $(CURDIR)/tiny.ofn -o $@\n", Some(&["Here"]), Some(&["Here"])),
        ("out.ofn: tiny.ofn\n\trobot convert -i $(CURDIR)/other/tiny.ofn -o $@\n", Some(&["Other"]), None),
    ];
    for (makefile, with_it, without_it) in cases {
        for (there, expected) in [(true, with_it), (false, without_it)] {
            for how in ["with the Makefile", "from the file alone"] {
                laid_out(makefile, there);
                if how == "from the file alone" {
                    let out = bin().args(["make", "--plan-only", "--regenerate", "-C"]).arg(&dir).output().unwrap();
                    assert!(out.status.success(), "the build did not plan:\n{}", String::from_utf8_lossy(&out.stderr));
                    std::fs::remove_file(dir.join("Makefile")).unwrap();
                }
                let out = bin().args(["make", "out.ofn", "-C"]).arg(&dir).output().unwrap();
                let said = String::from_utf8_lossy(&out.stderr);
                let classes: Option<Vec<&str>> = made();
                assert_eq!(
                    (out.status.success(), classes.as_deref()),
                    (expected.is_some(), expected),
                    "{how}, `other/tiny.ofn` there: {there}:\n{makefile}\n{said}"
                );
                assert!(expected.is_some() || said.contains("other/tiny.ofn"), "{how}: the missing file is not named:\n{said}");
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A mirror no rule makes is a file: what is made from it fails or stands as GNU
/// make has it, with the Makefile and from the file alone, and nothing fetches
/// it (EFO, #283). A module a pattern rule makes stands where it is on disk and
/// is no target where it is not; one whose own rule names the mirror or the
/// ⊥-module fails for want of that, and so does one whose ⊥-module another rule
/// names; none of them is touched, nothing is written on the way, and a run or a
/// roll-up of targets makes nothing after the one that failed so. Once the
/// mirrors are there, or a ⊥-module is, the same plan makes the modules.
#[test]
fn a_mirror_no_rule_makes_is_a_file_that_modules_are_made_from() {
    let root = scratch("ruleless_mirror_forms");
    let ont = root.join("src/ontology");
    let made = |names: &[&str]| Came::Made(names.iter().map(|n| n.to_string()).collect());
    let none = |name: &str, by: &str| Came::NoRule(name.to_string(), (!by.is_empty()).then(|| by.to_string()));
    const MIRRORS: [&str; 5] = ["mirror/pat.owl", "mirror/new.owl", "mirror/own.owl", "mirror/bot.owl", "mirror/used.owl"];
    const BOT: [&str; 1] = ["imports/pat_bot.owl"];
    let cases: Vec<(&[&str], &str, Came)> = vec![
        (&[], "imports/pat_import.owl", made(&[])),
        (&[], "imports/new_import.owl", none("imports/new_import.owl", "")),
        (&[], "imports/own_import.owl", none("mirror/own.owl", "imports/own_import.owl")),
        (&[], "imports/bot_import.owl", none("imports/bot_bot.owl", "imports/bot_import.owl")),
        (&[], "imports/used_import.owl", none("imports/used_bot.owl", "imports/used_import.owl")),
        (&[], "imports/pat_bot.owl", none("imports/pat_bot.owl", "")),
        (&[], "imports/own_bot.owl", none("mirror/own.owl", "imports/own_bot.owl")),
        (&[], "used.txt", none("imports/used_bot.owl", "used.txt")),
        (&[], "qc/pat_terms.txt", made(&[])),
        (&[], "qc/own_terms.txt", none("mirror/own.owl", "qc/own_terms.txt")),
        (&[], "mirror/pat.owl", none("mirror/pat.owl", "")),
        (&[], "mirror-pat", none("mirror-pat", "")),
        (&[], "mirror-pinned", none("mirror-pinned", "")),
        (&[], "all_imports", none("imports/new_import.owl", "all_imports")),
        (&[], "all", none("imports/new_import.owl", "all_imports")),
        (&[], "tables", none("mirror/own.owl", "qc/own_terms.txt")),
        (&BOT, "imports/pat_import.owl", made(&["imports/pat_import.owl"])),
        (&MIRRORS, "imports/pat_import.owl", made(&["imports/pat_bot.owl", "imports/pat_import.owl"])),
        (&MIRRORS, "imports/new_import.owl", made(&["imports/new_bot.owl", "imports/new_import.owl"])),
        (&MIRRORS, "imports/own_import.owl", made(&["imports/own_terms.txt", "imports/own_import.owl"])),
        (&MIRRORS, "imports/bot_import.owl", made(&["imports/bot_bot.owl", "imports/bot_import.owl"])),
        (&MIRRORS, "imports/used_import.owl", made(&["imports/used_bot.owl", "imports/used_import.owl"])),
        (&MIRRORS, "imports/pat_bot.owl", made(&["imports/pat_bot.owl"])),
        (&MIRRORS, "qc/own_terms.txt", made(&["qc/own_terms.txt"])),
        (&MIRRORS, "mirror/pat.owl", made(&[])),
        (&MIRRORS, "mirror-pat", none("mirror-pat", "")),
    ];

    // GNU make, where it is installed, says the same of each.
    for (there, goal, expected) in &cases {
        ruleless_mirrors_fixture(&root, None, there);
        if let Some(came) = came_of_make(&ont, goal) {
            assert_eq!(&came, expected, "GNU make has something else for `{goal}` with {there:?} there");
        }
    }

    ruleless_mirrors_fixture(&root, None, &[]);
    let out = bin().args(["make", "--plan-only", "--regenerate", "-C"]).arg(&ont).output().unwrap();
    assert!(out.status.success(), "the build did not plan:\n{}", String::from_utf8_lossy(&out.stderr));
    let plan = std::fs::read_to_string(root.join("owlmake.yaml")).unwrap();
    assert!(!plan.contains("127.0.0.1"), "the plan holds an address of a script no target runs:\n{plan}");
    ruleless_mirrors_fixture(&root, None, &MIRRORS);
    let out = bin().args(["make", "--plan-only", "--regenerate", "-C"]).arg(&ont).output().unwrap();
    assert!(out.status.success(), "the build did not plan:\n{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(plan, std::fs::read_to_string(root.join("owlmake.yaml")).unwrap(), "the plan depends on the mirrors there are");

    for how in ["with the Makefile", "from the file alone"] {
        for (there, goal, expected) in &cases {
            ruleless_mirrors_fixture(&root, Some(&plan), there);
            if how != "with the Makefile" {
                std::fs::remove_file(ont.join("Makefile")).unwrap();
            }
            let before = files_under(&root);
            let (came, said) = came_of_om(&ont, goal);
            assert_eq!(&came, expected, "{how}, with {there:?} there: `om make {goal}`\n{said}");
            if !matches!(expected, Came::Made(names) if !names.is_empty()) {
                assert_eq!(before, files_under(&root), "{how}: `om make {goal}` made nothing and wrote something:\n{said}");
            }
        }
        // Told to keep going, a run makes what does not need the missing file.
        for goal in ["all", "tables"] {
            ruleless_mirrors_fixture(&root, Some(&plan), &[]);
            let out = bin().args(["make", "-k", goal, "-C"]).arg(&ont).output().unwrap();
            let said = String::from_utf8_lossy(&out.stderr).to_string();
            assert!(!out.status.success() && ont.join("after.txt").exists(), "{how}: `om make -k {goal}`:\n{said}");
        }
        // Rebuilding the group fails too, and what is committed is as it was.
        ruleless_mirrors_fixture(&root, Some(&plan), &[]);
        let committed = |id: &str| std::fs::read(ont.join(format!("imports/{id}_import.owl"))).unwrap();
        let before: Vec<Vec<u8>> = ["pat", "own", "bot", "used"].map(committed).to_vec();
        for args in [&["make", "all_imports", "-C"][..], &["make", "all_imports", "--rebuild", "imports", "-C"]] {
            let out = bin().args(args).arg(&ont).output().unwrap();
            assert!(!out.status.success(), "{how}: `om {}` succeeded", args.join(" "));
            assert_eq!(before, ["pat", "own", "bot", "used"].map(committed).to_vec(), "{how}: `om {}`", args.join(" "));
        }
    }

    // No target is a mirror nothing makes, nor what a pattern rule makes from one.
    let out = bin().args(["make", "--list-targets", "-C"]).arg(&ont).output().unwrap();
    let listed = String::from_utf8_lossy(&out.stdout).to_string();
    let listed: Vec<&str> = listed.lines().collect();
    for name in ["mirror/pinned.owl", "imports/own_import.owl", "imports/pat_terms.txt"] {
        assert!(listed.contains(&name), "`{name}` is not listed: {listed:?}");
    }
    for name in ["mirror/pat.owl", "mirror-pat", "mirror-pinned", "mirror/own.owl", "imports/pat_bot.owl", "imports/new_import.owl"] {
        assert!(!listed.contains(&name), "`{name}` is listed, and nothing makes it: {listed:?}");
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// A name in `$(IMPORTS)` is no rule. A module the Makefile has none for is a
/// file, as it is for GNU make: absent, it is no target and what needs it fails
/// by its name, though its mirror and its term list are there; present, it is
/// read as it stands. A rule for its mirror still makes the mirror. With the
/// Makefile and from the file alone.
#[test]
fn a_module_the_makefile_has_no_rule_for_is_a_file() {
    let root = scratch("ruleless_module");
    let ont = root.join("src/ontology");
    let laid_out = |plan: Option<&str>, module: bool| {
        let _ = std::fs::remove_dir_all(&root);
        write(
            &ont.join("Makefile"),
            "ONT = x\n\
             ROBOT = robot\n\
             IMPORTS = a b\n\
             \n\
             all: x.owl\n\
             \n\
             x.owl: x-edit.ofn imports/a_import.owl\n\
             \t$(ROBOT) merge -i $< -i imports/a_import.owl -o $@\n\
             \techo $@ >> log.txt\n\
             \n\
             mirror/b.owl: b.ofn\n\
             \tcp $< $@\n\
             \techo $@ >> log.txt\n",
        );
        let ontology = |id: &str| {
            format!("Ontology(<http://example.org/{id}.owl>\nDeclaration(Class(<http://example.org/{id}/1>))\n)\n")
        };
        write(&ont.join("x-edit.ofn"), &ontology("x"));
        write(&ont.join("b.ofn"), &ontology("b"));
        write(&ont.join("mirror/a.owl"), &ontology("a"));
        for id in ["a", "b"] {
            write(&ont.join(format!("imports/{id}_terms.txt")), &format!("http://example.org/{id}/1\n"));
        }
        if module {
            write(&ont.join("imports/a_import.owl"), &ontology("committed"));
        }
        if let Some(plan) = plan {
            write(&root.join("owlmake.yaml"), plan);
        }
    };
    let made = |names: &[&str]| Came::Made(names.iter().map(|n| n.to_string()).collect());
    let none = |name: &str, by: Option<&str>| Came::NoRule(name.to_string(), by.map(str::to_string));
    let cases = [
        (false, "imports/a_import.owl", none("imports/a_import.owl", None)),
        (false, "imports/b_import.owl", none("imports/b_import.owl", None)),
        (false, "x.owl", none("imports/a_import.owl", Some("x.owl"))),
        (false, "all", none("imports/a_import.owl", Some("x.owl"))),
        (false, "mirror/b.owl", made(&["mirror/b.owl"])),
        (true, "imports/a_import.owl", made(&[])),
        (true, "x.owl", made(&["x.owl"])),
    ];
    for (module, goal, expected) in &cases {
        laid_out(None, *module);
        if let Some(came) = came_of_make(&ont, goal) {
            assert_eq!(&came, expected, "GNU make has something else for `{goal}`");
        }
    }
    laid_out(None, false);
    let out = bin().args(["make", "--plan-only", "--regenerate", "-C"]).arg(&ont).output().unwrap();
    assert!(out.status.success(), "the build did not plan:\n{}", String::from_utf8_lossy(&out.stderr));
    let plan = std::fs::read_to_string(root.join("owlmake.yaml")).unwrap();
    for how in ["with the Makefile", "from the file alone"] {
        for (module, goal, expected) in &cases {
            laid_out(Some(&plan), *module);
            if how != "with the Makefile" {
                std::fs::remove_file(ont.join("Makefile")).unwrap();
            }
            let (came, said) = came_of_om(&ont, goal);
            assert_eq!(&came, expected, "{how}, module there: {module}: `om make {goal}`\n{said}");
            assert_eq!(ont.join("imports/a_import.owl").exists(), *module, "{how}: `om make {goal}` made the module");
            assert!(!ont.join("imports/b_import.owl").exists(), "{how}: `om make {goal}` made the module of `b`");
        }
        // The last case built the release from the module that is there.
        let built = std::fs::read_to_string(ont.join("x.owl")).unwrap();
        assert!(built.contains("http://example.org/committed/1"), "{how}: the module was not read:\n{built}");
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// A target that opens the edit file makes none of the modules the edit file
/// imports, since no rule names them as something it is made from. Where one is
/// not there, the step that opens the edit file fails for want of it, as ROBOT
/// fails in the recipe make runs, and nothing is built or fetched on the way
/// (EFO's `normalize_src` in a checkout without `imports/mondo_import.owl`,
/// #288). So for a target of the repository's own and for the release alike.
/// Once the module has been asked for by name, both are built. `--rebuild
/// imports` makes what the target needs of the imports, and so none of them here.
#[test]
fn a_target_that_reads_the_edit_file_fails_where_a_module_it_imports_is_not_there() {
    let root = scratch("closure_absent");
    let ont = root.join("src/ontology");
    efo_imports_fixture(&root, None);
    let out = bin().args(["make", "--plan-only", "--regenerate", "-C"]).arg(&ont).output().unwrap();
    assert!(out.status.success(), "the build did not plan:\n{}", String::from_utf8_lossy(&out.stderr));
    let plan = std::fs::read_to_string(root.join("owlmake.yaml")).unwrap();
    for how in ["with the Makefile", "from the file alone"] {
        for goal in ["comp.owl", "x.owl"] {
            efo_imports_fixture(&root, Some(&plan));
            if let Some(made) = made_by_gnu_make(&ont, goal) {
                assert_eq!(made, [goal], "GNU make makes something else for `{goal}` than the one target");
            }
            if how != "with the Makefile" {
                std::fs::remove_file(ont.join("Makefile")).unwrap();
            }
            let before = files_under(&root);
            let om = |args: &[&str]| {
                let out = bin().arg("make").args(args).arg("-C").arg(&ont).output().unwrap();
                (out.status.success(), String::from_utf8_lossy(&out.stderr).to_string())
            };
            let (ok, said) = om(&[goal]);
            assert!(!ok && said.contains("imports/a_import.owl"), "{how}: `om make {goal}` without the module:\n{said}");
            assert_eq!(before, files_under(&root), "{how}: `om make {goal}` failed and wrote something:\n{said}");
            let (ok, said) = om(&["imports/a_import.owl"]);
            assert!(ok, "{how}: the module was not built:\n{said}");
            let (ok, said) = om(&[goal]);
            assert!(ok, "{how}: `om make {goal}` with the module there:\n{said}");

            efo_imports_fixture(&root, Some(&plan));
            if how != "with the Makefile" {
                std::fs::remove_file(ont.join("Makefile")).unwrap();
            }
            let (ok, said) = om(&[goal, "--rebuild", "imports"]);
            assert!(!ok && said.contains("imports/a_import.owl"), "{how}: `--rebuild imports`:\n{said}");
            assert_eq!(before, files_under(&root), "{how}: `--rebuild imports` wrote something:\n{said}");
        }
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// An import module follows the release its mirror is pinned to: once the file
/// that names the release holds another address, the mirror is fetched again
/// and the module cut from it, whether the module is named or a target needs
/// it, as GNU make does with each file older than what it is made from.
#[test]
fn a_module_follows_the_release_its_mirror_is_pinned_to() {
    let root = scratch("moved_pin");
    let ont = root.join("src/ontology");
    let (port, _) = serve_mirrors();
    pinned_mirror_fixture(&root, &format!("http://127.0.0.1:{port}/first.owl"));
    let om = |args: &[&str]| {
        let out = bin().arg("make").args(args).arg("-C").arg(&ont).output().unwrap();
        let said = String::from_utf8_lossy(&out.stderr).to_string();
        assert!(out.status.success(), "`om make {}` failed:\n{said}", args.join(" "));
        said
    };
    om(&["--plan-only", "--regenerate"]);
    std::fs::remove_file(ont.join("Makefile")).unwrap();
    om(&["pin.owl"]);
    for (goal, release) in [("pin.owl", "second"), ("imports/up_import.owl", "third")] {
        dated(&root, std::time::SystemTime::now() - std::time::Duration::from_secs(60));
        write(&ont.join("up_version.txt"), &format!("http://127.0.0.1:{port}/{release}.owl\n"));
        let said = om(&[goal]);
        let module = std::fs::read_to_string(ont.join("imports/up_import.owl")).unwrap();
        assert!(
            module.contains(&format!("fetched from /{release}.owl")),
            "`om make {goal}` kept the module of the release before:\n{module}\n{said}"
        );
        // Once it holds the pinned release it is up to date.
        dated(&root, std::time::SystemTime::now() - std::time::Duration::from_secs(60));
        let said = om(&["imports/up_import.owl"]);
        assert!(said.contains("`imports/up_import.owl` is up to date"), "{said}");
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// A module that needs a directory order-only (`imports/x_import.owl: … | tmp`)
/// needs it to be there and is not out of date because it is newer: everything a
/// build writes to `tmp` makes it so. What its rule is made from does date it.
#[test]
fn a_module_is_not_made_again_for_a_newer_directory_it_needs_order_only() {
    let root = scratch("order_only_module");
    let ont = root.join("src/ontology");
    let laid_out = |plan: Option<&str>| {
        let _ = std::fs::remove_dir_all(&root);
        write(
            &ont.join("Makefile"),
            "ONT = x\n\
             ROBOT = robot\n\
             IMPORTS = x\n\
             \n\
             all: imports/x_import.owl\n\
             \n\
             mirror/x.owl: x.ofn | tmp\n\
             \t$(ROBOT) merge -i $< -o $@\n\
             \techo $@ >> log.txt\n\
             \n\
             imports/%_import.owl: mirror/%.owl imports/%_terms.txt | tmp\n\
             \t$(ROBOT) extract -i $< -T imports/$*_terms.txt --method BOT -o $@\n\
             \techo $@ >> log.txt\n\
             \n\
             tmp:\n\
             \tmkdir -p $@\n",
        );
        let ontology = "Ontology(<http://example.org/x.owl>\nDeclaration(Class(<http://example.org/x/1>))\n)\n";
        for file in ["x.ofn", "x-edit.ofn", "mirror/x.owl", "imports/x_import.owl"] {
            write(&ont.join(file), ontology);
        }
        write(&ont.join("imports/x_terms.txt"), "http://example.org/x/1\n");
        dated(&root, std::time::SystemTime::now() - std::time::Duration::from_secs(3600));
        if let Some(plan) = plan {
            write(&root.join("owlmake.yaml"), plan);
        }
    };
    laid_out(None);
    let out = bin().args(["make", "--plan-only", "--regenerate", "-C"]).arg(&ont).output().unwrap();
    assert!(out.status.success(), "the build did not plan:\n{}", String::from_utf8_lossy(&out.stderr));
    let plan = std::fs::read_to_string(root.join("owlmake.yaml")).unwrap();

    const MODULE: &str = "imports/x_import.owl";
    let newer_directory = || std::fs::create_dir_all(ont.join("tmp")).unwrap();
    let newer_terms = || {
        newer_directory();
        write(&ont.join("imports/x_terms.txt"), "http://example.org/x/1\n");
    };
    let cases: [(&str, &dyn Fn(), &[&str]); 3] = [
        ("no directory", &|| (), &[]),
        ("a newer directory", &newer_directory, &[]),
        ("a newer directory and newer terms", &newer_terms, &[MODULE]),
    ];
    for (change, make_it, expected) in cases {
        laid_out(None);
        make_it();
        if let Some(made) = made_by_gnu_make(&ont, MODULE) {
            assert_eq!(made, expected, "GNU make makes something else after {change}");
        }
        for (how, alone) in [("with the Makefile", false), ("from the file alone", true)] {
            for given in [&[][..], &["IMP=true"][..]] {
                laid_out(Some(&plan));
                make_it();
                if alone {
                    std::fs::remove_file(ont.join("Makefile")).unwrap();
                }
                let out = bin().args(["make", MODULE]).args(given).arg("-C").arg(&ont).output().unwrap();
                let said = String::from_utf8_lossy(&out.stderr);
                assert!(out.status.success(), "{how} {given:?}, after {change}:\n{said}");
                let kept = std::fs::metadata(ont.join(MODULE)).unwrap().modified().unwrap().elapsed().unwrap().as_secs() > 1800;
                assert_eq!(kept, expected.is_empty(), "{how} {given:?}, after {change}:\n{said}");
            }
        }
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// MONDO's `p1` in small, laid out afresh at `root`: a target that asks for a
/// chain only pattern rules make, from a table (`data/acute.tsv`) the repository
/// does not hold. `kept/acute.txt` is made by such a rule too, and is committed,
/// and `own.owl` has a rule of its own that needs a file nothing makes.
fn pattern_chain_fixture(root: &Path, plan: Option<&str>) {
    let _ = std::fs::remove_dir_all(root);
    let ont = root.join("src/ontology");
    write(
        &ont.join("Makefile"),
        "all: p1 p2 kept/acute.txt own.owl\n\
         \n\
         p1: merge-acute\n\
         \n\
         p2: merge-known\n\
         \n\
         merge-%: data/%.owl tmp/remove_%.ru\n\
         \tcat $^ > merged-$*.txt\n\
         \n\
         data/%.owl: data/%.tsv\n\
         \tcp $< $@\n\
         \n\
         data/%_terms.txt: data/%.tsv\n\
         \tsort $< > $@\n\
         \n\
         tmp/remove_%.ru: data/%_terms.txt\n\
         \tmkdir -p tmp && sed 's/^/remove /' $< > $@\n\
         \n\
         kept/%.txt: data/%.tsv\n\
         \tcp $< $@\n\
         \n\
         own.owl: absent.tsv\n\
         \tcp $< $@\n",
    );
    write(&ont.join("data/known.tsv"), "known\n");
    write(&ont.join("kept/acute.txt"), "committed\n");
    write(&ont.join("x-edit.ofn"), "Ontology(<http://example.org/x-edit.owl>)\n");
    if let Some(plan) = plan {
        write(&root.join("owlmake.yaml"), plan);
        std::fs::remove_file(ont.join("Makefile")).unwrap();
    }
}

/// A target only a pattern rule makes is a target while there is something to
/// make it from, as it is for GNU make (#137). While the file its chain begins
/// with is not there and nothing makes it, `--list-targets` does not name the
/// target, asking for it fails by its own name, and a committed file of its name
/// stands. The plan states the target all the same, so the file a curator adds
/// is all that is needed, from the plan alone.
#[test]
fn a_target_a_pattern_rule_makes_from_nothing_is_no_target_until_the_file_is_there() {
    let root = scratch("pattern_chain");
    let ont = root.join("src/ontology");
    let om = |args: &[&str]| {
        let out = bin().arg("make").args(args).arg("-C").arg(&ont).output().unwrap();
        let said = format!("{}{}", String::from_utf8_lossy(&out.stderr), String::from_utf8_lossy(&out.stdout));
        (out.status.success(), said)
    };
    let listed = || -> Vec<String> {
        let out = bin().args(["make", "--list-targets", "-C"]).arg(&ont).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).lines().filter(|l| !l.contains("{stem}")).map(str::to_string).collect()
    };
    const CHAIN: [&str; 4] = ["data/acute.owl", "data/acute_terms.txt", "merge-acute", "tmp/remove_acute.ru"];

    // The plan is the same whether or not the table is there.
    pattern_chain_fixture(&root, None);
    assert!(om(&["--plan-only", "--regenerate"]).0, "the build did not plan");
    let plan = std::fs::read_to_string(root.join("owlmake.yaml")).unwrap();
    pattern_chain_fixture(&root, None);
    write(&ont.join("data/acute.tsv"), "acute\n");
    assert!(om(&["--plan-only", "--regenerate"]).0, "the build did not plan");
    assert_eq!(plan, std::fs::read_to_string(root.join("owlmake.yaml")).unwrap(), "the plan depends on a table");
    for name in CHAIN {
        assert!(plan.contains(name), "the plan does not state `{name}`:\n{plan}");
    }

    // What GNU make says there is no rule for, where it is installed: nothing
    // `--list-targets` names, and every target of the chain.
    let make_has = |name: &str| -> Option<bool> {
        let out = Command::new("make").args(["-n", name, "-C"]).arg(&ont).output().ok()?;
        Some(!String::from_utf8_lossy(&out.stderr).contains(&format!("No rule to make target '{name}'.")))
    };
    pattern_chain_fixture(&root, None);
    let names = listed();
    for name in &names {
        assert_ne!(make_has(name), Some(false), "`{name}` is listed, and make has no rule for it");
    }
    for name in CHAIN {
        assert_ne!(make_has(name), Some(true), "make has a rule for `{name}`");
        assert!(!names.iter().any(|n| n == name), "`{name}` is listed, and nothing makes it: {names:?}");
    }
    for name in ["p1", "p2", "merge-known", "tmp/remove_known.ru", "kept/acute.txt", "own.owl"] {
        assert!(names.iter().any(|n| n == name), "`{name}` is not listed: {names:?}");
    }

    // Asked for, it is not there to make; asked for by another, that one is named.
    pattern_chain_fixture(&root, Some(&plan));
    for name in CHAIN {
        let (ok, said) = om(&[name]);
        assert!(!ok && said.contains(&format!("no rule to make target `{name}`:")), "`om make {name}`:\n{said}");
        assert!(said.contains("data/acute.tsv"), "`om make {name}` does not say what is missing:\n{said}");
    }
    let (ok, said) = om(&["p1"]);
    assert!(!ok && said.contains("no rule to make target `merge-acute`, needed by `p1`"), "`om make p1`:\n{said}");
    // One with a rule of its own is named by what it needs.
    let (ok, said) = om(&["own.owl"]);
    assert!(!ok && said.contains("no rule to make target `absent.tsv`, needed by `own.owl`"), "{said}");
    // A committed file stands.
    let (ok, said) = om(&["kept/acute.txt"]);
    assert!(ok && said.contains("`kept/acute.txt` stands"), "`om make kept/acute.txt`:\n{said}");
    assert_eq!(std::fs::read_to_string(ont.join("kept/acute.txt")).unwrap(), "committed\n");

    // The table is added: the plan alone has the targets, and makes them.
    write(&ont.join("data/acute.tsv"), "acute\n");
    let names = listed();
    for name in CHAIN {
        assert!(names.iter().any(|n| n == name), "`{name}` is not listed with its table there: {names:?}");
    }
    let (ok, said) = om(&["p1", "kept/acute.txt"]);
    assert!(ok, "`om make p1` failed with the table there:\n{said}");
    assert_eq!(std::fs::read_to_string(ont.join("merged-acute.txt")).unwrap(), "acute\nremove acute\n");
    assert_eq!(std::fs::read_to_string(ont.join("kept/acute.txt")).unwrap(), "acute\n");
    let _ = std::fs::remove_dir_all(&root);
}

/// A table made from a mirror the build fetches by a rule follows that mirror,
/// as make has it follow: once the mirror is newer than the table, the next
/// build makes the table again, with the Makefile and from the file alone
/// (EFO's `build/mondo-mirror-obsoletes.tsv`, read from `mirror/mondo.owl`,
/// which `mondo_mirror_version.txt` pins). The imports group keeps its other
/// members by default, but this one is the product of rules that exist in
/// every run.
#[test]
fn a_table_made_from_a_mirror_with_a_rule_follows_the_mirror() {
    let root = scratch("mirror_table");
    let ont = root.join("src/ontology");
    let extra = "\na-table.tsv: mirror/a.owl\n\t$(ROBOT) query --input $< --select terms.sparql $@\n";
    let laid_out = |plan: Option<&str>| {
        efo_imports_fixture(&root, plan);
        let makefile = std::fs::read_to_string(ont.join("Makefile")).unwrap();
        write(&ont.join("Makefile"), &format!("{makefile}{extra}"));
        dated(&root, std::time::SystemTime::now() - std::time::Duration::from_secs(3600));
    };
    // The mirror after upstream adds a class: newer than the table made before.
    let renewed = || {
        write(
            &ont.join("mirror/a.owl"),
            "Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\n\
             Ontology(<http://example.org/a.owl>\n\
             Declaration(Class(<http://example.org/a/1>))\n\
             Declaration(Class(<http://example.org/a/2>))\n\
             )\n",
        );
    };
    let om = |args: &[&str]| bin().arg("make").args(args).arg("-C").arg(&ont).output().unwrap();
    let err = |out: &std::process::Output| String::from_utf8_lossy(&out.stderr).to_string();

    laid_out(None);
    let out = om(&["--plan-only", "--regenerate"]);
    assert!(out.status.success(), "the build did not plan:\n{}", err(&out));
    let plan = std::fs::read_to_string(root.join("owlmake.yaml")).unwrap();

    // Where GNU make is installed it is asked: a table as old as its mirror is
    // up to date, and one older than its mirror is made again.
    laid_out(Some(&plan));
    write(&ont.join("a-table.tsv"), "?s\n<http://example.org/a/1>\n");
    dated(&root, std::time::SystemTime::now() - std::time::Duration::from_secs(3600));
    let asked = || Command::new("make").args(["-n", "a-table.tsv", "-C"]).arg(&ont).output();
    if let Ok(before) = asked() {
        if before.status.success() {
            let remade = |out: &std::process::Output| String::from_utf8_lossy(&out.stdout).contains("query --input mirror/a.owl");
            assert!(!remade(&before), "GNU make remakes a table as old as its mirror");
            renewed();
            let after = asked().unwrap();
            assert!(remade(&after), "GNU make does not make the table again after its mirror changed");
        }
    }

    for how in ["with the Makefile", "from the file alone"] {
        laid_out(Some(&plan));
        if how != "with the Makefile" {
            std::fs::remove_file(ont.join("Makefile")).unwrap();
        }
        let out = om(&["a-table.tsv"]);
        assert!(out.status.success(), "{how}: the table was not made:\n{}", err(&out));
        let table = std::fs::read_to_string(ont.join("a-table.tsv")).unwrap();
        assert!(table.contains("http://example.org/a/1") && !table.contains("/a/2"), "{how}: {table}");
        // The table just made is dated back, so that the mirror written next
        // is newer whatever the clock's resolution: written in the same tick,
        // the two would have one time, and a table as old as its mirror is up
        // to date.
        dated(&root, std::time::SystemTime::now() - std::time::Duration::from_secs(3600));
        renewed();
        let out = om(&["a-table.tsv"]);
        assert!(out.status.success(), "{how}: the second build failed:\n{}", err(&out));
        let table = std::fs::read_to_string(ont.join("a-table.tsv")).unwrap();
        assert!(
            table.contains("http://example.org/a/2"),
            "{how}: the table was kept though its mirror is newer:\n{table}\n{}",
            err(&out)
        );
    }

    let _ = std::fs::remove_dir_all(&root);
}

/// A missing intermediate is left unmade only while the target that needs it
/// is otherwise up to date; once that target is to be made again, every
/// intermediate it depends on is made first, as GNU make makes them. EFO's
/// `qc/diff_efo.owl_entities.txt` is the shape: committed, made from
/// `qc/current_efo.owl_entities.txt` (rebuilt from the release) and
/// `qc/latest_efo.owl_entities.txt`, which is fetched and depends on nothing,
/// so its own prerequisites never make the diff out of date. Both
/// intermediates are `.PRECIOUS`, and stay. With the Makefile and from the
/// file alone.
#[test]
fn a_missing_intermediate_is_made_when_the_target_needing_it_is_made() {
    let root = scratch("intermediate");
    let makefile = "all: diff_x.txt\n\
                    \n\
                    cur_%.txt: src_%.txt\n\
                    \tcp $< $@\n\
                    \n\
                    lat_%.txt:\n\
                    \techo latest > $@\n\
                    \n\
                    .PRECIOUS: cur_%.txt lat_%.txt\n\
                    \n\
                    diff_%.txt: cur_%.txt lat_%.txt\n\
                    \tcat $^ > $@\n";
    let hour_ago = || std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
    // The committed diff, newer than its source (`fresh`) or older (`stale`).
    let laid_out = |stale: bool, plan: Option<&str>| {
        let _ = std::fs::remove_dir_all(&root);
        write(&root.join("Makefile"), makefile);
        write(&root.join("diff_x.txt"), "committed\n");
        write(&root.join("src_x.txt"), "source\n");
        if let Some(plan) = plan {
            write(&root.join("owlmake.yaml"), plan);
        }
        let older = if stale { "diff_x.txt" } else { "src_x.txt" };
        let file = std::fs::OpenOptions::new().write(true).open(root.join(older)).unwrap();
        file.set_times(std::fs::FileTimes::new().set_modified(hour_ago())).unwrap();
    };
    let om = |args: &[&str]| bin().arg("make").args(args).arg("-C").arg(&root).output().unwrap();
    let err = |out: &std::process::Output| String::from_utf8_lossy(&out.stderr).to_string();

    laid_out(true, None);
    let out = om(&["--plan-only", "--regenerate"]);
    assert!(out.status.success(), "the build did not plan:\n{}", err(&out));
    let plan = std::fs::read_to_string(root.join("owlmake.yaml")).unwrap();

    for how in ["with the Makefile", "from the file alone"] {
        let run = |stale: bool| {
            laid_out(stale, Some(&plan));
            if how != "with the Makefile" {
                std::fs::remove_file(root.join("Makefile")).unwrap();
            }
            om(&["diff_x.txt"])
        };
        // Up to date: neither intermediate is made, and the diff stands.
        let out = run(false);
        assert!(out.status.success(), "{how}, up to date: the build failed:\n{}", err(&out));
        assert_eq!(std::fs::read_to_string(root.join("diff_x.txt")).unwrap(), "committed\n", "{how}");
        assert!(!root.join("cur_x.txt").exists() && !root.join("lat_x.txt").exists(), "{how}: an intermediate was made");
        // Out of date through one intermediate: both are made, and kept.
        let out = run(true);
        assert!(out.status.success(), "{how}, out of date: the build failed:\n{}", err(&out));
        assert_eq!(std::fs::read_to_string(root.join("diff_x.txt")).unwrap(), "source\nlatest\n", "{how}");
        assert!(root.join("cur_x.txt").exists() && root.join("lat_x.txt").exists(), "{how}: a precious intermediate was removed");
    }

    let _ = std::fs::remove_dir_all(&root);
}

/// What a missing intermediate is made from is brought up to date before the
/// target that needs it is looked at, as GNU make brings it: with `a.mid`
/// missing, a newer `raw.txt` makes `a.src` again, and `a.mid` and `a.out` after
/// it. Where nothing behind the intermediate has changed, none of them is made;
/// and a source a switch keeps (`GEN=false`) stands however new what it is made
/// from is. The same holds of a target asked for by name, of one a release
/// artefact needs, and of files behind two intermediates. With the Makefile and
/// from the file alone.
#[test]
fn a_change_behind_a_missing_intermediate_makes_the_target_again() {
    let root = scratch("behind_an_intermediate");
    let makefile = "ONT = x\n\
                    ROBOT = robot\n\
                    GEN = true\n\
                    \n\
                    all: $(ONT).owl\n\
                    \n\
                    $(ONT).owl: source.ofn a.out\n\
                    \t$(ROBOT) convert -i $< -o $@\n\
                    \n\
                    %.out: %.mid\n\
                    \tcp $< $@\n\
                    \n\
                    %.mid: %.pre\n\
                    \tcp $< $@\n\
                    \n\
                    %.pre: %.src\n\
                    \tcp $< $@\n\
                    \n\
                    ifeq ($(GEN),true)\n\
                    a.src: raw.txt\n\
                    \tcp $< $@\n\
                    endif\n";
    let ontology = "Prefix(:=<http://example.org/x/>)\n\
                    Ontology(<http://example.org/source.owl>\n\
                    Declaration(Class(<http://example.org/x/X_0000001>))\n\
                    )\n";
    // Each file older than the one after it, and `raw.txt` the newest or the oldest.
    let laid_out = |changed: bool, plan: Option<&str>| {
        let _ = std::fs::remove_dir_all(&root);
        write(&root.join("Makefile"), makefile);
        write(&root.join("raw.txt"), "new\n");
        write(&root.join("a.src"), "old\n");
        write(&root.join("a.out"), "old\n");
        write(&root.join("source.ofn"), ontology);
        write(&root.join("x.owl"), "committed\n");
        if let Some(plan) = plan {
            write(&root.join("owlmake.yaml"), plan);
        }
        let hours_ago = [("raw.txt", if changed { 0 } else { 9 }), ("source.ofn", 5), ("a.src", 4), ("a.out", 3), ("x.owl", 2)];
        for (file, hours) in hours_ago {
            let at = std::time::SystemTime::now() - std::time::Duration::from_secs(hours * 3600);
            let file = std::fs::OpenOptions::new().write(true).open(root.join(file)).unwrap();
            file.set_times(std::fs::FileTimes::new().set_modified(at)).unwrap();
        }
    };
    let om = |args: &[&str]| bin().arg("make").args(args).arg("-C").arg(&root).output().unwrap();
    let err = |out: &std::process::Output| String::from_utf8_lossy(&out.stderr).to_string();
    let read = |file: &str| std::fs::read_to_string(root.join(file)).unwrap();

    laid_out(true, None);
    let out = om(&["--plan-only", "--regenerate"]);
    assert!(out.status.success(), "the build did not plan:\n{}", err(&out));
    let plan = read("owlmake.yaml");
    assert!(plan.contains("artefact: true"), "the plan releases nothing:\n{plan}");

    for how in ["with the Makefile", "from the file alone"] {
        for args in [&["a.out"][..], &["x.owl"], &[], &["a.out", "GEN=false"], &["x.owl", "GEN=false"]] {
            for changed in [true, false] {
                laid_out(changed, Some(&plan));
                if how != "with the Makefile" {
                    std::fs::remove_file(root.join("Makefile")).unwrap();
                }
                let out = om(args);
                let told = format!("{how}, {args:?}, changed {changed}:\n{}", err(&out));
                assert!(out.status.success(), "{told}");
                let made = changed && !args.contains(&"GEN=false");
                let expected = if made { "new\n" } else { "old\n" };
                assert_eq!(read("a.src"), expected, "{told}");
                assert_eq!(read("a.out"), expected, "{told}");
                assert_eq!(read("x.owl") != "committed\n", made && args != ["a.out"], "{told}");
                assert!(!root.join("a.mid").exists() && !root.join("a.pre").exists(), "an intermediate was left: {told}");
            }
        }
    }

    let _ = std::fs::remove_dir_all(&root);
}

/// `ONT` names the ontology only where the Makefile reads it. Given to a
/// Makefile that never reads it, on the command line or in the Makefile's own
/// assignment, it changes nothing the plan does: the plan is the same file
/// byte for byte, and a bare build makes the default goal alone, as make does.
/// On the command line it is a name the build never reads, so the run that
/// gave it is taken and builds what a run without it builds. A Makefile that
/// reads it still names its products after it.
#[test]
fn an_ont_the_makefile_never_reads_changes_nothing() {
    let root = scratch("unread_ont");
    write(
        &root.join("source.ofn"),
        "Prefix(:=<http://example.org/slim/>)\n\
         Ontology(<http://example.org/source.owl>\n\
         Declaration(Class(<http://example.org/slim/SLIM_0000001>))\n\
         )\n",
    );
    let rules = "prep.owl: source.ofn\n\
                 \t$(ROBOT) convert -i $< -o $@\n\
                 \n\
                 slim.owl: prep.owl\n\
                 \t$(ROBOT) convert -i $< -o $@\n\
                 \n\
                 all: slim.owl\n";
    let om = |args: &[&str]| bin().args(["make"]).args(args).arg("-C").arg(&root).output().unwrap();
    let err = |out: &std::process::Output| String::from_utf8_lossy(&out.stderr).to_string();
    let plan_with = |makefile: &str, args: &[&str]| {
        write(&root.join("Makefile"), makefile);
        let _ = std::fs::remove_file(root.join("owlmake.yaml"));
        let out = om(&[&["--plan-only", "--regenerate"], args].concat());
        assert!(out.status.success(), "{args:?}: the plan was not written:\n{}", err(&out));
        std::fs::read_to_string(root.join("owlmake.yaml")).unwrap()
    };

    let unread = format!("ROBOT = robot\n\n{rules}");
    let without = plan_with(&unread, &[]);
    assert!(!without.lines().any(|l| l.starts_with("id:")), "{without}");
    assert_eq!(plan_with(&unread, &["ONT=slim"]), without, "an `ONT` nothing reads changed the plan");
    let assigned = format!("ONT = slim\nROBOT = robot\n\n{rules}");
    assert_eq!(plan_with(&assigned, &[]), without, "an `ONT` the Makefile sets and never reads changed the plan");

    // A bare build makes the default goal, `prep.owl`, and nothing else.
    for args in [&["ONT=slim"][..], &[]] {
        let _ = std::fs::remove_file(root.join("prep.owl"));
        let out = om(args);
        assert!(
            out.status.success() && root.join("prep.owl").is_file() && !root.join("slim.owl").exists(),
            "{args:?}: a bare build did not make the default goal alone:\n{}",
            err(&out)
        );
    }

    // Read, `ONT` names the product.
    let read = format!("ONT = slim\nROBOT = robot\n\n{}", rules.replace("slim.owl", "$(ONT).owl"));
    let plan = plan_with(&read, &[]);
    assert!(plan.lines().any(|l| l == "id: slim"), "{plan}");
    assert!(entry(&plan, "slim.owl").contains("artefact: true"), "the product named after `ONT` is not released:\n{plan}");

    let _ = std::fs::remove_dir_all(&root);
}

/// A run names the ontology command its own way, as a workflow line does
/// (`ROBOT="robot --catalog catalog-v001.xml"`). Named by another path, with
/// other logging or with the plan's own catalog it is the same command to
/// every step, and the run builds what a run without it builds; another
/// program, or another catalog, is refused by name. A step that is a command
/// line spelling the command as the plan wrote it cannot be given the run's,
/// and fails by name where it would run. The same from the file alone, which
/// states the variable with the value the Makefile gives it.
#[test]
fn a_run_names_the_ontology_command_another_way() {
    let root = scratch("launcher");
    write(
        &root.join("source.ofn"),
        "Prefix(:=<http://example.org/slim/>)\n\
         Ontology(<http://example.org/source.owl>\n\
         Declaration(Class(<http://example.org/slim/SLIM_0000001>))\n\
         )\n",
    );
    write(
        &root.join("catalog-v001.xml"),
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n\
         <catalog prefer=\"public\" xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\"></catalog>\n",
    );
    write(
        &root.join("Makefile"),
        "ROBOT = ../bin/robot\n\
         \n\
         merged.owl: source.ofn\n\
         \t$(ROBOT) merge -i $< -o $@\n\
         \n\
         said.txt:\n\
         \techo $(ROBOT) > $@\n",
    );
    let om = |args: &[&str]| bin().args(["make"]).args(args).arg("-C").arg(&root).output().unwrap();
    let err = |out: &std::process::Output| String::from_utf8_lossy(&out.stderr).to_string();

    let out = om(&["--plan-only", "--regenerate"]);
    assert!(out.status.success(), "the build did not plan:\n{}", err(&out));
    let plan = std::fs::read_to_string(root.join("owlmake.yaml")).unwrap();
    assert!(plan.contains("assigned: {ROBOT: ../bin/robot}\n"), "the plan does not state the variable:\n{plan}");

    let run = |what: &str| {
        for same in ["ROBOT=../bin/robot", "ROBOT=robot --catalog catalog-v001.xml", "ROBOT=robot -vvv"] {
            let _ = std::fs::remove_file(root.join("merged.owl"));
            let out = om(&["merged.owl", same]);
            assert!(
                out.status.success() && root.join("merged.owl").is_file(),
                "{what}, `{same}`: the build failed:\n{}",
                err(&out)
            );
        }
        for other in ["ROBOT=echo", "ROBOT=robot --catalog other.xml", "ROBOT=robot --strict"] {
            let _ = std::fs::remove_file(root.join("merged.owl"));
            let out = om(&["merged.owl", other]);
            assert!(
                !out.status.success()
                    && err(&out).contains(&format!("`{other}` asks for a build this plan does not describe"))
                    && !root.join("merged.owl").exists(),
                "{what}, `{other}`: taken:\n{}",
                err(&out)
            );
        }
        let _ = std::fs::remove_file(root.join("said.txt"));
        let out = om(&["said.txt", "ROBOT=robot --catalog catalog-v001.xml"]);
        assert!(
            !out.status.success()
                && err(&out).contains("this step names the ontology command as the plan is written")
                && !root.join("said.txt").exists(),
            "{what}: a step that spells the command ran under another:\n{}",
            err(&out)
        );
        let out = om(&["said.txt", "ROBOT=../bin/robot"]);
        assert!(out.status.success(), "{what}: the build failed under the variable's own value:\n{}", err(&out));
        assert_eq!(std::fs::read_to_string(root.join("said.txt")).unwrap(), "../bin/robot\n", "{what}");
    };
    run("with the Makefile");
    std::fs::rename(root.join("Makefile"), root.join("Makefile.stash")).unwrap();
    run("from the file alone");
    assert_eq!(std::fs::read_to_string(root.join("owlmake.yaml")).unwrap(), plan, "the plan file was rewritten");

    let _ = std::fs::remove_dir_all(&root);
}

/// A `robot` that a line names by a path is owlmake's ontology command wherever a shell runs
/// it: in a loop, in quotes, in a `$(…)`, in a line `sh -c` is given, in text that is piped
/// to a shell or held by a variable. The same text is as the recipe has it where it is only
/// written. No program is at that path, so a line that started one would fail.
#[test]
fn a_program_named_by_a_path_is_owlmakes_wherever_a_line_runs_it() {
    let root = scratch("a_program_named_by_a_path");
    let version = bin().args(["robot", "--version"]).output().unwrap();
    let version = String::from_utf8(version.stdout).unwrap();
    let said = "a; ../bin/robot b\nc | ../bin/robot d\n";
    let recipes = [
        ("for i in --version; do ../bin/robot $$i; done > $@", version.as_str()),
        ("true && if true; then ../bin/robot --version; fi > $@", &version),
        ("printf '%s\\n' \"$$(../bin/robot --version)\" > $@", &version),
        ("X=$$(../bin/robot --version); echo \"$$X\" > $@", &version),
        ("\"../bin/robot\" --version > $@", &version),
        ("sh -c '../bin/robot --version' > $@", &version),
        ("env A=b ../bin/robot --version > $@", &version),
        ("R=\"true; ../bin/robot --version\" sh -c 'eval \"$$R\"' > $@", &version),
        ("echo \"true; ../bin/robot --version\" | sh > $@", &version),
        ("sh x.sh \"true; ../bin/robot --version\" > $@", &version),
        ("sh -c 'eval \"$$GIVEN\"' > $@", &version),
        ("X=\"a; ../bin/robot b\"; echo \"$$X\" | cat > $@; echo \"c | ../bin/robot d\" >> $@", said),
    ];
    let mut makefile = String::from("export GIVEN = true; ../bin/robot --version\n");
    for (n, (line, _)) in recipes.iter().enumerate() {
        makefile.push_str(&format!("\nmade{n}.txt:\n\t{line}\n"));
    }
    write(&root.join("Makefile"), &makefile);
    write(&root.join("x.sh"), "sh -c \"$1\"\n");
    let om = |args: &[&str]| bin().arg("make").args(args).arg("-C").arg(&root).output().unwrap();
    let out = om(&["--plan-only", "--regenerate"]);
    assert!(out.status.success(), "the build did not plan:\n{}", String::from_utf8_lossy(&out.stderr));

    let run = |what: &str| {
        for (n, (line, expected)) in recipes.iter().enumerate() {
            let target = format!("made{n}.txt");
            let out = om(&["-B", &target]);
            let made = std::fs::read_to_string(root.join(&target)).unwrap_or_default();
            let err = String::from_utf8_lossy(&out.stderr);
            assert!(out.status.success() && made == *expected, "{what}, `{line}` made:\n{made}\n{err}");
        }
    };
    run("with the Makefile");
    std::fs::rename(root.join("Makefile"), root.join("Makefile.stash")).unwrap();
    run("from the file alone");

    let _ = std::fs::remove_dir_all(&root);
}

/// An ontology command of a recipe that names the plan's own catalog
/// (EFO's `$(ROBOT) merge --catalog catalog-v001.xml -i $< …`) resolves its
/// imports by the file every command of the plan reads, so the target is
/// built, with its import merged through the catalog, with the Makefile and
/// from the file alone. One that names another catalog has its import read from
/// the file that one gives, and the step that opens its input says by which.
#[test]
fn a_command_naming_the_plans_own_catalog_is_run() {
    let root = scratch("own-catalog");
    write(
        &root.join("source.ofn"),
        "Prefix(:=<http://example.org/slim/>)\n\
         Ontology(<http://example.org/source.owl>\n\
         Import(<http://example.org/dep.owl>)\n\
         Declaration(Class(<http://example.org/slim/SLIM_0000001>))\n\
         )\n",
    );
    write(
        &root.join("dep.ofn"),
        "Prefix(:=<http://example.org/dep/>)\n\
         Ontology(<http://example.org/dep.owl>\n\
         Declaration(Class(<http://example.org/dep/DEP_0000001>))\n\
         )\n",
    );
    write(
        &root.join("catalog-v001.xml"),
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n\
         <catalog prefer=\"public\" xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n\
         \x20 <uri name=\"http://example.org/dep.owl\" uri=\"dep.ofn\"/>\n\
         </catalog>\n",
    );
    write(
        &root.join("dep2.ofn"),
        "Prefix(:=<http://example.org/dep/>)\n\
         Ontology(<http://example.org/dep.owl>\n\
         Declaration(Class(<http://example.org/dep/DEP_0000002>))\n\
         )\n",
    );
    write(
        &root.join("other.xml"),
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n\
         <catalog prefer=\"public\" xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n\
         \x20 <uri name=\"http://example.org/dep.owl\" uri=\"dep2.ofn\"/>\n\
         </catalog>\n",
    );
    write(
        &root.join("Makefile"),
        "ROBOT = robot\n\
         \n\
         merged.owl: source.ofn\n\
         \t$(ROBOT) merge --catalog catalog-v001.xml -i $< -o $@\n\
         \n\
         other.owl: source.ofn\n\
         \t$(ROBOT) merge --catalog other.xml -i $< -o $@\n",
    );
    let om = |args: &[&str]| bin().args(["make"]).args(args).arg("-C").arg(&root).output().unwrap();
    let err = |out: &std::process::Output| String::from_utf8_lossy(&out.stderr).to_string();

    let out = om(&["--plan-only", "--regenerate"]);
    assert!(out.status.success(), "the build did not plan:\n{}", err(&out));
    let plan = std::fs::read_to_string(root.join("owlmake.yaml")).unwrap();
    assert!(!plan.contains("unsupported-options"), "a catalog is refused:\n{plan}");
    assert!(!entry(&plan, "merged.owl").contains("boundary"), "the plan's own catalog is stated again:\n{plan}");
    assert!(entry(&plan, "other.owl").contains("catalog: other.xml"), "another catalog is not stated:\n{plan}");

    let run = |what: &str| {
        let _ = std::fs::remove_file(root.join("merged.owl"));
        let out = om(&["merged.owl"]);
        assert!(out.status.success(), "{what}: the build failed:\n{}", err(&out));
        let merged = std::fs::read_to_string(root.join("merged.owl")).unwrap();
        assert!(merged.contains("DEP_0000001"), "{what}: the import was not merged through the catalog:\n{merged}");
        assert!(!merged.contains("DEP_0000002"), "{what}: the import is the other catalog's:\n{merged}");
        let _ = std::fs::remove_file(root.join("other.owl"));
        let out = om(&["other.owl"]);
        assert!(out.status.success(), "{what}: the build by another catalog failed:\n{}", err(&out));
        let merged = std::fs::read_to_string(root.join("other.owl")).unwrap();
        assert!(
            merged.contains("DEP_0000002") && !merged.contains("DEP_0000001"),
            "{what}: the import was not read through the catalog the command names:\n{merged}"
        );
    };
    run("with the Makefile");
    std::fs::rename(root.join("Makefile"), root.join("Makefile.stash")).unwrap();
    run("from the file alone");

    let _ = std::fs::remove_dir_all(&root);
}

/// A catalog a line names ahead of its first command is the one its commands open
/// their documents by, whatever a command names itself: the first of several, on a
/// chain that opens a file, a pattern or nothing, on a command that writes a table,
/// and in each command of a line. The one `$(ROBOT)` names is the plan's own, and a
/// line that starts the program by another name has the conventional one. The plan
/// names the catalog, and the target is built by it with the Makefile and from the
/// file alone, whether the repository holds a `catalog-v001.xml` or not (#760).
#[test]
fn a_catalog_named_ahead_of_the_commands_is_the_one_they_open_by() {
    let dir = scratch("catalog_ahead");
    let imported = |from: &str| {
        format!(
            "Ontology(<http://x.org/dep.owl>\nDeclaration(Class(<http://x.org/D>))\n\
             AnnotationAssertion(<http://www.w3.org/2000/01/rdf-schema#label> <http://x.org/D> \"from {from}\")\n)\n"
        )
    };
    let maps_to = |from: &str| {
        format!(
            "<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\
             <uri name=\"http://x.org/dep.owl\" uri=\"{from}.ofn\"/></catalog>\n"
        )
    };
    let laid_out = |makefile: &str, conventional: bool| {
        let _ = std::fs::remove_dir_all(&dir);
        write(&dir.join("Makefile"), makefile);
        write(
            &dir.join("b.ofn"),
            "Ontology(<http://x.org/b.owl>\nImport(<http://x.org/dep.owl>)\n\
             Declaration(Class(<http://x.org/B>))\nSubClassOf(<http://x.org/B> <http://x.org/D>)\n)\n",
        );
        write(&dir.join("plain.ofn"), "Ontology(<http://x.org/plain.owl>\nDeclaration(Class(<http://x.org/P>))\n)\n");
        write(&dir.join("t.tsv"), "ID\tLabel\nID\tLABEL\nhttp://x.org/C\tc\n");
        for from in ["there", "third", "conventional"] {
            write(&dir.join(format!("{from}.ofn")), &imported(from));
            if from != "conventional" {
                write(&dir.join(format!("{from}.xml")), &maps_to(from));
            }
        }
        if conventional {
            write(&dir.join("catalog-v001.xml"), &maps_to("conventional"));
        }
    };
    let launcher = "ROBOT = robot --catalog there.xml\n";
    // What is assigned, the recipe, and the catalog its import is found by.
    let cases = [
        ("", "robot --catalog there.xml merge -i b.ofn -o $@", "there"),
        ("", "robot --catalog=there.xml merge --catalog third.xml -i b.ofn -o $@", "there"),
        ("", "robot --catalog there.xml --catalog third.xml merge -i b.ofn -o $@", "there"),
        ("", "robot --catalog there.xml merge -i plain.ofn merge --catalog third.xml -i b.ofn -o $@", "there"),
        ("", "robot --catalog there.xml template -t t.tsv merge -i b.ofn -o $@", "there"),
        ("", "robot --catalog there.xml merge --inputs 'b.o*' -o $@", "there"),
        ("", "robot merge --catalog there.xml --inputs 'b.o*' -o $@", "there"),
        ("", "robot --catalog there.xml export -i b.ofn --header 'SubClass Of' --export $@", "there"),
        ("", "robot export --catalog there.xml -i b.ofn --header 'SubClass Of' --export $@", "there"),
        ("", "robot annotate --catalog there.xml -i b.ofn -a rdfs:comment x export --header 'SubClass Of' --export $@", "there"),
        ("", "robot --catalog there.xml merge -i b.ofn -o $@ || echo no", "there"),
        ("", "if [ -f b.ofn ]; then robot --catalog there.xml merge -i b.ofn -o $@; fi", "there"),
        ("", "mkdir -p d && robot --catalog there.xml merge -i b.ofn -o $@", "there"),
        (launcher, "$(ROBOT) --catalog third.xml merge --catalog third.xml -i b.ofn -o $@", "there"),
        (launcher, "$(ROBOT) export -i b.ofn --header 'SubClass Of' --export $@", "there"),
        (launcher, "robot --catalog third.xml merge -i b.ofn -o $@", "third"),
        (launcher, "robot merge -i b.ofn -o $@", "conventional"),
    ];
    for (assigned, recipe, from) in cases {
        let goal = if recipe.contains("export") { "out.tsv" } else { "out.ofn" };
        let makefile = format!("{assigned}{goal}: b.ofn\n\t{recipe}\n");
        let file = if from == "conventional" { "catalog-v001.xml".to_string() } else { format!("{from}.xml") };
        for (how, conventional) in [("with the Makefile", true), ("without a `catalog-v001.xml`", false), ("from the file alone", true)] {
            if from == "conventional" && !conventional {
                continue;
            }
            laid_out(&makefile, conventional);
            if how == "from the file alone" {
                let out = bin().args(["make", "--plan-only", "--regenerate", "-C"]).arg(&dir).output().unwrap();
                assert!(out.status.success(), "the build did not plan:\n{}", String::from_utf8_lossy(&out.stderr));
                let plan = std::fs::read_to_string(dir.join("owlmake.yaml")).unwrap();
                assert!(plan.contains(&file), "the plan names no `{file}`:\n{makefile}\n{plan}");
                std::fs::remove_file(dir.join("Makefile")).unwrap();
                // What a run would do says so too, ahead of the commands.
                let out = bin().args(["make", "-n", goal, "-C"]).arg(&dir).output().unwrap();
                let said = String::from_utf8_lossy(&out.stdout);
                assert_eq!(said.matches("--catalog").count(), 1, "{makefile}\n{said}");
                assert!(said.contains(&format!("robot --catalog {file} ")), "{makefile}\n{said}");
            }
            let out = bin().args(["make", goal, "-C"]).arg(&dir).output().unwrap();
            let said = String::from_utf8_lossy(&out.stderr);
            let made = std::fs::read_to_string(dir.join(goal)).unwrap_or_default();
            let read: Vec<&str> =
                ["there", "third", "conventional"].into_iter().filter(|f| made.contains(&format!("from {f}"))).collect();
            assert_eq!((out.status.success(), read), (true, vec![from]), "{how}:\n{makefile}\n{said}");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A release built at the repository root is already where it is published:
/// the product is left as it is and the build succeeds, however the directory
/// is spelled (the current directory, a symlink to it), with the Makefile and
/// from the plan alone.
#[test]
fn a_release_built_at_the_root_keeps_its_product() {
    let root = scratch("root_release");
    write(
        &root.join("source.ofn"),
        "Prefix(:=<http://example.org/slim/>)\n\
         Ontology(<http://example.org/source.owl>\n\
         Declaration(Class(<http://example.org/slim/SLIM_0000001>))\n\
         )\n",
    );
    write(
        &root.join("Makefile"),
        "ONT = slim\n\
         ROBOT = robot\n\
         \n\
         all: $(ONT).owl\n\
         \n\
         prep.owl: source.ofn\n\
         \t$(ROBOT) convert -i $< -o $@\n\
         \n\
         $(ONT).owl: prep.owl\n\
         \t$(ROBOT) convert -i $< -o $@\n",
    );
    let link = scratch("root_release_link");
    let _ = std::fs::remove_file(&link);
    std::os::unix::fs::symlink(&root, &link).unwrap();

    let here = || bin().arg("make").current_dir(&root).output().unwrap();
    let linked = || bin().args(["make", "-C"]).arg(&link).output().unwrap();
    let dotted = || bin().args(["make", "-C"]).arg(root.join(".")).output().unwrap();
    let check = |how: &str, out: std::process::Output| {
        let log = String::from_utf8_lossy(&out.stderr).to_string();
        assert!(out.status.success(), "{how}: the build failed:\n{log}");
        assert!(log.contains("Building slim.owl"), "{how}: the release was not built:\n{log}");
        let product = std::fs::read_to_string(root.join("slim.owl"))
            .unwrap_or_else(|e| panic!("{how}: slim.owl is gone after the build ({e}):\n{log}"));
        assert!(product.contains("SLIM_0000001"), "{how}: slim.owl lost its content:\n{product}");
    };
    let rebuild = |how: &str, run: &dyn Fn() -> std::process::Output| {
        std::fs::remove_file(root.join("slim.owl")).unwrap();
        check(how, run());
    };

    check("in the root, with the Makefile", here());
    rebuild("through a symlink, with the Makefile", &linked);
    rebuild("as `<root>/.`, with the Makefile", &dotted);

    let out = bin().args(["make", "--plan-only", "--regenerate", "-C"]).arg(&root).output().unwrap();
    assert!(out.status.success(), "the plan file was not written:\n{}", String::from_utf8_lossy(&out.stderr));
    let stash = scratch("root_release_stash");
    std::fs::create_dir_all(&stash).unwrap();
    std::fs::rename(root.join("Makefile"), stash.join("Makefile")).unwrap();
    rebuild("in the root, from the plan", &here);
    rebuild("through a symlink, from the plan", &linked);
    rebuild("as `<root>/.`, from the plan", &dotted);

    let _ = std::fs::remove_file(&link);
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&stash);
}

/// A source file the default goal names has no rule and needs none, so planning
/// says nothing of it and a bare build only asks for it to be there. Where it is
/// not, the build fails and names it, after the work the goal names before it, as
/// GNU Make 4.3 does for each of these (`No rule to make target`, status 2) — and
/// from the plan alone as with the Makefile, since the plan names the file whether
/// or not the tree held it when the plan was written. A file a recipe of the goal
/// writes on the way is there in its turn, and a phony name with no rule is made of
/// nothing. What the goal needs after a `|` is asked for, and made, as the rest is.
#[test]
fn a_default_goal_asks_for_its_source_files_and_nothing_is_said_of_them() {
    let made = "out.txt:\n\techo made > $@\n";
    // The Makefile, the source files, and the one the build is then left without.
    let cases: [(&str, String, &[&str], Option<&str>); 9] = [
        ("recipe", "out.txt: input.txt\n\tcp input.txt out.txt\n".into(), &["input.txt"], Some("input.txt")),
        ("recipe-of-two", "out.txt: a.txt b.txt\n\tcat $^ > $@\n".into(), &["a.txt", "b.txt"], Some("b.txt")),
        ("group", format!("all: out.txt notes.txt\n\n{made}"), &["notes.txt"], Some("notes.txt")),
        ("alias", format!("all: every\n\nevery: out.txt notes.txt\n\n{made}"), &["notes.txt"], Some("notes.txt")),
        ("order-only", format!("all: out.txt | notes.txt\n\n{made}"), &["notes.txt"], Some("notes.txt")),
        (
            "order-only-under-an-alias",
            format!("all: every\n\nevery: out.txt | notes.txt\n\n{made}"),
            &["notes.txt"],
            Some("notes.txt"),
        ),
        ("order-only-made", format!("all: first.txt | out.txt\n\nfirst.txt:\n\techo first > $@\n\n{made}"), &[], None),
        (
            "listing",
            format!("all: out.txt $(patsubst parts/%.a,parts/%.b,$(wildcard parts/*.a))\n\n{made}"),
            &["parts/x.a", "parts/y.a", "parts/x.b", "parts/y.b"],
            Some("parts/y.b"),
        ),
        (
            "made-on-the-way",
            ".PHONY: all step nothing\nall: step out.txt nothing\n\nstep:\n\techo made > out.txt\n".into(),
            &[],
            None,
        ),
    ];
    for (name, makefile, sources, taken) in &cases {
        let root = scratch(&format!("default_goal_sources_{name}"));
        let om = |args: &[&str]| {
            let out = bin().arg("make").args(args).arg("-C").arg(&root).output().unwrap();
            (out.status.code(), String::from_utf8_lossy(&out.stderr).to_string())
        };
        let plan = || {
            let (status, said) = om(&["--plan-only", "--regenerate"]);
            assert_eq!(status, Some(0), "{name}: the plan was not written:\n{said}");
            assert!(!said.contains("skipped"), "{name}: planning says something is skipped:\n{said}");
            std::fs::read_to_string(root.join("owlmake.yaml")).unwrap()
        };
        let builds = |how: &str| {
            let _ = std::fs::remove_file(root.join("out.txt"));
            let (status, said) = om(&[]);
            assert_eq!(status, Some(0), "{name}, {how}:\n{said}");
            assert!(root.join("out.txt").is_file(), "{name}, {how}: `out.txt` was not made:\n{said}");
            assert!(!said.contains("skipped"), "{name}, {how}: the build says something is skipped:\n{said}");
        };
        let fails = |how: &str, without: &str| {
            let _ = std::fs::remove_file(root.join("out.txt"));
            let (status, said) = om(&[]);
            assert_eq!(status, Some(2), "{name}, {how}, without `{without}`:\n{said}");
            assert!(said.contains(&format!("no rule to make target `{without}`")), "{name}, {how}:\n{said}");
            assert_eq!(
                root.join("out.txt").exists(),
                !name.starts_with("recipe"),
                "{name}, {how}: what the goal names before `{without}` is built, and no recipe that reads it runs:\n{said}"
            );
        };

        write(&root.join("Makefile"), makefile);
        for source in *sources {
            write(&root.join(source), source);
        }
        let planned = plan();
        builds("with the Makefile");
        if let Some(without) = taken {
            std::fs::remove_file(root.join(without)).unwrap();
            assert_eq!(plan(), planned, "{name}: the plan holds whether `{without}` is there");
            fails("with the Makefile", without);
        }
        std::fs::remove_file(root.join("Makefile")).unwrap();
        if let Some(without) = taken {
            fails("from the plan alone", without);
            write(&root.join(without), without);
        }
        builds("from the plan alone");
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// A default goal that is one of the release's products is built as that
/// product: the first rule makes the input of the file named after `ONT`, so a
/// bare build makes that input and stops. `all`, which names the product
/// itself, still builds it. The same from the file alone.
#[test]
fn a_default_goal_inside_the_release_builds_that_goal_alone() {
    let root = scratch("goal_in_release");
    let ont = root.join("src/ontology");
    write(
        &ont.join("source.ofn"),
        "Prefix(:=<http://example.org/slim/>)\n\
         Ontology(<http://example.org/source.owl>\n\
         Declaration(Class(<http://example.org/slim/SLIM_0000001>))\n\
         )\n",
    );
    write(
        &ont.join("Makefile"),
        "ONT = slim\n\
         ROBOT = robot\n\
         \n\
         prep.owl: source.ofn\n\
         \t$(ROBOT) convert -i $< -o $@\n\
         \n\
         $(ONT).owl: prep.owl\n\
         \t$(ROBOT) convert -i $< -o $@\n\
         \n\
         all: $(ONT).owl\n",
    );
    let om = |args: &[&str]| bin().args(["make"]).args(args).arg("-C").arg(&ont).output().unwrap();
    let err = |out: &std::process::Output| String::from_utf8_lossy(&out.stderr).to_string();
    let built = |name: &str| ont.join(name).exists() || root.join(name).exists();
    let clear = || {
        for dir in [&ont, &root] {
            for name in ["prep.owl", "slim.owl"] {
                let _ = std::fs::remove_file(dir.join(name));
            }
        }
    };

    let out = om(&["--plan-only", "--regenerate"]);
    assert!(out.status.success(), "the build did not plan:\n{}", err(&out));
    let plan = std::fs::read_to_string(root.join("owlmake.yaml")).unwrap();
    assert!(
        plan.contains("default_targets: [prep.owl]\n"),
        "the plan does not record the default goal:\n{plan}"
    );

    let bare = |what: &str| {
        clear();
        let out = om(&[]);
        assert!(
            out.status.success() && built("prep.owl") && !built("slim.owl"),
            "{what}: a bare build did not make the default goal alone:\n{}",
            err(&out)
        );
    };
    bare("with the Makefile");
    std::fs::rename(ont.join("Makefile"), root.join("Makefile.stash")).unwrap();
    bare("from the file alone");

    let out = om(&["all"]);
    assert!(out.status.success() && built("slim.owl"), "`all` did not build the product:\n{}", err(&out));

    let _ = std::fs::remove_dir_all(&root);
}

/// A command's `-o $@` part way through a chain writes the target as the
/// document stands there, and a file written after `--add-prefixes` declares
/// those prefixes to whatever reads it back. `tests/fixtures/add-prefixes-chain`
/// holds MONDO's two rules over a small ontology:
///
/// ```text
/// x.owl tmp/x.owl.ofn: in.owl
///     robot merge -i $< annotate -V … -o $@ convert --add-prefixes prefixes.jsonld -f ofn -o tmp/x.owl.ofn
/// x.obo: tmp/x.owl.ofn
///     robot annotate -i $< … convert --check false -f obo -o $@.tmp.obo && grep -v ^owl-axioms $@.tmp.obo > $@ …
/// ```
///
/// Planned from the Makefile and built from the plan alone, with `-B` (as
/// MONDO's CI runs it) and without, all three files are the ones ROBOT 1.9.8
/// writes.
#[test]
fn a_target_written_part_way_through_a_chain_lacks_the_prefixes_added_after_it() {
    let root = scratch("add_prefixes_chain");
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/add-prefixes-chain");
    for name in ["Makefile", "in.owl", "prefixes.jsonld"] {
        write(&root.join(name), &std::fs::read_to_string(fixture.join(name)).unwrap());
    }
    let om = |args: &[&str]| bin().args(["make"]).args(args).arg("-C").arg(&root).output().unwrap();
    let err = |out: &std::process::Output| String::from_utf8_lossy(&out.stderr).to_string();
    let read = |name: &str| std::fs::read_to_string(root.join(name)).unwrap_or_default();
    let robot = |name: &str| std::fs::read_to_string(fixture.join("robot-1.9.8").join(name)).unwrap();

    let out = om(&["--plan-only", "--regenerate"]);
    assert!(out.status.success(), "the build did not plan:\n{}", err(&out));
    std::fs::rename(root.join("Makefile"), root.join("Makefile.stash")).unwrap();

    for forced in [true, false] {
        for name in ["x.owl", "x.obo", "tmp"] {
            let _ = std::fs::remove_file(root.join(name));
            let _ = std::fs::remove_dir_all(root.join(name));
        }
        let args: &[&str] = if forced { &["-B", "x.owl", "x.obo"] } else { &["x.owl", "x.obo"] };
        let out = om(args);
        assert!(out.status.success(), "{args:?}: the build from the plan failed:\n{}", err(&out));

        let owl = read("x.owl");
        assert!(
            !owl.contains("xmlns:OMIM="),
            "{args:?}: x.owl declares the prefixes the chain adds after it writes x.owl:\n{owl}"
        );
        assert_eq!(owl, robot("x.owl"), "{args:?}: x.owl is not what ROBOT writes");
        assert_eq!(read("tmp/x.owl.ofn"), robot("tmp/x.owl.ofn"), "{args:?}: tmp/x.owl.ofn is not what ROBOT writes");

        let obo = read("x.obo");
        assert!(
            obo.contains("idspace: OMIM https://omim.org/entry/") && obo.contains("skos:exactMatch OMIM:100100"),
            "{args:?}: x.obo is made from tmp/x.owl.ofn, which declares `OMIM`, but has no `idspace: OMIM` \
             line or does not shorten with it:\n{obo}"
        );
        assert_eq!(obo, robot("x.obo"), "{args:?}: x.obo is not what ROBOT writes");
    }

    let _ = std::fs::remove_dir_all(&root);
}

/// A configuration that tests `MIR` and never `IMP`, and has no import modules,
/// has no `imports` switch: a target made from a mirror is an ordinary target,
/// and `IMP=false` on the command line pins nothing. After the file it is made
/// from changes, `all IMP=false` makes it again, as GNU Make 4.3 does, where
/// `IMP` is a name the Makefile never reads. The plan says no more: no target
/// exists `when: [imports]`. The same from the file alone.
#[test]
fn a_switch_the_configuration_never_tests_pins_nothing() {
    let root = scratch("untested_switch");
    write(&root.join("seed.txt"), "first\n");
    write(&root.join("source.txt"), "upstream\n");
    write(
        &root.join("Makefile"),
        "MIR = true\n\
         \n\
         ifeq ($(MIR),true)\n\
         mirror/source.txt: source.txt\n\
         \tmkdir -p mirror && cp source.txt $@\n\
         endif\n\
         \n\
         slim.txt: mirror/source.txt seed.txt\n\
         \tcat mirror/source.txt seed.txt > $@\n\
         \n\
         all: slim.txt\n",
    );
    let om = |args: &[&str]| bin().args(["make"]).args(args).arg("-C").arg(&root).output().unwrap();
    let err = |out: &std::process::Output| String::from_utf8_lossy(&out.stderr).to_string();

    let out = om(&["--plan-only", "--regenerate"]);
    assert!(out.status.success(), "the build did not plan:\n{}", err(&out));
    let plan = std::fs::read_to_string(root.join("owlmake.yaml")).unwrap();
    assert!(!plan.contains("imports"), "the plan declares an `imports` switch the configuration never tests:\n{plan}");

    let rebuilt = |what: &str, seed: &str| {
        let out = om(&["all"]);
        assert!(out.status.success(), "{what}: the build failed:\n{}", err(&out));
        // Older than the seed that changes next, whatever the clock's grain.
        let hour_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
        for made in ["mirror/source.txt", "slim.txt"] {
            let file = std::fs::File::options().write(true).open(root.join(made)).unwrap();
            file.set_modified(hour_ago).unwrap();
        }
        write(&root.join("seed.txt"), seed);
        let out = om(&["all", "IMP=false"]);
        assert!(out.status.success(), "{what}: the build under `IMP=false` failed:\n{}", err(&out));
        assert_eq!(
            std::fs::read_to_string(root.join("slim.txt")).unwrap(),
            format!("upstream\n{seed}"),
            "{what}: `IMP=false` kept `slim.txt` though the configuration never reads `IMP`:\n{}",
            err(&out)
        );
    };
    rebuilt("with the Makefile", "second\n");
    std::fs::rename(root.join("Makefile"), root.with_extension("Makefile.stash")).unwrap();
    rebuilt("from the file alone", "third\n");

    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_file(root.with_extension("Makefile.stash"));
}

/// A switch no run mentions has the value its configuration sets, so the rules
/// of that value are the build's, and a target one of them makes is an ordinary
/// target: made again when a file it is made from is newer than it. `MIR` and
/// `IMP` are on here, and none of the mirrors is fetched on every build; `BRI`
/// is off. Each target on disk is older than the file it is made from, and each
/// is made again by the rule of the value set, as GNU Make 4.3 makes it: by the
/// half of its conditional that is taken, by the one rule of a conditional with
/// no other half, and through a mirror whose own rule makes it from a file.
/// The same from the file alone.
#[test]
fn an_out_of_date_target_of_a_switch_no_run_mentions_is_made_again() {
    let root = scratch("switch_unmentioned");
    write(
        &root.join("Makefile"),
        "MIR = true\n\
         IMP = true\n\
         BRI = false\n\
         \n\
         out.txt: both.txt one.txt imported.txt bridged.txt imports/x.txt\n\
         \tcat $^ > $@\n\
         \n\
         ifeq ($(MIR),true)\n\
         both.txt: source.txt\n\
         \tsed 's/^/mirrored /' $< > $@\n\
         one.txt: source.txt\n\
         \tsed 's/^/fetched /' $< > $@\n\
         mirror/x.txt: source.txt\n\
         \tcp $< $@\n\
         else\n\
         both.txt: source.txt\n\
         \tsed 's/^/unmirrored /' $< > $@\n\
         endif\n\
         \n\
         ifeq ($(IMP),true)\n\
         imported.txt: source.txt\n\
         \tsed 's/^/imported /' $< > $@\n\
         imports/x.txt: mirror/x.txt\n\
         \tsed 's/^/module of /' $< > $@\n\
         else\n\
         imported.txt: source.txt\n\
         \tsed 's/^/unimported /' $< > $@\n\
         endif\n\
         \n\
         ifeq ($(BRI),true)\n\
         bridged.txt: source.txt\n\
         \tsed 's/^/bridged /' $< > $@\n\
         else\n\
         bridged.txt: source.txt\n\
         \tsed 's/^/unbridged /' $< > $@\n\
         endif\n",
    );
    let om = |args: &[&str]| bin().args(["make"]).args(args).arg("-C").arg(&root).output().unwrap();
    let err = |out: &std::process::Output| String::from_utf8_lossy(&out.stderr).to_string();
    let made = ["both.txt", "one.txt", "imported.txt", "bridged.txt", "mirror/x.txt", "imports/x.txt"];
    write(&root.join("source.txt"), "nothing\n");

    let out = om(&["--plan-only", "--regenerate"]);
    assert!(out.status.success(), "the build did not plan:\n{}", err(&out));

    let rebuilt = |what: &str, source: &str| {
        for name in made {
            write(&root.join(name), "old\n");
            age(&root.join(name), 3600);
        }
        write(&root.join("source.txt"), source);
        let out = om(&["out.txt"]);
        assert!(out.status.success(), "{what}: the build failed:\n{}", err(&out));
        assert_eq!(
            std::fs::read_to_string(root.join("out.txt")).unwrap(),
            format!("mirrored {source}fetched {source}imported {source}unbridged {source}module of {source}"),
            "{what}: a target was left as it was, or made by the rule of a value nothing set:\n{}",
            err(&out)
        );
        let _ = std::fs::remove_file(root.join("out.txt"));
    };
    rebuilt("with the Makefile", "first\n");
    std::fs::rename(root.join("Makefile"), root.with_extension("Makefile.stash")).unwrap();
    rebuilt("from the file alone", "second\n");

    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_file(root.with_extension("Makefile.stash"));
}

/// A target only the other value of a switch has a rule for may use what a
/// command prints that a build runs once, as it starts, under that value alone
/// (`NOW := $(shell …)`). A plan's own commands of that kind are run by every
/// build, so it cannot state that one: the target is refused, by the command, in
/// a run that turns the switch on and has to make it, and every other target of
/// that run is made. A run that leaves the switch off never runs the command.
/// With the Makefile and from the file alone.
#[test]
fn a_command_one_value_of_a_switch_starts_a_build_with_is_refused_where_it_is_used() {
    let root = scratch("command_of_a_half");
    let makefile = "X = false\n\
                    \n\
                    all: out.txt\n\
                    \n\
                    out.txt:\n\
                    \techo out > $@\n\
                    \n\
                    ifeq ($(X),true)\n\
                    NOW := $(shell touch ran; cat now.txt)\n\
                    dated.txt: in.txt\n\
                    \techo \"$(NOW)\" > $@\n\
                    \n\
                    plain.txt: in.txt\n\
                    \tcp $< $@\n\
                    endif\n";
    let laid_out = |plan: Option<&str>| {
        let _ = std::fs::remove_dir_all(&root);
        write(&root.join("Makefile"), makefile);
        write(&root.join("in.txt"), "in\n");
        write(&root.join("now.txt"), "now\n");
        if let Some(plan) = plan {
            write(&root.join("owlmake.yaml"), plan);
        }
    };
    let om = |args: &[&str]| bin().arg("make").args(args).arg("-C").arg(&root).output().unwrap();
    let err = |out: &std::process::Output| String::from_utf8_lossy(&out.stderr).to_string();

    laid_out(None);
    let out = om(&["--plan-only", "--regenerate"]);
    assert!(out.status.success(), "the build did not plan:\n{}", err(&out));
    let plan = std::fs::read_to_string(root.join("owlmake.yaml")).unwrap();

    for how in ["with the Makefile", "from the file alone"] {
        for (args, refused, made) in
            [(&["-k", "X=true", "dated.txt", "plain.txt"][..], true, "plain.txt"), (&["all"][..], false, "out.txt")]
        {
            laid_out(Some(&plan));
            if how != "with the Makefile" {
                std::fs::remove_file(root.join("Makefile")).unwrap();
            }
            let out = om(args);
            let told = format!("{how}, {args:?}:\n{}", err(&out));
            assert_eq!(out.status.success(), !refused, "{told}");
            let why = "how `X=true` makes `dated.txt` cannot be stated in the plan: it uses what `touch ran; cat now.txt` prints";
            assert_eq!(err(&out).contains(why), refused, "{told}");
            assert!(root.join(made).exists() && !root.join("dated.txt").exists() && !root.join("ran").exists(), "{told}");
        }
    }

    let _ = std::fs::remove_dir_all(&root);
}

/// Each half of a conditional may give a variable what a command prints that a build runs
/// once, as it starts. A plan holds the command of the half it is written under. A run
/// that turns the switch has every target that reads the variable refused, by the command
/// of its own half: one that reads it through another variable, one that has a value of
/// its own made of it, one a pattern rule makes, and one whose first pattern rule needs a
/// file that is not there. A target that reads none of it is made in both. With the
/// Makefile alone, with the file beside it, and from the file alone.
#[test]
fn a_command_each_half_of_a_conditional_has_for_a_variable_is_the_one_the_run_selects_or_is_refused() {
    let root = scratch("command_of_each_half");
    let makefile = "IMP = true\n\
                    ifeq ($(IMP),true)\n\
                    V := $(shell echo data)\n\
                    else\n\
                    V := $(shell echo more)\n\
                    endif\n\
                    W := <$(V)>\n\
                    \n\
                    out.txt:\n\
                    \techo \"$(W)\" > $@\n\
                    own.txt: OWN = its $(V)\n\
                    own.txt:\n\
                    \techo \"$(OWN)\" > $@\n\
                    %.one:\n\
                    \techo \"$* $(V)\" > $@\n\
                    %.two: %.none\n\
                    \techo none > $@\n\
                    %.two:\n\
                    \techo \"$* $(V)\" > $@\n\
                    plain.txt:\n\
                    \techo plain > $@\n";
    let err = |out: &std::process::Output| String::from_utf8_lossy(&out.stderr).to_string();
    let targets =
        [("out.txt", "<data>\n"), ("own.txt", "its data\n"), ("a.one", "a data\n"), ("a.two", "a data\n"), ("plain.txt", "plain\n")];
    for how in ["with the Makefile alone", "with the Makefile and the file", "from the file alone"] {
        for turned in [false, true] {
            let _ = std::fs::remove_dir_all(&root);
            write(&root.join("Makefile"), makefile);
            if how != "with the Makefile alone" {
                let out = bin().args(["make", "--plan-only", "--regenerate", "-C"]).arg(&root).output().unwrap();
                assert!(out.status.success(), "the build did not plan:\n{}", err(&out));
            }
            if how == "from the file alone" {
                std::fs::remove_file(root.join("Makefile")).unwrap();
            }
            for (target, holds) in targets {
                let refused = turned && target != "plain.txt";
                let mut run = bin();
                run.args(["make", target, "-C"]).arg(&root);
                if turned {
                    run.arg("IMP=false");
                }
                let out = run.output().unwrap();
                let told = format!("{target}, IMP turned {turned}, {how}:\n{}", err(&out));
                assert_eq!(out.status.success(), !refused, "{told}");
                let made = std::fs::read_to_string(root.join(target)).ok();
                assert_eq!(made.as_deref(), (!refused).then_some(holds), "{told}");
                let why = format!("how `IMP=false` makes `{target}` cannot be stated in the plan: it uses what `echo more` prints");
                assert_eq!(err(&out).contains(&why), refused, "{told}");
            }
        }
    }

    let _ = std::fs::remove_dir_all(&root);
}

/// A pattern rule that only a switch turned off has makes nothing in a run that
/// turns the switch on: neither a target asked for by name nor one another target
/// needs. A run that leaves the switch off makes both by it. With the Makefile and
/// from the file alone.
#[test]
fn a_pattern_rule_only_the_off_half_has_makes_nothing_with_the_switch_on() {
    let root = scratch("off_half_pattern");
    let makefile = "MIR = false\n\
                    all: a.out\n\
                    ifeq ($(MIR),true)\n\
                    fetched.txt:\n\
                    \techo fetched > $@\n\
                    else\n\
                    %.out: %.in\n\
                    \tcp $< $@\n\
                    endif\n";
    let err = |out: &std::process::Output| String::from_utf8_lossy(&out.stderr).to_string();
    for (goal, made, on) in [("all", "a.out", true), ("b.out", "b.out", true), ("all", "a.out", false), ("b.out", "b.out", false)] {
        for how in ["with the Makefile", "from the file alone"] {
            let _ = std::fs::remove_dir_all(&root);
            write(&root.join("Makefile"), makefile);
            write(&root.join("a.in"), "a\n");
            write(&root.join("b.in"), "b\n");
            let out = bin().args(["make", "--plan-only", "--regenerate", "-C"]).arg(&root).output().unwrap();
            assert!(out.status.success(), "the build did not plan:\n{}", err(&out));
            if how != "with the Makefile" {
                std::fs::remove_file(root.join("Makefile")).unwrap();
            }
            let mut run = bin();
            run.args(["make", goal, "-C"]).arg(&root);
            if on {
                run.arg("MIR=true");
            }
            let out = run.output().unwrap();
            let told = format!("{goal}, MIR on {on}, {how}:\n{}", err(&out));
            assert_eq!(out.status.success(), !on, "{told}");
            assert_eq!(root.join(made).exists(), !on, "{told}");
            assert_eq!(on, err(&out).contains(&format!("no rule to make target `{made}`")), "{told}");
        }
    }

    let _ = std::fs::remove_dir_all(&root);
}

/// A target of several double-colon rules runs the recipe of each whose own needs are
/// newer than the file was before any of them ran, and of every one where there is no
/// file. One that fails ends the target, and under `-k` those after it are run all the
/// same. The lines `log.txt` holds after each run are those GNU Make 4.3 leaves.
#[test]
fn each_of_a_targets_rules_is_run_for_what_it_needs_itself() {
    let root = scratch("several_rules");
    let makefile = "log.txt:: a.in\n\techo a >> $@\n\
                    log.txt:: b.in | dir\n\ttest ! -e bad\n\techo b >> $@\n\
                    log.txt:: c.mid\n\techo c >> $@\n\
                    c.mid: c.in\n\tcp $< $@\ndir:\n\tmkdir $@\n";
    // What is newer than the files are, whether the second rule fails, whether there is
    // no `log.txt`, the options, and what is then in it: `Err` where the run fails.
    type Run<'a> = (&'a [&'a str], bool, bool, &'a [&'a str], Result<&'a str, &'a str>);
    let runs: [Run; 7] = [
        (&[], false, false, &[], Ok("a b c")),
        (&[], false, false, &[], Ok("a b c")),
        (&["b.in"], false, false, &[], Ok("a b c b")),
        (&["a.in", "b.in", "c.in"], true, false, &[], Err("a b c b a")),
        (&["a.in", "b.in", "c.in"], true, false, &["-k"], Err("a b c b a a c")),
        (&[], true, true, &["-k"], Err("a c")),
        (&[], false, true, &[], Ok("a b c")),
    ];
    for how in ["with the Makefile", "from the file alone"] {
        let _ = std::fs::remove_dir_all(&root);
        write(&root.join("Makefile"), makefile);
        for name in ["a.in", "b.in", "c.in"] {
            write(&root.join(name), name);
        }
        let om = |args: &[&str]| bin().arg("make").args(args).arg("-C").arg(&root).output().unwrap();
        let out = om(&["--plan-only", "--regenerate"]);
        assert!(out.status.success(), "the build did not plan:\n{}", String::from_utf8_lossy(&out.stderr));
        if how == "from the file alone" {
            std::fs::remove_file(root.join("Makefile")).unwrap();
        }
        for (at, (newer, bad, gone, options, left)) in runs.iter().enumerate() {
            for name in *newer {
                let later = std::time::SystemTime::now() + std::time::Duration::from_secs(1);
                std::fs::File::options().append(true).open(root.join(name)).unwrap().set_modified(later).unwrap();
            }
            let _ = std::fs::remove_file(root.join("bad"));
            if *bad {
                write(&root.join("bad"), "");
            }
            if *gone {
                std::fs::remove_file(root.join("log.txt")).unwrap();
            }
            let out = om(&[&["log.txt"][..], options].concat());
            let told = format!("run {}, {how}:\n{}", at + 1, String::from_utf8_lossy(&out.stderr));
            assert_eq!(out.status.success(), left.is_ok(), "{told}");
            let lines = std::fs::read_to_string(root.join("log.txt")).unwrap();
            assert_eq!(lines.split_whitespace().collect::<Vec<_>>().join(" "), left.unwrap_or_else(|l| l), "{told}");
            // What the run after this one finds is no newer than what this one made.
            let before = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
            for name in ["a.in", "b.in", "c.in", "c.mid"] {
                std::fs::File::options().append(true).open(root.join(name)).unwrap().set_modified(before).unwrap();
            }
        }
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// Of several jobs that wait for one target, each is told that its recipe failed, whichever of
/// them comes to it first and however soon after: under `-k` none is made from the file that
/// the recipe left half written, and the recipe runs once. It is so for targets of the release
/// as for others.
#[test]
fn each_job_that_waits_for_a_target_is_told_that_it_failed() {
    let root = scratch("told_of_a_failure");
    let needing: Vec<String> = (0..12).map(|n| format!("n{n}")).collect();
    let needing = needing.join(" ");
    for (at, (released, goal)) in [("", "together"), (&needing, "all")].into_iter().enumerate() {
        let dir = root.join(at.to_string());
        let makefile = format!("MAIN_FILES = {released}\nall together: {needing}\n{needing}: p\n\tcp p $@\np: a\n\techo half >> $@; false\n");
        write(&dir.join("Makefile"), &makefile);
        write(&dir.join("a"), "a");
        let om = |args: &[&str]| bin().arg("make").args(args).arg("-C").arg(&dir).output().unwrap();
        let out = om(&["--plan-only", "--regenerate"]);
        assert!(out.status.success(), "the build did not plan:\n{}", String::from_utf8_lossy(&out.stderr));
        std::fs::remove_file(dir.join("Makefile")).unwrap();
        // Which job is let go when differs from run to run.
        for run in 0..25 {
            let out = om(&["-k", "-j12", goal]);
            let told = format!("run {run} with a release of `{released}`:\n{}", String::from_utf8_lossy(&out.stderr));
            assert!(!out.status.success(), "{told}");
            let made: Vec<&str> = needing.split(' ').filter(|name| dir.join(name).exists()).collect();
            assert!(made.is_empty(), "made from what a recipe that failed left: {made:?}, {told}");
            assert_eq!(std::fs::read_to_string(dir.join("p")).unwrap(), "half\n", "{told}");
            std::fs::remove_file(dir.join("p")).unwrap();
        }
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// Under `-k` a target whose first double-colon rule went well and a later one failed fails
/// the first target that comes to it alone: every other is made from it as its rules left it,
/// and the run has failed. One whose first rule failed fails all that need it. It is so
/// however many jobs there are, for targets of the release as for others, and for the steps
/// of `prepare_release`. The files there are after each run are those GNU Make 4.3 and
/// 4.4.1 leave.
#[test]
fn a_target_left_half_made_fails_the_first_that_needs_it() {
    let root = scratch("half_made");
    let makefile = "all: x y\n\
                    y: x\n\tcp x y\nz: x\n\tcp x z\nw: v\n\tcp v w\nv: x\n\tcp x v\n\
                    prepare_release: x y\n\techo done > released\n\
                    x:: b\n\techo two >> $@\nx:: a\n\tfalse\n\
                    p:: a\n\tfalse\np:: b\n\techo two >> $@\nq: p\n\tcp p q\nr: p\n\tcp p r\n\
                    m:: b\n\techo two >> $@\nm:: a none\n\techo one >> $@\nn o: m\n\tcp m $@\n";
    let runs: [(&[&str], &str); 15] = [
        (&["-k", "all"], "x y"),
        (&["-k", "y"], "x"),
        (&["-k", "y", "z"], "x z"),
        (&["-k", "z", "y"], "x y"),
        (&["-k", "-j4", "y", "z"], "x z"),
        (&["-k", "-j4", "all", "z"], "x y z"),
        (&["-k", "x", "y"], "x y"),
        (&["-k", "w", "y", "z"], "x y z"),
        (&["-k", "-j4", "w", "y", "z"], "x y z"),
        (&["-k", "prepare_release", "z"], "x y z"),
        (&["-k", "y", "prepare_release"], "x"),
        (&["-k", "p", "q", "r"], "p"),
        (&["-k", "n", "o"], "m o"),
        (&["-k", "-j4", "o", "n"], "m n"),
        (&["y", "z"], "x"),
    ];
    // Which of the targets are the release's: none, all of them, and those on either side of one.
    let releases = ["", "x y z w v p q r m n o", "y z q n", "x v p m"];
    let made_with = |at: usize, released: &str| {
        let dir = root.join(at.to_string());
        write(&dir.join("Makefile"), &format!("MAIN_FILES = {released}\n{makefile}"));
        ["a", "b"].iter().for_each(|name| write(&dir.join(name), name));
        let om = |args: &[&str]| bin().arg("make").args(args).arg("-C").arg(&dir).output().unwrap();
        let out = om(&["--plan-only", "--regenerate"]);
        assert!(out.status.success(), "the build did not plan:\n{}", String::from_utf8_lossy(&out.stderr));
        std::fs::remove_file(dir.join("Makefile")).unwrap();
        for (args, left) in runs {
            let out = om(args);
            let told = format!("{args:?} with a release of `{released}`:\n{}", String::from_utf8_lossy(&out.stderr));
            assert!(!out.status.success(), "{told}");
            let mut there: Vec<String> = std::fs::read_dir(&dir)
                .unwrap()
                .map(|entry| entry.unwrap().file_name().into_string().unwrap())
                .filter(|name| !["a", "b", "owlmake.yaml"].contains(&name.as_str()))
                .collect();
            there.sort();
            assert_eq!(there.join(" "), left, "{told}");
            there.iter().for_each(|name| std::fs::remove_file(dir.join(name)).unwrap());
        }
    };
    std::thread::scope(|threads| {
        for (at, released) in releases.into_iter().enumerate() {
            let made_with = &made_with;
            threads.spawn(move || made_with(at, released));
        }
    });
    let _ = std::fs::remove_dir_all(&root);
}

/// A variable that the recipe of one of a target's rules assigns is there for the rules after
/// it in a run that runs that one, and a rule with no recipe is run by that of the pattern rule
/// that fits, for what it needs and what the pattern rule needs. What is assigned is text, and
/// is as the recipe has it, a path as well. The lines `log.txt` holds after each run are those
/// GNU Make 4.3 leaves.
#[test]
fn a_rule_gives_the_next_what_it_assigns_and_takes_a_pattern_rules_recipe() {
    let root = scratch("rules_that_pass_on");
    let makefile = "log.txt:: a.in\n\t$(eval V := ./b.txt)echo a >> $@\n\
                    log.txt:: b.in\n\techo V=$(V) >> $@\nlog.txt:: c.in\n\
                    %.txt: %.src\n\techo from-$< >> $@\n";
    let runs: [(&[&str], &str); 6] = [
        (&[], "a V=./b.txt from-log.src"),
        (&[], "a V=./b.txt from-log.src"),
        (&["b.in"], "a V=./b.txt from-log.src V="),
        (&["a.in", "c.in"], "a V=./b.txt from-log.src V= a from-log.src"),
        (&["log.src"], "a V=./b.txt from-log.src V= a from-log.src from-log.src"),
        (&["a.in", "b.in"], "a V=./b.txt from-log.src V= a from-log.src from-log.src a V=./b.txt"),
    ];
    let files = ["a.in", "b.in", "c.in", "log.src"];
    write(&root.join("Makefile"), makefile);
    files.iter().for_each(|name| write(&root.join(name), name));
    let om = |args: &[&str]| bin().arg("make").args(args).arg("-C").arg(&root).output().unwrap();
    let out = om(&["--plan-only", "--regenerate"]);
    assert!(out.status.success(), "the build did not plan:\n{}", String::from_utf8_lossy(&out.stderr));
    std::fs::remove_file(root.join("Makefile")).unwrap();
    let dated = |name: &str, at: std::time::SystemTime| {
        std::fs::File::options().append(true).open(root.join(name)).unwrap().set_modified(at).unwrap();
    };
    let an_hour = std::time::Duration::from_secs(3600);
    for (at, (newer, left)) in runs.iter().enumerate() {
        newer.iter().for_each(|name| dated(name, std::time::SystemTime::now() + an_hour));
        let out = om(&["log.txt"]);
        let told = format!("run {}:\n{}", at + 1, String::from_utf8_lossy(&out.stderr));
        assert!(out.status.success(), "{told}");
        let lines = std::fs::read_to_string(root.join("log.txt")).unwrap();
        assert_eq!(lines.split_whitespace().collect::<Vec<_>>().join(" "), *left, "{told}");
        // What the next run finds is older than what this one made.
        files.iter().for_each(|name| dated(name, std::time::SystemTime::now() - an_hour));
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// What make does with a rule and no plan states is refused by name, for the
/// target it is about: nothing is made on the way to it, it is refused however new
/// a file of its name is, and under `-k` every other target is made. With the
/// Makefile and from the file alone.
#[test]
fn a_target_no_plan_can_state_is_refused_and_the_others_are_made() {
    let root = scratch("refused_target");
    // Each Makefile makes `other.txt`; the target refused; what the refusal says.
    let cases = [
        // `V` is given to what `x.txt` needs as well, whose recipe is another for it.
        (
            "x.txt: V = one\nx.txt: mid.txt Makefile\n\tcp $< $@\nmid.txt: need.txt\n\tcp $< $@\nneed.txt:\n\techo $(V) > $@\n",
            "the line `x.txt: … V = …` gives `V` to all it needs as well, and the recipe of `need.txt` reads it",
        ),
        // Both values are made of the target, and differ in what they make of it.
        (
            "V = $@\nx.txt: V = $(basename $@)\nx.txt: need.txt\n\techo $(V) > $@\nneed.txt:\n\techo $(V) > $@\n",
            "the line `x.txt: … V = …` gives `V` to all it needs as well, and the recipe of `need.txt` reads it",
        ),
        // The first is run by the recipe of the pattern rule, which names what that rule needs.
        (
            "x.txt:: need.txt\nx.txt:: other.txt\n\techo b >> $@\n%.txt: %.in\n\tcat $^ > $@\nneed.txt:\n\techo need > $@\n",
            "`x.txt` has 2 double-colon rules, one of them with no recipe, and the recipe the pattern rule for `%.txt` \
             gives it names all that rule needs",
        ),
        (
            "x.txt: V = one\nx.txt:: need.txt\nx.txt:: other.txt\n\techo b >> $@\n%.txt: %.in\n\tcp $< $@\nneed.txt:\n\techo need > $@\n",
            "and the line `x.txt: … V = …` gives the target a variable of its own",
        ),
        (
            "x.txt: export V = one\nx.txt: need.txt\n\techo $$V > $@\nneed.txt:\n\techo $$V > $@\n",
            "gives `V` to all it needs as well, and the recipe of `need.txt` reads it from its environment",
        ),
        // The build exports `V`, so whatever the recipe of `need.txt` starts has the value
        // given to `x.txt` where that is what asks for it.
        (
            "export V = all\nx.txt: V = one\nx.txt: need.txt\n\techo $$V > $@\nneed.txt:\n\t./script.sh > $@\n",
            "gives `V` to all it needs as well, and the recipe of `need.txt` starts `./script.sh`, which may read it",
        ),
        (
            "x.txt: V ?= one\nx.txt: V += two\nx.txt: need.txt\n\techo $(V) > $@\nneed.txt:\n\techo need > $@\n",
            "gives it a value only where the run has none (`?=`)",
        ),
        (
            "x.txt: VERSION = one\nx.txt: need.txt\n\techo $(VERSION) > $@\nneed.txt:\n\techo need > $@\n",
            "gives it a value of its own for an input of every run",
        ),
    ];
    let om = |args: &[&str]| bin().arg("make").args(args).arg("-C").arg(&root).output().unwrap();
    let err = |out: &std::process::Output| String::from_utf8_lossy(&out.stderr).to_string();
    for (rules, why) in cases {
        for there in [false, true] {
            for how in ["with the Makefile", "from the file alone"] {
                let _ = std::fs::remove_dir_all(&root);
                write(&root.join("Makefile"), &format!("other.txt:\n\techo other > $@\n{rules}"));
                if there {
                    write(&root.join("x.txt"), "committed\n");
                }
                let out = om(&["--plan-only", "--regenerate"]);
                assert!(out.status.success(), "{rules}: the build did not plan:\n{}", err(&out));
                if how != "with the Makefile" {
                    std::fs::remove_file(root.join("Makefile")).unwrap();
                }
                let out = om(&["-k", "x.txt", "other.txt"]);
                let told = format!("{rules}\n{how}, there {there}:\n{}", err(&out));
                assert!(!out.status.success() && err(&out).contains(why), "{told}");
                assert!(err(&out).contains("no plan can state how `x.txt` is made"), "{told}");
                assert!(root.join("other.txt").exists() && !root.join("need.txt").exists(), "{told}");
                let held = std::fs::read_to_string(root.join("x.txt")).ok();
                assert_eq!(held.as_deref(), there.then_some("committed\n"), "{told}");
            }
        }
    }

    let _ = std::fs::remove_dir_all(&root);
}

/// Where a line gives a target a variable that the recipe of something it needs reads, and
/// another pattern rule before that one may make what it needs, the files there are say
/// whether a plan can state it: it is made by the first, and refused by name where the one
/// that reads the variable makes it. A file that says how a pattern target makes a name of
/// another shape is refused as well. With the Makefile and from the file alone.
#[test]
fn a_need_made_by_a_later_pattern_rule_that_reads_a_targets_variable_is_refused() {
    let root = scratch("handed_to_a_later_rule");
    let makefile = "V = all\nx.out: V = one\nx.out: x.mid\n\tcp $< $@\n%.mid: %.a\n\techo first > $@\n\
                    %.mid: %.b\n\techo second $(V) > $@\n";
    let om = |args: &[&str]| bin().arg("make").args(args).arg("-C").arg(&root).output().unwrap();
    let err = |out: &std::process::Output| String::from_utf8_lossy(&out.stderr).to_string();
    for how in ["with the Makefile", "from the file alone"] {
        for (there, holds) in [("x.a", Some("first\n")), ("x.b", None)] {
            let _ = std::fs::remove_dir_all(&root);
            write(&root.join("Makefile"), makefile);
            write(&root.join(there), "");
            let out = om(&["--plan-only", "--regenerate"]);
            assert!(out.status.success(), "the build did not plan:\n{}", err(&out));
            if how == "from the file alone" {
                std::fs::remove_file(root.join("Makefile")).unwrap();
            }
            let out = om(&["x.out"]);
            let told = format!("{how}, {there}:\n{}", err(&out));
            assert_eq!(std::fs::read_to_string(root.join("x.out")).ok().as_deref(), holds, "{told}");
            assert_eq!(out.status.success(), holds.is_some(), "{told}");
            let why = "the line `x.out: … V = …` gives `V` to all it needs as well, and the recipe of `x.mid` reads it";
            assert!(holds.is_some() || err(&out).contains(why), "{told}");
        }
    }
    let file = root.join("owlmake.yaml");
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("only_for: x.mid"), "{text}");
    write(&file, &text.replace("only_for: x.mid", "only_for: x.out"));
    let out = om(&["x.out"]);
    let why = "is `only_for` `x.out`, which is no name of its shape";
    assert!(!out.status.success() && err(&out).contains(why), "{}", err(&out));
    let _ = std::fs::remove_dir_all(&root);
}

/// What the recipe of a pattern target makes with it is another pattern target: the file
/// says so with `made_with`, and one that names a target of one name there, or says it of
/// one, is refused by that name.
#[test]
fn what_a_pattern_target_is_made_with_is_a_pattern_target() {
    let root = scratch("made_with");
    write(&root.join("Makefile"), "x: f.g f.h\n\tcat $^ > $@\n%.g %.h: %.a\n\techo g > $*.g\n\techo h > $*.h\n");
    write(&root.join("f.a"), "");
    let om = |args: &[&str]| bin().arg("make").args(args).arg("-C").arg(&root).output().unwrap();
    let out = om(&["--plan-only", "--regenerate"]);
    assert!(out.status.success(), "the build did not plan:\n{}", String::from_utf8_lossy(&out.stderr));
    std::fs::remove_file(root.join("Makefile")).unwrap();
    let file = root.join("owlmake.yaml");
    let text = std::fs::read_to_string(&file).unwrap();
    let said = "made_with: [\"{stem}.h\"]";
    assert!(text.contains(said), "{text}");
    write(&file, &text.replace(said, "made_with: [f.h]"));
    let out = om(&["x"]);
    let told = String::from_utf8_lossy(&out.stderr).to_string();
    assert!(!out.status.success() && told.contains("target `{stem}.g` is a pattern target and has `f.h`, a target of one name"), "{told}");
    write(&file, &text);
    let out = om(&["x"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(std::fs::read_to_string(root.join("x")).unwrap(), "g\nh\n");
    let _ = std::fs::remove_dir_all(&root);
}

/// What a run's command line gives a variable stands in the place of what a line
/// gives one target, as it does in the place of what every other target has. What the
/// run's environment gives does not, and nor does a command line where the line says
/// `override`. One that a line adds to and nothing else gives a value is refused, by the
/// variable. With the Makefile alone, with the file beside it, and from the file alone.
#[test]
fn a_command_line_gives_a_variable_of_one_target_as_it_does_any() {
    let root = scratch("own_variable_given");
    let makefile = "V = of the build\n\
                    own.txt: V = its own\n\
                    own.txt:\n\
                    \techo \"$(V)\" > $@\n\
                    kept.txt: override V = its own\n\
                    kept.txt:\n\
                    \techo \"$(V)\" > $@\n\
                    other.txt:\n\
                    \techo \"$(V)\" > $@\n\
                    alone.txt: W = its own\n\
                    alone.txt:\n\
                    \techo \"$(W)\" > $@\n\
                    more.txt: W += more\n\
                    more.txt:\n\
                    \techo \"$(W)\" > $@\n\
                    PART ?= one\n\
                    D ?= $(PART)-made\n\
                    made.txt: D = its own\n\
                    made.txt:\n\
                    \techo \"$(D)\" > $@\n\
                    rest.txt:\n\
                    \techo \"$(D)\" > $@\n\
                    U = of the build\n\
                    only.txt: U = its own\n\
                    only.txt:\n\
                    \techo \"$(U)\" > $@\n";
    let err = |out: &std::process::Output| String::from_utf8_lossy(&out.stderr).to_string();
    // The target, what the run gives it, and what it then holds: nothing where the run is
    // refused.
    for (target, given, holds) in [
        ("own.txt", "V=given", Some("given\n")),
        ("own.txt", "V=its own", Some("its own\n")),
        ("own.txt", "V=of the build", Some("of the build\n")),
        ("own.txt", "env", Some("its own\n")),
        ("kept.txt", "V=given", Some("its own\n")),
        ("other.txt", "V=given", Some("given\n")),
        ("alone.txt", "W=its own", Some("its own\n")),
        ("alone.txt", "W=given", Some("given\n")),
        ("more.txt", "W=given", Some("given\n")),
        ("more.txt", "env", Some("given more\n")),
        ("alone.txt", "env", Some("its own\n")),
        ("made.txt", "D=its own", Some("its own\n")),
        ("made.txt", "D=given", Some("given\n")),
        ("rest.txt", "D=given", Some("given\n")),
        // Nothing but the target with a value of its own reads it.
        ("only.txt", "U=given", Some("given\n")),
        ("only.txt", "U=of the build", Some("of the build\n")),
        ("only.txt", "env", Some("its own\n")),
    ] {
        for how in ["with the Makefile alone", "with the Makefile and the file", "from the file alone"] {
            let _ = std::fs::remove_dir_all(&root);
            write(&root.join("Makefile"), makefile);
            if how != "with the Makefile alone" {
                let out = bin().args(["make", "--plan-only", "--regenerate", "-C"]).arg(&root).output().unwrap();
                assert!(out.status.success(), "the build did not plan:\n{}", err(&out));
            }
            if how == "from the file alone" {
                std::fs::remove_file(root.join("Makefile")).unwrap();
            }
            let mut run = bin();
            run.args(["make", target, "-C"]).arg(&root);
            if given == "env" {
                run.env("V", "given").env("W", "given");
            } else {
                run.arg(given);
            }
            let out = run.output().unwrap();
            let told = format!("{target} {given}, {how}:\n{}", err(&out));
            assert_eq!(out.status.success(), holds.is_some(), "{told}");
            assert_eq!(std::fs::read_to_string(root.join(target)).ok().as_deref(), holds, "{told}");
            let refused = format!("`{given}` asks for a build of `{target}` this plan does not describe");
            assert_eq!(err(&out).contains(&refused), holds.is_none(), "{told}");
        }
    }

    let _ = std::fs::remove_dir_all(&root);
}

/// A release artefact may be made from a target that only the other value of a
/// switch has a rule for. The run that turns the switch on makes the target and
/// then the artefact; one that leaves it off has no rule for the target, and
/// stops where the file is not there, naming it, as make does. With the Makefile
/// and from the file alone.
#[test]
fn a_release_made_from_a_target_of_the_other_value_stops_without_it() {
    let root = scratch("release_from_a_half");
    let makefile = "ONT = x\n\
                    ROBOT = robot\n\
                    X = false\n\
                    \n\
                    all: $(ONT).owl\n\
                    \n\
                    $(ONT).owl: source.ofn extra.txt\n\
                    \t$(ROBOT) convert -i $< -o $@\n\
                    \n\
                    ifeq ($(X),true)\n\
                    extra.txt:\n\
                    \techo extra > $@\n\
                    endif\n";
    let laid_out = |plan: Option<&str>| {
        let _ = std::fs::remove_dir_all(&root);
        write(&root.join("Makefile"), makefile);
        write(&root.join("source.ofn"), "Ontology(<http://example.org/source.owl>)\n");
        if let Some(plan) = plan {
            write(&root.join("owlmake.yaml"), plan);
        }
    };
    let om = |args: &[&str]| bin().arg("make").args(args).arg("-C").arg(&root).output().unwrap();
    let err = |out: &std::process::Output| String::from_utf8_lossy(&out.stderr).to_string();

    laid_out(None);
    let out = om(&["--plan-only", "--regenerate"]);
    assert!(out.status.success(), "the build did not plan:\n{}", err(&out));
    let plan = std::fs::read_to_string(root.join("owlmake.yaml")).unwrap();
    assert!(plan.contains("artefact: true"), "the plan releases nothing:\n{plan}");

    for how in ["with the Makefile", "from the file alone"] {
        for (args, on) in [(&["x.owl"][..], false), (&[], false), (&["x.owl", "X=true"], true), (&["X=true"], true)] {
            laid_out(Some(&plan));
            if how != "with the Makefile" {
                std::fs::remove_file(root.join("Makefile")).unwrap();
            }
            let out = om(args);
            let told = format!("{how}, {args:?}:\n{}", err(&out));
            assert_eq!(out.status.success(), on, "{told}");
            assert_eq!((root.join("x.owl").exists(), root.join("extra.txt").exists()), (on, on), "{told}");
            assert_eq!(err(&out).contains("no rule to make target `extra.txt`, needed by `x.owl`"), !on, "{told}");
        }
    }

    let _ = std::fs::remove_dir_all(&root);
}

/// A target only `ifeq ($(IMP),true)` has a rule for is of the imports, also
/// where the build has other files made from a mirror: `IMP=false` keeps it
/// however old it is. It is made by an ordinary rule of its own, though, so a run
/// that says nothing of `IMP` makes it again when what it is made from is newer.
/// With the Makefile and from the file alone.
#[test]
fn a_target_the_imports_switch_guards_is_kept_only_when_the_run_says_so() {
    let root = scratch("guarded_beside_a_mirror");
    let makefile = "IMP = true\n\
                    MIR = true\n\
                    \n\
                    all: made.txt imports/local-a.txt\n\
                    \n\
                    ifeq ($(MIR),true)\n\
                    mirror/a.txt: upstream.txt\n\
                    \tcp $< $@\n\
                    endif\n\
                    \n\
                    imports/local-a.txt: mirror/a.txt\n\
                    \tcp $< $@\n\
                    \n\
                    ifeq ($(IMP),true)\n\
                    made.txt: in.txt\n\
                    \tcp $< $@\n\
                    endif\n";
    let laid_out = |plan: Option<&str>| {
        let _ = std::fs::remove_dir_all(&root);
        write(&root.join("Makefile"), makefile);
        if let Some(plan) = plan {
            write(&root.join("owlmake.yaml"), plan);
        }
        let hours_ago = [("upstream.txt", 5), ("mirror/a.txt", 4), ("imports/local-a.txt", 3), ("made.txt", 2), ("in.txt", 0)];
        for (file, hours) in hours_ago {
            write(&root.join(file), &format!("{file} as committed\n"));
            let at = std::time::SystemTime::now() - std::time::Duration::from_secs(hours * 3600);
            let file = std::fs::OpenOptions::new().write(true).open(root.join(file)).unwrap();
            file.set_times(std::fs::FileTimes::new().set_modified(at)).unwrap();
        }
    };
    let om = |args: &[&str]| bin().arg("make").args(args).arg("-C").arg(&root).output().unwrap();
    let err = |out: &std::process::Output| String::from_utf8_lossy(&out.stderr).to_string();

    laid_out(None);
    let out = om(&["--plan-only", "--regenerate"]);
    assert!(out.status.success(), "the build did not plan:\n{}", err(&out));
    let plan = std::fs::read_to_string(root.join("owlmake.yaml")).unwrap();

    for how in ["with the Makefile", "from the file alone"] {
        for (args, made) in [
            (&["made.txt", "IMP=false"][..], false),
            (&["made.txt", "--keep", "imports"], false),
            (&["made.txt", "IMP=true"], true),
            (&["made.txt"], true),
            (&[], true),
        ] {
            laid_out(Some(&plan));
            if how != "with the Makefile" {
                std::fs::remove_file(root.join("Makefile")).unwrap();
            }
            let out = om(args);
            let told = format!("{how}, {args:?}:\n{}", err(&out));
            assert!(out.status.success(), "{told}");
            let holds = std::fs::read_to_string(root.join("made.txt")).unwrap();
            assert_eq!(holds, if made { "in.txt as committed\n" } else { "made.txt as committed\n" }, "{told}");
        }
    }

    let _ = std::fs::remove_dir_all(&root);
}

/// `IMP=false` takes away the rules that stand under the switch, so a module whose rule
/// stands outside it is made again when its mirror is newer, as make makes it. `--keep
/// imports` names the group and keeps every module, whatever its rule stands under, and
/// `--rebuild imports` makes every one again. The same where nothing reads `IMP`, with the
/// Makefile and from the file alone.
#[test]
fn keeping_the_imports_by_name_keeps_a_module_the_switch_does_not_cover() {
    let root = scratch("kept_by_name");
    let rules = "IMPORTS = a\n\
                 out.txt: imports/a_import.owl\n\
                 \tcat $< > $@\n\
                 imports/a_import.owl: mirror/a.owl\n\
                 \tcat $< > $@\n\
                 mirror/a.owl: a.ofn\n\
                 \tcat $< > $@\n";
    let reads_the_switch = format!("IMP = true\n{rules}ifeq ($(IMP),true)\nother.txt: a.ofn\n\tcp $< $@\nendif\n");
    let om = |args: &[&str]| bin().arg("make").args(args).arg("-C").arg(&root).output().unwrap();
    for (makefile, how) in [(rules, "nothing reads IMP"), (&reads_the_switch, "another rule stands under IMP")] {
        for from_the_file in [false, true] {
            for (args, newer, made) in [
                (&["out.txt", "IMP=false"][..], true, true),
                (&["out.txt", "--keep", "imports"], true, false),
                (&["out.txt"], true, true),
                (&["out.txt", "--rebuild", "imports"], false, true),
                (&["out.txt"], false, false),
            ] {
                let _ = std::fs::remove_dir_all(&root);
                write(&root.join("Makefile"), makefile);
                let ages = [("a.ofn", 5), ("mirror/a.owl", if newer { 1 } else { 4 }), ("imports/a_import.owl", 3), ("out.txt", 2)];
                for (file, hours) in ages {
                    let text = format!("Ontology(<http://example.org/{file}>)\n");
                    write(&root.join(file), &text);
                    let at = std::time::SystemTime::now() - std::time::Duration::from_secs(hours * 3600);
                    let file = std::fs::OpenOptions::new().write(true).open(root.join(file)).unwrap();
                    file.set_times(std::fs::FileTimes::new().set_modified(at)).unwrap();
                }
                if from_the_file {
                    let planned = om(&["--plan-only", "--regenerate"]);
                    assert!(planned.status.success(), "{}", String::from_utf8_lossy(&planned.stderr));
                    std::fs::remove_file(root.join("Makefile")).unwrap();
                }
                let out = om(args);
                let told = format!("{how}, from the file: {from_the_file}, {args:?}:\n{}", String::from_utf8_lossy(&out.stderr));
                assert!(out.status.success(), "{told}");
                let module = std::fs::read_to_string(root.join("imports/a_import.owl")).unwrap();
                assert_eq!(module.contains("mirror/a.owl"), made, "{told}");
            }
        }
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// The default goal is the first rule a configuration defines, so one that sits
/// in a conditional on a switch is the goal under one value of the switch alone.
/// Here `fetched.ofn: clean` is defined under `MIR=true` and the rule after it
/// makes `copy.owl` from the fetched file: a bare build under `MIR=false` makes
/// `copy.owl` and leaves the fetched file where it is, and one under `MIR=true`
/// clears and fetches. The same from the file alone.
#[test]
fn a_default_goal_inside_a_switch_is_the_goal_under_that_value_alone() {
    let root = scratch("goal_in_switch");
    let ont = root.join("src/ontology");
    write(
        &ont.join("source.ofn"),
        "Prefix(:=<http://example.org/slim/>)\n\
         Ontology(<http://example.org/source.owl>\n\
         Declaration(Class(<http://example.org/slim/SLIM_0000001>))\n\
         )\n",
    );
    write(
        &ont.join("Makefile"),
        "ROBOT = robot\n\
         MIR = true\n\
         \n\
         ifeq ($(MIR),true)\n\
         fetched.ofn: clean\n\
         \tcp source.ofn $@\n\
         endif\n\
         \n\
         copy.owl: fetched.ofn\n\
         \t$(ROBOT) convert -i $< -o $@\n\
         \n\
         clean:\n\
         \trm -f fetched.ofn copy.owl\n\
         .PHONY: clean\n",
    );
    let om = |args: &[&str]| bin().args(["make"]).args(args).arg("-C").arg(&ont).output().unwrap();
    let err = |out: &std::process::Output| String::from_utf8_lossy(&out.stderr).to_string();
    let built = |name: &str| ont.join(name).exists() || root.join(name).exists();

    let out = om(&["--plan-only", "--regenerate"]);
    assert!(out.status.success(), "the build did not plan:\n{}", err(&out));
    let plan = std::fs::read_to_string(root.join("owlmake.yaml")).unwrap();
    assert!(
        plan.contains("default_target_cases:\n- {group: mirrors, value: \"false\", targets: [fetched.ofn, copy.owl]}\n"),
        "the plan does not record the goal of a build under `MIR=false`:\n{plan}"
    );

    let bare = |what: &str| {
        for name in ["fetched.ofn", "copy.owl"] {
            let _ = std::fs::remove_file(ont.join(name));
            let _ = std::fs::remove_file(root.join(name));
        }
        let out = om(&[]);
        assert!(
            out.status.success() && built("fetched.ofn") && !built("copy.owl"),
            "{what}: a bare build did not clear and fetch alone:\n{}",
            err(&out)
        );
        let out = om(&["MIR=false"]);
        assert!(
            out.status.success() && built("fetched.ofn") && built("copy.owl"),
            "{what}: a bare build under `MIR=false` did not make the goal of that value from the file \
             fetched before it:\n{}",
            err(&out)
        );
    };
    bare("with the Makefile");
    std::fs::rename(ont.join("Makefile"), root.join("Makefile.stash")).unwrap();
    bare("from the file alone");

    let _ = std::fs::remove_dir_all(&root);
}

/// A rule that runs every query of a folder and merges what each one writes,
/// and a check over every query of another folder but one, are stated with the
/// folders' patterns: a pair of a query and the file it writes for each name,
/// the first of the written files as what the merge opens over, and the name
/// left out. A rule that makes one file for each query states each file's own
/// intermediate as what its merge opens over. The plan is as it was written
/// after a query is added and another removed, and a build from it alone
/// writes for the files there are what ROBOT 1.9.10 writes
/// (`tests/fixtures/listed-queries/robot`) and runs a check added to the
/// folder.
#[test]
fn a_plan_only_repo_runs_the_queries_a_folder_holds() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/listed-queries");
    let root = scratch("listed_queries");
    copy_tree(&fixture.join("src"), &root.join("src"));
    let ont = root.join("src/ontology");
    for dir in ["tmp", "reports", "parts"] {
        std::fs::create_dir_all(ont.join(dir)).unwrap();
    }
    let om = |args: &[&str]| bin().args(["make"]).args(args).arg("-C").arg(&ont).output().unwrap();
    let err = |out: &std::process::Output| String::from_utf8_lossy(&out.stderr).to_string();

    let out = om(&["--plan-only", "--regenerate"]);
    assert!(out.status.success(), "the build did not plan:\n{}", err(&out));
    let plan = std::fs::read_to_string(root.join("owlmake.yaml")).unwrap();
    for stated in [
        "selects: [{each: \"../sparql/tags/*-tags.sparql\", as: {query: \"{each:path}\", output: \"tmp/{each:stem}.ttl\"}}]\n",
        "{op: boundary, input: {each: \"../sparql/tags/*-tags.sparql\", first: true, as: \"tmp/{each:stem}.ttl\"}}\n",
        "    - {each: \"../sparql/qc/qc-*.sparql\", except: [../sparql/qc/qc-skip.sparql], as: \"{each:path}\"}\n",
        // A target made for each file opens over its own file, not the first
        // of them all.
        "- {op: boundary, input: \"tmp/{each:stem}.part.ttl\"}\n",
    ] {
        assert!(plan.contains(stated), "the plan does not state\n{stated}\n{plan}");
    }
    std::fs::rename(ont.join("Makefile"), root.join("Makefile.stash")).unwrap();

    let out = om(&["all_parts"]);
    assert!(out.status.success(), "the build of a file for each query failed:\n{}", err(&out));
    for name in ["a-tags.owl", "b-tags.owl"] {
        assert_eq!(
            std::fs::read_to_string(ont.join("parts").join(name)).unwrap(),
            std::fs::read_to_string(fixture.join("robot/parts").join(name)).unwrap(),
            "parts/{name}, against robot/parts"
        );
    }

    let written = |robot: &str, names: &[&str]| {
        for name in names {
            assert_eq!(
                std::fs::read_to_string(ont.join("tmp").join(name)).unwrap(),
                std::fs::read_to_string(fixture.join("robot").join(robot).join(name)).unwrap(),
                "tmp/{name}, against robot/{robot}"
            );
        }
    };
    let out = om(&["tmp/tags.ttl", "qc.txt"]);
    assert!(out.status.success(), "the build failed from the file alone:\n{}", err(&out));
    written("ab", &["a-tags.ttl", "b-tags.ttl", "tags.ttl"]);
    assert!(ont.join("qc.txt").exists(), "the check over every query but the one left out did not pass");

    // One query goes and another comes.
    std::fs::remove_file(root.join("src/sparql/tags/a-tags.sparql")).unwrap();
    std::fs::copy(fixture.join("added/c-tags.sparql"), root.join("src/sparql/tags/c-tags.sparql")).unwrap();
    std::fs::remove_file(ont.join("tmp/tags.ttl")).unwrap();
    let out = om(&["tmp/tags.ttl"]);
    assert!(out.status.success(), "the build failed after the folder changed:\n{}", err(&out));
    written("bc", &["b-tags.ttl", "c-tags.ttl", "tags.ttl"]);

    // A check that comes to the folder is run, and this one finds rows.
    std::fs::copy(fixture.join("added/qc-every.sparql"), root.join("src/sparql/qc/qc-every.sparql")).unwrap();
    std::fs::remove_file(ont.join("qc.txt")).unwrap();
    let out = om(&["qc.txt"]);
    assert!(
        !out.status.success() && !ont.join("qc.txt").exists(),
        "a check added to the folder was not run:\n{}",
        err(&out)
    );
    assert_eq!(std::fs::read_to_string(root.join("owlmake.yaml")).unwrap(), plan, "the plan file was rewritten");

    let _ = std::fs::remove_dir_all(&root);
}

/// A recipe that lists the files it is about to publish stops at the listing
/// when one of them is not there: the listing is a step of the plan, and what
/// follows it does not run. The same from the file alone.
#[test]
fn a_listing_of_named_files_stops_its_recipe_when_one_is_missing() {
    let root = scratch("listing_guard");
    let ont = root.join("src/ontology");
    write(&ont.join("source.txt"), "one\n");
    write(
        &ont.join("Makefile"),
        "asset.txt: source.txt\n\
         \tcp source.txt $@\n\
         \n\
         .PHONY: publish\n\
         publish:\n\
         \tls -alt asset.txt notes.txt\n\
         \tcp asset.txt published.txt\n",
    );
    let om = |args: &[&str]| bin().args(["make"]).args(args).arg("-C").arg(&ont).output().unwrap();
    let err = |out: &std::process::Output| String::from_utf8_lossy(&out.stderr).to_string();
    let published = || ont.join("published.txt").exists() || root.join("published.txt").exists();

    let out = om(&["--plan-only", "--regenerate"]);
    assert!(out.status.success(), "the build did not plan:\n{}", err(&out));
    let plan = std::fs::read_to_string(root.join("owlmake.yaml")).unwrap();
    assert!(plan.contains("ls -alt asset.txt notes.txt"), "the plan does not hold the listing:\n{plan}");

    let publish = |what: &str| {
        let _ = std::fs::remove_file(ont.join("notes.txt"));
        let _ = std::fs::remove_file(ont.join("published.txt"));
        let out = om(&[]);
        assert!(out.status.success(), "{what}: the file to publish was not made:\n{}", err(&out));
        let out = om(&["publish"]);
        assert!(
            !out.status.success() && !published(),
            "{what}: the recipe went on past a listing of a file that is not there:\n{}",
            err(&out)
        );
        write(&ont.join("notes.txt"), "two\n");
        let out = om(&["publish"]);
        assert!(out.status.success() && published(), "{what}: the recipe did not run:\n{}", err(&out));
    };
    publish("with the Makefile");
    std::fs::rename(ont.join("Makefile"), root.join("Makefile.stash")).unwrap();
    publish("from the file alone");

    let _ = std::fs::remove_dir_all(&root);
}

/// A default goal that reaches every release product through a grouping
/// target (`all: qc all_things`, `all_things: <the product>`) is the release:
/// the plan lists the release where the goal reaches it, after the check, and a
/// bare build runs the check, then the release plan. It copies nothing to the
/// repository root, where no recipe of the goal puts anything: that is what
/// `prepare_release` is for. The same from the file alone.
#[test]
fn a_default_goal_that_reaches_the_release_through_a_group_is_the_release() {
    let root = scratch("goal_reaches_release");
    let ont = root.join("src/ontology");
    write(
        &ont.join("source.ofn"),
        "Prefix(:=<http://example.org/slim/>)\n\
         Ontology(<http://example.org/source.owl>\n\
         Declaration(Class(<http://example.org/slim/SLIM_0000001>))\n\
         )\n",
    );
    write(
        &ont.join("Makefile"),
        "ONT = slim\n\
         ROBOT = robot\n\
         \n\
         all: qc all_things\n\
         \n\
         all_things: $(ONT).owl\n\
         \n\
         qc:\n\
         \techo checked >> qc.log\n\
         .PHONY: all all_things qc\n\
         \n\
         prep.owl: source.ofn\n\
         \t$(ROBOT) convert -i $< -o $@\n\
         \n\
         $(ONT).owl: prep.owl\n\
         \t$(ROBOT) convert -i $< -o $@\n",
    );
    let om = |args: &[&str]| bin().args(["make"]).args(args).arg("-C").arg(&ont).output().unwrap();
    let err = |out: &std::process::Output| String::from_utf8_lossy(&out.stderr).to_string();

    let out = om(&["--plan-only", "--regenerate"]);
    assert!(out.status.success(), "the build did not plan:\n{}", err(&out));
    let plan = std::fs::read_to_string(root.join("owlmake.yaml")).unwrap();
    assert!(
        plan.contains(
            "default_targets: [qc, slim.owl, all_things]\n"
        ),
        "the plan does not list the release where the goal reaches it:\n{plan}"
    );

    let bare = |what: &str| {
        for path in [ont.join("slim.owl"), ont.join("prep.owl"), root.join("slim.owl"), ont.join("qc.log")] {
            let _ = std::fs::remove_file(path);
        }
        let out = om(&[]);
        let log = err(&out);
        assert!(out.status.success(), "{what}: the bare build failed:\n{log}");
        assert!(log.contains("executing release plan"), "{what}: the release plan did not run:\n{log}");
        assert!(ont.join("slim.owl").is_file(), "{what}: the release was not built:\n{log}");
        assert!(!root.join("slim.owl").exists(), "{what}: the bare build published the release:\n{log}");
        let checked = std::fs::read_to_string(ont.join("qc.log")).unwrap_or_default();
        assert_eq!(checked.lines().count(), 1, "{what}: the check did not run once:\n{log}");
        assert!(
            log.find("running target `qc`") < log.find("executing release plan"),
            "{what}: the check did not run before the release:\n{log}"
        );
    };
    bare("with the Makefile");
    std::fs::rename(ont.join("Makefile"), root.join("Makefile.stash")).unwrap();
    bare("from the file alone");

    let _ = std::fs::remove_dir_all(&root);
}

/// What `om all` writes outside the ontology directory is what a rule names there:
/// a prerequisite of `all` at the root of the repository or in a folder of it, and
/// a goal given by such a path beside `all`. With the Makefile and from the file
/// alone.
#[test]
fn all_writes_outside_the_ontology_directory_only_what_a_rule_says() {
    let artefact = "x.owl: x-edit.ofn\n\trobot convert -i $< -o $@\n";
    let says = |all: &str| format!("ONT = x\n{all}.PHONY: all\n{artefact}");
    let plain = says("all: x.owl\n");
    let paths = says("all: x.owl ../../x.owl ../../release/x.owl\n")
        + "../../x.owl: x.owl\n\tcp $< $@\n\
           ../../release/x.owl: x.owl\n\tmkdir -p $(dir $@)\n\tcp $< $@\n";
    let table = plain.clone() + "../../table.csv: x.owl\n\techo made > $@\n";
    let cases: [(&str, &str, &[&str], &[&str]); 3] = [
        ("plain", &plain, &["all"], &["src/ontology/x.owl"]),
        ("paths", &paths, &["all"], &["release/x.owl", "src/ontology/x.owl", "x.owl"]),
        ("table", &table, &["all", "../../table.csv"], &["src/ontology/x.owl", "table.csv"]),
    ];
    for (name, makefile, goals, expected) in cases {
        let root = scratch(&format!("all_{name}"));
        let ont = root.join("src/ontology");
        write(&ont.join("Makefile"), makefile);
        write(
            &ont.join("x-edit.ofn"),
            "Ontology(<http://example.org/x.owl>\nDeclaration(Class(<http://example.org/X_1>))\n)\n",
        );
        let files = ["release/x.owl", "src/ontology/x.owl", "table.csv", "x.owl"];
        for alone in [false, true] {
            if alone {
                let out = bin().args(["make", "--plan-only", "--regenerate", "-C"]).arg(&ont).output().unwrap();
                assert!(out.status.success(), "{name}: {}", String::from_utf8_lossy(&out.stderr));
                std::fs::remove_file(ont.join("Makefile")).unwrap();
            }
            for command in [&[][..], &["make"]] {
                for file in files {
                    let _ = std::fs::remove_file(root.join(file));
                }
                let out = bin().args(command).args(goals).arg("-C").arg(&ont).output().unwrap();
                let said = String::from_utf8_lossy(&out.stderr);
                assert!(out.status.success(), "{name}, `om {command:?} {goals:?}`, alone: {alone}:\n{said}");
                let made: Vec<&str> = files.into_iter().filter(|f| root.join(f).is_file()).collect();
                assert_eq!(made, expected, "{name}, `om {command:?} {goals:?}`, alone: {alone}:\n{said}");
            }
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// A target's recipe runs at most once in an invocation, however many ways the
/// run reaches it: as a prerequisite of the default goal and again as the file
/// the goal's recipe would read, or as a goal named on the command line ahead
/// of a goal that needs it. That holds for a phony target and for one whose
/// recipe leaves no file of its name, with the Makefile and from the file alone.
#[test]
fn a_target_runs_once_in_an_invocation() {
    let root = scratch("runs_once");
    write(
        &root.join("Makefile"),
        "stamp.txt: clean\n\
         \techo built > stamp.txt\n\
         \n\
         clean:\n\
         \techo cleaned >> clean.log\n\
         .PHONY: clean\n\
         \n\
         other.txt: prepare clean\n\
         \techo other > other.txt\n\
         \n\
         prepare:\n\
         \techo prepared >> prepare.log\n",
    );
    let lines = |name: &str| {
        std::fs::read_to_string(root.join(name)).map(|t| t.lines().count()).unwrap_or(0)
    };
    let run = |what: &str, args: &[&str], ran: &[(&str, usize)]| {
        for name in ["stamp.txt", "other.txt", "clean.log", "prepare.log"] {
            let _ = std::fs::remove_file(root.join(name));
        }
        let out = bin().args(["make"]).args(args).arg("-C").arg(&root).output().unwrap();
        let err = String::from_utf8_lossy(&out.stderr).to_string();
        assert!(out.status.success(), "{what}: `om make {}` failed:\n{err}", args.join(" "));
        for (name, n) in ran {
            assert_eq!(lines(name), *n, "{what}: `om make {}`, lines of {name}:\n{err}", args.join(" "));
        }
    };
    let all = |what: &str| {
        run(what, &[], &[("clean.log", 1), ("stamp.txt", 1), ("prepare.log", 0), ("other.txt", 0)]);
        run(what, &["clean", "stamp.txt"], &[("clean.log", 1), ("stamp.txt", 1)]);
        run(what, &["other.txt"], &[("clean.log", 1), ("prepare.log", 1), ("other.txt", 1)]);
        run(
            what,
            &["prepare", "clean", "stamp.txt", "other.txt"],
            &[("clean.log", 1), ("prepare.log", 1), ("stamp.txt", 1), ("other.txt", 1)],
        );
    };
    all("with the Makefile");
    let out = bin().args(["make", "--plan-only", "--regenerate", "-C"]).arg(&root).output().unwrap();
    assert!(out.status.success(), "the plan file was not written:\n{}", String::from_utf8_lossy(&out.stderr));
    let stash = scratch("runs_once_stash");
    std::fs::create_dir_all(&stash).unwrap();
    std::fs::rename(root.join("Makefile"), stash.join("Makefile")).unwrap();
    all("from the file alone");

    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&stash);
}

/// The release version is what a file holds as a run starts. Where a pattern rule makes that
/// file again in the run, a recipe that stamps the version after it would have the new one
/// in make: it is refused by name, with the Makefile and from the plan alone. A run that
/// does not make the file, that names the version, or that only makes the file, builds.
#[test]
fn a_version_file_the_run_makes_again_is_refused_where_the_version_is_used() {
    let root = scratch("version_made_again");
    write(
        &root.join("Makefile"),
        "VERSION = $(shell cat n.txt)\n\
         all: out.txt\n\
         out.txt:\n\
         \techo \"v$(VERSION)\" > $@\n\
         %.txt: %.src\n\
         \tcp $< $@\n",
    );
    let om = |args: &[&str]| bin().args(["make"]).args(args).arg("-C").arg(&root).output().unwrap();
    let check = |how: &str| {
        let run = |args: &[&str]| {
            let _ = std::fs::remove_file(root.join("out.txt"));
            write(&root.join("n.txt"), "7\n");
            write(&root.join("n.src"), "9\n");
            age(&root.join("n.txt"), 3600);
            let out = om(args);
            let made = std::fs::read_to_string(root.join("out.txt")).unwrap_or_default();
            (out.status.success(), made, String::from_utf8_lossy(&out.stderr).to_string())
        };
        let built = |args: &[&str], expected: &str| {
            let (ok, made, err) = run(args);
            assert!(ok && made == expected, "{how}: {args:?} made {made:?}:\n{err}");
        };
        built(&["out.txt"], "v7\n");
        built(&["n.txt", "out.txt", "VERSION=5"], "v5\n");
        built(&["n.txt"], "");
        let (ok, made, err) = run(&["n.txt", "out.txt"]);
        assert!(!ok && made.is_empty() && err.contains("read from `n.txt`"), "{how}: made {made:?}:\n{err}");
        // The file is made now, and the next run reads what it holds.
        let out = om(&["n.txt", "out.txt"]);
        assert!(out.status.success(), "{how}: {}", String::from_utf8_lossy(&out.stderr));
        assert_eq!(std::fs::read_to_string(root.join("out.txt")).unwrap(), "v9\n", "{how}");
    };
    check("with the Makefile");
    let out = om(&["--plan-only", "--regenerate"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    std::fs::remove_file(root.join("Makefile")).unwrap();
    check("from the plan alone");
    let _ = std::fs::remove_dir_all(&root);
}

/// A name only a pattern rule makes is built by name, with the Makefile and
/// from the file alone, by the rule GNU Make 4.3 takes for it: of the rules
/// whose pattern fits the name, the one that leaves the shortest stem
/// (`ab%.out` over `a%.out` for `abc.out`), and of two that leave stems of one
/// length, the first defined (`c%.res` over `%d.res` for `cxd.res`). A rule
/// that reads what its stem holds — gives it to a function, or names a
/// variable with it — makes each name as it does there. One that reads it in a
/// way no plan states is listed, and a name of its shape is refused, naming what
/// the rule reads; the rest of the build is planned and built as ever.
#[test]
fn a_name_only_a_pattern_rule_makes_is_built_by_the_rule_make_takes() {
    let root = scratch("pattern_rules");
    write(
        &root.join("Makefile"),
        "all: base.txt\n\
         \n\
         base.txt:\n\
         \techo base > $@\n\
         \n\
         a%.out:\n\
         \techo \"first $*\" > $@\n\
         \n\
         ab%.out:\n\
         \techo \"second $*\" > $@\n\
         \n\
         c%.res:\n\
         \techo \"first c $*\" > $@\n\
         \n\
         %d.res:\n\
         \techo \"second c $*\" > $@\n\
         \n\
         TAXON_x = 9606\n\
         codes-%.txt:\n\
         \techo $(subst _,:,$*) > $@\n\
         \n\
         taxa-%.txt:\n\
         \techo $(TAXON_$*) > $@\n\
         \n\
         count-%.txt:\n\
         \techo $(words $(TAXON_$*)) > $@\n\
         \n\
         said-%.txt:\n\
         \techo $(if $(TAXON_$*),known,not known) > $@\n\
         \n\
         flat-%.txt:\n\
         \techo $(foreach part,$(PARTS_$*),-i $(notdir $(part))) > $@\n",
    );
    let om = |args: &[&str]| bin().args(["make"]).args(args).arg("-C").arg(&root).output().unwrap();
    let err = |out: &std::process::Output| String::from_utf8_lossy(&out.stderr).to_string();
    let read = |name: &str| std::fs::read_to_string(root.join(name)).unwrap_or_default();
    let check = |how: &str| {
        let listed = String::from_utf8_lossy(&om(&["--list-targets"]).stdout).to_string();
        for pattern in ["a{stem}.out", "ab{stem}.out", "c{stem}.res", "{stem}d.res", "codes-{stem}.txt", "count-{stem}.txt"] {
            assert!(listed.lines().any(|l| l == pattern), "{how}: `{pattern}` is not listed:\n{listed}");
        }
        for name in ["abc.out", "cxd.res", "base.txt", "codes-a_b.txt", "taxa-x.txt"] {
            let _ = std::fs::remove_file(root.join(name));
        }
        let out = om(&["abc.out", "cxd.res", "all", "codes-a_b.txt", "taxa-x.txt"]);
        assert!(out.status.success(), "{how}: the names were not built:\n{}", err(&out));
        assert_eq!(read("abc.out"), "second c\n", "{how}: `abc.out` was not built by the rule of the shortest stem");
        assert_eq!(read("cxd.res"), "first c xd\n", "{how}: `cxd.res` was not built by the first of two rules");
        assert_eq!(read("base.txt"), "base\n", "{how}: the rest of the build did not run");
        assert_eq!(read("codes-a_b.txt"), "a:b\n", "{how}: a function of the stem");
        assert_eq!(read("taxa-x.txt"), "9606\n", "{how}: a variable the stem names");
        // Each is what a name of its shape shows it by: the last, a run that gives the variable
        // a folder no value of the configuration has.
        for (args, says) in [
            (&["count-x.txt"][..], "$(words "),
            (&["said-x.txt"], "$(if …)"),
            (&["flat-x.txt", "PARTS_x=src/one.txt src/two.txt"], "is made otherwise"),
        ] {
            let out = om(args);
            assert!(
                !out.status.success() && err(&out).contains(says) && !root.join(args[0]).exists(),
                "{how}: `{}` was not refused for what the rule makes of the text the stem names:\n{}",
                args[0],
                err(&out)
            );
        }
    };
    check("with the Makefile");
    let out = om(&["--plan-only", "--regenerate"]);
    assert!(out.status.success(), "the plan file was not written:\n{}", err(&out));
    let stash = scratch("pattern_rules_stash");
    std::fs::create_dir_all(&stash).unwrap();
    std::fs::rename(root.join("Makefile"), stash.join("Makefile")).unwrap();
    check("from the file alone");

    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&stash);
}

/// What a build with no Makefile is told, it can act on in `owlmake.yaml`. A
/// plan that names an ontology and marks no target a release artefact says so
/// in the file's own terms: `artefact: true`, under `targets:`. It sends the
/// reader to no Makefile, recipe variable or `release:` rule, and doing what it
/// says covers the release, which a run then builds. The standard build's rule for
/// a product the repository has to build itself names the key of the file that
/// states it.
#[test]
fn a_plan_only_repo_is_told_what_to_change_in_its_own_file() {
    let root = scratch("own_file_messages");
    write(
        &root.join("source.ofn"),
        "Prefix(:=<http://example.org/slim/>)\n\
         Ontology(<http://example.org/source.owl>\n\
         Declaration(Class(<http://example.org/slim/SLIM_0000001>))\n\
         )\n",
    );
    // `ONT` is read, so the plan has an id; no product is named after it.
    write(
        &root.join("Makefile"),
        "ONT = pr\n\
         ROBOT = robot\n\
         \n\
         $(ONT)_slim.owl: source.ofn\n\
         \t$(ROBOT) convert -i $< -o $@\n\
         \n\
         all: $(ONT)_slim.owl\n",
    );
    let om = |dir: &Path, args: &[&str]| bin().args(["make"]).args(args).arg("-C").arg(dir).output().unwrap();
    let said = |out: &std::process::Output| {
        format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr))
    };
    // What only a repository that still has its build files could look at.
    let elsewhere = ["Makefile", "$(", "`release:`", "override"];

    let out = om(&root, &["--plan-only", "--regenerate"]);
    assert!(out.status.success(), "the repository did not plan:\n{}", said(&out));
    let file = root.join("owlmake.yaml");
    let plan = std::fs::read_to_string(&file).unwrap();
    assert!(plan.lines().any(|l| l == "id: pr"), "{plan}");
    assert!(!plan.contains("artefact: true"), "the fixture marks a release artefact:\n{plan}");

    let stash = scratch("own_file_messages_stash");
    std::fs::create_dir_all(&stash).unwrap();
    std::fs::rename(root.join("Makefile"), stash.join("Makefile")).unwrap();

    let out = om(&root, &["--plan-only"]);
    let text = said(&out);
    let gap = text.lines().find(|l| l.contains("no release artefact")).unwrap_or_else(|| {
        panic!("a plan with an id and no release artefact reported no gap:\n{text}")
    });
    for part in ["owlmake.yaml", "`targets:`", "`artefact: true`", "pr.owl"] {
        assert!(gap.contains(part), "the gap does not say `{part}`:\n{gap}");
    }
    for part in elsewhere {
        assert!(!gap.contains(part), "the gap sends a plan-only repository to `{part}`:\n{gap}");
    }

    // Doing what the gap says covers the release, and the release builds.
    let marked = plan.replacen("- {target: pr_slim.owl, ", "- {target: pr_slim.owl, artefact: true, ", 1);
    assert_ne!(marked, plan, "the plan states no `pr_slim.owl` target:\n{plan}");
    write(&file, &marked);
    let out = om(&root, &["--plan-only"]);
    let text = said(&out);
    assert!(
        out.status.success() && !text.contains("no release artefact") && text.contains("[✓] pr_slim.owl"),
        "marking the target `artefact: true` did not cover the release:\n{text}"
    );
    let out = om(&root, &["all"]);
    assert!(
        out.status.success() && root.join("pr_slim.owl").is_file(),
        "the release did not build the marked artefact:\n{}",
        said(&out)
    );

    // The standard build cannot build a `custom-` artefact; its rule says where
    // the repository states how.
    let standard = scratch("own_file_messages_standard");
    write(
        &standard.join("xx-edit.ofn"),
        "Prefix(:=<http://purl.obolibrary.org/obo/xx.owl#>)\n\
         Ontology(<http://purl.obolibrary.org/obo/xx.owl>\n\
         Declaration(Class(<http://purl.obolibrary.org/obo/XX_0000001>))\n\
         )\n",
    );
    write(&standard.join("owlmake.yaml"), "id: xx\nrelease_artefacts: [base, custom-special]\nexport_formats: [owl]\n");
    let out = om(&standard, &["special.owl"]);
    let text = said(&out);
    let line = text.lines().find(|l| l.contains("custom release artefact")).unwrap_or_else(|| {
        panic!("the rule for a custom artefact did not say it has to be written:\n{text}")
    });
    assert!(
        !out.status.success() && line.contains("under targets: in owlmake.yaml"),
        "the rule does not name where the repository states the artefact:\n{text}"
    );
    assert!(!line.contains("Makefile"), "the rule sends a plan-only repository to a Makefile:\n{line}");

    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&stash);
    let _ = std::fs::remove_dir_all(&standard);
}

/// A repository whose one mirror is what a SPARQL endpoint answers, as OBA's
/// SwissLipids mirror is. The rule for `tmp/q_sub.sparql` writes a CONSTRUCT
/// query from the import's term list, and the pattern rule for `tmp/q_%.ttl`
/// POSTs the query a file of that name holds, put on one line, as the form
/// field `query`, asking for Turtle. The mirror merges what the endpoint
/// answered.
fn endpoint_mirror_fixture(root: &Path, endpoint: &str) {
    let ont = root.join("src/ontology");
    write(
        &ont.join("sl-edit.ofn"),
        "Prefix(:=<http://example.org/sl/>)\n\
         Ontology(<http://example.org/sl.owl>\n\
         Import(<http://example.org/sl/imports/lip_import.owl>)\n\
         Declaration(Class(<http://example.org/sl/SL_0000001>))\n\
         )\n",
    );
    write(
        &ont.join("catalog-v001.xml"),
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n\
         <catalog prefer=\"public\" xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n\
         <uri name=\"http://example.org/sl/imports/lip_import.owl\" uri=\"imports/lip_import.owl\"/>\n\
         </catalog>\n",
    );
    write(&ont.join("imports/lip_terms.txt"), "LIP:2\n");
    let endpoint = format!("ENDPOINT = {endpoint}");
    let makefile = [
        "ONT = sl",
        "SRC = sl-edit.ofn",
        "ROBOT = robot",
        "TMPDIR = tmp",
        "IMPORTDIR = imports",
        "BASE = http://example.org/sl",
        "IMPORTS = lip",
        endpoint.as_str(),
        r#"PREFIXES="PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema\#> PREFIX LIP: <http://example.org/lip/LIP_>""#,
        "",
        "all: sl.owl",
        "",
        "$(TMPDIR)/q_sub.sparql: $(IMPORTDIR)/lip_terms.txt",
        "\tmkdir -p $(TMPDIR)",
        "\techo $(PREFIXES) > $@",
        "\techo \"CONSTRUCT { ?s rdfs:subClassOf ?o } WHERE { VALUES ?s { \" >> $@",
        "\tcat $< >> $@",
        "\techo \"} ?s rdfs:subClassOf ?o }\" >> $@",
        "",
        "$(TMPDIR)/q_%.ttl: $(TMPDIR)/q_%.sparql",
        concat!("\t", r"$(eval Q := $(shell tr '\n' ' ' < $< | sed 's/\#/\\#/g'))"),
        concat!("\t", r"curl -L -H 'accept:text/turtle' '$(ENDPOINT)' \"),
        "\t\t--data-urlencode 'query=$(Q)' -o $@",
        "",
        "mirror/lip.owl: $(TMPDIR)/q_sub.ttl",
        "\t$(ROBOT) merge $(patsubst %, -i %, $^) convert --output $@",
        "",
        "imports/%_import.owl: mirror/%.owl imports/%_terms.txt",
        "\t$(ROBOT) extract -i $< -T imports/$*_terms.txt --method BOT -O $(BASE)/$@ -o $@",
        "",
        "sl.owl: $(SRC) imports/lip_import.owl",
        "\t$(ROBOT) merge -i $(SRC) -o $@",
        "",
    ]
    .join("\n");
    write(&ont.join("Makefile"), &makefile);
}

/// What [`serve_endpoint`] answers every request with.
const ENDPOINT_ANSWER: &str = "@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n\
    <http://example.org/lip/LIP_2> rdfs:subClassOf <http://example.org/lip/LIP_1> ;\n\
    \x20   rdfs:label \"answered by the endpoint\" .\n";

/// One request [`serve_endpoint`] was sent: its request line, its headers as
/// sent, and its body.
type Sent = (String, Vec<(String, String)>, Vec<u8>);

/// Answer every request on a local port with [`ENDPOINT_ANSWER`] as Turtle,
/// dated years ago, and record each request whole. The port, and the record.
fn serve_endpoint() -> (u16, std::sync::Arc<std::sync::Mutex<Vec<Sent>>>) {
    use std::io::{BufRead as _, BufReader, Read as _, Write as _};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let sent = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let record = sent.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut request = String::new();
            let _ = reader.read_line(&mut request);
            let mut headers = Vec::new();
            loop {
                let mut header = String::new();
                if reader.read_line(&mut header).unwrap_or(0) == 0 || header.trim().is_empty() {
                    break;
                }
                if let Some((name, value)) = header.split_once(':') {
                    headers.push((name.trim().to_string(), value.trim().to_string()));
                }
            }
            let length = headers
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case("content-length"))
                .map_or(0, |(_, v)| v.parse::<usize>().unwrap());
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            record.lock().unwrap().push((request.trim_end().to_string(), headers, body));
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: text/turtle\r\nLast-Modified: Thu, 01 Jan 2015 00:00:00 GMT\r\n\
                 Content-Length: {}\r\nConnection: close\r\n\r\n{ENDPOINT_ANSWER}",
                ENDPOINT_ANSWER.len()
            );
        }
    });
    (port, sent)
}

/// **The acceptance test applied to a mirror a SPARQL endpoint answers.**
///
/// The rule that asks the endpoint is a step of the plan: a fetch that POSTs
/// the form field `query`, what the recipe's own command prints of the query file when
/// the recipe runs, with the `accept` header the recipe gives. The plan states the command
/// and holds none of the query, and with the build configuration gone the mirror
/// is built: the query file from the term list, the endpoint asked with the
/// bytes curl sends for the recipe, and the mirror from the answer.
#[test]
fn a_plan_only_repo_builds_a_mirror_a_sparql_endpoint_answers() {
    let root = scratch("endpoint");
    let (port, sent) = serve_endpoint();
    endpoint_mirror_fixture(&root, &format!("http://127.0.0.1:{port}/sparql/"));
    let ont = root.join("src/ontology");
    let ok = |args: &[&str]| -> String {
        let out = bin().arg("make").args(args).arg("-C").arg(&ont).output().unwrap();
        let log = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        assert!(out.status.success(), "`om make {}` failed:\n{log}", args.join(" "));
        log
    };

    // ---- the plan names the query file and holds none of the query ---------
    ok(&["--plan-only", "--regenerate"]);
    let plan_text = std::fs::read_to_string(root.join("owlmake.yaml")).unwrap();
    let ttl = entry(&plan_text, "tmp/q_sub.ttl");
    let endpoint = format!("ENDPOINT: {{default: http://127.0.0.1:{port}/sparql/,");
    assert!(plan_text.contains(&endpoint), "the address a run may give is not the endpoint's:\n{plan_text}");
    for expected in [
        "  needs: [tmp/q_sub.sparql]\n",
        "op: fetch",
        "url: \"{param:ENDPOINT}\"",
        "headers: [accept:text/turtle]",
        r##"{command: "tr '\\n' ' ' < tmp/q_sub.sparql | sed 's/\\#/\\\\#/g'","##,
        "as_assignment: {before: nothing, after: nothing}",
        "single_quoted: true",
        "form: [{name: query, value: \"{capture:1}\"}]",
    ] {
        assert!(ttl.contains(expected), "the endpoint's answer is not fetched as the rule asks for it ({expected}):\n{ttl}");
    }
    assert!(!ttl.contains("CONSTRUCT"), "the plan holds the query the file held when it was written:\n{ttl}");
    entry(&plan_text, "tmp/q_sub.sparql");

    // ---- move the build file OUT OF THE TREE ------------------------------
    let stash = scratch("endpoint_stash");
    std::fs::create_dir_all(&stash).unwrap();
    std::fs::rename(ont.join("Makefile"), stash.join("Makefile")).unwrap();

    // ---- the mirror, from what the endpoint answers ------------------------
    let before = std::time::SystemTime::now() - std::time::Duration::from_secs(5);
    ok(&["mirror/lip.owl"]);
    let requests = sent.lock().unwrap().clone();
    assert_eq!(requests.len(), 1, "{requests:?}");
    let (request, headers, body) = &requests[0];
    assert_eq!(request, "POST /sparql/ HTTP/1.1");
    let header = |name: &str| -> Vec<&str> {
        headers.iter().filter(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str()).collect()
    };
    assert_eq!(header("accept"), ["text/turtle"], "{headers:?}");
    assert_eq!(header("content-type"), ["application/x-www-form-urlencoded"], "{headers:?}");
    // What curl 8.5.0 sends for this recipe under GNU Make 4.3 (odkfull v1.6).
    assert_eq!(
        String::from_utf8_lossy(body),
        "query=PREFIX+rdfs%3A+%3Chttp%3A%2F%2Fwww.w3.org%2F2000%2F01%2Frdf-schema%23%3E+\
         PREFIX+LIP%3A+%3Chttp%3A%2F%2Fexample.org%2Flip%2FLIP_%3E+\
         CONSTRUCT+%7B+%3Fs+rdfs%3AsubClassOf+%3Fo+%7D+WHERE+%7B+VALUES+%3Fs+%7B++LIP%3A2+%7D+\
         %3Fs+rdfs%3AsubClassOf+%3Fo+%7D+"
    );
    assert_eq!(std::fs::read_to_string(ont.join("tmp/q_sub.ttl")).unwrap(), ENDPOINT_ANSWER);
    // The answer is made when it is asked for, whatever date the endpoint
    // gives it, so it is not older than the query it answers.
    let answered = std::fs::metadata(ont.join("tmp/q_sub.ttl")).unwrap().modified().unwrap();
    assert!(answered >= before, "the answer is dated as the endpoint dates it");
    let mirror = std::fs::read_to_string(ont.join("mirror/lip.owl")).unwrap();
    assert!(
        mirror.contains("http://example.org/lip/LIP_2") && mirror.contains("answered by the endpoint"),
        "the mirror is not what the endpoint answered:\n{mirror}"
    );
    // In place and no older than what it merges: the endpoint is not asked again.
    ok(&["mirror/lip.owl"]);
    assert_eq!(sent.lock().unwrap().len(), 1);

    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&stash);
}

/// A repository whose mirror its own rule makes from a template, reading no
/// ontology, as OBA's `mirror/lipidmaps.owl` is made from
/// `src/templates/lipidmaps.tsv`.
fn template_mirror_fixture(root: &Path) {
    let ont = root.join("src/ontology");
    write(
        &ont.join("tm-edit.ofn"),
        "Prefix(:=<http://example.org/tm/>)\n\
         Ontology(<http://example.org/tm.owl>\n\
         Import(<http://example.org/tm/imports/lm_import.owl>)\n\
         Declaration(Class(<http://example.org/tm/TM_0000001>))\n\
         )\n",
    );
    write(
        &ont.join("catalog-v001.xml"),
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n\
         <catalog prefer=\"public\" xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n\
         <uri name=\"http://example.org/tm/imports/lm_import.owl\" uri=\"imports/lm_import.owl\"/>\n\
         </catalog>\n",
    );
    write(&ont.join("imports/lm_terms.txt"), "http://example.org/lm/LM_2\n");
    write(
        &root.join("src/templates/lm.tsv"),
        "ID\tLabel\tParent\n\
         ID\tA rdfs:label\tSC %\n\
         LM:1\tlipid one\t\n\
         LM:2\tlipid two\tLM:1\n",
    );
    let makefile = [
        "ONT = tm",
        "SRC = tm-edit.ofn",
        "ROBOT = robot",
        "TEMPLATEDIR = ../templates",
        "BASE = http://example.org/tm",
        "IMPORTS = lm",
        "",
        "all: tm.owl",
        "",
        "mirror/lm.owl: $(TEMPLATEDIR)/lm.tsv",
        "\t$(ROBOT) template --prefix \"LM: http://example.org/lm/LM_\" $(patsubst %, --template %, $^) \\",
        "\t\tannotate --ontology-iri $(BASE)/$@ convert -f ofn --output $@.tmp.owl && mv $@.tmp.owl $@",
        "",
        "imports/%_import.owl: mirror/%.owl imports/%_terms.txt",
        "\t$(ROBOT) extract -i $< -T imports/$*_terms.txt --method BOT -O $(BASE)/$@ -o $@",
        "",
        "tm.owl: $(SRC) imports/lm_import.owl",
        "\t$(ROBOT) merge -i $(SRC) -o $@",
        "",
    ]
    .join("\n");
    write(&ont.join("Makefile"), &makefile);
}

/// A mirror whose recipe opens with a template reads no ontology: a plan-only
/// repository builds it from the template's rows alone.
#[test]
fn a_plan_only_repo_builds_a_mirror_its_recipe_makes_from_a_template() {
    let root = scratch("template_mirror");
    template_mirror_fixture(&root);
    let ont = root.join("src/ontology");
    let ok = |args: &[&str]| -> String {
        let out = bin().arg("make").args(args).arg("-C").arg(&ont).output().unwrap();
        let log = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        assert!(out.status.success(), "`om make {}` failed:\n{log}", args.join(" "));
        log
    };
    ok(&["--plan-only", "--regenerate"]);
    let stash = scratch("template_mirror_stash");
    std::fs::create_dir_all(&stash).unwrap();
    std::fs::rename(ont.join("Makefile"), stash.join("Makefile")).unwrap();

    ok(&["mirror/lm.owl"]);
    let mirror = std::fs::read_to_string(ont.join("mirror/lm.owl")).unwrap();
    for expected in ["Ontology(<http://example.org/tm/mirror/lm.owl>", "SubClassOf(", "\"lipid two\""] {
        assert!(mirror.contains(expected), "the mirror is not the template's rows ({expected}):\n{mirror}");
    }

    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&stash);
}

/// A configuration beside an edit file, with no Makefile, is what the plan is
/// made from. One that does not parse, or that names no `id`, stops the plan
/// naming the file and what is wrong with it, and writes no plan; the stock
/// options are for a directory that has no configuration at all.
#[test]
fn a_configuration_that_cannot_be_read_stops_the_plan() {
    let root = scratch("unreadable_config");
    let edit = "Prefix(:=<http://purl.obolibrary.org/obo/>)\n\
                Ontology(<http://purl.obolibrary.org/obo/x.owl>\n\
                Declaration(Class(<http://purl.obolibrary.org/obo/X_0000001>))\n\
                )\n";
    let plan_with = |name: &str, config: Option<&str>| {
        let dir = root.join(name);
        write(&dir.join("x-edit.ofn"), edit);
        if let Some(config) = config {
            write(&dir.join("x-odk.yaml"), config);
        }
        let out = bin().args(["make", "--plan-only", "--regenerate", "-C"]).arg(&dir).output().unwrap();
        let plan = String::from_utf8_lossy(&out.stdout).to_string();
        let err = String::from_utf8_lossy(&out.stderr).to_string();
        (out.status.success(), plan, err, dir.join("owlmake.yaml").exists())
    };

    // What is read is obeyed: one export format, against the stock three.
    let (ok, plan, err, _) = plan_with("stated", Some("id: x\nexport_formats: [owl]\n"));
    assert!(ok, "a readable configuration did not plan:\n{err}");
    assert!(plan.contains("x.owl") && !plan.contains("x.obo"), "the configuration's formats were not used:\n{plan}");
    let (ok, plan, err, _) = plan_with("none", None);
    assert!(ok, "an edit file alone did not plan:\n{err}");
    assert!(plan.contains("x.obo") && plan.contains("x.json"), "the stock build lost a format:\n{plan}");

    for (name, config, says) in [
        ("unparsed", "id: x\nexport_formats: [owl\n", "line 3"),
        ("no_id", "export_formats: [owl]\n", "id"),
        ("blank_id", "id: ''\nexport_formats: [owl]\n", "id"),
        ("empty", "", "id"),
        ("mistyped", "id: x\nexport_formats: owl\n", "export_formats"),
    ] {
        let (ok, plan, err, wrote) = plan_with(name, Some(config));
        assert!(!ok, "{name}: a configuration that cannot be read was planned around:\n{plan}");
        assert!(err.contains("x-odk.yaml"), "{name}: the error does not name the file:\n{err}");
        assert!(err.contains(says), "{name}: the error does not say what is wrong ({says}):\n{err}");
        assert!(plan.is_empty() && !wrote, "{name}: a plan was produced all the same:\n{plan}");
    }

    let _ = std::fs::remove_dir_all(&root);
}

/// A recipe that opens by reading a file no rule builds fails when the file is
/// absent: the target names the missing input and nothing is written. A recipe
/// that reads no ontology, or makes the file it then reads, still builds.
#[test]
fn a_plan_only_repo_fails_a_step_whose_input_is_missing() {
    let root = scratch("missing_input");
    let ont = root.join("src/ontology");
    write(
        &ont.join("mi-edit.ofn"),
        "Prefix(:=<http://example.org/mi/>)\n\
         Ontology(<http://example.org/mi.owl>\n\
         Declaration(Class(<http://example.org/mi/MI_0000001>))\n\
         )\n",
    );
    write(
        &ont.join("rows.tsv"),
        "ID\tLabel\n\
         ID\tA rdfs:label\n\
         http://example.org/mi/MI_0000002\ttwo\n",
    );
    write(&ont.join("classes.sparql"), "SELECT ?s WHERE { ?s a <http://www.w3.org/2002/07/owl#Class> }\n");
    let makefile = [
        "ONT = mi",
        "SRC = mi-edit.ofn",
        "ROBOT = robot",
        "",
        "all: mi.owl",
        "",
        "mi.owl: $(SRC)",
        "\t$(ROBOT) convert -i $< -o $@",
        "",
        "converted.owl:",
        "\t$(ROBOT) convert -i missing.owl -o $@",
        "",
        "annotated.owl:",
        "\t$(ROBOT) annotate -i missing.owl --ontology-iri http://example.org/mi/annotated.owl -o $@",
        "",
        "classes.tsv:",
        "\t$(ROBOT) query -i missing.owl --query classes.sparql $@",
        "",
        "report.tsv:",
        "\t$(ROBOT) report -i missing.owl -o $@",
        "",
        "merged-before.owl:",
        "\t$(ROBOT) template --merge-before -i missing.owl --template rows.tsv -o $@",
        "",
        "unnamed.owl:",
        "\t$(ROBOT) convert -i missing -o $@",
        "",
        "rows.owl:",
        "\t$(ROBOT) template --template rows.tsv -o $@",
        "",
        "rows-over-missing.owl:",
        "\t$(ROBOT) template -i missing.owl --template rows.tsv -o $@",
        "",
        "staged.owl: mi.owl",
        "\tcp mi.owl staged-copy.owl",
        "\t$(ROBOT) convert -i staged-copy.owl -o $@",
        "",
    ]
    .join("\n");
    write(&ont.join("Makefile"), &makefile);

    let run = |args: &[&str]| -> (bool, String) {
        let out = bin().arg("make").args(args).arg("-C").arg(&ont).output().unwrap();
        let log = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        (out.status.success(), log)
    };
    let (planned, log) = run(&["--plan-only", "--regenerate"]);
    assert!(planned, "planning failed:\n{log}");
    let stash = scratch("missing_input_stash");
    std::fs::create_dir_all(&stash).unwrap();
    std::fs::rename(ont.join("Makefile"), stash.join("Makefile")).unwrap();

    for (target, input) in [
        ("converted.owl", "missing.owl"),
        ("annotated.owl", "missing.owl"),
        ("classes.tsv", "missing.owl"),
        ("report.tsv", "missing.owl"),
        ("merged-before.owl", "missing.owl"),
        ("unnamed.owl", "missing"),
    ] {
        let (ok, log) = run(&[target]);
        assert!(!ok, "`{target}` was built from an input that does not exist:\n{log}");
        assert!(
            log.contains(&format!("input `{input}` of `{target}` does not exist")),
            "`{target}` does not name its missing input:\n{log}"
        );
        assert!(!ont.join(target).exists(), "`{target}` was written by a step that had nothing to read");
    }

    for target in ["rows.owl", "rows-over-missing.owl", "staged.owl"] {
        let (ok, log) = run(&[target]);
        assert!(ok, "`{target}` needs no file that is missing, and failed:\n{log}");
        assert!(ont.join(target).is_file(), "`{target}` was not written:\n{log}");
    }
    let rows = std::fs::read_to_string(ont.join("rows.owl")).unwrap();
    assert!(rows.contains("MI_0000002"), "the template's row is not in rows.owl:\n{rows}");

    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&stash);
}

/// Answer `GET` or `POST` of `/there`, whatever query follows it, with `there\n`,
/// and of any other path with a 404 and a page that says so, on a local port.
/// The port.
fn serve_there_or_404() -> u16 {
    use std::io::{BufRead as _, BufReader, Read as _, Write as _};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut request = String::new();
            let _ = reader.read_line(&mut request);
            let mut length = 0;
            loop {
                let mut header = String::new();
                if reader.read_line(&mut header).unwrap_or(0) == 0 || header.trim().is_empty() {
                    break;
                }
                if let Some(n) = header.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = n.trim().parse().unwrap();
                }
            }
            let _ = reader.read_exact(&mut vec![0; length]);
            let (status, body) = match request.split(['?', ' ']).nth(1) {
                Some("/there") => ("200 OK", "there\n"),
                _ => ("404 Not Found", "not found\n"),
            };
            let _ = write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    port
}

/// A variable the build configuration assigns and only recipes read is a run's to give
/// where it is the address of a download or the file one is written to, with the quotes
/// the value brings, and where it is the one name a rule needs: `make
/// TABLE_URL='"http://…"' TABLE=terms.tsv sync merge`. A run that gives none has the
/// configuration's.
#[test]
fn a_plan_only_repo_takes_the_address_of_a_download_and_the_one_file_a_rule_needs() {
    let root = scratch("named_download");
    let port = serve_there_or_404();
    let u = format!("http://127.0.0.1:{port}");
    write(
        &root.join("Makefile"),
        &[
            format!("TABLE_URL = \"{u}/gone?gid=0&output=tsv\""),
            format!("PLAIN_URL = {u}/gone"),
            "TABLE = NOFILE".into(),
            "all: table.tsv plain.tsv quoted.tsv".into(),
            "table.tsv:".into(),
            "\twget $(TABLE_URL) -O $@".into(),
            "plain.tsv:".into(),
            "\tcurl -sSL $(PLAIN_URL) -o $@".into(),
            "quoted.tsv:".into(),
            "\twget \"$(PLAIN_URL)\" -O $@".into(),
            "sync:".into(),
            "\twget $(TABLE_URL) -O $(TABLE)".into(),
            "merge: $(TABLE)".into(),
            "\tcat $< >> merged.txt".into(),
            "".into(),
        ]
        .join("\n"),
    );
    let om = |args: &[&str]| bin().arg("make").args(args).arg("-C").arg(&root).output().unwrap();
    let log = |out: &std::process::Output| {
        format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr))
    };
    let out = om(&["--plan-only", "--regenerate"]);
    assert!(out.status.success(), "{}", log(&out));
    std::fs::remove_file(root.join("Makefile")).unwrap();

    for target in ["table.tsv", "plain.tsv", "quoted.tsv", "sync"] {
        let out = om(&[target]);
        assert!(!out.status.success(), "`{target}` got the configuration's address, which answers 404:\n{}", log(&out));
        assert!(!root.join(target).exists() && !root.join("NOFILE").exists(), "`{target}` left a file");
    }
    let out = om(&["merge"]);
    assert!(!out.status.success() && log(&out).contains("NOFILE"), "{}", log(&out));

    let table_url = format!("TABLE_URL=\"{u}/there?gid=0&output=tsv\"");
    let plain_url = format!("PLAIN_URL={u}/there");
    let out = om(&["all", &table_url, &plain_url]);
    assert!(out.status.success(), "{}", log(&out));
    for target in ["table.tsv", "plain.tsv", "quoted.tsv"] {
        assert_eq!(std::fs::read_to_string(root.join(target)).unwrap(), "there\n", "{target}");
        std::fs::remove_file(root.join(target)).unwrap();
    }
    // An address a run gives in quotes, where the configuration's has none.
    let out = om(&["plain.tsv", &format!("PLAIN_URL=\"{u}/there?gid=0&output=tsv\"")]);
    assert!(out.status.success(), "{}", log(&out));
    assert_eq!(std::fs::read_to_string(root.join("plain.tsv")).unwrap(), "there\n");
    let out = om(&["sync", "merge", &table_url, "TABLE=terms.tsv"]);
    assert!(out.status.success(), "{}", log(&out));
    assert_eq!(std::fs::read_to_string(root.join("merged.txt")).unwrap(), "there\n");
    let _ = std::fs::remove_dir_all(&root);
}

/// A download that gets an HTTP error fails its target and leaves no file a
/// later step or a later run could take for the download, whatever shape the
/// line has: a file the tool writes, one the shell opens for it, or one written
/// at the end of a pipeline. curl without `-f` would write the error page and
/// succeed, and a shell would leave the file empty; owlmake does neither, on
/// purpose. What a recipe itself makes of the failure stands: a fallback runs,
/// a test is false, and a line that may fail fails alone.
#[test]
fn a_download_that_gets_an_http_error_fails_and_leaves_no_file() {
    let root = scratch("fetch_errors");
    let u = format!("http://127.0.0.1:{}", serve_there_or_404());
    let fails = [
        ("curl.txt", "curl -sL $(U)/gone -o $@"),
        ("curl-f.txt", "curl -sfL $(U)/gone -o $@"),
        ("curl-to-stdout.txt", "curl -sL $(U)/gone > $@"),
        ("curl-post.txt", "curl -s -d x=1 $(U)/gone -o $@"),
        ("wget.txt", "wget -q $(U)/gone -O $@"),
        ("wget-named.txt", "wget -q $(U)/gone && mv gone $@"),
        ("then-read.txt", "curl -sL $(U)/gone -o $@.tmp && grep found $@.tmp > $@"),
        ("curl-post-to-stdout.txt", "curl -s -d x=1 $(U)/gone > $@"),
        ("curl-log.txt", "curl -sL $(U)/gone > $@ 2> $@.log"),
        ("curl-variable.txt", "p=gone; curl -sL $(U)/$$p > $@"),
        ("curl-piped.txt", "curl -sL $(U)/gone | cat > $@"),
        ("curl-f-piped.txt", "curl -sfL $(U)/gone | cat > $@"),
        ("wget-piped.txt", "wget -q -O - $(U)/gone | cat > $@"),
        ("piped-twice.txt", "curl -sL $(U)/gone | sort | uniq > $@"),
        ("piped-to-a-loop.txt", "curl -sL $(U)/gone | while read l; do echo \"$$l\"; done > $@"),
        ("in-a-loop.txt", "for p in gone; do curl -sL $(U)/$$p | cat > $@; done"),
        ("after-cd.txt", "cd . && curl -sL $(U)/gone | cat > $@"),
        ("in-a-group.txt", "( curl -sL $(U)/gone | cat ) > $@"),
    ];
    let stands = [
        ("fallback.txt", "curl -sL $(U)/gone | cat > $@ || curl -sL $(U)/there | cat > $@", Some("there\n")),
        ("tested.txt", "if curl -sL $(U)/gone | cat > $@.x; then echo yes > $@; else echo no > $@; fi", Some("no\n")),
        ("may-fail.txt", "curl -sL $(U)/gone | cat > $@ || true", None),
        ("piped.txt", "curl -sL $(U)/there | cat > $@", Some("there\n")),
    ];
    let rules = fails.iter().copied().chain(stands.iter().map(|(target, recipe, _)| (*target, *recipe)));
    let rules: String = rules.map(|(target, recipe)| format!("{target}:\n\t{recipe}\n")).collect();
    let all: Vec<&str> = fails.iter().map(|f| f.0).chain(stands.iter().map(|s| s.0)).collect();
    write(&root.join("Makefile"), &format!("U = {u}\nall: {}\n{rules}", all.join(" ")));
    let om = |args: &[&str]| {
        let out = bin().arg("make").args(args).arg("-C").arg(&root).output().unwrap();
        (out.status.success(), String::from_utf8_lossy(&out.stderr).to_string())
    };
    let (planned, log) = om(&["--plan-only", "--regenerate"]);
    assert!(planned, "{log}");
    std::fs::remove_file(root.join("Makefile")).unwrap();

    // A second run finds nothing to take for a download that was made.
    for run in ["first", "second"] {
        let (built, log) = om(&["-k", "all"]);
        assert!(!built, "{log}");
        let mut wrong: Vec<String> = Vec::new();
        for (target, recipe) in fails {
            if !log.contains(&format!("[FAIL] {target}:")) {
                wrong.push(format!("`{recipe}` did not fail"));
            }
            if root.join(target).exists() {
                wrong.push(format!("`{recipe}` left {:?}", std::fs::read_to_string(root.join(target)).unwrap()));
            }
        }
        for (target, recipe, expected) in stands {
            if log.contains(&format!("[FAIL] {target}:")) {
                wrong.push(format!("`{recipe}` failed"));
            }
            let made = std::fs::read_to_string(root.join(target)).ok();
            if made.as_deref() != expected {
                wrong.push(format!("`{recipe}` left {made:?}, not {expected:?}"));
            }
        }
        assert!(wrong.is_empty(), "the {run} run:\n{}\n\n{log}", wrong.join("\n"));
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// **The acceptance test applied to a download whose address the run gives.**
///
/// A variable a recipe's `curl` or `wget` line names is the run's to give,
/// wherever it stands in the line: the server ahead of a path, the whole
/// address, a header, an option's value. The plan refers to it, so with the
/// build configuration gone each download is made from the address this run
/// names, on its command line or in its environment, and from the default
/// where it names none.
#[test]
fn a_download_is_made_from_the_address_the_run_gives() {
    let root = scratch("fetch_addresses");
    let server = format!("http://127.0.0.1:{}", serve_there_or_404());
    let rules = [
        ("to-file.txt", "wget $(U)/there -O $@"),
        ("curl.txt", "curl -sL -H \"$(HEADER)\" $(U)/there -o $@"),
        ("quoted.txt", "curl -sL \"$(U)/there\" > $@"),
        ("named.txt", "wget $(U)/there && mv there $@"),
        ("piped.txt", "curl -sL $(U)/there | cat > $@"),
        ("decoded.txt", "wget --compression=$(CODING) $(U)/there -O $@"),
        ("whole.txt", "wget $(URL) -O $@"),
        ("unset.txt", "wget $(UNSET)/there -O $@"),
    ];
    let targets: Vec<&str> = rules.iter().map(|(target, _)| *target).collect();
    let text: String = rules.iter().map(|(target, recipe)| format!("{target}:\n\t{recipe}\n")).collect();
    // Nothing answers on the port the defaults name but the last one.
    let makefile = |u: &str| {
        format!(
            "U ?= {u}\nURL ?= {u}/there?as=text\nHEADER ?= Accept: text/plain\nCODING ?= gzip\nall: {}\n{text}",
            targets.join(" ")
        )
    };
    let build = |u: &str, args: &[String], env: &[(&str, String)]| {
        let _ = std::fs::remove_dir_all(&root);
        write(&root.join("Makefile"), &makefile(u));
        let om = |args: &[String], env: &[(&str, String)]| {
            let out = bin().arg("make").args(args).arg("-C").arg(&root).envs(env.iter().cloned()).output().unwrap();
            (out.status.success(), String::from_utf8_lossy(&out.stderr).to_string())
        };
        let (planned, log) = om(&["--plan-only".to_string(), "--regenerate".to_string()], &[]);
        assert!(planned, "{log}");
        std::fs::remove_file(root.join("Makefile")).unwrap();
        let mut given = vec!["-k".to_string(), "all".to_string()];
        given.extend(args.iter().cloned());
        let (_, log) = om(&given, env);
        for target in &targets {
            let made = std::fs::read_to_string(root.join(target)).ok();
            assert_eq!(made.as_deref(), Some("there\n"), "{target} under {args:?} and {env:?}\n{log}");
        }
    };
    let nowhere = "http://127.0.0.1:9";
    let given = |name: &str, value: &str| format!("{name}={value}");
    let unset = given("UNSET", &server);
    let (u, url) = (server.clone(), format!("{server}/there"));
    build(nowhere, &[given("U", &u), given("URL", &url), unset.clone()], &[]);
    build(nowhere, &[], &[("U", u), ("URL", url), ("UNSET", server.clone())]);
    build(&server, &[unset], &[]);
    let _ = std::fs::remove_dir_all(&root);
}

/// **The acceptance test applied to a recipe's `curl` and `wget` lines.**
///
/// owlmake fetches every one itself, so the plan asks the machine for neither
/// tool: a line that is one URL to one file is a fetch step, and any other
/// shape — a stage of a pipeline, a file named after its URL, more than one
/// URL, a list of them, a request with a method and a body — runs as the
/// command it is, which owlmake answers. A line with an option owlmake does
/// not read is refused by that option when the plan is made.
///
/// And a fetched file is dated as the line's tool dates it: by the server for
/// wget and `curl -R`, when it is written for curl. What is made from it is
/// remade, or left, accordingly — with the build configuration gone.
#[test]
fn a_plan_only_repo_fetches_as_its_curl_and_wget_lines_do() {
    let root = scratch("fetch_lines");
    let (port, sent) = serve_endpoint();
    let u = format!("http://127.0.0.1:{port}");
    write(
        &root.join("Makefile"),
        &[
            "all: from-curl.txt from-curl-r.txt from-wget.txt piped.txt named.txt posted.txt both.txt listed".to_string(),
            "m-curl.ttl:".into(),
            format!("\tcurl -sSL {u}/m.ttl -o $@"),
            "m-curl-r.ttl:".into(),
            format!("\tcurl -sSL -R {u}/m.ttl -o $@"),
            "m-wget.ttl:".into(),
            format!("\twget -q {u}/m.ttl -O $@"),
            "from-curl.txt: m-curl.ttl".into(),
            "\tcp $< $@".into(),
            "from-curl-r.txt: m-curl-r.ttl".into(),
            "\tcp $< $@".into(),
            "from-wget.txt: m-wget.ttl".into(),
            "\tcp $< $@".into(),
            "piped.txt:".into(),
            format!("\twget -q -O - \"{u}/piped.ttl\" | \\"),
            "\t\ttr a-z A-Z > $@".into(),
            "named.txt:".into(),
            format!("\twget -q {u}/dir/named.ttl && cp named.ttl $@"),
            "posted.txt: body.txt".into(),
            format!("\tcurl -s -X POST --data-binary @body.txt   --header 'Content-Type:text/plain'   {u}/load > $@"),
            "both.txt:".into(),
            format!("\twget -q {u}/a.ttl {u}/b.ttl -O $@"),
            "listed:".into(),
            "\tif [ -s list.txt ]; then wget -q -i list.txt --backups=1 -P got; fi".into(),
            "mirrored:".into(),
            format!("\twget -q -r -np {u}/dir/"),
            "".into(),
        ]
        .join("\n"),
    );
    write(&root.join("body.txt"), "one\ntwo\r\nthree\n");
    write(&root.join("list.txt"), &format!("{u}/p1.yaml\n\n{u}/p2.yaml\n"));
    write(&root.join("got/p1.yaml"), "kept\n");
    for made in ["from-curl.txt", "from-curl-r.txt", "from-wget.txt"] {
        write(&root.join(made), "old\n");
        age(&root.join(made), 60);
    }
    let om = |args: &[&str]| bin().args(["make"]).args(args).arg("-C").arg(&root).output().unwrap();
    let log = |out: &std::process::Output| {
        format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr))
    };

    // ---- the plan asks for neither tool, and names what it does not read ---
    let out = om(&["--plan-only", "--regenerate"]);
    assert!(out.status.success(), "{}", log(&out));
    assert!(
        log(&out).contains("unsupported option `wget -r`") && log(&out).contains("unsupported option `wget -np`"),
        "the options owlmake does not read are not named when the plan is made:\n{}",
        log(&out)
    );
    assert!(!log(&out).contains("needs on PATH"), "{}", log(&out));
    let plan = std::fs::read_to_string(root.join("owlmake.yaml")).unwrap();
    assert!(!plan.contains("requires:"), "the plan asks the machine for a tool:\n{plan}");
    let target = |name: &str| entry(&plan, name);
    assert!(target("m-curl.ttl").contains("op: fetch") && !target("m-curl.ttl").contains("server_time"), "{plan}");
    assert!(target("m-curl-r.ttl").contains("server_time: true"), "{plan}");
    assert!(target("m-wget.ttl").contains("server_time: true"), "{plan}");
    assert!(target("mirrored").contains("op: unsupported-options"), "{plan}");

    // ---- move the build file OUT OF THE TREE ------------------------------
    let stash = scratch("fetch_lines_stash");
    std::fs::create_dir_all(&stash).unwrap();
    std::fs::rename(root.join("Makefile"), stash.join("Makefile")).unwrap();

    let before = std::time::SystemTime::now() - std::time::Duration::from_secs(5);
    let out = om(&["all"]);
    assert!(out.status.success(), "{}", log(&out));
    let text = |name: &str| std::fs::read_to_string(root.join(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
    let dated = |name: &str| std::fs::metadata(root.join(name)).unwrap().modified().unwrap();

    // Dated as the tool dates it, and what is made from it remade or left.
    assert!(dated("m-curl.ttl") >= before, "curl's file is dated as the server dates it");
    assert!(dated("m-curl-r.ttl") < before, "`curl -R`'s file is dated when it was written");
    assert!(dated("m-wget.ttl") < before, "wget's file is dated when it was written");
    assert_eq!(text("from-curl.txt"), ENDPOINT_ANSWER, "what is made from curl's file was left out of date");
    assert_eq!(text("from-curl-r.txt"), "old\n");
    assert_eq!(text("from-wget.txt"), "old\n");

    // Every shape, fetched by owlmake.
    assert_eq!(text("piped.txt"), ENDPOINT_ANSWER.to_uppercase());
    assert_eq!(text("named.txt"), ENDPOINT_ANSWER);
    assert!(dated("named.ttl") < before, "a file wget names itself is dated by the server");
    assert_eq!(text("posted.txt"), ENDPOINT_ANSWER);
    assert_eq!(text("both.txt"), ENDPOINT_ANSWER.repeat(2));
    assert_eq!(text("got/p1.yaml"), ENDPOINT_ANSWER);
    assert_eq!(text("got/p1.yaml.1"), "kept\n", "the file already there is not kept as `--backups=1` keeps it");
    assert_eq!(text("got/p2.yaml"), ENDPOINT_ANSWER);
    let requests = sent.lock().unwrap().clone();
    let mut lines: Vec<&str> = requests.iter().map(|(line, _, _)| line.as_str()).collect();
    lines.sort_unstable();
    assert_eq!(
        lines,
        [
            "GET /a.ttl HTTP/1.1",
            "GET /b.ttl HTTP/1.1",
            "GET /dir/named.ttl HTTP/1.1",
            "GET /m.ttl HTTP/1.1",
            "GET /m.ttl HTTP/1.1",
            "GET /m.ttl HTTP/1.1",
            "GET /p1.yaml HTTP/1.1",
            "GET /p2.yaml HTTP/1.1",
            "GET /piped.ttl HTTP/1.1",
            "POST /load HTTP/1.1",
        ]
    );
    for (line, headers, body) in &requests {
        let header = |name: &str| -> Vec<&str> {
            headers.iter().filter(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str()).collect()
        };
        let agent = header("user-agent").join(" ").to_ascii_lowercase();
        assert!(!agent.contains("curl") && !agent.contains("wget"), "`{line}` was sent by the machine's own tool: {agent}");
        if line.starts_with("POST") {
            // What curl 8.5.0 sends for the line (odkfull v1.6.1).
            assert_eq!(header("content-type"), ["text/plain"], "{headers:?}");
            assert_eq!(String::from_utf8_lossy(body), "one\ntwo\r\nthree\n");
        }
    }

    // A line owlmake cannot fetch fails by the option it does not read.
    let out = om(&["mirrored"]);
    assert!(!out.status.success(), "a `wget -r` owlmake does not run was reported as built:\n{}", log(&out));
    assert!(log(&out).contains("wget") && log(&out).contains("-r"), "{}", log(&out));

    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&stash);
}

/// **The acceptance test applied to a recipe's `touch`.**
///
/// `touch` of a file that is there dates it now, so what is made from the file
/// is remade. A goal that touches a prerequisite of a later goal has that goal
/// remade: `restamp all` copies the touched `stamp` onto `out.txt`, which was
/// newer than `stamp` before. MONDO's `wget URL -O $@ && touch $@` dates its
/// download now, not as the server dated it, so what is made from it is
/// remade, where what is made from a download wget dated alone is left. A
/// second build finds every target up to date. GNU Make 4.3 (odkfull v1.6.1)
/// builds the same.
#[test]
fn a_plan_only_repo_remakes_what_is_made_from_a_file_a_recipe_touches() {
    let root = scratch("touch");
    let (port, _) = serve_endpoint();
    let u = format!("http://127.0.0.1:{port}");
    write(
        &root.join("Makefile"),
        &[
            "all: out.txt from-touched.txt from-wget.txt".to_string(),
            "stamp:".into(),
            "\ttouch $@".into(),
            "out.txt: stamp".into(),
            "\tcp stamp $@".into(),
            "restamp:".into(),
            "\ttouch stamp".into(),
            "m-touched.ttl:".into(),
            format!("\twget -q {u}/m.ttl -O $@ && touch $@"),
            "m-wget.ttl:".into(),
            format!("\twget -q {u}/m.ttl -O $@"),
            "from-touched.txt: m-touched.ttl".into(),
            "\tcp $< $@".into(),
            "from-wget.txt: m-wget.ttl".into(),
            "\tcp $< $@".into(),
            "".into(),
        ]
        .join("\n"),
    );
    write(&root.join("stamp"), "s\n");
    age(&root.join("stamp"), 2 * 86_400);
    write(&root.join("out.txt"), "old\n");
    age(&root.join("out.txt"), 86_400);
    for made in ["from-touched.txt", "from-wget.txt"] {
        write(&root.join(made), "old\n");
        age(&root.join(made), 60);
    }
    let om = |args: &[&str]| bin().args(["make"]).args(args).arg("-C").arg(&root).output().unwrap();
    let log = |out: &std::process::Output| {
        format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr))
    };
    let out = om(&["--plan-only", "--regenerate"]);
    assert!(out.status.success(), "{}", log(&out));

    // ---- move the build file OUT OF THE TREE ------------------------------
    let stash = scratch("touch_stash");
    std::fs::create_dir_all(&stash).unwrap();
    std::fs::rename(root.join("Makefile"), stash.join("Makefile")).unwrap();

    let out = om(&["restamp", "all"]);
    assert!(out.status.success(), "{}", log(&out));
    let text = |name: &str| std::fs::read_to_string(root.join(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
    assert_eq!(
        text("out.txt"),
        "s\n",
        "`out.txt` was left as made before the `stamp` that `restamp` touched:\n{}",
        log(&out)
    );
    assert_eq!(
        text("from-touched.txt"),
        ENDPOINT_ANSWER,
        "what is made from a download `touch` dated now was left:\n{}",
        log(&out)
    );
    assert_eq!(text("from-wget.txt"), "old\n", "what is made from a download the server dated was remade");

    let out = om(&["all"]);
    assert!(out.status.success(), "{}", log(&out));
    for target in ["out.txt", "from-touched.txt", "from-wget.txt"] {
        assert!(
            log(&out).contains(&format!("`{target}` is up to date")),
            "a second build remade `{target}`:\n{}",
            log(&out)
        );
    }

    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&stash);
}

/// A recipe that copies or moves a file onto its target makes the target those
/// bytes, whatever the file's name says it holds: the file is not parsed and
/// nothing is written in its place. The same holds for every ontology
/// extension, for a copy that closes a longer recipe, for a copy another
/// command follows or edits in place, and for the plan alone.
#[test]
fn a_plan_only_repo_copies_an_ontology_file_onto_its_target() {
    let root = scratch("copy_onto_target");
    let ttl = "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
               # a comment no ontology writer would keep\n\
               <http://example.org/x.owl> a owl:Ontology .\n";
    let owl = "<?xml version=\"1.0\"?>\n\
               <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" \
               xmlns:owl=\"http://www.w3.org/2002/07/owl#\">\n\
               <!-- kept -->\n\
               <owl:Ontology rdf:about=\"http://example.org/x.owl\"/>\n\
               </rdf:RDF>\n";
    // Named as ontologies and holding none.
    let not_an_ontology = "{\"a prefix map\": \"not a graph document\"}\n";
    write(&root.join("x.ttl"), ttl);
    write(&root.join("x.owl"), owl);
    for name in ["x.ofn", "x.obo", "x.json", "x.owl.gz", "y.obo"] {
        write(&root.join(name), not_an_ontology);
    }
    std::fs::create_dir_all(root.join("stage")).unwrap();
    std::fs::create_dir_all(root.join("tmp")).unwrap();
    write(
        &root.join("Makefile"),
        "tmp/x.ttl: x.ttl\n\
         \tcp $< $@\n\
         tmp/x.owl: x.owl\n\
         \tcp x.owl $@\n\
         tmp/x.ofn: x.ofn\n\
         \tmkdir -p tmp && cp x.ofn $@\n\
         tmp/x.obo: x.obo\n\
         \tcp $< $@\n\
         tmp/x.json: x.json\n\
         \tcp $< $@\n\
         tmp/x.owl.gz: x.owl.gz\n\
         \tcp $< $@\n\
         tmp/last.owl: x.owl\n\
         \tmkdir -p tmp\n\
         \tcp x.ttl stage/last.ttl\n\
         \tcp $< $@\n\
         tmp/staged.ttl: x.ttl\n\
         \tcp x.ttl stage/s.ttl\n\
         \tmv stage/s.ttl $@\n\
         tmp/moved.obo: y.obo\n\
         \tmv $< $@\n\
         tmp/edited.owl: x.owl\n\
         \tcp $< $@\n\
         \tsed -i 's/kept/changed/' $@\n\
         tmp/logged.owl: x.owl\n\
         \tcp $< $@\n\
         \twc -l x.ttl > stage/log.txt\n",
    );
    let om = |args: &[&str]| bin().args(["make"]).args(args).arg("-C").arg(&root).output().unwrap();
    let err = |out: &std::process::Output| String::from_utf8_lossy(&out.stderr).to_string();
    let copies: [(&str, &str); 9] = [
        ("tmp/x.ttl", ttl),
        ("tmp/x.owl", owl),
        ("tmp/x.ofn", not_an_ontology),
        ("tmp/x.obo", not_an_ontology),
        ("tmp/x.json", not_an_ontology),
        ("tmp/x.owl.gz", not_an_ontology),
        ("tmp/last.owl", owl),
        ("tmp/staged.ttl", ttl),
        ("tmp/logged.owl", owl),
    ];
    let build_copies = |when: &str| {
        for (target, bytes) in copies {
            let out = om(&[target]);
            assert!(out.status.success(), "{when}: `{target}` was not built:\n{}", err(&out));
            assert_eq!(
                std::fs::read_to_string(root.join(target)).unwrap(),
                bytes,
                "{when}: `{target}` is not a byte copy of its source"
            );
        }
        assert!(!root.join("stage/s.ttl").exists(), "{when}: the move left its source behind");
        let out = om(&["tmp/edited.owl"]);
        assert!(out.status.success(), "{when}: `tmp/edited.owl` was not built:\n{}", err(&out));
        assert_eq!(
            std::fs::read_to_string(root.join("tmp/edited.owl")).unwrap(),
            owl.replace("kept", "changed"),
            "{when}: `tmp/edited.owl` is not the copy as the recipe edited it"
        );
    };

    build_copies("with the Makefile");

    let out = om(&["--plan-only", "--regenerate"]);
    assert!(out.status.success(), "the plan file was not written:\n{}", err(&out));
    let stash = scratch("copy_onto_target_stash");
    std::fs::create_dir_all(&stash).unwrap();
    std::fs::rename(root.join("Makefile"), stash.join("Makefile")).unwrap();
    std::fs::remove_dir_all(root.join("tmp")).unwrap();
    std::fs::create_dir_all(root.join("tmp")).unwrap();
    build_copies("from the plan alone");

    // A move onto the target takes the prerequisite with it.
    let out = om(&["tmp/moved.obo"]);
    assert!(out.status.success(), "`tmp/moved.obo` was not built:\n{}", err(&out));
    assert_eq!(std::fs::read_to_string(root.join("tmp/moved.obo")).unwrap(), not_an_ontology);
    assert!(!root.join("y.obo").exists(), "the move left its source behind");

    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&stash);
}

/// **The acceptance test applied to what a mirror is made from.**
///
/// A file a mirror's rule reads, and a rule of its own makes, is a prerequisite
/// like any other: it is brought up to date before the mirror is dated against
/// it or built from it. Here the mirror merges the endpoint's answer to a query
/// file a rule writes from the import's term list, so a term added to the list
/// reaches the mirror through both rules, by every way a mirror is built, with
/// the build configuration gone.
#[test]
fn a_plan_only_repo_remakes_what_its_mirror_is_made_from() {
    let root = scratch("mirror_inputs");
    let (port, sent) = serve_endpoint();
    endpoint_mirror_fixture(&root, &format!("http://127.0.0.1:{port}/sparql/"));
    let ont = root.join("src/ontology");
    let ok = |args: &[&str]| -> String {
        let out = bin().arg("make").args(args).arg("-C").arg(&ont).output().unwrap();
        let log = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        assert!(out.status.success(), "`om make {}` failed:\n{log}", args.join(" "));
        log
    };
    ok(&["--plan-only", "--regenerate"]);
    let stash = scratch("mirror_inputs_stash");
    std::fs::create_dir_all(&stash).unwrap();
    std::fs::rename(ont.join("Makefile"), stash.join("Makefile")).unwrap();

    ok(&["mirror/lip.owl"]);
    assert_eq!(sent.lock().unwrap().len(), 1);

    // Add a term to the list, everything built so far being older than it.
    let add_term = |term: &str| {
        for built in ["tmp/q_sub.sparql", "tmp/q_sub.ttl", "mirror/lip.owl"] {
            age(&ont.join(built), 60);
        }
        let terms = ont.join("imports/lip_terms.txt");
        let listed = std::fs::read_to_string(&terms).unwrap();
        write(&terms, &format!("{listed}{term}\n"));
    };
    // The query file is written again from the list and the endpoint is asked
    // again with it.
    let remade = |how: &str, term: &str, asked: usize| {
        let requests = sent.lock().unwrap().clone();
        assert_eq!(requests.len(), asked, "`om make {how}` did not ask the endpoint again: {requests:?}");
        let query = std::fs::read_to_string(ont.join("tmp/q_sub.sparql")).unwrap();
        assert!(query.contains(term), "`om make {how}` left the query file as it was:\n{query}");
        let body = String::from_utf8_lossy(&requests[asked - 1].2).replace("%3A", ":");
        assert!(body.contains(term), "`om make {how}` sent the query the file held before: {body}");
    };

    add_term("LIP:3");
    ok(&["--rebuild", "mirrors", "mirror/lip.owl"]);
    remade("--rebuild mirrors mirror/lip.owl", "LIP:3", 2);

    add_term("LIP:4");
    ok(&["mirror/lip.owl"]);
    remade("mirror/lip.owl", "LIP:4", 3);

    add_term("LIP:5");
    ok(&["--imports", "fresh", "mirror/lip.owl"]);
    remade("--imports fresh mirror/lip.owl", "LIP:5", 4);

    // Nothing changed: nothing is asked for again.
    ok(&["mirror/lip.owl"]);
    assert_eq!(sent.lock().unwrap().len(), 4);

    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&stash);
}

/// A mirror made from a file another rule makes from a source, in a build file
/// at the repository root: editing the source remakes the file and then the
/// mirror, whether the mirrors are rebuilt or the mirror is only asked for —
/// and under `MIR=false`, which is no switch of a build that never reads `MIR`.
/// A mirror kept because it is current is reported as that: the log names a
/// switch only where the run gave one the build has.
#[test]
fn a_plan_only_repo_remakes_a_mirror_input_from_its_edited_source() {
    let root = scratch("mirror_input_source");
    let source = |label: &str| {
        write(
            &root.join("x.ttl"),
            &format!(
                "@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n\
                 @prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
                 <http://example.org/x.owl> a owl:Ontology .\n\
                 <http://example.org/A> a owl:Class ; rdfs:label \"{label}\" .\n"
            ),
        );
    };
    source("first");
    write(&root.join("imports/x_terms.txt"), "http://example.org/A\n");
    write(
        &root.join("Makefile"),
        "ROBOT = robot\n\
         IMPORTS = x\n\
         ONT = x\n\
         \n\
         tmp/x.ttl: x.ttl\n\
         \tmkdir -p tmp && cat x.ttl > $@\n\
         \n\
         mirror/x.owl: tmp/x.ttl\n\
         \t$(ROBOT) merge -i $< convert --output $@\n\
         \n\
         imports/%_import.owl: mirror/%.owl imports/%_terms.txt\n\
         \t$(ROBOT) extract -i $< -T imports/$*_terms.txt --method BOT -o $@\n",
    );
    let ok = |args: &[&str]| -> String {
        let out = bin().arg("make").args(args).arg("-C").arg(&root).output().unwrap();
        let log = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        assert!(out.status.success(), "`om make {}` failed:\n{log}", args.join(" "));
        log
    };
    ok(&["--plan-only", "--regenerate"]);
    let stash = scratch("mirror_input_source_stash");
    std::fs::create_dir_all(&stash).unwrap();
    std::fs::rename(root.join("Makefile"), stash.join("Makefile")).unwrap();

    ok(&["--imports", "fresh", "mirror/x.owl"]);
    let holds = |name: &str, label: &str, how: &str| {
        let text = std::fs::read_to_string(root.join(name)).unwrap();
        assert!(text.contains(label), "after `om make {how}`, {name} does not say \"{label}\":\n{text}");
    };
    holds("mirror/x.owl", "first", "--imports fresh mirror/x.owl");

    for (label, args) in [
        ("second", &["--rebuild", "mirrors", "mirror/x.owl"][..]),
        ("third", &["mirror/x.owl"][..]),
        ("fourth", &["--imports", "fresh", "imports/x_import.owl"][..]),
        ("fifth", &["MIR=false", "mirror/x.owl"][..]),
    ] {
        age(&root.join("tmp/x.ttl"), 60);
        age(&root.join("mirror/x.owl"), 60);
        source(label);
        ok(args);
        let how = args.join(" ");
        holds("tmp/x.ttl", label, &how);
        holds("mirror/x.owl", label, &how);
    }
    holds("imports/x_import.owl", "fourth", "--imports fresh imports/x_import.owl");

    for (args, reports) in [
        (&["mirror/x.owl"][..], "mirror: x is up to date"),
        (&["MIR=false", "mirror/x.owl"][..], "mirror: x is up to date"),
        (&["--keep", "mirrors", "mirror/x.owl"][..], "mirror: x pinned (--keep mirrors)"),
    ] {
        let said = ok(args);
        assert!(said.contains(reports), "`om make {}` does not say `{reports}`:\n{said}", args.join(" "));
    }

    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&stash);
}

/// A repository of the standard build, stated by its `owlmake.yaml` alone, with
/// one design pattern whose one row names a class of the import:
/// `UBERON:0000955`, which the committed import module does not hold and the
/// ontology at the address `upstream` labels "brain" ([`UPSTREAM_UBERON`]).
fn pattern_fixture(root: &Path, upstream: &str) {
    let ont = root.join("src/ontology");
    write(
        &ont.join("cl-edit.owl"),
        "Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\n\
         Ontology(<http://purl.obolibrary.org/obo/cl.owl>\n\
         Import(<http://purl.obolibrary.org/obo/cl/imports/uberon_import.owl>)\n\
         Declaration(Class(<http://purl.obolibrary.org/obo/CL_0000000>))\n\
         AnnotationAssertion(rdfs:label <http://purl.obolibrary.org/obo/CL_0000000> \"cell\")\n\
         )\n",
    );
    write(
        &ont.join("catalog-v001.xml"),
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n\
         <catalog prefer=\"public\" xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n\
         <uri name=\"http://purl.obolibrary.org/obo/cl/imports/uberon_import.owl\" uri=\"imports/uberon_import.owl\"/>\n\
         </catalog>\n",
    );
    write(&ont.join("imports/uberon_terms.txt"), "http://purl.obolibrary.org/obo/UBERON_0000955\n");
    write(
        &ont.join("imports/uberon_import.owl"),
        "Ontology(<http://purl.obolibrary.org/obo/cl/imports/uberon_import.owl>\n\
         Declaration(Class(<http://purl.obolibrary.org/obo/UBERON_0001062>))\n\
         )\n",
    );
    write(
        &root.join("src/patterns/dosdp-patterns/part_of_x.yaml"),
        "pattern_name: part_of_x\n\
         pattern_iri: http://purl.obolibrary.org/obo/cl/patterns/part_of_x.yaml\n\
         classes:\n\
         \x20 cell: CL:0000000\n\
         relations:\n\
         \x20 part_of: BFO:0000050\n\
         vars:\n\
         \x20 part: \"'cell'\"\n\
         name:\n\
         \x20 text: \"%s cell\"\n\
         \x20 vars: [part]\n\
         equivalentTo:\n\
         \x20 text: \"'cell' and ('part_of' some %s)\"\n\
         \x20 vars: [part]\n",
    );
    write(
        &root.join("src/patterns/data/default/part_of_x.tsv"),
        "defined_class\tpart\nCL:1000001\tUBERON:0000955\n",
    );
    write(
        &root.join("src/sparql/terms.sparql"),
        "SELECT DISTINCT ?term\n\
         WHERE {\n\
         \x20 { ?s1 ?p1 ?term . }\n\
         \x20 UNION\n\
         \x20 { ?term ?p2 ?o2 . }\n\
         \x20 FILTER(isIRI(?term))\n\
         }\n",
    );
    write(
        &root.join("owlmake.yaml"),
        &format!(
            "id: cl\n\
             export_formats: [owl]\n\
             use_dosdps: true\n\
             import_group:\n\
             \x20 products:\n\
             \x20 - {{id: uberon, mirror_from: \"{upstream}\"}}\n"
        ),
    );
}

/// What the import of [`pattern_fixture`] is cut from, as its source publishes it.
const UPSTREAM_UBERON: &str = "Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\n\
     Ontology(<http://purl.obolibrary.org/obo/uberon.owl>\n\
     Declaration(Class(<http://purl.obolibrary.org/obo/UBERON_0000955>))\n\
     AnnotationAssertion(rdfs:label <http://purl.obolibrary.org/obo/UBERON_0000955> \"brain\")\n\
     )\n";

/// Serve `body` for every `GET` on a local port, and return the port.
fn serve(body: &'static str) -> u16 {
    use std::io::{BufRead as _, BufReader, Write as _};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            loop {
                let mut header = String::new();
                if reader.read_line(&mut header).unwrap_or(0) == 0 || header.trim().is_empty() {
                    break;
                }
            }
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    port
}

/// The files a local server has by their paths, which a test may change, and the paths
/// asked of it.
#[derive(Clone, Default)]
struct Served {
    files: std::sync::Arc<std::sync::Mutex<std::collections::HashMap<String, String>>>,
    asked: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
}

impl Served {
    /// Serve them on a local port, and return the port. A path that is none of them has a
    /// 404 and a page that says so. One put there as `PATH as RDF/XML` is given to a request
    /// that asks for that before anything else.
    fn start(&self) -> u16 {
        use std::io::{BufRead as _, BufReader, Write as _};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let served = self.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut request = String::new();
                let _ = reader.read_line(&mut request);
                let mut wants_rdf_xml = false;
                loop {
                    let mut header = String::new();
                    if reader.read_line(&mut header).unwrap_or(0) == 0 || header.trim().is_empty() {
                        break;
                    }
                    wants_rdf_xml |= header.to_lowercase().starts_with("accept: application/rdf+xml,");
                }
                let path = request.split(' ').nth(1).unwrap_or_default().to_string();
                let as_rdf_xml = served.files.lock().unwrap().get(&format!("{path} as RDF/XML")).filter(|_| wants_rdf_xml).cloned();
                let file = as_rdf_xml.or_else(|| served.files.lock().unwrap().get(&path).cloned());
                served.asked.lock().unwrap().push(path);
                let (status, body) = match file {
                    Some(body) => ("200 OK", body),
                    None => ("404 Not Found", "not found\n".to_string()),
                };
                let length = body.len();
                let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{body}");
            }
        });
        port
    }

    fn put(&self, path: &str, body: &str) {
        self.files.lock().unwrap().insert(path.to_string(), body.to_string());
    }
}

/// A server may have a vocabulary in several syntaxes, which need not say the same, and
/// chooses by what a request asks for: an ontology is asked for as RDF/XML, whether a command
/// line names its address or another ontology imports it.
#[test]
fn an_ontology_is_asked_for_as_rdf_xml() {
    let root = scratch("asked_for_as_rdf_xml");
    let served = Served::default();
    let port = served.start();
    let vocabulary = format!("http://127.0.0.1:{port}/vocabulary");
    served.put("/vocabulary", &format!("<{vocabulary}> a <http://www.w3.org/2002/07/owl#Ontology> .\n<http://x/InTurtle> a <http://www.w3.org/2002/07/owl#Class> .\n"));
    served.put(
        "/vocabulary as RDF/XML",
        &format!(
            "<?xml version=\"1.0\"?>\n<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" \
             xmlns:owl=\"http://www.w3.org/2002/07/owl#\">\n<owl:Ontology rdf:about=\"{vocabulary}\"/>\n\
             <owl:Class rdf:about=\"http://x/InRdfXml\"/>\n</rdf:RDF>\n"
        ),
    );
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("importing.ofn"), format!("Ontology(<http://x/importing.owl>\nImport(<{vocabulary}>)\n)\n")).unwrap();
    for arguments in [["-I", &vocabulary], ["-i", "importing.ofn"]] {
        let ran = Command::new(env!("CARGO_BIN_EXE_om")).current_dir(&root).arg("merge").args(arguments).args(["-o", "out.ofn"]).output().unwrap();
        assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stderr));
        let out = std::fs::read_to_string(root.join("out.ofn")).unwrap();
        assert!(out.contains("http://x/InRdfXml") && !out.contains("InTurtle"), "{arguments:?}: {out}");
    }
}

/// A catalog may map an import to an address of the web, as LSDAO's maps Dublin Core's
/// terms. Every step that reads the import, and what it imports in turn, reads what the
/// address gives as the step runs: a document changed there, and another address in the
/// catalog, are in the next build of the same plan. An address that answers with an error
/// fails the target by name and leaves no file.
#[test]
fn an_import_the_catalog_maps_to_an_address_is_read_from_there() {
    let root = scratch("import_from_an_address");
    let served = Served::default();
    let port = served.start();
    let document = |iri: &str, class: &str, more: &str| {
        format!(
            "Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\nOntology(<{iri}>\n{more}\
             Declaration(Class(<http://x/{class}>))\nAnnotationAssertion(rdfs:label <http://x/{class}> \"{class}\")\n\
             SubClassOf(<http://x/{class}> ObjectSomeValuesFrom(<http://x/p> <http://x/Top>))\n)\n"
        )
    };
    let nested = "Import(<http://x/second.owl>)\n";
    let targets = ["merged.ofn", "reasoned.ofn", "labels.csv", "report.tsv", "by_iri.ofn", "chain.ofn"];
    let makefile = "ONT = x\nROBOT = robot --catalog catalog-v001.xml\n\
         all: merged.ofn reasoned.ofn labels.csv report.tsv by_iri.ofn chain.ofn\n\
         merged.ofn: x-edit.ofn catalog-v001.xml\n\t$(ROBOT) merge -i $< -o $@\n\
         reasoned.ofn: x-edit.ofn catalog-v001.xml\n\t$(ROBOT) reason -i $< --reasoner ELK annotate --version-iri http://x/v -o $@\n\
         labels.csv: x-edit.ofn catalog-v001.xml labels.rq\n\t$(ROBOT) query -i $< --use-graphs true --query labels.rq $@\n\
         report.tsv: x-edit.ofn catalog-v001.xml\n\t$(ROBOT) report -i $< --fail-on none --labels true -o $@\n\
         by_iri.ofn: catalog-v001.xml\n\t$(ROBOT) merge -I http://x/imp.owl -o $@\n\
         chain.ofn: x-edit.ofn catalog-v001.xml\n\t$(ROBOT) merge -i $< remove --term http://x/X relax -o $@.tmp.ofn && mv $@.tmp.ofn $@\n";
    // The tree with a catalog of `entries`, planned, and its Makefile gone.
    let lay = |name: &str, catalog: &str| {
        let ont = root.join(name);
        let _ = std::fs::remove_dir_all(&ont);
        write(&ont.join("Makefile"), makefile);
        write(&ont.join("x-edit.ofn"), &document("http://x/x.owl", "X", "Import(<http://x/imp.owl>)\n"));
        write(&ont.join("labels.rq"), "SELECT ?s ?l WHERE { GRAPH ?g { ?s <http://www.w3.org/2000/01/rdf-schema#label> ?l } } ORDER BY ?s\n");
        write(&ont.join("catalog-v001.xml"), catalog);
        let out = bin().args(["make", "--regenerate", "--plan-only", "-C"]).arg(&ont).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        std::fs::remove_file(ont.join("Makefile")).unwrap();
        ont
    };
    let catalog = |first: &str, second: &str| {
        format!(
            "<catalog prefer=\"public\" xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n\
             <!-- <uri name=\"http://x/imp.owl\" uri=\"nowhere.ofn\"/> -->\n\
             <uri name=\"http://x/imp.owl\" uri=\"{first}\"/>\n<uri name=\"http://x/second.owl\" uri=\"{second}\"/>\n</catalog>\n"
        )
    };
    let build = |ont: &Path| {
        let out = bin().args(["make", "-B", "all", "-C"]).arg(ont).output().unwrap();
        (out.status.success(), String::from_utf8_lossy(&out.stderr).to_string())
    };
    let made = |ont: &Path| targets.map(|t| std::fs::read_to_string(ont.join(t)).unwrap_or_else(|e| panic!("{t}: {e}")));

    // The same documents out of files are the measure.
    let from_files = |class: &str| {
        let ont = lay("files", &catalog("imp.ofn", "second.ofn"));
        write(&ont.join("imp.ofn"), &document("http://x/imp.owl", class, nested));
        write(&ont.join("second.ofn"), &document("http://x/second.owl", "Second", ""));
        let (went, said) = build(&ont);
        assert!(went, "{said}");
        made(&ont)
    };

    let ont = lay("web", &catalog(&format!("http://127.0.0.1:{port}/imp.ofn"), &format!("http://127.0.0.1:{port}/second.ofn")));
    let plan = std::fs::read_to_string(ont.join("owlmake.yaml")).unwrap();
    assert!(!plan.contains("127.0.0.1"), "the plan states an address of the catalog:\n{plan}");
    assert_eq!(*served.asked.lock().unwrap(), Vec::<String>::new(), "writing the plan fetched something");
    served.put("/second.ofn", &document("http://x/second.owl", "Second", ""));
    for (class, path) in [("One", "/imp.ofn"), ("Two", "/imp.ofn"), ("Three", "/moved/imp.ofn")] {
        served.put(path, &document("http://x/imp.owl", class, nested));
        write(&ont.join("catalog-v001.xml"), &catalog(&format!("http://127.0.0.1:{port}{path}"), &format!("http://127.0.0.1:{port}/second.ofn")));
        let (went, said) = build(&ont);
        assert!(went, "{class}: {said}");
        for (target, (web, file)) in targets.iter().zip(made(&ont).into_iter().zip(from_files(class))) {
            assert_eq!(web, file, "{class}: {target}");
            assert!(web.contains(class) || *target == "report.tsv", "{class}: {target}:\n{web}");
        }
    }

    for target in targets {
        std::fs::remove_file(ont.join(target)).unwrap();
    }
    write(&ont.join("catalog-v001.xml"), &catalog("imp.ofn", &format!("http://127.0.0.1:{port}/gone.ofn")));
    write(&ont.join("imp.ofn"), &document("http://x/imp.owl", "One", nested));
    for target in targets {
        let out = bin().args(["make", target, "-C"]).arg(&ont).output().unwrap();
        let said = String::from_utf8_lossy(&out.stderr).to_string();
        assert!(!out.status.success(), "{target} was made without what it imports");
        assert!(said.contains("http://x/second.owl") && said.contains("/gone.ofn"), "{target}: {said}");
        assert!(!ont.join(target).exists(), "{target} is there");
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// A command reads an import where the catalog says it is, by whichever of its entries. One
/// that writes as a ROBOT goes by `<uri>` entries alone, and reads any other import from its
/// own IRI, whatever is there.
#[test]
fn a_command_that_emulates_a_release_goes_by_the_uri_entries_of_a_catalog() {
    let dir = scratch("catalog_by_release");
    let served = Served::default();
    let port = served.start();
    let iri = format!("http://127.0.0.1:{port}/imp.ofn");
    let import = |class: &str| format!("Ontology(<{iri}>\nDeclaration(Class(<http://x/{class}>))\n)\n");
    served.put("/imp.ofn", &import("OfTheWeb"));
    write(&dir.join("sub/imp.ofn"), &import("OfTheCatalog"));
    write(&dir.join("x.ofn"), &format!("Ontology(<http://x/x.owl>\nImport(<{iri}>)\n)\n"));
    let entries = |entries: &str| format!("<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">{entries}</catalog>\n");
    let uri = |place: &str| format!("<uri name=\"{iri}\" uri=\"{place}\"/>");
    write(&dir.join("next.xml"), &entries(&uri("sub/imp.ofn")));
    for (says, of_a_release) in [
        (uri("sub/imp.ofn"), "OfTheCatalog"),
        ("<nextCatalog catalog=\"next.xml\"/>".to_string(), "OfTheWeb"),
        (format!("<rewriteURI uriStartString=\"http://127.0.0.1:{port}/\" rewritePrefix=\"sub/\"/>"), "OfTheWeb"),
        ("<uriSuffix uriSuffix=\"/imp.ofn\" uri=\"sub/imp.ofn\"/>".to_string(), "OfTheWeb"),
        ("<delegateURI uriStartString=\"http://127\" catalog=\"next.xml\"/>".to_string(), "OfTheWeb"),
    ] {
        write(&dir.join("catalog.xml"), &entries(&says));
        for (release, class) in [(None, "OfTheCatalog"), (Some("1.9.5"), of_a_release), (Some("1.9.11"), of_a_release)] {
            let out = bin()
                .current_dir(&dir)
                .args(release.map(|release| format!("__emulate-robot-version={release}")))
                .args(["merge", "--catalog", "catalog.xml", "-i", "x.ofn", "-o", "out.ofn"])
                .output()
                .unwrap();
            assert!(out.status.success(), "{says} {release:?}: {}", String::from_utf8_lossy(&out.stderr));
            let merged = std::fs::read_to_string(dir.join("out.ofn")).unwrap();
            assert!(merged.contains(&format!("<http://x/{class}>")), "{says} {release:?}:\n{merged}");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A configuration may keep its mirrors by default and say so of each in the half of `else`
/// (`MIR=false`, as LSDAO's has it). A run that turns them on, on its command line or by the
/// make a recipe starts, fetches each mirror and cuts its module from what came; one that does
/// not says the line of the `else`, fetches nothing, and leaves the mirror there is.
#[test]
fn a_run_that_turns_the_mirrors_on_fetches_them_where_the_default_has_them_off() {
    let root = scratch("mirrors_off_by_default");
    let ont = root.join("src/ontology");
    let (port, asked) = serve_mirrors();
    let makefile = format!(
        "ONT = x\nSRC = x-edit.owl\nIMP=false# whether to make the imports\nMIR=false# whether to fetch\nROBOT = robot\n\
         IMPORTS = a b\nTMPDIR = tmp\nMIRRORDIR = mirror\nIMPORTDIR = imports\nOBOBASE = http://127.0.0.1:{port}\n\
         .PHONY: all_imports refresh-imports mirror-a mirror-b\n\
         all_imports: $(patsubst %, $(IMPORTDIR)/%_import.owl, $(IMPORTS))\n\
         refresh-imports:\n\t$(MAKE) IMP=true MIR=true all_imports -B\n\
         $(IMPORTDIR)/%_import.owl: $(MIRRORDIR)/%.owl\n\
         \tif [ $(IMP) = true ]; then $(ROBOT) remove -i $< --term http://x/B convert --format ofn --output $@; fi\n\
         .PRECIOUS: $(IMPORTDIR)/%_import.owl\n\
         ifeq ($(strip $(MIR)),true)\n\
         .PRECIOUS: $(MIRRORDIR)/a.owl $(MIRRORDIR)/b.owl\n\
         mirror-a: | $(TMPDIR)\n\
         \tcurl -L $(OBOBASE)/a.owl --create-dirs -o $(TMPDIR)/a-download.owl --retry 4 --max-time 200 && \\\n\
         \t$(ROBOT) convert -i $(TMPDIR)/a-download.owl -o $(TMPDIR)/$@.owl\n\
         mirror-b: | $(TMPDIR)\n\
         \t$(ROBOT) convert -I $(OBOBASE)/b.owl -o $(TMPDIR)/$@.owl\n\
         $(MIRRORDIR)/%.owl: mirror-% | $(MIRRORDIR)\n\
         \tif [ -f $(TMPDIR)/mirror-$*.owl ]; then if cmp -s $(TMPDIR)/mirror-$*.owl $@ ; then echo \"Mirror identical, ignoring.\"; \
         else echo \"Mirrors different, updating.\" &&\\\n\t\tcp $(TMPDIR)/mirror-$*.owl $@; fi; fi\n\
         else\n\
         $(MIRRORDIR)/%.owl:\n\t@echo \"Not refreshing $@ because the mirrors are off (MIR=$(MIR)).\"\n\
         endif\n\
         $(TMPDIR) $(MIRRORDIR):\n\tmkdir -p $@\n"
    );
    let there = "Ontology(<http://x/there.owl>\nDeclaration(Class(<http://x/There>))\n)\n";
    let lay = || {
        let _ = std::fs::remove_dir_all(&root);
        write(&ont.join("Makefile"), &makefile);
        write(&ont.join("x-edit.owl"), "Ontology(<http://x/x.owl>)\n");
        for name in ["mirror/a.owl", "mirror/b.owl", "imports/a_import.owl", "imports/b_import.owl"] {
            write(&ont.join(name), there);
        }
        let out = bin().args(["make", "--regenerate", "--plan-only", "-C"]).arg(&ont).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        std::fs::remove_file(ont.join("Makefile")).unwrap();
    };
    let on: [&[&str]; 2] = [&["refresh-imports"], &["IMP=true", "MIR=true", "all_imports", "-B"]];
    let off: [&[&str]; 2] = [&["all_imports", "-B"], &["IMP=true", "MIR=false", "all_imports", "-B"]];
    for (args, fetches) in on.into_iter().map(|args| (args, true)).chain(off.into_iter().map(|args| (args, false))) {
        lay();
        asked.lock().unwrap().clear();
        let out = bin().arg("make").args(args).arg("-C").arg(&ont).output().unwrap();
        let said = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{args:?}: {said}");
        let mut paths = asked.lock().unwrap().clone();
        paths.sort();
        assert_eq!(paths, if fetches { vec!["/a.owl", "/b.owl"] } else { vec![] }, "{args:?}: {said}");
        for id in ["a", "b"] {
            let mirror = std::fs::read_to_string(ont.join(format!("mirror/{id}.owl"))).unwrap();
            assert_eq!(mirror.contains(&format!("fetched from /{id}.owl")), fetches, "{args:?}: {said}\n{mirror}");
            assert_eq!(mirror == there, !fetches, "{args:?}: {said}");
            assert_eq!(said.contains(&format!("Not refreshing mirror/{id}.owl")), !fetches, "{args:?}: {said}");
            let module = std::fs::read_to_string(ont.join(format!("imports/{id}_import.owl"))).unwrap();
            assert_eq!(module.contains(&format!("fetched from /{id}.owl")), fetches, "{args:?}: {said}\n{module}");
        }
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// The mirror of an import that is made from a file is up to date while it is newer than
/// the file, whether or not a run says `MIR=true`, and a `mirror-<id>` beside it, which
/// it is not made from, changes nothing of that. GNU Make does nothing here either.
#[test]
fn an_imports_mirror_made_from_a_file_goes_by_its_age() {
    let root = scratch("imports_mirror_by_age");
    let ont = root.join("src/ontology");
    let makefile = "ONT = x\nSRC = x-edit.owl\nMIR = true\nIMP = true\n.PHONY: mirror-a all\nall: imports/a_import.owl\n\
                    imports/a_import.owl: mirror/a.owl\n\tcp $< $@\nifeq ($(MIR),true)\nmirror/a.owl: pin\n\techo fetched >> log\n\
                    \tcp $< $@\nmirror-a: pin\n\techo named >> log\nendif\n";
    let config = "id: x\nimport_group:\n  products:\n    - id: a\n      mirror_type: custom\n";
    write(&ont.join("Makefile"), makefile);
    write(&ont.join("x-odk.yaml"), config);
    for (file, seconds) in [("x-edit.owl", 40), ("pin", 30), ("mirror/a.owl", 20), ("imports/a_import.owl", 10)] {
        write(&ont.join(file), file);
        age(&ont.join(file), seconds);
    }
    let om = |args: &[&str]| {
        let out = bin().arg("make").args(args).arg("-C").arg(&ont).output().unwrap();
        assert!(out.status.success(), "`om make {}`:\n{}", args.join(" "), String::from_utf8_lossy(&out.stderr));
    };
    om(&["--regenerate", "--plan-only"]);
    for how in ["with the build configuration", "from the plan alone"] {
        for args in [&["all"][..], &["all", "MIR=true"]] {
            om(args);
            assert!(!ont.join("log").exists(), "{args:?} {how} ran {}", std::fs::read_to_string(ont.join("log")).unwrap());
        }
        let _ = std::fs::remove_file(ont.join("Makefile"));
        let _ = std::fs::remove_file(ont.join("x-odk.yaml"));
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// A module goes by its age once its mirror is up to date, whichever goal reaches it: a
/// run that fetches the mirror cuts the module again where what came differs from the
/// mirror there was, and leaves it otherwise, also where `MIR=true` turns on a rule that
/// finds the mirror up to date. The module each build leaves is GNU Make 4.3's.
#[test]
fn a_module_is_cut_again_only_where_its_mirror_is_new() {
    let fetched = "mirror/%.owl: mirror-%\n\tif cmp -s tmp/mirror-$*.owl $@; then echo same; else cp tmp/mirror-$*.owl $@; fi\n\
                   mirror-a:\n\tmkdir -p tmp\n\tcp pin tmp/$@.owl\n";
    let of_a_file = "ifeq ($(MIR),true)\nmirror/a.owl: pin\n\tcp $< $@\nmirror-a: pin\n\t@:\nendif\n";
    let root = scratch("module_by_its_mirror");
    let ont = root.join("src/ontology");
    let holds = |name: &str| format!("Ontology(<http://x.org/{name}>)\n");
    for (mirrors, rules, upstream, args, module) in [
        ("true", fetched, "mirror", &["imports/a_import.owl"][..], "module"),
        ("true", fetched, "mirror", &["x.owl"], "module"),
        ("true", fetched, "new", &["thing.txt"], "new"),
        ("true", fetched, "new", &["x.owl"], "new"),
        ("false", of_a_file, "new", &["all", "MIR=true"], "module"),
    ] {
        let _ = std::fs::remove_dir_all(&root);
        write(
            &ont.join("Makefile"),
            &format!(
                "ONT = x\nSRC = x-edit.owl\nMIRRORDIR = mirror\nMIR = {mirrors}\nIMP = true\n\
                 ASSETS = imports/a_import.owl x.owl\nRELEASE_ASSETS = x.owl\n.PHONY: mirror-a all\n\
                 .PRECIOUS: mirror/%.owl\nall: imports/a_import.owl\nimports/a_import.owl: mirror/a.owl\n\tcp $< $@\n\
                 thing.txt: imports/a_import.owl\n\tcp $< $@\nx.owl: x-edit.owl imports/a_import.owl\n\tcp $< $@\n{rules}"
            ),
        );
        write(&ont.join("x-odk.yaml"), "id: x\nimport_group:\n  products:\n    - id: a\n      mirror_type: custom\n");
        let om = |args: &[&str], how: &str| {
            let out = bin().arg("make").args(args).arg("-C").arg(&ont).output().unwrap();
            assert!(out.status.success(), "`om make {args:?}` {how}:\n{}", String::from_utf8_lossy(&out.stderr));
        };
        om(&["--regenerate", "--plan-only"], "to write the plan");
        for how in ["with the build configuration", "from the plan alone"] {
            let files = [("x-edit.owl", "edit"), ("pin", upstream), ("mirror/a.owl", "mirror"), ("imports/a_import.owl", "module")];
            for (seconds, (file, name)) in (1..=4).rev().zip(files) {
                write(&ont.join(file), &holds(name));
                age(&ont.join(file), seconds * 10);
            }
            om(args, how);
            let left = std::fs::read_to_string(ont.join("imports/a_import.owl")).unwrap();
            assert_eq!(left, holds(module), "MIR = {mirrors}, upstream holds `{upstream}`, {args:?} {how}");
            for made in ["Makefile", "x-odk.yaml", "thing.txt", "x.owl"] {
                let _ = std::fs::remove_file(ont.join(made));
            }
        }
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// A module the file states by its import alone, with no target of its name, is made from
/// the import's mirror: it is made again where the mirror is, and stands otherwise.
#[test]
fn a_module_without_a_rule_of_its_own_follows_its_mirror() {
    let root = scratch("module_stated_by_its_import");
    let ont = root.join("src/ontology");
    let holds = |name: &str| format!("Ontology(<http://x.org/{name}>)\n");
    for (oldest_first, module) in [
        (["x-edit.owl", "pin", "mirror/a.owl", "imports/a_import.owl"], "a_import.owl"),
        (["x-edit.owl", "mirror/a.owl", "imports/a_import.owl", "pin"], "pin"),
    ] {
        let _ = std::fs::remove_dir_all(&root);
        write(
            &root.join("owlmake.yaml"),
            "use_builtin_rules: false\nid: x\nversion: '{today}'\nedit_file: x-edit.owl\n\
             default_targets: [imports/a_import.owl]\nimports:\n- id: a\n\
             \u{20} source: <custom mirror script>\n\u{20} output: imports/a_import.owl\n\u{20} steps:\n\
             \u{20} - {op: copy-file, src: [mirror/a.owl], dst: imports/a_import.owl}\n\
             \u{20} product: {id: a, mirror_type: custom}\n\u{20} mirror_inputs: [pin]\n\u{20} mirror_steps:\n\
             \u{20} - {op: copy-file, src: [pin], dst: mirror/a.owl}\n",
        );
        for (seconds, file) in (1..=4).rev().zip(oldest_first) {
            write(&ont.join(file), &holds(file.rsplit('/').next().unwrap()));
            age(&ont.join(file), seconds * 10);
        }
        let out = bin().args(["make", "imports/a_import.owl", "-C"]).arg(&ont).output().unwrap();
        let said = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{said}");
        let left = std::fs::read_to_string(ont.join("imports/a_import.owl")).unwrap();
        assert_eq!(left, holds(module), "oldest first: {oldest_first:?}\n{said}");
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// Under `MIR=false` nothing makes a mirror. A module that a pattern rule makes from one
/// that is not there has no rule then, so the file on disk stands, and one that is not there
/// cannot be made; a module whose own rule names the mirror fails for want of it. GNU Make
/// 4.3 ends as each run here does.
#[test]
fn a_module_stands_where_the_run_leaves_its_mirror_without_a_rule() {
    let root = scratch("module_pinned_without_a_mirror");
    let ont = root.join("src/ontology");
    for (mirrors, rule, there, args, builds) in [
        ("true", "imports/%_import.owl: mirror/%.owl", true, &["thing.txt", "MIR=false"][..], true),
        ("false", "imports/%_import.owl: mirror/%.owl", true, &["imports/a_import.owl"], true),
        ("true", "imports/%_import.owl: mirror/%.owl", false, &["thing.txt", "MIR=false"], false),
        ("true", "imports/a_import.owl: mirror/a.owl", true, &["thing.txt", "MIR=false"], false),
    ] {
        let _ = std::fs::remove_dir_all(&root);
        write(
            &ont.join("Makefile"),
            &format!(
                "ONT = x\nSRC = x-edit.owl\nMIRRORDIR = mirror\nMIR = {mirrors}\nIMP = true\n.PHONY: mirror-a all\n\
                 all: imports/a_import.owl\n{rule}\n\tcp $< $@\nthing.txt: imports/a_import.owl\n\tcp $< $@\n\
                 ifeq ($(MIR),true)\nmirror/%.owl: mirror-%\n\tcp tmp/mirror-$*.owl $@\n\
                 mirror-a:\n\tmkdir -p tmp mirror\n\tcp x-edit.owl tmp/$@.owl\nendif\n"
            ),
        );
        write(&ont.join("x-odk.yaml"), "id: x\nimport_group:\n  products:\n    - id: a\n      mirror_type: custom\n");
        write(&ont.join("x-edit.owl"), "Ontology(<http://x.org/edit>)\n");
        let module = "Ontology(<http://x.org/module>)\n";
        if there {
            write(&ont.join("imports/a_import.owl"), module);
        }
        let om = |args: &[&str]| bin().arg("make").args(args).arg("-C").arg(&ont).output().unwrap();
        om(&["--regenerate", "--plan-only"]);
        for how in ["with the build configuration", "from the plan alone"] {
            let out = om(args);
            let said = String::from_utf8_lossy(&out.stderr);
            assert_eq!(out.status.success(), builds, "MIR = {mirrors}, `{rule}`, module there: {there}, {args:?} {how}:\n{said}");
            let left = std::fs::read_to_string(ont.join("imports/a_import.owl")).ok();
            assert_eq!(left.as_deref(), there.then_some(module), "MIR = {mirrors}, `{rule}`, {args:?} {how}:\n{said}");
            assert!(!ont.join("mirror/a.owl").exists(), "a mirror was made under MIR=false {how}:\n{said}");
            for file in ["Makefile", "x-odk.yaml", "thing.txt"] {
                let _ = std::fs::remove_file(ont.join(file));
            }
        }
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// Each spelling of a standard switch builds in a repository with nothing under it, as
/// `make IMP=true` and `make IMP=false` do there. A group nobody has is refused by name.
#[test]
fn a_standard_group_with_nothing_in_it_is_rebuilt_and_kept() {
    let root = scratch("nothing_imported");
    write(&root.join("owlmake.yaml"), "id: tiny\n");
    let ont = root.join("src/ontology");
    write(&ont.join("tiny-edit.owl"), "Ontology(<http://purl.obolibrary.org/obo/tiny.owl>)\n");
    let om = |args: &[&str]| bin().args(["make", "tiny.owl"]).args(args).arg("-C").arg(&ont).output().unwrap();
    for args in [&["IMP=true"][..], &["--rebuild", "imports"], &["IMP=false"], &["--keep", "imports"], &["--rebuild", "patterns"]] {
        let _ = std::fs::remove_file(ont.join("tiny.owl"));
        let out = om(args);
        assert!(out.status.success(), "{args:?}:\n{}", String::from_utf8_lossy(&out.stderr));
        assert!(ont.join("tiny.owl").is_file(), "{args:?} built nothing");
    }
    let out = om(&["--rebuild", "importz"]);
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success() && said.contains("no `importz` group"), "{said}");
    let _ = std::fs::remove_dir_all(&root);
}

/// `--list-files` names files alone: the mirror of an import, and not the phony name that
/// fetches it, which `--list-targets` gives with the rest.
#[test]
fn a_list_of_files_holds_no_phony_mirror() {
    let root = scratch("files_listed");
    write(&root.join("owlmake.yaml"), "id: tiny\nimport_group:\n  products:\n  - id: ro\n");
    let ont = root.join("src/ontology");
    write(&ont.join("tiny-edit.owl"), "Ontology(<http://purl.obolibrary.org/obo/tiny.owl>)\n");
    write(&ont.join("imports/ro_terms.txt"), "http://purl.obolibrary.org/obo/BFO_0000050\n");
    let listed = |how: &str| -> Vec<String> {
        let out = bin().args(["make", how, "-C"]).arg(&ont).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).lines().map(str::to_string).collect()
    };
    let (targets, files) = (listed("--list-targets"), listed("--list-files"));
    for name in ["mirror/ro.owl", "imports/ro_import.owl"] {
        assert!(targets.iter().chain(&files).filter(|n| *n == name).count() == 2, "`{name}` is a target and a file");
    }
    assert!(targets.iter().any(|name| name == "mirror-ro"), "`mirror-ro` is a target: {targets:?}");
    assert!(!files.iter().any(|name| name == "mirror-ro"), "`mirror-ro` is no file: {files:?}");
    let _ = std::fs::remove_dir_all(&root);
}

/// `--list-targets` gives the mirrors a run can make under its own values of the switches,
/// from the plan alone as with the Makefile: one whose rule stands under `MIR` is none of
/// them with the mirrors off, until its file is there. GNU Make has a rule for the same
/// names, where it is installed.
#[test]
fn a_mirror_that_goes_with_its_switch_is_listed_where_the_switch_is_on() {
    let root = scratch("mirrors_listed");
    let ont = root.join("src/ontology");
    let makefile = "ONT = x\nSRC = x-edit.owl\nROBOT = robot\nIMPORTS = a b\nMIR = true\nIMP = true\n\
         .PHONY: all_imports\nall_imports: imports/a_import.owl imports/b_import.owl\n\
         imports/%_import.owl: mirror/%.owl\n\t$(ROBOT) extract -i $< -T terms.txt --method BOT -o $@\n\
         ifeq ($(MIR),true)\nmirror/a.owl: up.ofn\n\tcp $< $@\nendif\n\
         mirror/b.owl: up.ofn\n\tcp $< $@\n";
    let up = "Ontology(<http://x.org/up.owl>\nDeclaration(Class(<http://x.org/A>))\n)\n";
    write(&root.join("src/ontology/Makefile"), makefile);
    write(&ont.join("x-edit.owl"), "Ontology(<http://x.org/x.owl>)\n");
    write(&ont.join("up.ofn"), up);
    write(&ont.join("terms.txt"), "http://x.org/A\n");
    let listed = |mir: &str| -> String {
        let out = bin().args(["make", "--list-targets", &format!("MIR={mir}"), "-C"]).arg(&ont).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let names = String::from_utf8_lossy(&out.stdout).to_string();
        names.lines().filter(|name| name.starts_with("mirror/")).collect::<Vec<_>>().join(" ")
    };
    let make_has = |name: &str, mir: &str| -> Option<bool> {
        let out = Command::new("make").args(["-n", name, &format!("MIR={mir}"), "-C"]).arg(&ont).output().ok()?;
        Some(out.status.success())
    };
    for (name, mir, has) in
        [("a", "true", true), ("b", "true", true), ("a", "false", false), ("b", "false", true)]
    {
        assert_ne!(make_has(&format!("mirror/{name}.owl"), mir), Some(!has), "make on `{name}` under MIR={mir}");
    }
    let both = "mirror/a.owl mirror/b.owl";
    assert_eq!((listed("true").as_str(), listed("false").as_str()), (both, "mirror/b.owl"));
    let out = bin().args(["make", "--plan-only", "--regenerate", "-C"]).arg(&ont).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    std::fs::remove_file(ont.join("Makefile")).unwrap();
    assert_eq!((listed("true").as_str(), listed("false").as_str()), (both, "mirror/b.owl"));
    write(&ont.join("mirror/a.owl"), up);
    assert_eq!(listed("false"), both, "a mirror that is there is a target");
    let _ = std::fs::remove_dir_all(&root);
}

/// **The acceptance test applied to the switches an engine's recipes test.**
///
/// A build whose mirror, module and pattern recipes test `MIR`, `IMP` and `PAT`
/// themselves (`if [ $(MIR) = true ]`), with no conditional of the
/// configuration around them, is told by the same switches whether owlmake's
/// engines run: the mirror is fetched again only under `MIR` and `IMP`, the
/// module cut again only under `IMP`, and the pattern products made only under
/// `PAT`, whatever the configuration gives each switch when a run says nothing. The
/// environment of a run says it where the configuration assigns the switch nothing,
/// or only a default. As GNU Make builds each from the same tree.
#[test]
fn a_switch_only_an_engines_recipes_test_decides_whether_it_runs() {
    let upstream = format!("http://127.0.0.1:{}/a.owl", serve(
        "Ontology(<http://x.org/a.owl>\nDeclaration(Class(<http://x.org/A>))\n\
         SubClassOf(<http://x.org/A> <http://x.org/fetched>)\n)\n",
    ));
    let makefile = |assigned: &str| {
        format!(
            "ONT = x\nSRC = x-edit.owl\nROBOT = robot\n{assigned}IMPORTS = a\nPATTERNDIR = ../patterns\n\
             DOSDP_TSV_FILES_DEFAULT = $(wildcard $(PATTERNDIR)/data/default/*.tsv)\n\
             NAMES = $(strip $(patsubst %.tsv,%,$(notdir $(DOSDP_TSV_FILES_DEFAULT))))\n\
             MODULES = $(foreach name, $(NAMES), $(PATTERNDIR)/data/default/$(name).ofn)\n\
             .PHONY: mirror-a all_imports\n\
             all_imports: imports/a_import.owl\n\
             imports/a_import.owl: mirror/a.owl imports/a_terms.txt\n\
             \tif [ $(IMP) = true ]; then $(ROBOT) extract -i $< -T imports/a_terms.txt --method BOT \
             convert -f ofn -o $@.tmp.owl && mv $@.tmp.owl $@; fi\n\
             mirror/a.owl: mirror-a\n\
             \tif [ $(IMP) = true ] && [ $(MIR) = true ] && [ -f tmp/mirror-a.owl ]; then cp tmp/mirror-a.owl $@; fi\n\
             mirror-a:\n\
             \tif [ $(MIR) = true ] && [ $(IMP) = true ]; then curl -sL {upstream} --create-dirs -o mirror/a.owl && \
             $(ROBOT) convert -i mirror/a.owl -f ofn -o $@.tmp.owl && mv $@.tmp.owl tmp/$@.owl; fi\n\
             $(MODULES): $(SRC) $(DOSDP_TSV_FILES_DEFAULT)\n\
             \tif [ $(PAT) = true ]; then dosdp-tools generate --infile=$(PATTERNDIR)/data/default \
             --template=$(PATTERNDIR)/dosdp-patterns --batch-patterns=\"$(NAMES)\" --ontology=$< \
             --obo-prefixes=true --outfile=$(PATTERNDIR)/data/default; fi\n\
             $(PATTERNDIR)/definitions.owl: $(MODULES)\n\
             \tif [ $(PAT) = true ]; then $(ROBOT) merge $(addprefix -i , $^) \
             annotate --ontology-iri http://x.org/definitions.owl convert -f ofn -o definitions.ofn && mv definitions.ofn $@; fi\n"
        )
    };
    let on = "IMP = true\nMIR = true\nPAT = true\n";
    // Each value ends with the blank before the note, which a test that quotes it reads.
    let noted = "IMP = true # imports\nMIR = true # mirrors\nPAT = true # patterns\n";
    let mirrors_off = "IMP = true\nMIR = false\nPAT = false\n";
    let on_by_default = "IMP ?= true\nMIR ?= true\nPAT ?= true\n";
    // What the module is cut from — the mirror fetched, the one there was, or
    // nothing — and whether the definitions are made.
    // A switch is on for the word the recipes test, and for no other that says so.
    let cases: [(&str, &[&str], &str, bool); 18] = [
        (on, &[], "fetched", true),
        (on, &["MIR=yes", "PAT=1"], "there", false),
        ("", &["IMP=yes", "MIR=true"], "kept", false),
        (on, &["MIR=false"], "there", true),
        (on, &["IMP=false"], "kept", true),
        (on, &["IMP=false", "MIR=true", "PAT=false"], "kept", false),
        (on, &["IMP=false", "MIR=false", "PAT=false"], "kept", false),
        (mirrors_off, &[], "there", false),
        (mirrors_off, &["MIR=true", "PAT=true"], "fetched", true),
        (mirrors_off, &["IMP=false"], "kept", false),
        ("", &[], "kept", false),
        ("", &["IMP=true"], "there", false),
        ("", &["IMP=true", "MIR=true", "PAT=true"], "fetched", true),
        ("", &["env IMP=true", "env PAT=true"], "there", true),
        (on_by_default, &[], "fetched", true),
        (on_by_default, &["env MIR=false", "env PAT=false"], "there", false),
        (on_by_default, &["env IMP=false", "IMP=true"], "fetched", true),
        (on, &["env IMP=false", "env PAT=false"], "fetched", true),
    ];
    let root = scratch("engine_switches");
    let ont = root.join("src/ontology");
    // A recipe may quote what it tests (`[ "$(MIR)" = true ]`), which says the same.
    let spelled = |quoted: bool, makefile: String| match quoted {
        true => ["IMP", "MIR", "PAT"]
            .iter()
            .fold(makefile, |text, name| text.replace(&format!("[ $({name}) "), &format!("[ \"$({name})\" "))),
        false => makefile,
    };
    let with_notes: [(bool, (&str, &[&str], &str, bool)); 6] = [
        (false, (noted, &[], "fetched", true)),
        (false, (noted, &["IMP=true", "MIR=false"], "there", true)),
        (false, (noted, &["IMP=false"], "kept", true)),
        (true, (noted, &[], "kept", false)),
        (true, (noted, &["IMP=true"], "there", false)),
        (true, (noted, &["IMP=true", "MIR=true", "PAT=true"], "fetched", true)),
    ];
    let without = [false, true].into_iter().flat_map(|quoted| cases.into_iter().map(move |case| (quoted, case)));
    for (quoted, (assigned, args, module, definitions)) in without.chain(with_notes) {
        let _ = std::fs::remove_dir_all(&root);
        write(&ont.join("Makefile"), &spelled(quoted, makefile(assigned)));
        write(&ont.join("x-edit.owl"), "Ontology(<http://x.org/x.owl>)\n");
        write(&ont.join("tmp/.keep"), "");
        write(&ont.join("imports/a_terms.txt"), "http://x.org/A\n");
        write(&ont.join("imports/a_import.owl"), "kept\n");
        // The module there is was cut before the mirror there is was fetched.
        age(&ont.join("imports/a_import.owl"), 60);
        write(
            &ont.join("mirror/a.owl"),
            "Ontology(<http://x.org/a.owl>\nDeclaration(Class(<http://x.org/A>))\n\
             SubClassOf(<http://x.org/A> <http://x.org/there>)\n)\n",
        );
        let patterns = root.join("src/patterns");
        write(&patterns.join("definitions.owl"), "kept\n");
        write(&patterns.join("data/default/part_of_x.tsv"), "defined_class\tx\nCL:1000001\tUBERON:0000955\n");
        write(
            &patterns.join("dosdp-patterns/part_of_x.yaml"),
            "pattern_name: part_of_x\npattern_iri: http://x.org/part_of_x\nclasses:\n  cell: CL:0000000\n\
             relations: {}\nvars:\n  x: \"'cell'\"\nname:\n  text: \"%s cell\"\n  vars: [x]\n\
             subClassOf:\n  text: \"'cell'\"\n",
        );
        let om = |args: &[&str]| {
            let (environment, args): (Vec<&str>, Vec<&str>) = args.iter().partition(|arg| arg.starts_with("env "));
            let environment = environment.iter().filter_map(|given| given["env ".len()..].split_once('='));
            let out = bin().envs(environment).arg("make").args(&args).arg("-C").arg(&ont).output().unwrap();
            let said = String::from_utf8_lossy(&out.stderr).to_string();
            assert!(out.status.success(), "`om make {}` under\n{assigned}\n{said}", args.join(" "));
            said
        };
        om(&["--regenerate", "--plan-only"]);
        std::fs::remove_file(ont.join("Makefile")).unwrap();
        let mut goals = vec!["all_imports", "../patterns/definitions.owl"];
        goals.extend(args);
        let said = om(&goals);
        let read = |path: &Path| std::fs::read_to_string(path).unwrap();
        let (imported, defined) = (read(&ont.join("imports/a_import.owl")), read(&patterns.join("definitions.owl")));
        let held: Vec<&str> = ["fetched", "there", "kept"].into_iter().filter(|text| imported.contains(text)).collect();
        assert_eq!(held, [module], "the module, quoted {quoted}, under {args:?} and\n{assigned}\n{imported}\n{said}");
        assert_eq!(defined != "kept\n", definitions, "the definitions under {args:?} and\n{assigned}\n{defined}\n{said}");
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// **The acceptance test applied to the labels of the pattern modules.**
///
/// A pattern's text is filled with the labels of the ontology the rule of its module
/// gives the generator, and of what that imports, by the catalog. uPheno gives it one
/// with labels of its own choosing in place of the edit file's. A generator given none
/// writes the IRI.
#[test]
fn a_pattern_module_has_the_labels_of_the_ontology_its_rule_names() {
    let root = scratch("labels_of_the_pattern_modules");
    let ont = root.join("src/ontology");
    let patterns = root.join("src/patterns");
    let ontology = |iri: &str, import: &str, label: &str| {
        format!(
            "Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\nOntology(<http://x.org/{iri}>\n{import}\
             Declaration(Class(<http://purl.obolibrary.org/obo/UBERON_0000955>))\n\
             AnnotationAssertion(rdfs:label <http://purl.obolibrary.org/obo/UBERON_0000955> \"{label}\")\n)\n"
        )
    };
    let cases = [
        ("--ontology=$<", "brain of the edit file cell"),
        ("--ontology=$(LABELS)", "brain of the labels cell"),
        ("--ontology imports.owl", "brain of the import cell"),
        ("", "http://purl.obolibrary.org/obo/UBERON_0000955 cell"),
    ];
    for (named, label) in cases {
        let _ = std::fs::remove_dir_all(&root);
        write(
            &ont.join("Makefile"),
            &format!(
                "ONT = x\nSRC = x-edit.owl\nLABELS = tmp/labels.owl\nPATTERNDIR = ../patterns\nPAT = true\n\
                 DOSDP_TSV_FILES_DEFAULT = $(wildcard $(PATTERNDIR)/data/default/*.tsv)\n\
                 NAMES = $(strip $(patsubst %.tsv,%,$(notdir $(DOSDP_TSV_FILES_DEFAULT))))\n\
                 MODULES = $(foreach name, $(NAMES), $(PATTERNDIR)/data/default/$(name).ofn)\n\
                 $(LABELS): labels.txt\n\tcp $< $@\n\
                 $(MODULES): $(SRC) $(LABELS) $(DOSDP_TSV_FILES_DEFAULT)\n\
                 \tdosdp-tools generate --infile=$(PATTERNDIR)/data/default --catalog=catalog-v001.xml \
                 --template=$(PATTERNDIR)/dosdp-patterns --batch-patterns=\"$(NAMES)\" {named} \
                 --obo-prefixes=true --outfile=$(PATTERNDIR)/data/default\n\
                 $(PATTERNDIR)/definitions.owl: $(MODULES)\n\
                 \trobot merge $(addprefix -i , $^) \
                 annotate --ontology-iri http://x.org/definitions.owl convert -f ofn -o definitions.ofn && mv definitions.ofn $@\n"
            ),
        );
        write(&ont.join("x-edit.owl"), &ontology("x.owl", "", "brain of the edit file"));
        write(&ont.join("labels.txt"), &ontology("labels.owl", "", "brain of the labels"));
        write(&ont.join("tmp/.keep"), "");
        write(
            &ont.join("imports.owl"),
            "Ontology(<http://x.org/imports.owl>\nImport(<http://x.org/imported.owl>)\n)\n",
        );
        write(&ont.join("imported.owl"), &ontology("imported.owl", "", "brain of the import"));
        write(
            &ont.join("catalog-v001.xml"),
            "<?xml version=\"1.0\"?>\n<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n\
             <uri name=\"http://x.org/imported.owl\" uri=\"imported.owl\"/>\n</catalog>\n",
        );
        write(&patterns.join("data/default/part_of_x.tsv"), "defined_class\tx\nCL:1000001\tUBERON:0000955\n");
        write(
            &patterns.join("dosdp-patterns/part_of_x.yaml"),
            "pattern_name: part_of_x\npattern_iri: http://x.org/part_of_x\nclasses:\n  cell: CL:0000000\n\
             relations: {}\nvars:\n  x: \"'cell'\"\nname:\n  text: \"%s cell\"\n  vars: [x]\n",
        );
        let om = |args: &[&str]| {
            let out = bin().arg("make").args(args).arg("-C").arg(&ont).output().unwrap();
            let said = String::from_utf8_lossy(&out.stderr).to_string();
            assert!(out.status.success(), "`om make {}` with `{named}`:\n{said}", args.join(" "));
            said
        };
        om(&["--regenerate", "--plan-only"]);
        std::fs::remove_file(ont.join("Makefile")).unwrap();
        let said = om(&["../patterns/definitions.owl"]);
        let defined = std::fs::read_to_string(patterns.join("definitions.owl")).unwrap();
        assert!(
            defined.contains(&format!(" \"{label}\"")),
            "with `{named}` the class is not called `{label}`:\n{defined}\n{said}"
        );
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// **The acceptance test applied to the pattern modules.**
///
/// `definitions.owl` is made from the pattern modules, and a module from its
/// template, its table and the preprocessed edit file — which is made from the
/// edit file, and which `clean` removes. `refresh-imports` is `clean`, then the
/// imports, with patterns kept, so the modules stay. The definitions are
/// generated again after the imports were refreshed, and read the labels the
/// refreshed import brought; again after the edit file changed; and not when
/// nothing they are made from changed. A request for them writes what they are
/// made from and none of the files the import seed is made from.
#[test]
fn definitions_are_generated_again_after_the_imports_are_refreshed() {
    let root = scratch("patterns_after_refresh");
    let ont = root.join("src/ontology");
    let definitions = root.join("src/patterns/definitions.owl");
    pattern_fixture(&root, &format!("http://127.0.0.1:{}/uberon.owl", serve(UPSTREAM_UBERON)));
    let om = |args: &[&str]| {
        let out = bin().arg("make").args(args).arg("-C").arg(&ont).output().unwrap();
        assert!(out.status.success(), "`om make {}` failed:\n{}", args.join(" "), String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stderr).to_string()
    };
    let label = || {
        let text = std::fs::read_to_string(&definitions).unwrap();
        text.lines()
            .find(|l| l.contains("rdfs:label") && l.contains("CL_1000001"))
            .unwrap_or_else(|| panic!("the pattern's class has no label:\n{text}"))
            .to_string()
    };
    let made = || std::fs::metadata(&definitions).unwrap().modified().unwrap();

    // The committed import does not hold the row's class, so the label has its
    // IRI where its name would stand.
    om(&["../patterns/definitions.owl"]);
    assert!(label().contains("UBERON_0000955 cell"), "{}", label());
    assert!(ont.join("tmp/cl-preprocess.owl").is_file(), "what the modules are made from was not built");
    let module = root.join("src/patterns/data/default/part_of_x.ofn");
    assert!(module.is_file(), "the pattern module was not written");
    for unasked in [
        "src/patterns/data/default/part_of_x.txt",
        "src/patterns/pattern.owl",
        "src/ontology/tmp/pattern_owl_seed.txt",
        "src/ontology/tmp/all_pattern_terms.txt",
    ] {
        assert!(!root.join(unasked).exists(), "a request for the definitions wrote `{unasked}`");
    }

    // Nothing changed: the definitions stand.
    let first = made();
    let said = om(&["../patterns/definitions.owl"]);
    assert_eq!(made(), first, "generated again though nothing changed:\n{said}");

    // The imports are refreshed, and the definitions requested again.
    om(&["refresh-imports"]);
    let import = std::fs::read_to_string(ont.join("imports/uberon_import.owl")).unwrap();
    assert!(import.contains("brain"), "the refreshed import holds no label:\n{import}");
    assert!(module.is_file(), "`refresh-imports` removed the pattern module");
    let said = om(&["../patterns/definitions.owl"]);
    assert!(
        label().contains("\"brain cell\""),
        "after `refresh-imports` the definitions were not generated again: {}\n{said}",
        label()
    );

    // Requested once more, they stand again.
    let refreshed = made();
    let said = om(&["../patterns/definitions.owl"]);
    assert_eq!(made(), refreshed, "generated again though nothing changed since the refresh:\n{said}");

    // The edit file changes, and the definitions are requested again.
    let edit = std::fs::read_to_string(ont.join("cl-edit.owl")).unwrap();
    std::fs::write(ont.join("cl-edit.owl"), edit).unwrap();
    let said = om(&["../patterns/definitions.owl"]);
    assert!(made() > refreshed, "after the edit file changed the definitions were not generated again:\n{said}");

    let _ = std::fs::remove_dir_all(&root);
}

/// A release file that is made from no pattern is made without one: a request for a
/// mapping set downloads it, and reads neither the edit file nor a pattern table, as GNU
/// Make has it with the standard rules.
#[test]
fn a_release_file_made_from_no_pattern_is_made_without_the_definitions() {
    let root = scratch("mapping_without_patterns");
    let ont = root.join("src/ontology");
    let port = serve("#mapping_set_id: http://x.org/maps\nsubject_id\tpredicate_id\tobject_id\n");
    pattern_fixture(&root, "http://127.0.0.1:9/uberon.owl");
    let plan = std::fs::read_to_string(root.join("owlmake.yaml")).unwrap();
    write(
        &root.join("owlmake.yaml"),
        &format!(
            "{plan}use_mappings: true\nsssom_mappingset_group:\n\x20 release_mappings: true\n\x20 products:\n\
             \x20 - {{id: maps, maintenance: mirror, mirror_from: \"http://127.0.0.1:{port}/maps.sssom.tsv\"}}\n"
        ),
    );
    std::fs::create_dir_all(root.join("src/mappings")).unwrap();
    let out = bin().args(["make", "../mappings/maps.sssom.tsv", "-C"]).arg(&ont).output().unwrap();
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{said}");
    assert!(root.join("src/mappings/maps.sssom.tsv").is_file(), "the mapping set was not made:\n{said}");
    for unasked in ["src/patterns/definitions.owl", "src/patterns/data/default/part_of_x.ofn", "src/ontology/tmp/cl-preprocess.owl"] {
        assert!(!root.join(unasked).exists(), "a request for a mapping set wrote `{unasked}`:\n{said}");
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// A target made from the definitions has them brought up to date before its
/// recipe runs, as it has any other prerequisite. `tmp/pre_seed.txt` is a query
/// over the merged edit file, and the merge reads `../patterns/definitions.owl`:
/// a row added to a pattern table puts the table's module out of date, so the
/// module, the definitions and the merge are made again before the query, and
/// the query lists the row's class. With nothing changed the definitions
/// stand; with `-B` they are made again.
#[test]
fn a_target_made_from_the_definitions_has_them_brought_up_to_date_first() {
    let root = scratch("definitions_before_their_readers");
    let ont = root.join("src/ontology");
    let definitions = root.join("src/patterns/definitions.owl");
    let module = root.join("src/patterns/data/default/part_of_x.ofn");
    let table = root.join("src/patterns/data/default/part_of_x.tsv");
    let seed = ont.join("tmp/pre_seed.txt");
    pattern_fixture(&root, "http://127.0.0.1:9/uberon.owl");
    let om = |args: &[&str]| {
        let out = bin().arg("make").args(args).arg("-C").arg(&ont).output().unwrap();
        assert!(out.status.success(), "`om make {}` failed:\n{}", args.join(" "), String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stderr).to_string()
    };
    let made = || std::fs::metadata(&definitions).unwrap().modified().unwrap();
    om(&["../patterns/definitions.owl"]);

    // A row is added to the table after its module and the definitions were made.
    age(&module, 60);
    age(&definitions, 60);
    std::fs::write(&table, "defined_class\tpart\nCL:1000001\tUBERON:0000955\nCL:1000002\tUBERON:0001062\n").unwrap();
    let said = om(&["tmp/pre_seed.txt", "IMP=false", "MIR=false"]);
    let listed = std::fs::read_to_string(&seed).unwrap();
    assert!(
        listed.contains("CL_1000002"),
        "the seed was queried from definitions made before the row was added:\n{listed}\n{said}"
    );

    // Nothing changed since: the definitions stand.
    let current = made();
    let said = om(&["tmp/pre_seed.txt", "IMP=false", "MIR=false"]);
    assert_eq!(made(), current, "the definitions were generated again though nothing changed:\n{said}");

    // `-B` makes every target again, the definitions among them.
    let said = om(&["-B", "tmp/pre_seed.txt", "IMP=false", "MIR=false"]);
    assert!(made() > current, "`-B` left the definitions as they were:\n{said}");

    let _ = std::fs::remove_dir_all(&root);
}

/// **The acceptance test applied to the pattern half of the import seed.**
///
/// `tmp/seed.txt` holds `tmp/all_pattern_terms.txt`, which has a rule under each
/// value of `PAT`: with patterns, the terms the tables name beside a query over
/// `pattern.owl`, and with patterns kept, a query over the definitions. Each run
/// judges the file, and every file it is made from, by the rule it has itself,
/// whatever run wrote it: what a run with patterns kept left behind, as
/// `refresh-imports` is one, is made again by the next with patterns, and a row
/// added to a table reaches the seed. A run that needs no seed makes none of the
/// files that are only for it.
///
/// What each run makes, and which of three terms the list then holds, is what
/// GNU Make 4.3 did with the generated Makefile and these files, with the tools
/// of `obolibrary/odkfull:v1.7`. The last two are given an option of owlmake's own,
/// `--rebuild patterns`, which makes again what the goal needs of the patterns. The
/// terms of the kept definitions are in the order ROBOT 1.9.11 gives them.
#[test]
fn the_pattern_terms_of_the_import_seed_are_made_by_the_rule_of_the_run() {
    let root = scratch("seed_pattern_terms");
    let ont = root.join("src/ontology");
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/odk-1.6.1/dosdp-default");
    pattern_fixture(&root, "http://127.0.0.1:9/uberon.owl");
    std::fs::remove_file(root.join("owlmake.yaml")).unwrap();
    std::fs::remove_file(ont.join("cl-edit.owl")).unwrap();
    std::fs::copy(fixture.join("Makefile"), ont.join("Makefile")).unwrap();
    std::fs::copy(fixture.join("config.yaml"), ont.join("pats-odk.yaml")).unwrap();
    write(&ont.join("pats.Makefile"), "");
    write(
        &ont.join("pats-edit.owl"),
        "Ontology(<http://purl.obolibrary.org/obo/pats.owl>\n\
         Declaration(Class(<http://purl.obolibrary.org/obo/CL_0000000>))\n)\n",
    );
    write(
        &root.join("src/patterns/definitions.owl"),
        "Ontology(<http://purl.obolibrary.org/obo/pats/patterns/definitions.owl>\n\
         <http://purl.obolibrary.org/obo/pats/releases/2026-10-05/patterns/definitions.owl>\n\
         Declaration(Class(<http://purl.obolibrary.org/obo/CL_7777777>))\n\
         Declaration(Class(<http://purl.obolibrary.org/obo/CL_7777778>))\n\
         SubClassOf(<http://purl.obolibrary.org/obo/CL_7777777> <http://purl.obolibrary.org/obo/CL_7777778>)\n)\n",
    );
    write(
        &ont.join("imports/ro_import.owl"),
        "Ontology(<http://purl.obolibrary.org/obo/pats/imports/ro_import.owl>\n\
         Declaration(ObjectProperty(<http://purl.obolibrary.org/obo/BFO_0000050>))\n)\n",
    );
    let om = |args: &[&str]| {
        let out = bin().arg("make").args(args).args(["MIR=false", "IMP=false", "-C"]).arg(&root).output().unwrap();
        let said = String::from_utf8_lossy(&out.stderr).to_string();
        assert!(out.status.success(), "`om make {}` failed:\n{said}", args.join(" "));
        said
    };
    om(&["--plan-only", "--regenerate"]);
    for file in ["Makefile", "pats.Makefile", "pats-odk.yaml"] {
        std::fs::rename(ont.join(file), root.join(format!("{file}.stash"))).unwrap();
    }

    // The files a run may make, each by the letter it has below.
    let files = [
        ('S', "src/ontology/tmp/seed.txt"),
        ('A', "src/ontology/tmp/all_pattern_terms.txt"),
        ('Q', "src/ontology/tmp/pattern_owl_seed.txt"),
        ('P', "src/patterns/pattern.owl"),
        ('T', "src/patterns/data/default/part_of_x.txt"),
        ('M', "src/patterns/data/default/part_of_x.ofn"),
        ('D', "src/patterns/definitions.owl"),
        ('B', "src/ontology/pats-base.owl"),
    ];
    // Every file there is, an hour older and still in the order it was made in.
    fn older(dir: &Path) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            if entry.path().is_dir() {
                older(&entry.path());
                continue;
            }
            let at = entry.metadata().unwrap().modified().unwrap() - std::time::Duration::from_secs(3600);
            std::fs::OpenOptions::new().write(true).open(entry.path()).unwrap().set_modified(at).unwrap();
        }
    }
    enum Then {
        Nothing,
        Row(&'static str),
        Touch(&'static str),
        Remove(&'static str),
        Clean,
    }
    use Then::*;
    let (table, template) = ("src/patterns/data/default/part_of_x.tsv", "src/patterns/dosdp-patterns/part_of_x.yaml");
    let seed = "tmp/seed.txt";
    let terms = "../patterns/data/default/part_of_x.txt";
    let base = "pats-base.owl";
    for (step, (then, args, made, held)) in [
        (Nothing, &[base, "COMP=false", "PAT=false"][..], "B", ""),
        (Touch("src/ontology/pats-edit.owl"), &[base, "COMP=false", "PAT=false"][..], "B", ""),
        (Nothing, &[seed, "PAT=false"][..], "SA", "7777777"),
        (Nothing, &[seed, "PAT=false"][..], "", "7777777"),
        (Nothing, &[base, "COMP=false"][..], "MDB", "7777777"),
        (Nothing, &[seed][..], "SAQPT", "0000955"),
        (Nothing, &[seed][..], "", "0000955"),
        (Row("0001062"), &[seed][..], "SATMD", "0001062"),
        (Touch(template), &[seed][..], "SAQPTMD", "0001062"),
        (Nothing, &[seed, "PAT=false"][..], "", "0001062"),
        (Touch("src/patterns/definitions.owl"), &[seed, "PAT=false"][..], "SAD", "0001062"),
        (Nothing, &[seed][..], "", "0001062"),
        (Remove("src/ontology/tmp/pattern_owl_seed.txt"), &[seed][..], "SAQ", "0001062"),
        (Remove("src/patterns/data/default/part_of_x.txt"), &[terms][..], "T", "0001062"),
        (Nothing, &[seed][..], "SA", "0001062"),
        (Clean, &[seed, "PAT=false"][..], "SA", "0001062"),
        (Nothing, &[seed][..], "SAQMD", "0001062"),
        (Nothing, &[seed][..], "", "0001062"),
        (Nothing, &["-B", seed][..], "SAQPTMD", "0001062"),
        (Nothing, &[seed, "--rebuild", "patterns"][..], "SAQPTMD", "0001062"),
        (Nothing, &[base, "COMP=false", "--rebuild", "patterns"][..], "MDB", "0001062"),
    ]
    .into_iter()
    .enumerate()
    {
        older(&root);
        let started = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
        match then {
            Nothing => {}
            Row(part) => write(&root.join(table), &format!("defined_class\tpart\nCL:1000001\tUBERON:{part}\n")),
            Touch(file) => write(&root.join(file), &std::fs::read_to_string(root.join(file)).unwrap()),
            Remove(file) => std::fs::remove_file(root.join(file)).unwrap(),
            Clean => std::fs::remove_dir_all(ont.join("tmp")).unwrap(),
        }
        let said = om(args);
        let new = |file: &&(char, &str)| {
            std::fs::metadata(root.join(file.1)).and_then(|m| m.modified()).is_ok_and(|at| at > started)
        };
        let how = format!("run {}, `om make {}`", step + 1, args.join(" "));
        assert_eq!(files.iter().filter(new).map(|f| f.0).collect::<String>(), made, "made by {how}:\n{said}");
        if step == 2 {
            let listed = std::fs::read_to_string(ont.join("tmp/all_pattern_terms.txt")).unwrap();
            let terms = [
                "http://www.w3.org/2002/07/owl#Class",
                "http://purl.obolibrary.org/obo/pats/releases/2026-10-05/patterns/definitions.owl",
                "http://www.w3.org/2002/07/owl#Ontology",
                "http://purl.obolibrary.org/obo/CL_7777778",
                "http://purl.obolibrary.org/obo/pats/patterns/definitions.owl",
                "http://purl.obolibrary.org/obo/CL_7777777",
            ];
            assert_eq!(listed, format!("term\r\n{}\r\n", terms.join("\r\n")));
        }
        for list in ["tmp/all_pattern_terms.txt", seed] {
            if held.is_empty() {
                assert!(!ont.join(list).exists(), "{list} was made by {how}:\n{said}");
                continue;
            }
            let text = std::fs::read_to_string(ont.join(list)).unwrap();
            let there: Vec<&str> = ["7777777", "0000955", "0001062"].into_iter().filter(|t| text.contains(t)).collect();
            // The seed holds the terms of the edit file and its imports besides.
            assert!(list == seed && there.contains(&held) || there == [held], "{list} after {how}: {there:?}\n{said}");
        }
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// A pattern table without its template stops the definitions before any
/// module is written, whichever table it is: the module of a table ahead of it
/// is not made either, and the error names the template.
#[test]
fn a_table_without_its_template_stops_the_definitions_with_no_module_made() {
    let root = scratch("table_without_template");
    let ont = root.join("src/ontology");
    pattern_fixture(&root, "http://127.0.0.1:9/uberon.owl");
    // After `part_of_x.tsv` in name order, so that table's module comes first.
    write(
        &root.join("src/patterns/data/default/zz_copy.tsv"),
        "defined_class\tpart\nCL:1000003\tUBERON:0000955\n",
    );
    let out = bin().args(["make", "../patterns/definitions.owl", "-C"]).arg(&ont).output().unwrap();
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "a table without its template was built:\n{said}");
    assert!(said.contains("zz_copy.yaml"), "the error does not name the missing template:\n{said}");
    assert!(
        !root.join("src/patterns/data/default/part_of_x.ofn").exists(),
        "a module was written before the stage stopped:\n{said}"
    );

    let _ = std::fs::remove_dir_all(&root);
}

/// `make -n` prints the command that makes the modules whether or not each table has its
/// template yet, since a step ahead of it may write that. It says which is not there.
#[test]
fn a_dry_run_goes_on_past_a_table_without_its_template() {
    let root = scratch("dry_run_without_template");
    let ont = root.join("src/ontology");
    pattern_fixture(&root, "http://127.0.0.1:9/uberon.owl");
    write(
        &root.join("src/patterns/data/default/zz_copy.tsv"),
        "defined_class\tpart\nCL:1000003\tUBERON:0000955\n",
    );
    let out = bin().args(["make", "-n", "../patterns/definitions.owl", "-C"]).arg(&ont).output().unwrap();
    let (printed, said) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success(), "`make -n` stopped:\n{said}");
    assert!(printed.contains("dosdp-tools generate"), "the command that makes the modules is not printed:\n{printed}");
    assert!(said.contains("zz_copy.yaml` is not there"), "the missing template is not named:\n{said}");

    let _ = std::fs::remove_dir_all(&root);
}

/// `pattern_clean` removes `all_pattern_terms.txt` and the pattern modules
/// with their term files. The lists that name the modules exist only while
/// patterns are generated, so with patterns kept (`PAT=false`, in any of its
/// spellings) it removes `all_pattern_terms.txt` alone and the modules stay.
#[test]
fn pattern_clean_leaves_the_modules_when_patterns_are_kept() {
    let root = scratch("pattern_clean");
    let ont = root.join("src/ontology");
    pattern_fixture(&root, "http://127.0.0.1:9/uberon.owl");
    let om = |args: &[&str]| {
        let out = bin().arg("make").args(args).arg("-C").arg(&ont).output().unwrap();
        assert!(out.status.success(), "`om make {}` failed:\n{}", args.join(" "), String::from_utf8_lossy(&out.stderr));
    };
    let module = root.join("src/patterns/data/default/part_of_x.ofn");
    let terms = root.join("src/patterns/all_pattern_terms.txt");
    om(&["../patterns/definitions.owl"]);
    assert!(module.is_file(), "the pattern module was not written");

    for kept in [&["PAT=false"][..], &["--keep", "patterns"], &["--patterns", "cached"]] {
        std::fs::write(&terms, "http://purl.obolibrary.org/obo/UBERON_0000955\n").unwrap();
        om(&[kept, &["pattern_clean"]].concat());
        assert!(module.is_file(), "`pattern_clean` under {kept:?} removed the pattern module");
        assert!(!terms.exists(), "`pattern_clean` under {kept:?} left `all_pattern_terms.txt`");
    }

    om(&["pattern_clean"]);
    assert!(!module.exists(), "`pattern_clean` with patterns generated left the pattern module");
    let _ = std::fs::remove_dir_all(&root);
}

/// The pattern products have no rule while patterns are kept: the definitions
/// asked for by name under `PAT=false` are the committed ones, however new the
/// table they are made from is, and a product that is not there stops the build
/// by name.
#[test]
fn a_pattern_product_stands_when_patterns_are_kept() {
    let root = scratch("kept_pattern_product");
    let ont = root.join("src/ontology");
    pattern_fixture(&root, "http://127.0.0.1:9/uberon.owl");
    let definitions = root.join("src/patterns/definitions.owl");
    write(&definitions, "committed\n");
    age(&definitions, 60);
    let om = |args: &[&str]| {
        let out = bin().arg("make").args(args).arg("-C").arg(&ont).output().unwrap();
        (out.status.success(), String::from_utf8_lossy(&out.stderr).to_string())
    };
    for kept in [&["PAT=false"][..], &["--keep", "patterns"]] {
        let (ok, said) = om(&[&["../patterns/definitions.owl"], kept].concat());
        assert!(ok, "under {kept:?}:\n{said}");
        assert_eq!(std::fs::read_to_string(&definitions).unwrap(), "committed\n", "generated under {kept:?}:\n{said}");
        for absent in ["../patterns/pattern.owl", "update_patterns", "dosdp"] {
            let (ok, said) = om(&[&[absent], kept].concat());
            assert!(!ok && said.contains(&format!("`{absent}` is pinned by PAT=false but is not present")), "{said}");
        }
    }
    let (ok, said) = om(&["../patterns/definitions.owl"]);
    assert!(ok, "{said}");
    assert_ne!(std::fs::read_to_string(&definitions).unwrap(), "committed\n", "not generated:\n{said}");

    let _ = std::fs::remove_dir_all(&root);
}

/// A plan that lists no imports has no import module. Asking for the imports to
/// be rebuilt — by a switch, by a flag, or by naming one of the targets that
/// refresh them — succeeds and writes nothing under `imports/` or `mirror/`.
#[test]
fn a_plan_with_no_imports_writes_no_import_module() {
    let root = scratch("no_imports");
    let ont = root.join("src/ontology");
    write(
        &ont.join("tiny-edit.owl"),
        "Prefix(:=<http://purl.obolibrary.org/obo/>)\n\
         Ontology(<http://purl.obolibrary.org/obo/tiny.owl>\n\
         Declaration(Class(<http://purl.obolibrary.org/obo/TINY_0000001>))\n\
         Declaration(Class(<http://purl.obolibrary.org/obo/TINY_0000002>))\n\
         SubClassOf(<http://purl.obolibrary.org/obo/TINY_0000002> <http://purl.obolibrary.org/obo/TINY_0000001>)\n\
         )\n",
    );
    write(&ont.join("owlmake.yaml"), "id: tiny\n");

    let out = bin().args(["make", "--plan-only", "-C"]).arg(&ont).output().unwrap();
    let printed = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success() && printed.contains("imports (0)"), "the fixture must plan no imports:\n{printed}");

    for args in [
        &["tiny.owl", "--imports", "fresh"][..],
        &["tiny.owl", "IMP=true"],
        &["tiny.owl", "MIR=true"],
        &["refresh-imports"],
        &["no-mirror-refresh-imports"],
        &["refresh-imports-excluding-large"],
        &["all_imports"],
    ] {
        let out = bin().args(["make"]).args(args).arg("-C").arg(&ont).output().unwrap();
        assert!(out.status.success(), "{args:?} failed:\n{}", String::from_utf8_lossy(&out.stderr));
        // A run that names the release product builds it. One that refreshes the
        // imports cleans first, and the product is among what `clean` removes.
        if args[0] == "tiny.owl" {
            assert!(ont.join("tiny.owl").is_file(), "{args:?} did not build the release product");
        }
        for dir in ["imports", "mirror"] {
            assert!(
                !ont.join(dir).exists(),
                "{args:?} wrote under `{dir}/` for a plan with no imports: {:?}\n{}",
                std::fs::read_dir(ont.join(dir)).unwrap().flatten().map(|e| e.file_name()).collect::<Vec<_>>(),
                String::from_utf8_lossy(&out.stderr)
            );
        }
    }
    assert!(!ont.join("tiny.owl").exists(), "`refresh-imports` left the release product its `clean` removes");

    let _ = std::fs::remove_dir_all(&root);
}

/// A recipe's `$(shell …)` over a file another rule makes is run when its step
/// runs, after that rule, whatever the command: the plan names the file and
/// holds nothing of what it held on the day the plan was written. So the plan
/// alone, the Makefile out of the tree, writes what the file holds now — on
/// one line where the recipe quotes it, as the line is given to the shell.
#[test]
fn a_plan_only_repo_reads_a_file_its_build_makes_when_the_step_runs() {
    let root = scratch("made_read");
    write(&root.join("x.txt"), "first\nmore\n");
    write(
        &root.join("Makefile"),
        "tmp/n.txt: x.txt\n\
         \tmkdir -p tmp && cat x.txt > $@\n\
         \n\
         out.txt: tmp/n.txt\n\
         \techo \"$(shell head -1 tmp/n.txt)\" > $@\n\
         \n\
         count.txt: tmp/n.txt\n\
         \techo $(shell wc -l < tmp/n.txt) lines > $@\n\
         \n\
         quoted.txt: tmp/n.txt\n\
         \techo \"$(shell cat tmp/n.txt)\" '<$(shell cat tmp/n.txt)>' > $@\n\
         \n\
         all: out.txt count.txt quoted.txt\n",
    );
    let om = |args: &[&str]| bin().args(["make"]).args(args).arg("-C").arg(&root).output().unwrap();
    let err = |out: &std::process::Output| String::from_utf8_lossy(&out.stderr).to_string();
    let held = |name: &str| std::fs::read_to_string(root.join(name)).unwrap_or_default();

    let out = om(&["--regenerate", "all"]);
    assert!(out.status.success(), "the build did not run:\n{}", err(&out));
    assert_eq!(held("out.txt"), "first\n", "the step did not read the file its prerequisite made");
    assert_eq!(held("count.txt"), "2 lines\n");
    assert_eq!(held("quoted.txt"), "first more <first more>\n");
    let plan = held("owlmake.yaml");
    assert!(plan.contains("head -1 tmp/n.txt"), "the plan does not name the file the step reads:\n{plan}");
    assert!(!plan.contains("first"), "the plan holds what the file held when it was written:\n{plan}");

    // The Makefile gone and the source edited, the same plan writes what the
    // file holds now, and is the same file.
    let stash = scratch("made_read_stash");
    std::fs::create_dir_all(&stash).unwrap();
    std::fs::rename(root.join("Makefile"), stash.join("Makefile")).unwrap();
    write(&root.join("x.txt"), "second\n");
    let out = om(&["all"]);
    assert!(out.status.success(), "the plan alone did not build:\n{}", err(&out));
    assert_eq!(held("out.txt"), "second\n", "the plan alone wrote what the file held before");
    assert_eq!(held("count.txt"), "1 lines\n");
    assert_eq!(held("quoted.txt"), "second <second>\n");
    assert_eq!(held("owlmake.yaml"), plan, "the plan changed with what the file holds");

    // What a recipe line cannot be given is refused when the plan is made, by
    // name: a function computing on what the command will print.
    let refused = scratch("made_read_refused");
    write(&refused.join("x.txt"), "first\n");
    write(
        &refused.join("Makefile"),
        "tmp/n.txt: x.txt\n\
         \tmkdir -p tmp && cat x.txt > $@\n\
         \n\
         out.txt: tmp/n.txt\n\
         \techo $(word 1,$(shell cat tmp/n.txt)) > $@\n",
    );
    let out = bin().args(["make", "--plan-only", "--regenerate", "-C"]).arg(&refused).output().unwrap();
    assert!(
        !out.status.success() && err(&out).contains("$(word 1,$(shell cat tmp/n.txt))"),
        "a computation on a file the build makes must be refused by name:\n{}",
        err(&out)
    );
    assert!(!refused.join("owlmake.yaml").exists(), "a refused configuration wrote a plan");

    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&stash);
    let _ = std::fs::remove_dir_all(&refused);
}

/// **The acceptance test applied to a mirror read from its address.**
///
/// The standard build reads an import's `mirror_from` with `convert -I`, so the
/// address's name says whether a gzip file is there: a name ending `.gz` must be
/// answered with one, whether or not it is called a content coding, and gzip
/// bytes under any other name are no ontology. The mirror step takes and refuses
/// what the command does, naming the address, and a refused one leaves no
/// mirror. As ODK 1.6.1 builds each with ROBOT 1.9.10.
#[test]
fn a_mirror_is_read_from_its_address_as_convert_reads_it() {
    use std::io::{BufRead as _, BufReader, Write as _};
    const DOCUMENT: &[u8] = b"<?xml version=\"1.0\"?>\n\
<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" xmlns:owl=\"http://www.w3.org/2002/07/owl#\">\n\
\x20   <owl:Ontology rdf:about=\"http://example.org/a\"/>\n\
\x20   <owl:Class rdf:about=\"http://example.org/A\"/>\n\
</rdf:RDF>\n";
    let gz = {
        let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        enc.write_all(DOCUMENT).unwrap();
        enc.finish().unwrap()
    };
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut lines = BufReader::new(stream.try_clone().unwrap()).lines().map_while(Result::ok);
            let request = lines.next().unwrap_or_default();
            lines.take_while(|line| !line.is_empty()).for_each(drop);
            // `/file/…` and `/coded/…` are the gzip file, the second called a
            // coding; `/plain/…` is the document, and `/moved` leads to a file.
            let (status, header, body): (&str, &str, &[u8]) = match request.split(['/', ' ']).nth(2).unwrap_or("") {
                "file" => ("200 OK", "", &gz),
                "coded" => ("200 OK", "Content-Encoding: gzip\r\n", &gz),
                "moved" => ("302 Found", "Location: /file/a.owl.gz\r\n", b""),
                _ => ("200 OK", "", DOCUMENT),
            };
            let _ = write!(stream, "HTTP/1.1 {status}\r\n{header}Content-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            let _ = stream.write_all(body);
        }
    });
    let addresses = [
        ("m1", "file/a.owl.gz", true),
        ("m2", "plain/a.owl.gz", false),
        ("m3", "file/a.owl", false),
        ("m4", "moved", true),
        ("m5", "plain/a.owl", true),
        ("m6", "coded/a.owl.gz", true),
        ("m7", "coded/a.owl", true),
    ];
    let root = scratch("mirror_gzip");
    let ont = root.join("src/ontology");
    write(&ont.join("mini-edit.owl"), "Ontology(<http://purl.obolibrary.org/obo/mini.owl>)\n");
    let mut file = String::from("id: mini\nimport_group:\n  products:\n");
    for (id, path, _) in addresses {
        file.push_str(&format!("  - {{id: {id}, mirror_from: \"http://127.0.0.1:{port}/{path}\"}}\n"));
        write(&ont.join(format!("imports/{id}_terms.txt")), "");
    }
    write(&root.join("owlmake.yaml"), &file);
    let mut mirrors = Vec::new();
    for (id, path, taken) in addresses {
        let mirror = format!("mirror/{id}.owl");
        let out = bin().args(["make", &mirror, "MIR=true", "IMP=true", "-C"]).arg(&ont).output().unwrap();
        let said = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.success(), taken, "{path}:\n{said}");
        assert_eq!(ont.join(&mirror).exists(), taken, "{path}:\n{said}");
        if taken {
            mirrors.push(std::fs::read_to_string(ont.join(&mirror)).unwrap());
        } else {
            let error = said.lines().find(|line| line.contains("[FAIL]") || line.starts_with("Error")).unwrap_or("");
            assert!(error.contains(&format!("http://127.0.0.1:{port}/{path}")), "{path} is not named:\n{said}");
        }
    }
    assert!(mirrors[0].contains("http://example.org/A"), "{}", mirrors[0]);
    assert!(mirrors.iter().all(|mirror| *mirror == mirrors[0]), "one document came out as different mirrors");
    let _ = std::fs::remove_dir_all(&root);
}

/// **The acceptance test applied to a download that is gone on with.**
///
/// `wget --continue` adds to a file what follows the bytes it holds, whether or not
/// the server sends parts of a document, and leaves one that holds them all as it is,
/// its date with it, so nothing made from it is remade. A fetch that fails leaves the
/// part it was given. `--read-timeout` has a server that stops sending asked again. The
/// files hold what GNU Make 4.4.1 and wget 1.25.0 leave of them. The bytes a file
/// holds beforehand are written in capitals, which tells them from those fetched.
#[test]
fn a_download_goes_on_with_the_file_it_has_part_of() {
    use std::io::{BufRead as _, BufReader, Write as _};
    const DOCUMENT: &str = "one\ntwo\nthree\nfour\n";
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let record = asked.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut lines = BufReader::new(stream.try_clone().unwrap()).lines().map_while(Result::ok);
            let path = lines.next().unwrap_or_default().split(' ').nth(1).unwrap_or("").to_string();
            let headers: Vec<String> = lines.take_while(|line| !line.is_empty()).collect();
            let range = headers.iter().find_map(|h| h.strip_prefix("Range: bytes=")?.strip_suffix('-')?.parse::<usize>().ok());
            let said = range.map_or(path.clone(), |from| format!("{path} {from}"));
            let before = record.lock().unwrap().iter().filter(|asked: &&String| asked.starts_with(path.as_str())).count();
            record.lock().unwrap().push(said);
            let dated = "Last-Modified: Wed, 01 Jan 2020 00:00:00 GMT\r\n";
            let (status, header, body) = match (path.as_str(), range) {
                ("/gone", _) => ("404 Not Found", String::new(), ""),
                ("/whole", _) | (_, None) => ("200 OK", dated.to_string(), DOCUMENT),
                (_, Some(from)) if from >= DOCUMENT.len() => ("416 Range Not Satisfiable", String::new(), ""),
                (_, Some(from)) => {
                    let part = format!("{dated}Content-Range: bytes {from}-{}/{0}\r\n", DOCUMENT.len());
                    ("206 Partial Content", part, &DOCUMENT[from..])
                }
            };
            let _ = write!(stream, "HTTP/1.1 {status}\r\n{header}Content-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            if path == "/stalls" && before == 0 {
                // Four bytes, and then nothing for longer than the line waits.
                let _ = stream.write_all(&body.as_bytes()[..4]);
                let _ = stream.flush();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_secs(20));
                    drop(stream);
                });
                continue;
            }
            let _ = stream.write_all(body.as_bytes());
        }
    });

    let root = scratch("download_goes_on");
    let options = "--retry-connrefused --read-timeout=1 --continue --progress=bar:force";
    write(
        &root.join("Makefile"),
        &format!(
            "URL = http://127.0.0.1:{port}\n\
             .PHONY: fetch part full longer whole gone stalls named\n\
             fetch part full longer:\n\twget {options} \"$(URL)/$@\" -O $@.txt\n\
             whole gone stalls:\n\twget {options} $(URL)/$@ -O $@.txt\n\
             named:\n\twget -c -P d $(URL)/named.txt\n\
             after.txt: full.txt\n\tcp $< $@\n\
             full.txt: ;\n"
        ),
    );
    write(&root.join("d/named.txt"), "ONE\nT");
    for (name, held) in [
        ("part", "ONE\nT"),
        ("full", "ONE\nTWO\nTHREE\nFOUR\n"),
        ("longer", "ONE\nTWO\nTHREE\nFOUR\nFIVE\n"),
        ("whole", "ONE\nT"),
        ("gone", "ONE\nT"),
        ("stalls", "ONE\nT"),
    ] {
        write(&root.join(format!("{name}.txt")), held);
    }
    let day = |year: i64| std::time::UNIX_EPOCH + std::time::Duration::from_secs(((year - 1970) * 31_557_600) as u64);
    let dated = |file: &str, at| std::fs::File::options().append(true).open(root.join(file)).unwrap().set_modified(at).unwrap();
    for file in ["part.txt", "full.txt", "longer.txt", "whole.txt", "gone.txt", "stalls.txt", "d/named.txt"] {
        dated(file, day(2021));
    }
    write(&root.join("after.txt"), "made from it\n");
    dated("after.txt", day(2022));

    let planned = make_with_proxies(&root, &["--plan-only", "--regenerate"], &[]);
    assert!(planned.status.success(), "{}", String::from_utf8_lossy(&planned.stderr));
    std::fs::remove_file(root.join("Makefile")).unwrap();
    let built = make_with_proxies(&root, &["fetch", "part", "full", "longer", "whole", "stalls", "named", "after.txt"], &[]);
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    assert!(!make_with_proxies(&root, &["gone"], &[]).status.success(), "a 404 is no download");

    let served = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_577_836_800);
    for (file, holds, date) in [
        ("fetch.txt", DOCUMENT, served),
        ("part.txt", "ONE\nTwo\nthree\nfour\n", served),
        ("full.txt", "ONE\nTWO\nTHREE\nFOUR\n", day(2021)),
        ("longer.txt", "ONE\nTWO\nTHREE\nFOUR\nFIVE\n", day(2021)),
        ("whole.txt", "ONE\nTwo\nthree\nfour\n", served),
        ("stalls.txt", "ONE\nTwo\nthree\nfour\n", served),
        ("d/named.txt", "ONE\nTwo\nthree\nfour\n", served),
        ("gone.txt", "ONE\nT", day(2021)),
        ("after.txt", "made from it\n", day(2022)),
    ] {
        assert_eq!(std::fs::read_to_string(root.join(file)).unwrap(), holds, "{file}");
        assert_eq!(std::fs::metadata(root.join(file)).unwrap().modified().unwrap(), date, "{file}");
    }
    // Only what is missing is asked for, by each attempt.
    let asked = asked.lock().unwrap().clone();
    assert_eq!(asked[..2], ["/fetch".to_string(), "/part 5".to_string()], "{asked:?}");
    assert!(asked.contains(&"/stalls 5".to_string()) && asked.contains(&"/stalls 9".to_string()), "{asked:?}");
    let _ = std::fs::remove_dir_all(&root);
}

/// **The acceptance test applied to the limits a recipe gives a download.**
///
/// A fetch is tried as often as its line says, over HTTP and FTP, and no try takes longer than
/// the line lets it. The plan states what the line says; a limit the shell gives is read when
/// the line runs, and one that is no number is refused by name. Which lines succeed and how
/// often each asks is as GNU Make 4.3 has it with curl 8.5.0 and wget 1.21.4; one that fails
/// leaves no file.
#[test]
fn a_download_keeps_to_the_limits_its_recipe_gives_it() {
    use std::io::{BufRead as _, BufReader, Write as _};
    use std::time::Duration;
    let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    // Each connection is one try: what it asks for is noted, and then answered.
    let serve = |answer: fn(&str, bool, &mut std::net::TcpStream), ftp: bool| {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let asked = asked.clone();
        std::thread::spawn(move || {
            for mut stream in listener.incoming().map_while(Result::ok) {
                let asked = asked.clone();
                std::thread::spawn(move || {
                    let path = if ftp {
                        "ftp".to_string()
                    } else {
                        let mut lines = BufReader::new(stream.try_clone().unwrap()).lines().map_while(Result::ok);
                        let path = lines.next().unwrap_or_default().split(' ').nth(1).unwrap_or("").to_string();
                        lines.take_while(|line| !line.is_empty()).for_each(drop);
                        path
                    };
                    let first = !asked.lock().unwrap().contains(&path);
                    asked.lock().unwrap().push(path.clone());
                    answer(&path, first, &mut stream);
                });
            }
        });
        port
    };
    // A server goes silent for four seconds, longer than any line here waits for it.
    const SILENT: Duration = Duration::from_secs(4);
    let http = serve(
        |path, first, stream| {
            let what = path.rsplit('/').next().unwrap_or_default();
            if what == "slow" || what == "slow-at-first" && first {
                std::thread::sleep(SILENT);
            }
            let status = if what == "busy" { "503 Service Unavailable" } else { "200 OK" };
            let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Length: 2000\r\nConnection: close\r\n\r\n");
            for _ in 0..20 {
                let _ = stream.write_all(&[b'a'; 100]);
                if what == "drip" {
                    std::thread::sleep(SILENT / 20);
                }
            }
        },
        false,
    );
    let ftp = serve(|_, _, _| std::thread::sleep(SILENT), true);

    let root = scratch("fetch_limits");
    // The target, its line, whether it is made and how often it is asked for.
    let lines = [
        ("time", "curl -sf --max-time 1 $(U)/$@/slow -o $@", false, 1),
        ("drip", "curl -sf -m 1 $(U)/$@/drip -o $@", false, 1),
        ("each", "curl -sf --retry 1 --retry-delay 1 -m 1 $(U)/$@/slow-at-first -o $@", true, 2),
        ("late", "T=1; curl -sf --max-time $$T $(U)/$@/slow -o $@", false, 1),
        ("retry", "curl -sf --retry 1 --retry-delay 1 $(U)/$@/busy -o $@", false, 2),
        ("standard", "curl -sfL $(U)/$@/slow --create-dirs -o $@ --retry 4 --max-time 200", true, 1),
        ("once", "wget -q -t 1 $(U)/$@/busy -O $@", false, 1),
        ("silent", "wget -q --tries=1 --timeout=1 $(U)/$@/slow -O $@", false, 1),
        ("again", "wget -q -t2 -T1 --waitretry=1 $(U)/$@/slow-at-first -O $@", true, 2),
        ("rate", "curl -sf --limit-rate 1K $(U)/$@/fast -o $@", true, 1),
        ("ftp", "wget -q -t2 -T1 --waitretry=1 ftp://127.0.0.1:$(F)/pub/a -O $@", false, 2),
        ("soon", "curl -sf --max-time soon $(U)/$@/fast -o $@", false, 0),
    ];
    let rules: String = lines.iter().map(|(target, line, ..)| format!("{target}:\n\t{line}\n")).collect();
    write(&root.join("Makefile"), &format!("U = http://127.0.0.1:{http}\nF = {ftp}\n{rules}"));
    let planned = make_with_proxies(&root, &["--plan-only", "--regenerate"], &[]);
    assert!(planned.status.success(), "{}", String::from_utf8_lossy(&planned.stderr));
    let plan = std::fs::read_to_string(root.join("owlmake.yaml")).unwrap();
    for stated in ["{tries: 5, time: 200}", "{tries: 2, longest_delay: 1, connect: 1, silence: 1}", "{rate: 1024}"] {
        assert!(plan.contains(&format!("limits: {stated}")), "{stated} is not in the plan:\n{plan}");
    }
    std::fs::remove_file(root.join("Makefile")).unwrap();

    let mut args = vec!["-k", "-j", "12"];
    args.extend(lines.iter().map(|(target, ..)| *target).filter(|target| *target != "rate"));
    let built = make_with_proxies(&root, &args, &[]);
    let said = String::from_utf8_lossy(&built.stderr).into_owned();
    let began = std::time::Instant::now();
    assert!(make_with_proxies(&root, &["rate"], &[]).status.success());
    assert!(began.elapsed() > Duration::from_millis(1700), "2,000 bytes came in {:?}", began.elapsed());

    let asked = asked.lock().unwrap().clone();
    for (target, line, made, tries) in lines {
        assert_eq!(root.join(target).exists(), made, "{line}\n{said}");
        let of = |path: &&String| path.trim_start_matches('/').split('/').next() == Some(target);
        assert_eq!(asked.iter().filter(of).count(), tries, "{line}\n{asked:?}\n{said}");
    }
    assert!(said.contains("unsupported option `curl --max-time soon`"), "{said}");
    let _ = std::fs::remove_dir_all(&root);
}

/// The variables a machine names its proxies by.
const PROXY_VARIABLES: [&str; 10] = [
    "http_proxy", "HTTP_PROXY", "https_proxy", "HTTPS_PROXY", "ftp_proxy", "FTP_PROXY", "all_proxy", "ALL_PROXY", "no_proxy",
    "NO_PROXY",
];

/// `om make ARGS… -C ROOT` where the environment names the proxies `given` and
/// no others.
fn make_with_proxies(root: &Path, args: &[&str], given: &[(&str, &str)]) -> std::process::Output {
    let mut cmd = bin();
    for name in PROXY_VARIABLES {
        cmd.env_remove(name);
    }
    cmd.arg("make").args(args).arg("-C").arg(root).envs(given.iter().copied()).output().unwrap()
}

/// An HTTP proxy on a local port that answers for every server behind it: each
/// address of `files` with its bytes, dated 2015-01-01 00:00:00 UTC, or, where
/// they open with `Location: `, with that redirect. One whose bytes open with
/// `locked` is given to the login `someone:s3cret`, and any other request of it is
/// asked for one. It opens no tunnel. A
/// request made of it as of a server (`GET /a.txt`) is answered the same way.
/// The port, and each request's method and address, with the login it gave the
/// proxy and the one it gave the server.
fn serve_proxy(files: Vec<(String, &'static [u8])>) -> (u16, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    use std::io::{BufRead as _, BufReader, Write as _};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let record = asked.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut lines = BufReader::new(stream.try_clone().unwrap()).lines().map_while(Result::ok);
            let Some(request) = lines.next() else { continue };
            let mut words = request.split_whitespace();
            let (method, address) = (words.next().unwrap_or("").to_string(), words.next().unwrap_or("").to_string());
            let mut logins = String::new();
            for header in lines.by_ref().take_while(|line| !line.is_empty()) {
                let (name, value) = header.split_once(": ").unwrap_or((&header, ""));
                if ["proxy-authorization", "authorization"].contains(&name.to_ascii_lowercase().as_str()) {
                    logins.push_str(&format!(" {name}={value}"));
                }
            }
            record.lock().unwrap().push(format!("{method} {address}{logins}"));
            let file = files.iter().find(|(at, _)| *at == address).map(|(_, bytes)| *bytes);
            let (status, headers, body): (&str, String, &[u8]) = match (method.as_str(), file) {
                ("CONNECT", _) => ("407 Proxy Authentication Required", String::new(), b""),
                (_, Some(moved)) if moved.starts_with(b"Location: ") => {
                    ("302 Found", format!("{}\r\n", String::from_utf8_lossy(moved)), b"")
                }
                (_, Some(locked)) if locked.starts_with(b"locked") && !logins.ends_with("Basic c29tZW9uZTpzM2NyZXQ=") => {
                    ("401 Unauthorized", "WWW-Authenticate: Basic realm=\"a\"\r\n".to_string(), b"who?")
                }
                (_, Some(bytes)) => ("200 OK", "Last-Modified: Thu, 01 Jan 2015 00:00:00 GMT\r\n".to_string(), bytes),
                (_, None) => ("404 Not Found", String::new(), b"no such file"),
            };
            let _ = write!(stream, "HTTP/1.1 {status}\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            let _ = stream.write_all(body);
        }
    });
    (port, asked)
}

/// An import that no catalog maps and only the web has is read before the steps of a build
/// say what the ontology's own statements are: the property it alone declares is the one the
/// cardinalities are on, and its unnamed individual is numbered where it is named. A run
/// fetches it once, however many recipes open an ontology that imports it. As ROBOT 1.9.11
/// has it (`scripts/gen_imports_on_the_web_fixture.sh`).
#[test]
fn a_build_reads_an_import_only_the_web_has_before_what_imports_it() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/imports-on-the-web");
    const LEAF: &[u8] = include_bytes!("fixtures/imports-on-the-web/leaf.owl");
    let import = "http://ontology.invalid/leaf.owl";
    let (port, asked) = serve_proxy(vec![(import.to_string(), LEAF)]);
    let root = scratch("import-on-the-web");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::copy(fixtures.join("in.owl"), root.join("in.owl")).unwrap();
    let makefile = "all: converted.ofn merged.ofn alone.ofn tested.ofn\n\
         converted.ofn: in.owl\n\trobot convert -i $< -f ofn -o $@\n\
         merged.ofn: in.owl\n\trobot merge -i $< -o $@\n\
         alone.ofn: in.owl\n\trobot remove -i $< --select imports --trim false convert -f ofn -o $@\n\
         tested.ofn: in.owl\n\tif [ -f in.owl ]; then robot convert --input in.owl --format ofn --output $@ ; fi\n";
    std::fs::write(root.join("Makefile"), makefile).unwrap();
    let planned = bin().args(["make", "--regenerate", "--plan-only", "-C"]).arg(&root).output().unwrap();
    assert!(planned.status.success(), "{}", String::from_utf8_lossy(&planned.stderr));
    std::fs::remove_file(root.join("Makefile")).unwrap();
    let proxy = format!("http://127.0.0.1:{port}");
    let built = make_with_proxies(&root, &["all"], &[("http_proxy", &proxy)]);
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    for (made, recorded) in [("converted", "converted"), ("merged", "merged"), ("alone", "alone"), ("tested", "converted")] {
        let text = std::fs::read_to_string(root.join(format!("{made}.ofn"))).unwrap();
        let robot = std::fs::read_to_string(fixtures.join(format!("{recorded}.robot.ofn"))).unwrap();
        assert_eq!(text, robot, "{made}.ofn");
    }
    assert_eq!(*asked.lock().unwrap(), [format!("GET {import}")]);
    let _ = std::fs::remove_dir_all(&root);
}

/// A build that exports its proxy (`export http_proxy = …`) downloads through
/// it with the build configuration gone, whatever proxy the machine names, and
/// one a run assigns stands in its place: a fetch step, a fetch in a shell
/// line, an ontology read from its IRI and an import's mirror alike.
#[test]
fn a_download_goes_through_the_proxy_the_build_exports() {
    const ONTOLOGY: &[u8] = b"Prefix(:=<http://example.org/>)\nOntology(<http://example.org/a>\nDeclaration(Class(:A))\n)\n";
    let served = || {
        vec![
            ("http://ontology.invalid/a.txt".to_string(), &b"through the proxy\n"[..]),
            ("http://ontology.invalid/a.ofn".to_string(), ONTOLOGY),
        ]
    };
    let ((exported, asked), (assigned, asked_of_the_runs)) = (serve_proxy(served()), serve_proxy(served()));
    let root = scratch("exported_proxy");
    write(
        &root.join("Makefile"),
        &format!(
            "ROBOT = robot\nPORT = {exported}\nexport http_proxy = http://127.0.0.1:$(PORT)\n\
             all: fetched.txt piped.txt read.ofn\n\
             fetched.txt:\n\tcurl -sSL http://ontology.invalid/a.txt -o $@\n\
             piped.txt:\n\twget -q -O - http://ontology.invalid/a.txt | tr a-z A-Z > $@\n\
             read.ofn:\n\t$(ROBOT) convert -I http://ontology.invalid/a.ofn -o $@\n\
             IMPORTS = a\n.PHONY: all_imports mirror-a\nall_imports: imports/a_import.owl\n\
             imports/a_import.owl: mirror/a.owl imports/a_terms.txt\n\
             \t$(ROBOT) extract -i $< -T imports/a_terms.txt --method BOT -o $@\n\
             mirror/a.owl: mirror-a\n\tcp tmp/mirror-a.owl $@\n\
             mirror-a:\n\tcurl -sSL http://ontology.invalid/a.ofn --create-dirs -o tmp/mirror-a.owl\n"
        ),
    );
    write(&root.join("a-edit.owl"), "Ontology(<http://example.org/a-edit>)\n");
    write(&root.join("imports/a_terms.txt"), "http://example.org/A\n");
    let nowhere = [("http_proxy", "http://127.0.0.1:1")];
    let out = make_with_proxies(&root, &["--plan-only", "--regenerate"], &nowhere);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    std::fs::remove_file(root.join("Makefile")).unwrap();
    let ran = format!("http_proxy=http://127.0.0.1:{assigned}");
    for (args, through) in [(&["all"][..], &asked), (&["-B", "all", ran.as_str()][..], &asked_of_the_runs)] {
        let out = make_with_proxies(&root, args, &nowhere);
        let said = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{args:?} did not build through the proxy:\n{said}");
        assert_eq!(std::fs::read(root.join("piped.txt")).unwrap(), b"THROUGH THE PROXY\n");
        assert_eq!(
            std::mem::take(&mut *through.lock().unwrap()),
            ["a.txt", "a.txt", "a.ofn"].map(|file| format!("GET http://ontology.invalid/{file}")),
            "{args:?}\n{said}"
        );
    }
    // The mirror an import is cut from comes the same way.
    let out = make_with_proxies(&root, &["all_imports"], &nowhere);
    assert!(out.status.success() && root.join("imports/a_import.owl").is_file(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(std::mem::take(&mut *asked.lock().unwrap()), ["GET http://ontology.invalid/a.ofn"]);
    let _ = std::fs::remove_dir_all(&root);
}

/// **The acceptance test applied to a machine behind a proxy.**
///
/// The plan of a repository that downloads is the same whatever proxies the
/// environment names when it is written, and names none. Built from the plan
/// alone, every download goes through the proxy the RUN names: a fetch step, a
/// fetch in a shell line and an ontology read from its IRI, whether the
/// environment names the proxy or the command line does. Each address goes its
/// own way: one `no_proxy` lists is reached directly, and one a redirect leads
/// to by the proxy of its own scheme. No server here exists but the proxy, so
/// a download that does not go through it fails.
#[test]
fn a_plan_only_repo_fetches_through_the_runs_proxies() {
    const ONTOLOGY: &[u8] = b"Prefix(:=<http://example.org/>)\nOntology(<http://example.org/a>\nDeclaration(Class(:A))\n)\n";
    let (port, asked) = serve_proxy(vec![
        ("http://ontology.invalid/a.txt".into(), b"through the proxy\n"),
        ("http://ontology.invalid/a.ofn".into(), ONTOLOGY),
        ("/local.txt".into(), b"directly\n"),
        ("/moved.txt".into(), b"Location: https://ontology.invalid/a.txt"),
    ]);
    let root = scratch("proxy");
    write(
        &root.join("Makefile"),
        &format!(
            "ROBOT = robot\n\
             all: fetched.txt piped.txt read.ofn\n\
             \n\
             fetched.txt:\n\
             \tcurl -sSL http://ontology.invalid/a.txt -o $@\n\
             \n\
             piped.txt:\n\
             \twget -q -O - http://ontology.invalid/a.txt | tr a-z A-Z > $@\n\
             \n\
             read.ofn:\n\
             \t$(ROBOT) convert -I http://ontology.invalid/a.ofn -o $@\n\
             \n\
             local.txt:\n\
             \tcurl -sSL http://127.0.0.1:{port}/local.txt -o $@\n\
             \n\
             secure.txt:\n\
             \tcurl -sSL https://ontology.invalid/a.txt -o $@\n\
             \n\
             moved.txt:\n\
             \tcurl -sSL http://127.0.0.1:{port}/moved.txt -o $@\n"
        ),
    );
    let log = |out: &std::process::Output| {
        format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr))
    };
    let proxy = format!("http://127.0.0.1:{port}");
    let with_login = format!("http://me:s3cret@127.0.0.1:{port}");
    let nowhere = "http://127.0.0.1:1";

    let mut plans = Vec::new();
    for given in [&[][..], &[("http_proxy", nowhere), ("HTTPS_PROXY", nowhere), ("no_proxy", "elsewhere.invalid")][..]] {
        let out = make_with_proxies(&root, &["--plan-only", "--regenerate"], given);
        assert!(out.status.success(), "the Makefile did not plan:\n{}", log(&out));
        plans.push(std::fs::read_to_string(root.join("owlmake.yaml")).unwrap());
    }
    assert_eq!(plans[0], plans[1], "the plan differs with the proxies the environment names when it is written");
    assert!(!plans[0].contains("proxy") && !plans[0].contains(nowhere), "the plan names a proxy:\n{}", plans[0]);
    assert!(asked.lock().unwrap().is_empty(), "writing the plan fetched something");

    // ---- move the build file OUT OF THE TREE ------------------------------
    let stash = scratch("proxy_stash");
    std::fs::create_dir_all(&stash).unwrap();
    std::fs::rename(root.join("Makefile"), stash.join("Makefile")).unwrap();

    let expected = |login: &str| {
        ["a.txt", "a.txt", "a.ofn"].map(|file| format!("GET http://ontology.invalid/{file}{login}"))
    };
    let assigned = format!("http_proxy={with_login}");
    for (args, given, requests) in [
        (&["all"][..], &[("http_proxy", proxy.as_str())][..], expected("")),
        (&["-B", "all"][..], &[("ALL_PROXY", proxy.as_str())][..], expected("")),
        (&["-B", "all", assigned.as_str()][..], &[("http_proxy", nowhere)][..], expected(" Proxy-Authorization=Basic bWU6czNjcmV0")),
    ] {
        let out = make_with_proxies(&root, args, given);
        assert!(out.status.success(), "{args:?} with {given:?} did not build through the proxy:\n{}", log(&out));
        assert_eq!(std::fs::read(root.join("fetched.txt")).unwrap(), b"through the proxy\n");
        assert_eq!(std::fs::read(root.join("piped.txt")).unwrap(), b"THROUGH THE PROXY\n");
        assert!(std::fs::read_to_string(root.join("read.ofn")).unwrap().contains("Declaration(Class("));
        assert_eq!(std::mem::take(&mut *asked.lock().unwrap()), requests, "{args:?} with {given:?}");
    }

    // ---- each address by its own route ------------------------------------
    let out = make_with_proxies(&root, &["local.txt"], &[("http_proxy", nowhere), ("NO_PROXY", "ontology.invalid,127.0.0.0/8")]);
    assert!(out.status.success(), "an address `no_proxy` lists was not reached directly:\n{}", log(&out));
    assert_eq!(std::mem::take(&mut *asked.lock().unwrap()), ["GET /local.txt"]);
    for (target, given, requests) in [
        ("secure.txt", ("https_proxy", proxy.as_str()), &["CONNECT ontology.invalid:443"][..]),
        ("moved.txt", ("HTTPS_PROXY", proxy.as_str()), &["GET /moved.txt", "CONNECT ontology.invalid:443"][..]),
    ] {
        let out = make_with_proxies(&root, &[target], &[given]);
        assert!(!out.status.success() && !root.join(target).exists(), "{target} built through a proxy that opens no tunnel");
        assert_eq!(std::mem::take(&mut *asked.lock().unwrap()), requests, "{target}: {}", log(&out));
    }

    // ---- a proxy owlmake cannot go through ---------------------------------
    let out = make_with_proxies(&root, &["-B", "fetched.txt"], &[("all_proxy", "socks5h://me:s3cret@127.0.0.1:1")]);
    let said = log(&out);
    assert!(
        !out.status.success() && said.contains("`all_proxy`") && said.contains("`socks5h://127.0.0.1:1` is not an HTTP proxy"),
        "a proxy of another kind must be refused by name:\n{said}"
    );
    assert!(!said.contains("s3cret"), "the proxy's login was printed:\n{said}");

    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&stash);
}

/// Serve `files` over FTP on a local port, as an anonymous FTP server does: a
/// login, `TYPE`, `CWD` from `/`, `MDTM`, `PASV` and `EPSV`, and `RETR` of a
/// file by its name in the directory changed to. Every file is dated
/// 2015-01-01 00:00:00 UTC. The port, and every command the clients sent.
fn serve_ftp(files: &'static [(&'static str, &'static [u8])]) -> (u16, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    use std::io::{BufRead as _, BufReader, Write as _};
    use std::net::TcpListener;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let said = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let record = said.clone();
    // A name in the directory `cwd` (`""` is `/`), or a path from `/`.
    let path = |cwd: &str, name: &str| match name.strip_prefix('/') {
        Some(_) => name.trim_end_matches('/').to_string(),
        None => format!("{cwd}/{name}"),
    };
    std::thread::spawn(move || {
        for control in listener.incoming() {
            let Ok(control) = control else { continue };
            let record = record.clone();
            std::thread::spawn(move || {
                let mut out = control.try_clone().unwrap();
                let mut lines = BufReader::new(control);
                let mut cwd = String::new();
                let mut data: Option<TcpListener> = None;
                let _ = out.write_all(b"220 ready\r\n");
                let mut line = String::new();
                while lines.read_line(&mut line).unwrap_or(0) > 0 {
                    let command = line.trim_end().to_string();
                    line.clear();
                    record.lock().unwrap().push(command.clone());
                    let (verb, arg) = command.split_once(' ').unwrap_or((command.as_str(), ""));
                    let file = files.iter().find(|(p, _)| *p == path(&cwd, arg)).map(|(_, bytes)| *bytes);
                    let reply = match verb {
                        "USER" => "331 password, please".to_string(),
                        "PASS" => "230 logged in".to_string(),
                        "TYPE" => "200 type set".to_string(),
                        "CWD" => {
                            let to = path(&cwd, arg);
                            if files.iter().any(|(p, _)| p.starts_with(&format!("{to}/"))) {
                                cwd = to;
                                "250 changed".to_string()
                            } else {
                                "550 no such directory".to_string()
                            }
                        }
                        "MDTM" if file.is_some() => "213 20150101000000".to_string(),
                        "PASV" | "EPSV" => {
                            let opened = TcpListener::bind("127.0.0.1:0").unwrap();
                            let p = opened.local_addr().unwrap().port();
                            data = Some(opened);
                            match verb {
                                "PASV" => format!("227 Entering Passive Mode (127,0,0,1,{},{})", p >> 8, p & 255),
                                _ => format!("229 Entering Extended Passive Mode (|||{p}|)"),
                            }
                        }
                        "RETR" => match (file, data.take()) {
                            (Some(bytes), Some(opened)) => {
                                let _ = out.write_all(b"150 sending\r\n");
                                let (mut sent, _) = opened.accept().unwrap();
                                let _ = sent.write_all(bytes);
                                drop(sent);
                                "226 sent".to_string()
                            }
                            _ => "550 no such file".to_string(),
                        },
                        "QUIT" => {
                            let _ = out.write_all(b"221 bye\r\n");
                            break;
                        }
                        "MDTM" | "SIZE" => "550 no such file".to_string(),
                        _ => "502 not implemented".to_string(),
                    };
                    let _ = out.write_all(format!("{reply}\r\n").as_bytes());
                }
            });
        }
    });
    (port, said)
}

/// **The acceptance test applied to a file retrieved over FTP.**
///
/// MONDO's two FTP lines, a wget to a file it names and a wget that names the
/// file after its URL, each followed by a `touch`, plan to steps owlmake runs
/// itself, and build from the plan alone with the Makefile gone. So do a wget
/// line without the `touch` and curl lines with `-R`, one with a login of its
/// own. Each file is the server's bytes, every one of them. wget dates a file
/// it retrieves over FTP when it writes it; curl with `-R` dates it by the
/// server. A URL that names a directory is refused by name.
#[test]
fn a_plan_only_repo_retrieves_files_over_ftp() {
    const RDO: &[u8] = b"format-version: 1.2\r\nontology: doid/rdo\n\n[Term]\nid: DOID:4\n\0\xff\n";
    const MIM: &[u8] = b"#MIM number\tGeneID\ttype\n100050\t-\tphenotype\n";
    let (port, said) = serve_ftp(&[("/pub/ontology/disease/RDO.obo", RDO), ("/gene/DATA/mim2gene_medgen", MIM)]);
    let root = scratch("ftp");
    write(
        &root.join("Makefile"),
        &format!(
            "F = ftp://127.0.0.1:{port}\n\
             \n\
             all: mirror/rdo.obo mim2gene_medgen\n\
             \n\
             mirror/rdo.obo:\n\
             \twget  --no-check-certificate $(F)/pub/ontology/disease/RDO.obo -O $@ && touch $@\n\
             \n\
             mim2gene_medgen:\n\
             \twget $(F)/gene/DATA/mim2gene_medgen && touch $@\n\
             \n\
             written.obo:\n\
             \twget -q $(F)/pub/ontology/disease/RDO.obo -O $@\n\
             \n\
             dated.obo:\n\
             \tcurl -sSR $(F)/pub/ontology/disease/RDO.obo -o $@\n\
             \n\
             login.obo:\n\
             \tcurl -sSR -u someone:s3cret $(F)/pub/ontology/disease/RDO.obo -o $@\n\
             \n\
             listing.html:\n\
             \twget -q $(F)/pub/ -O $@\n"
        ),
    );
    // The folder the first of them is written into: wget makes none.
    std::fs::create_dir(root.join("mirror")).unwrap();
    let om = |args: &[&str]| bin().arg("make").args(args).arg("-C").arg(&root).output().unwrap();
    let log = |out: &std::process::Output| {
        format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr))
    };

    let out = om(&["--plan-only", "--regenerate"]);
    assert!(out.status.success(), "the Makefile did not plan:\n{}", log(&out));
    let plan = std::fs::read_to_string(root.join("owlmake.yaml")).unwrap();
    let refused: Vec<&str> = plan.lines().filter(|l| l.contains("unsupported-options")).collect();
    assert!(
        refused.len() == 1 && refused[0].contains(&format!("ftp://127.0.0.1:{port}/pub/]")),
        "a wget or curl line that retrieves one file over FTP is refused, where only the directory listing \
         should be:\n{}",
        refused.join("\n")
    );

    // ---- move the build file OUT OF THE TREE ------------------------------
    let stash = scratch("ftp_stash");
    std::fs::create_dir_all(&stash).unwrap();
    std::fs::rename(root.join("Makefile"), stash.join("Makefile")).unwrap();

    let before = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
    let out = om(&["mirror/rdo.obo", "mim2gene_medgen", "written.obo", "dated.obo", "login.obo"]);
    assert!(out.status.success(), "a file retrieved over FTP did not build from the plan alone:\n{}", log(&out));
    for (file, served) in
        [("mirror/rdo.obo", RDO), ("mim2gene_medgen", MIM), ("written.obo", RDO), ("dated.obo", RDO), ("login.obo", RDO)]
    {
        assert!(std::fs::read(root.join(file)).unwrap() == served, "{file} is not the file the server sent, byte for byte");
    }
    let modified = |file: &str| std::fs::metadata(root.join(file)).unwrap().modified().unwrap();
    let server_date = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_420_070_400);
    assert_eq!(modified("dated.obo"), server_date, "curl -R dates the file it retrieves over FTP by the server");
    assert_eq!(modified("login.obo"), server_date, "curl -R dates the file it retrieves over FTP by the server");
    assert!(modified("written.obo") > before, "wget dates the file it retrieves over FTP when it writes it");
    let said = said.lock().unwrap().clone();
    for command in ["USER anonymous", "USER someone", "PASS s3cret", "TYPE I", "RETR mim2gene_medgen"] {
        assert!(said.iter().any(|c| c == command), "the server was never sent `{command}`: {said:?}");
    }

    // ---- a URL that names a directory -------------------------------------
    let out = om(&["listing.html"]);
    assert!(
        !out.status.success() && log(&out).contains(&format!("ftp://127.0.0.1:{port}/pub/")),
        "a URL that names a directory must be refused by name:\n{}",
        log(&out)
    );
    assert!(!root.join("listing.html").exists());

    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&stash);
}

/// An import whose mirror no rule of the build makes is cut from the mirror
/// file the repository holds, as `make` cuts it: with no module committed, the
/// release makes the module from that file, and a run that refreshes its mirrors
/// has no rule to refresh this one by and reads it as it stands. Where the mirror
/// is not there either, the release is refused with the file named. With the
/// Makefile and from the file alone.
#[test]
fn an_import_is_cut_from_a_mirror_the_repository_holds() {
    let root = scratch("held_mirror");
    let ont = root.join("src/ontology");
    write(
        &ont.join("Makefile"),
        "ONT = tiny\n\
         ROBOT = robot\n\
         IMPORTS = x\n\
         MIRRORDIR = ./upstream\n\
         \n\
         all: $(ONT).owl\n\
         \n\
         $(ONT).owl: tiny-edit.ofn imports/x_import.owl\n\
         \t$(ROBOT) merge -i $< -i imports/x_import.owl -o $@\n\
         \n\
         imports/%_import.owl: $(MIRRORDIR)/%.owl imports/%_terms.txt\n\
         \t$(ROBOT) extract -i $< -T imports/$*_terms.txt --method BOT -o $@\n\
         .PRECIOUS: imports/%_import.owl\n",
    );
    write(
        &ont.join("tiny-edit.ofn"),
        "Prefix(:=<http://example.org/tiny/>)\n\
         Ontology(<http://example.org/tiny.owl>\n\
         Declaration(Class(<http://example.org/tiny/TINY_0000001>))\n\
         )\n",
    );
    let mirror = "Prefix(:=<http://example.org/x/>)\n\
         Ontology(<http://example.org/x.owl>\n\
         Declaration(Class(<http://example.org/x/X_1>))\n\
         Declaration(Class(<http://example.org/x/X_2>))\n\
         Declaration(Class(<http://example.org/x/X_3>))\n\
         SubClassOf(<http://example.org/x/X_1> <http://example.org/x/X_2>)\n\
         )\n";
    write(&ont.join("upstream/x.owl"), mirror);
    write(&ont.join("imports/x_terms.txt"), "http://example.org/x/X_1\n");
    let om = |args: &[&str]| bin().args(["make"]).args(args).arg("-C").arg(&ont).output().unwrap();
    let err = |out: &std::process::Output| String::from_utf8_lossy(&out.stderr).to_string();

    let out = om(&["--plan-only", "--regenerate"]);
    assert!(out.status.success(), "the build did not plan:\n{}", err(&out));

    let clear = || {
        for name in ["tiny.owl", "imports/x_import.owl"] {
            let _ = std::fs::remove_file(ont.join(name));
        }
    };
    let release = |how: &str| {
        for args in [vec!["tiny.owl"], vec!["tiny.owl", "MIR=true"]] {
            clear();
            let out = om(&args);
            let log = err(&out);
            assert!(out.status.success(), "{how}, {args:?}: the release was refused:\n{log}");
            let module = std::fs::read_to_string(ont.join("imports/x_import.owl")).unwrap_or_default();
            assert!(
                module.contains("X_1") && module.contains("X_2") && !module.contains("X_3"),
                "{how}, {args:?}: the module was not cut from the mirror:\n{module}\n{log}"
            );
            assert!(std::fs::read_to_string(ont.join("tiny.owl")).unwrap().contains("X_1"), "{how}, {args:?}:\n{log}");
            assert_eq!(std::fs::read_to_string(ont.join("upstream/x.owl")).unwrap(), mirror, "{how}, {args:?}");
        }
        // The plan has no mirror to make, so there is nothing to rebuild.
        let out = om(&["tiny.owl", "--rebuild", "mirrors"]);
        assert!(out.status.success() && err(&out).contains("nothing named `mirrors`"), "{how}:\n{}", err(&out));
        clear();
        std::fs::rename(ont.join("upstream/x.owl"), root.join("x.stash")).unwrap();
        let out = om(&["tiny.owl"]);
        std::fs::rename(root.join("x.stash"), ont.join("upstream/x.owl")).unwrap();
        let log = err(&out);
        assert!(
            !out.status.success() && log.contains("made from `upstream/x.owl`, which is not there and which nothing makes"),
            "{how}: a release with no mirror was not refused by the file it lacks:\n{log}"
        );
        assert!(!ont.join("tiny.owl").exists(), "{how}: a release was made without its import:\n{log}");
    };
    release("with the Makefile");
    std::fs::rename(ont.join("Makefile"), root.join("Makefile.stash")).unwrap();
    release("from the file alone");

    let _ = std::fs::remove_dir_all(&root);
}

/// A file says a target exists under a switch (`when`) where the repository put
/// its rule under one. Where nothing reads `IMP`, a module is of the `imports` group
/// because it is an import's; that is not the repository's to say, and the file does
/// not hold it. Where the switch guards another rule, a module and a file made from a
/// mirror have rules that stand whatever it is, and neither is of its group. The plan is
/// the same from the Makefile and from the file alone, groups and all.
#[test]
fn a_file_says_when_only_where_the_repository_has_the_switch() {
    let modules = "imports/%_import.owl: mirror/%.owl imports/%_terms.txt\n\
         \t$(ROBOT) extract -i $< -T imports/$*_terms.txt --method BOT -o $@\n\n\
         mirror/x.owl:\n\
         \tcurl -L http://example.org/x.owl -o $@\n\n\
         imports/local.txt: mirror/x.owl\n\
         \tgrep -c Class $< > $@\n";
    let head = "ONT = tiny\nROBOT = robot\nSRC = tiny-edit.ofn\nIMPORTS = x\nIMP = true\n\n\
         all: $(ONT).owl imports/local.txt\n\n\
         $(ONT).owl: $(SRC) imports/x_import.owl\n\
         \t$(ROBOT) merge -i $< -i imports/x_import.owl -o $@\n\n";
    let guarded = "ifeq ($(IMP),true)\nstamp.txt: $(SRC)\n\tcp $< $@\nendif\n";
    for (name, makefile, said) in [
        ("when_unswitched", format!("{head}{modules}"), Vec::new()),
        ("when_switched", format!("{head}{modules}{guarded}"), vec!["stamp.txt"]),
    ] {
        let root = scratch(name);
        let ont = root.join("src/ontology");
        write(&ont.join("Makefile"), &makefile);
        write(&ont.join("tiny-edit.ofn"), "Ontology(<http://example.org/tiny.owl>)\n");
        write(&ont.join("imports/x_terms.txt"), "http://example.org/x/X_1\n");
        let out = bin().args(["make", "--plan-only", "--regenerate", "-C"]).arg(&ont).output().unwrap();
        assert!(out.status.success(), "{name}: {}", String::from_utf8_lossy(&out.stderr));
        let file = std::fs::read_to_string(root.join("owlmake.yaml")).unwrap();
        let stated: serde_yaml::Value = serde_yaml::from_str(&file).unwrap();
        let when: Vec<&str> = stated["targets"]
            .as_sequence()
            .unwrap()
            .iter()
            .filter(|t| t.get("when").is_some())
            .map(|t| t["target"].as_str().unwrap())
            .collect();
        assert_eq!(when, said, "{name}: the targets the file says exist under a switch\n{file}");

        let plan = || {
            let repo = owlmake::odk::OdkRepo::load(&ont).expect("loading");
            owlmake::odk::builtin::comparable(&repo.plan(&[]).expect("planning"))
        };
        let with_makefile = plan();
        std::fs::remove_file(ont.join("Makefile")).unwrap();
        let alone = plan();
        let differ: Vec<&String> =
            with_makefile.keys().chain(alone.keys()).filter(|k| with_makefile.get(*k) != alone.get(*k)).collect();
        assert!(differ.is_empty(), "{name}: the file alone gives another plan: {differ:?}\n{file}");
        let groups = with_makefile["field refresh_groups"].to_string();
        assert_eq!(groups.contains("imports/x_import.owl"), said.is_empty(), "{name}: the groups are {groups}");
        assert!(!groups.contains("imports/local.txt"), "{name}: the groups are {groups}");
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// A file at the repository root is no target of the build directory, whatever
/// its name. ZFA commits a copy of each release file at its root: with
/// `src/ontology/zfa.owl` absent, a check that reads it has it made first, and
/// the copy is left as it is. So for an import module a release published under
/// the root, and for an intermediate the build removes when it is done: a file
/// of that name at the root is not the one it made. With the Makefile and from
/// the file alone.
#[test]
fn a_file_at_the_repository_root_is_not_the_target_of_the_build_directory() {
    let root = scratch("root_copies");
    let ont = root.join("src/ontology");
    let makefile = "ONT = tiny\n\
         ROBOT = robot\n\
         IMPORTS = x\n\
         \n\
         all: $(ONT).owl\n\
         \n\
         $(ONT).owl: $(ONT)-special.owl imports/x_import.owl\n\
         \t$(ROBOT) merge -i $< -i imports/x_import.owl -o $@\n\
         \n\
         $(ONT)-special.owl: tiny-edit.ofn\n\
         \t$(ROBOT) convert -i $< -o $@\n\
         \n\
         imports/%_import.owl: mirror/%.owl imports/%_terms.txt\n\
         \t$(ROBOT) extract -i $< -T imports/$*_terms.txt --method BOT -o $@\n\
         .PRECIOUS: imports/%_import.owl\n\
         \n\
         reports/check.txt: $(ONT).owl notes.tmp\n\
         \tmkdir -p reports && cat notes.tmp > $@ && grep -c 'owl:Class rdf:about' $(ONT).owl >> $@\n\
         \n\
         notes.tmp:\n\
         \techo classes > $@\n\
         .INTERMEDIATE: notes.tmp\n";
    write(&ont.join("Makefile"), makefile);
    write(
        &ont.join("tiny-edit.ofn"),
        "Prefix(:=<http://example.org/tiny/>)\n\
         Ontology(<http://example.org/tiny.owl>\n\
         Declaration(Class(<http://example.org/tiny/TINY_0000001>))\n\
         )\n",
    );
    write(
        &ont.join("mirror/x.owl"),
        "Prefix(:=<http://example.org/x/>)\n\
         Ontology(<http://example.org/x.owl>\n\
         Declaration(Class(<http://example.org/x/X_1>))\n\
         Declaration(Class(<http://example.org/x/X_2>))\n\
         SubClassOf(<http://example.org/x/X_1> <http://example.org/x/X_2>)\n\
         )\n",
    );
    write(&ont.join("imports/x_terms.txt"), "http://example.org/x/X_1\n");
    let om = |args: &[&str]| bin().args(["make"]).args(args).arg("-C").arg(&ont).output().unwrap();
    let err = |out: &std::process::Output| String::from_utf8_lossy(&out.stderr).to_string();

    let out = om(&["--plan-only", "--regenerate"]);
    assert!(out.status.success(), "the build did not plan:\n{}", err(&out));

    let made = ["tiny.owl", "tiny-special.owl", "imports/x_import.owl"];
    let check = |what: &str| {
        for name in made.iter().chain(&["reports/check.txt"]) {
            let _ = std::fs::remove_file(ont.join(name));
        }
        // Written last, so that each is newer than everything it would be made from.
        for name in made.iter().chain(&["notes.tmp"]) {
            write(&root.join(name), "from an earlier release\n");
        }
        let out = om(&["reports/check.txt"]);
        let log = err(&out);
        assert!(out.status.success(), "{what}: the check failed:\n{log}");
        assert_eq!(
            std::fs::read_to_string(ont.join("reports/check.txt")).unwrap(),
            "classes\n3\n",
            "{what}: the check did not read the target this build makes:\n{log}"
        );
        for name in made {
            assert!(ont.join(name).is_file(), "{what}: `{name}` was not made in the build directory:\n{log}");
        }
        assert!(!ont.join("notes.tmp").exists(), "{what}: the intermediate was kept:\n{log}");
        for name in made.iter().chain(&["notes.tmp"]) {
            assert_eq!(
                std::fs::read_to_string(root.join(name)).unwrap_or_default(),
                "from an earlier release\n",
                "{what}: the build touched `{name}` at the repository root:\n{log}"
            );
        }
    };
    check("with the Makefile");
    std::fs::rename(ont.join("Makefile"), root.join("Makefile.stash")).unwrap();
    check("from the file alone");

    let _ = std::fs::remove_dir_all(&root);
}

/// What a release artefact is made from is no release artefact, wherever it is:
/// `prep.owl`, beside the two products made from it, is built and not published,
/// and the plan marks the products alone. It is built as any target is — once in
/// a run, for both products and on several threads; again under `-B`; not again
/// because the folder it waits for (`| tmp`) is newer — and where it fails, no
/// product is made from the file an earlier run left. With the Makefile and from
/// the file alone.
#[test]
fn what_a_release_artefact_is_made_from_is_built_and_not_released() {
    let root = scratch("unreleased_intermediate");
    let ont = root.join("src/ontology");
    let source = "Prefix(:=<http://example.org/slim/>)\n\
         Ontology(<http://example.org/source.owl>\n\
         Declaration(Class(<http://example.org/slim/SLIM_0000001>))\n\
         )\n";
    write(&ont.join("source.ofn"), source);
    write(
        &ont.join("Makefile"),
        "ONT = slim\n\
         ROBOT = robot\n\
         MAIN_PRODUCTS = $(ONT) $(ONT)-base\n\
         \n\
         all: $(ONT).owl $(ONT)-base.owl\n\
         \n\
         prep.owl: source.ofn | tmp\n\
         \techo prep >> runs.log\n\
         \t$(ROBOT) convert -i $< -o $@\n\
         \n\
         tmp:\n\
         \tmkdir -p $@\n\
         \n\
         $(ONT).owl $(ONT)-base.owl: prep.owl\n\
         \t$(ROBOT) convert -i $< -o $@\n\
         \n\
         prepare_release: $(ONT).owl $(ONT)-base.owl\n\
         \tcp $^ ../..\n",
    );
    let om = |args: &[&str]| bin().args(["make"]).args(args).arg("-C").arg(&ont).output().unwrap();
    let err = |out: &std::process::Output| String::from_utf8_lossy(&out.stderr).to_string();
    let runs = || std::fs::read_to_string(ont.join("runs.log")).unwrap_or_default().lines().count();
    let products = ["slim.owl", "slim-base.owl"];

    let out = om(&["--plan-only", "--regenerate"]);
    assert!(out.status.success(), "the build did not plan:\n{}", err(&out));
    let plan = std::fs::read_to_string(root.join("owlmake.yaml")).unwrap();
    // The entry a target is stated in: its own, or the products' one.
    let entry = |name: &str| {
        plan.split("\n- ").find(|t| t.contains(&format!("target: {name}"))).unwrap_or_else(|| panic!("no {name}:\n{plan}"))
    };
    assert!(entry("\"{each:name}.owl\"").contains("artefact: true"), "the products are not marked:\n{plan}");
    assert!(!entry("prep.owl").contains("artefact: true"), "`prep.owl` is marked as released:\n{plan}");

    let release = |how: &str| {
        for dir in [&ont, &root] {
            for name in products.iter().chain(&["prep.owl", "runs.log"]) {
                let _ = std::fs::remove_file(dir.join(name));
            }
        }
        write(&ont.join("source.ofn"), source);
        let make = |what: &str, args: &[&str], made: usize| {
            let out = om(args);
            let log = err(&out);
            assert!(out.status.success(), "{how}, {what}: the release failed:\n{log}");
            assert_eq!(runs(), made, "{how}, {what}: `prep.owl` was not made as often as it should be:\n{log}");
            for name in products {
                let text = std::fs::read_to_string(root.join(name)).unwrap_or_default();
                assert!(text.contains("SLIM_0000001"), "{how}, {what}: `{name}` was not published:\n{log}");
            }
            assert!(ont.join("prep.owl").is_file(), "{how}, {what}: `prep.owl` was not built:\n{log}");
            assert!(!root.join("prep.owl").exists(), "{how}, {what}: `prep.owl` was published:\n{log}");
        };
        make("the first time", &["prepare_release"], 1);
        // A file written into the folder makes the folder newer than `prep.owl`.
        std::thread::sleep(std::time::Duration::from_millis(1100));
        write(&ont.join("tmp/newer.txt"), "");
        make("up to date", &["prepare_release"], 1);
        make("by its name, up to date", &["prep.owl"], 1);
        make("under `-B`", &["-B", "prepare_release"], 2);
        make("under `-B` on four threads", &["-B", "-j4", "prepare_release"], 3);

        // The next build of `prep.owl` fails, and the one before it is still there.
        std::thread::sleep(std::time::Duration::from_millis(1100));
        write(&ont.join("source.ofn"), "Ontology(<http://example.org/source.owl>\nnot an axiom\n");
        for name in products {
            std::fs::remove_file(ont.join(name)).unwrap();
        }
        let out = om(&["-k", "prepare_release"]);
        let log = err(&out);
        assert!(!out.status.success(), "{how}: a release whose input failed succeeded:\n{log}");
        for name in products {
            assert!(
                !ont.join(name).exists(),
                "{how}: `{name}` was made from the `prep.owl` of an earlier run:\n{log}"
            );
        }

        // With nothing to make `prep.owl` from, the release fails at it, by the name of
        // the file it needs.
        std::fs::remove_file(ont.join("source.ofn")).unwrap();
        let out = om(&["prepare_release"]);
        let log = err(&out);
        assert!(
            !out.status.success() && log.contains("no rule to make target `source.ofn`, needed by `prep.owl`"),
            "{how}: a release that cannot make its input was not refused:\n{log}"
        );
    };
    release("with the Makefile");
    std::fs::rename(ont.join("Makefile"), root.join("Makefile.stash")).unwrap();
    release("from the file alone");

    let _ = std::fs::remove_dir_all(&root);
}

/// A release directory is a target like any other, made by an
/// `ontology-release-runner`, and a product is a copy of a file in it. The
/// runner runs where the directory is missing or older than its input; a product
/// is copied again where the directory is newer; a file of the directory changed
/// in place is what is copied, and one that is not there fails the copy. Each
/// step's outcome is the one GNU Make has with the real runner, that of ODK 1.7,
/// and the file alone builds as the Makefile does.
#[test]
fn a_product_is_copied_out_of_a_release_directory_as_make_copies_it() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/release-runner/variants-from-obo");
    let real = |file: &str| std::fs::read(fixture.join("expect").join(file)).unwrap();
    for from_the_file_alone in [false, true] {
        let root = scratch(&format!("release_directory_{from_the_file_alone}"));
        let ont = root.join("src/ontology");
        write(
            &ont.join("Makefile"),
            "ODK_VERSION_MAKEFILE = v1.7\n\
             ONT = tiny\n\
             \n\
             all: $(ONT)-simple.owl\n\
             \n\
             oort: tiny-edit.obo\n\
             \tontology-release-runner --reasoner elk $< --no-subsets --asserted --relaxed --simple --allow-overwrite --outdir oort\n\
             \n\
             $(ONT)-simple.owl: oort\n\
             \tcp oort/$@ $@\n\
             \n\
             $(ONT)-simple.obo: oort\n\
             \tcp oort/$@ $@\n\
             \n\
             build-using-oort: tiny-edit.obo\n\
             \tontology-release-runner --outdir build --simple --allow-overwrite --reasoner elk tiny-edit.obo\n\
             \ttouch $@\n",
        );
        std::fs::copy(fixture.join("tree/tiny-edit.obo"), ont.join("tiny-edit.obo")).unwrap();
        let om = |args: &[&str]| {
            let out = bin().args(["make"]).args(args).arg("-C").arg(&ont).output().unwrap();
            (out.status.success(), String::from_utf8_lossy(&out.stderr).into_owned())
        };
        let (ok, said) = om(&["--plan-only", "--regenerate"]);
        assert!(ok, "the build did not plan:\n{said}");
        if from_the_file_alone {
            std::fs::rename(ont.join("Makefile"), root.join("Makefile.stash")).unwrap();
        }
        let modified = |file: &str| std::fs::metadata(ont.join(file)).and_then(|m| m.modified()).ok();
        let watched = ["oort/tiny.owl", "tiny-simple.owl", "tiny-simple.obo", "build/tiny.owl", "build-using-oort"];
        // Which of the watched files a build makes, and whether it succeeds.
        let step = |what: &str, goals: &[&str], made: &[&str], succeeds: bool| {
            let before = watched.map(modified);
            std::thread::sleep(std::time::Duration::from_millis(20));
            let (ok, said) = om(goals);
            assert_eq!(ok, succeeds, "{what}:\n{said}");
            let after = watched.map(modified);
            let remade: Vec<&str> = (0..watched.len()).filter(|&i| before[i] != after[i]).map(|i| watched[i]).collect();
            assert_eq!(remade, made, "{what}:\n{said}");
        };
        let at = |file: &str, seconds: i64| {
            let time = std::time::SystemTime::now() - std::time::Duration::from_secs(1000) + std::time::Duration::from_secs(seconds as u64);
            std::fs::File::open(ont.join(file)).unwrap().set_modified(time).unwrap();
        };
        at("tiny-edit.obo", 0);
        step("nothing there", &["tiny-simple.owl"], &["oort/tiny.owl", "tiny-simple.owl"], true);
        assert!(std::fs::read(ont.join("tiny-simple.owl")).unwrap() == real("tiny-simple.owl"), "not the real runner's file");
        step("all of it there", &["tiny-simple.owl"], &[], true);
        step("another product", &["tiny-simple.obo"], &["tiny-simple.obo"], true);
        assert!(std::fs::read(ont.join("tiny-simple.obo")).unwrap() == real("tiny-simple.obo"), "not the real runner's file");

        std::fs::remove_file(ont.join("tiny-simple.owl")).unwrap();
        std::fs::write(ont.join("oort/tiny-simple.owl"), "by hand\n").unwrap();
        step("a file of the directory changed in place", &["tiny-simple.owl"], &["tiny-simple.owl"], true);
        assert_eq!(std::fs::read_to_string(ont.join("tiny-simple.owl")).unwrap(), "by hand\n");

        std::fs::File::open(ont.join("tiny-edit.obo")).unwrap().set_modified(std::time::SystemTime::now()).unwrap();
        step(
            "an input newer than the directory",
            &["tiny-simple.owl", "tiny-simple.obo"],
            &["oort/tiny.owl", "tiny-simple.owl", "tiny-simple.obo"],
            true,
        );
        assert!(std::fs::read(ont.join("tiny-simple.owl")).unwrap() == real("tiny-simple.owl"), "not the real runner's file");

        std::fs::remove_file(ont.join("oort/tiny-simple.owl")).unwrap();
        std::fs::remove_file(ont.join("tiny-simple.owl")).unwrap();
        step("a directory without the file", &["tiny-simple.owl"], &[], false);

        std::fs::remove_dir_all(ont.join("oort")).unwrap();
        std::fs::create_dir(ont.join("oort")).unwrap();
        at("oort", 0);
        step("an old empty directory", &["tiny-simple.owl"], &["oort/tiny.owl", "tiny-simple.owl"], true);
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(ont.join("oort/another.txt"), "").unwrap();
        step("a file put in the directory", &["tiny-simple.owl"], &["tiny-simple.owl"], true);

        step("a release recorded by a stamp", &["build-using-oort"], &["build/tiny.owl", "build-using-oort"], true);
        step("the stamp there", &["build-using-oort"], &[], true);
        step("the default goal", &[], &[], true);
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// An `ontology-release-runner` with an option owlmake does not implement writes
/// nothing. A build that reaches one is refused by the option's name: a release with a product copied out of that directory before anything of
/// it is built, and any other target when the run comes to the directory. Each
/// product is planned as its recipe says, the copy of a file of the directory, and
/// a target that needs none of it is built. The same from the file alone.
#[test]
fn a_release_directory_owlmake_cannot_write_is_refused_by_name() {
    let root = scratch("release_directory");
    let ont = root.join("src/ontology");
    write(
        &ont.join("Makefile"),
        "ONT = tiny\n\
         MAIN_PRODUCTS = $(ONT)-base $(ONT)-simple\n\
         \n\
         all: $(ONT)-base.owl $(ONT)-simple.owl\n\
         \n\
         oort: tiny-edit.obo\n\
         \tontology-release-runner --reasoner elk $< --simple --makeEL --allow-overwrite --outdir oort\n\
         \n\
         $(ONT)-simple.owl: oort\n\
         \tcp oort/$(ONT)-simple.owl $@\n\
         \n\
         $(ONT)-base.owl: tiny-edit.obo\n\
         \trobot convert -i $< -o $@\n\
         \n\
         copied.txt: oort\n\
         \tcp oort/$(ONT)-metadata.txt $@\n\
         \n\
         other.txt:\n\
         \techo other > $@\n",
    );
    write(&ont.join("tiny-edit.obo"), "format-version: 1.2\nontology: tiny\n\n[Term]\nid: TINY:0000001\nname: a\n");
    let om = |args: &[&str]| {
        let out = bin().args(["make"]).args(args).arg("-C").arg(&ont).output().unwrap();
        let said = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
        (out.status.success(), said)
    };
    let (ok, said) = om(&["--plan-only", "--regenerate"]);
    assert!(ok, "the build did not plan:\n{said}");
    let plan = std::fs::read_to_string(root.join("owlmake.yaml")).unwrap();
    let simple = plan.split("- target: ").find(|t| t.starts_with("tiny-simple.owl\n")).unwrap();
    assert!(
        simple.contains("op: copy-file") && !simple.contains("op: reason"),
        "the product is not planned as its recipe says:\n{plan}"
    );

    let refusal = "unsupported option `ontology-release-runner --makeEL`";
    let refused = |how: &str| {
        let (_, said) = om(&["--plan-only"]);
        assert!(said.contains(refusal), "{how}: the plan does not say what it cannot build:\n{said}");
        for (args, reason) in [
            (&[][..], "a release"),
            (&["tiny-simple.owl"], "a product"),
            (&["copied.txt"], "a target that needs the directory"),
            (&["oort"], "the directory"),
        ] {
            let (ok, said) = om(args);
            assert!(!ok && said.contains(refusal), "{how}: {reason} was not refused by name:\n{said}");
            assert!(!ont.join("tiny-base.owl").exists(), "{how}: {reason} was refused after it was begun:\n{said}");
        }
        let _ = std::fs::remove_file(ont.join("other.txt"));
        let (ok, said) = om(&["other.txt"]);
        assert!(ok && ont.join("other.txt").is_file(), "{how}: a target that needs none of it was not built:\n{said}");
    };
    refused("with the Makefile");
    std::fs::rename(ont.join("Makefile"), root.join("Makefile.stash")).unwrap();
    refused("from the file alone");

    let _ = std::fs::remove_dir_all(&root);
}

/// `prepare_release` makes the release files in the order its prerequisites reach
/// them, as `make` does: `slim.owl` and what is made from it as the list of
/// release files has them, before `slim-base.owl`, and a report a check asks for
/// where the check stands. With the Makefile and from the file alone.
#[test]
fn a_release_is_made_in_the_order_its_prerequisites_reach_it() {
    let root = scratch("release_order");
    let ont = root.join("src/ontology");
    write(
        &ont.join("source.ofn"),
        "Prefix(:=<http://example.org/slim/>)\n\
         Ontology(<http://example.org/source.owl>\n\
         Declaration(Class(<http://example.org/slim/SLIM_0000001>))\n\
         )\n",
    );
    write(
        &ont.join("Makefile"),
        "ONT = slim\n\
         ROBOT = robot\n\
         ASSETS = slim.obo slim.json slim.owl slim-base.owl reports/slim-base.txt\n\
         \n\
         prepare_release: checks $(ASSETS)\n\
         \techo released > released.txt\n\
         .PHONY: prepare_release checks\n\
         \n\
         checks: reports/slim-base.txt\n\
         \techo checked\n\
         \n\
         slim.owl slim-base.owl: source.ofn\n\
         \t$(ROBOT) convert -i $< -o $@\n\
         \n\
         slim.obo slim.json: slim.owl\n\
         \t$(ROBOT) convert --check false -i $< -o $@\n\
         \n\
         reports/slim-base.txt: slim-base.owl\n\
         \tmkdir -p reports && grep -c SLIM_0000001 $< > $@\n",
    );
    let om = |args: &[&str]| bin().args(["make"]).args(args).arg("-C").arg(&ont).output().unwrap();
    let err = |out: &std::process::Output| String::from_utf8_lossy(&out.stderr).to_string();
    let out = om(&["--plan-only", "--regenerate"]);
    assert!(out.status.success(), "the build did not plan:\n{}", err(&out));

    // The order GNU Make 4.3 makes them in.
    let made = ["slim-base.owl", "reports/slim-base.txt", "slim.owl", "slim.obo", "slim.json"];
    let release = |how: &str| {
        for name in made.iter().chain(&["released.txt"]) {
            let _ = std::fs::remove_file(ont.join(name));
        }
        let out = om(&["prepare_release"]);
        let log = err(&out);
        assert!(out.status.success() && ont.join("released.txt").is_file(), "{how}: the release failed:\n{log}");
        // A target the check has made is said again where the release comes to it.
        let mut order: Vec<&str> = Vec::new();
        for line in log.lines() {
            let named = line.split_once("] Building ").or_else(|| line.split_once("make: running target `"));
            let name = named.and_then(|(_, rest)| rest.split([' ', '`']).next()).unwrap_or_default();
            if made.contains(&name) && !order.contains(&name) {
                order.push(name);
            }
        }
        assert_eq!(order, made, "{how}:\n{log}");
    };
    release("with the Makefile");
    std::fs::rename(ont.join("Makefile"), root.join("Makefile.stash")).unwrap();
    release("from the file alone");

    let _ = std::fs::remove_dir_all(&root);
}

/// **The acceptance test applied to an FTP server behind a proxy.**
///
/// Built from the plan alone, a file on an FTP server is retrieved through the
/// proxy the run names for one: `ftp_proxy`, or the proxy of every scheme, and
/// not `http_proxy`. The proxy is asked for the FTP URL, with the line's login
/// where it has one, as curl 8.5.0 and wget 1.21.4 ask it. The bytes are the
/// file's, and curl with `-R` dates them by the proxy's answer. A file the proxy
/// does not have is an error that names it.
#[test]
fn a_plan_only_repo_retrieves_files_over_ftp_through_the_runs_proxy() {
    const RDO: &[u8] = b"ontology: doid/rdo\n\0\xff\n";
    let (port, asked) = serve_proxy(vec![
        ("ftp://files.invalid/pub/RDO.obo".into(), RDO),
        ("ftp://someone:p%40ss@files.invalid:2121//pub/a%20b.obo".into(), RDO),
    ]);
    let (ftp_port, _) = serve_ftp(&[("/pub/RDO.obo", b"directly\n")]);
    let root = scratch("ftp_proxy");
    write(
        &root.join("Makefile"),
        &format!(
            "all: wget.obo curl.obo login.obo piped.obo\n\
             \n\
             wget.obo:\n\
             \twget -q ftp://files.invalid/pub/RDO.obo -O $@\n\
             \n\
             curl.obo:\n\
             \tcurl -sSR ftp://files.invalid/pub/RDO.obo -o $@\n\
             \n\
             login.obo:\n\
             \tcurl -sS -u someone:p@ss 'ftp://files.invalid:2121//pub/a%20b.obo' -o $@\n\
             \n\
             piped.obo:\n\
             \twget -q -O - ftp://files.invalid/pub/RDO.obo | cat > $@\n\
             \n\
             gone.obo:\n\
             \twget -q ftp://files.invalid/pub/gone.obo -O $@\n\
             \n\
             direct.obo:\n\
             \twget -q ftp://127.0.0.1:{ftp_port}/pub/RDO.obo -O $@\n"
        ),
    );
    let log = |out: &std::process::Output| {
        format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr))
    };
    let proxy = format!("http://127.0.0.1:{port}");
    let nowhere = "http://127.0.0.1:1";
    let out = make_with_proxies(&root, &["--plan-only", "--regenerate"], &[("ftp_proxy", nowhere)]);
    assert!(out.status.success(), "the Makefile did not plan:\n{}", log(&out));
    let plan = std::fs::read_to_string(root.join("owlmake.yaml")).unwrap();
    assert!(!plan.contains("proxy") && !plan.contains(nowhere), "the plan names a proxy:\n{plan}");

    // ---- move the build file OUT OF THE TREE ------------------------------
    let stash = scratch("ftp_proxy_stash");
    std::fs::create_dir_all(&stash).unwrap();
    std::fs::rename(root.join("Makefile"), stash.join("Makefile")).unwrap();

    let assigned = format!("ftp_proxy={proxy}");
    for (args, given) in [
        (&["all"][..], &[("ftp_proxy", proxy.as_str()), ("http_proxy", nowhere)][..]),
        (&["-B", "all"][..], &[("FTP_PROXY", proxy.as_str()), ("all_proxy", nowhere)][..]),
        (&["-B", "all"][..], &[("all_proxy", proxy.as_str())][..]),
        (&["-B", "all", assigned.as_str()][..], &[("ftp_proxy", nowhere)][..]),
    ] {
        let out = make_with_proxies(&root, args, given);
        assert!(out.status.success(), "{args:?} with {given:?} did not build through the proxy:\n{}", log(&out));
        for file in ["wget.obo", "curl.obo", "login.obo", "piped.obo"] {
            assert!(std::fs::read(root.join(file)).unwrap() == RDO, "{file} is not the file the proxy sent, byte for byte");
        }
        assert_eq!(
            std::mem::take(&mut *asked.lock().unwrap()),
            [
                "GET ftp://files.invalid/pub/RDO.obo",
                "GET ftp://files.invalid/pub/RDO.obo",
                "GET ftp://someone:p%40ss@files.invalid:2121//pub/a%20b.obo Authorization=Basic c29tZW9uZTpwQHNz",
                "GET ftp://files.invalid/pub/RDO.obo",
            ],
            "{args:?} with {given:?}"
        );
    }
    let server_date = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_420_070_400);
    assert_eq!(std::fs::metadata(root.join("curl.obo")).unwrap().modified().unwrap(), server_date);

    let out = make_with_proxies(&root, &["gone.obo"], &[("ftp_proxy", &proxy)]);
    let said = log(&out);
    assert!(
        !out.status.success() && said.contains("ftp://files.invalid/pub/gone.obo") && said.contains("404 Not Found"),
        "a file the proxy does not have must be refused by name:\n{said}"
    );
    assert!(!root.join("gone.obo").exists());

    let out = make_with_proxies(&root, &["direct.obo"], &[("ftp_proxy", nowhere), ("no_proxy", "127.0.0.1")]);
    assert!(out.status.success(), "an address `no_proxy` lists was not reached directly:\n{}", log(&out));
    assert_eq!(std::fs::read(root.join("direct.obo")).unwrap(), b"directly\n");

    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&stash);
}

/// **The acceptance test applied to a login kept in `~/.netrc`.**
///
/// A wget line logs in to an FTP server with what `~/.netrc` gives it, and to an HTTP
/// server that answers 401; a curl line does where it says `--netrc`, over FTP and
/// over HTTP, with its request. The plan says when a step does and not with what: the
/// file is read when the step runs, so the login is the one it holds then. Any other
/// line logs in as `anonymous`, and so does each where the file has no login for the
/// server, or is not there. A wget line that an HTTP server refuses fails then.
#[test]
fn a_plan_only_repo_logs_in_with_the_netrc_of_whoever_runs_it() {
    const RDO: &[u8] = b"ontology: doid/rdo\n";
    let (port, said) = serve_ftp(&[("/pub/RDO.obo", RDO)]);
    let (http_port, asked) =
        serve_proxy(vec![("/a.txt".into(), b"over http\n"), ("/locked.txt".into(), b"locked\n"), ("/moved.txt".into(), b"Location: /locked.txt")]);
    let root = scratch("netrc");
    let home = scratch("netrc_home");
    write(
        &root.join("Makefile"),
        &format!(
            "F = ftp://127.0.0.1:{port}/pub/RDO.obo\n\
             H = http://127.0.0.1:{http_port}/a.txt\n\
             all: wget.obo wget-piped.obo curl-netrc.obo curl-n.obo curl.obo given.obo http.txt http-netrc.txt\n\
             \n\
             wget.obo:\n\
             \twget -q $(F) -O $@\n\
             \n\
             wget-piped.obo:\n\
             \twget -q -O - $(F) | cat > $@\n\
             \n\
             curl-netrc.obo:\n\
             \tcurl -sS --netrc $(F) -o $@\n\
             \n\
             curl-n.obo:\n\
             \tcurl -sSn $(F) | cat > $@\n\
             \n\
             curl.obo:\n\
             \tcurl -sS $(F) -o $@\n\
             \n\
             given.obo:\n\
             \tcurl -sS --netrc -u given:pw $(F) -o $@\n\
             \n\
             http.txt:\n\
             \tcurl -sS $(H) -o $@\n\
             \n\
             http-netrc.txt:\n\
             \tcurl -sS --netrc-optional $(H) -o $@\n\
             \n\
             L = http://127.0.0.1:{http_port}/locked.txt\n\
             locked: wget-locked.txt wget-moved.txt wget-locked-piped.txt wget-user.txt\n\
             \n\
             wget-locked.txt:\n\
             \twget -q $(L) -O $@\n\
             \n\
             wget-moved.txt:\n\
             \twget -q http://127.0.0.1:{http_port}/moved.txt -O $@\n\
             \n\
             wget-locked-piped.txt:\n\
             \twget -q -O - $(L) | cat > $@\n\
             \n\
             wget-user.txt:\n\
             \twget -q http://someone@127.0.0.1:{http_port}/locked.txt -O $@\n\
             \n\
             curl-locked.txt:\n\
             \tcurl -sSf $(L) -o $@\n"
        ),
    );
    let om = |args: &[&str]| {
        let mut cmd = bin();
        for name in PROXY_VARIABLES {
            cmd.env_remove(name);
        }
        let out = cmd.arg("make").args(args).arg("-C").arg(&root).env("HOME", &home).output().unwrap();
        assert!(out.status.success(), "{args:?}:\n{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    };
    write(&home.join(".netrc"), "machine 127.0.0.1 login planner password frozen\n");
    om(&["--plan-only", "--regenerate"]);
    let plan = std::fs::read_to_string(root.join("owlmake.yaml")).unwrap();
    assert!(!plan.contains("planner") && !plan.contains("frozen"), "the plan holds a login:\n{plan}");
    // A step that reads the file says when, and a shell line says it itself. Where a run
    // may give the address, wget's step says what it does over HTTP.
    for step in [
        "dst: wget.obo, coding: identity, server_time: true, netrc: when_asked}",
        "dst: curl-netrc.obo, netrc: sent}",
        "dst: http-netrc.txt, netrc: sent}",
        "dst: curl.obo}",
        "dst: http.txt}",
    ] {
        assert!(plan.contains(step), "{step}:\n{plan}");
    }

    // ---- move the build file OUT OF THE TREE ------------------------------
    let stash = scratch("netrc_stash");
    std::fs::create_dir_all(&stash).unwrap();
    std::fs::rename(root.join("Makefile"), stash.join("Makefile")).unwrap();

    // The logins one build gave the FTP server, in the order of its targets,
    // and the ones it gave the HTTP server.
    let logins = || {
        let ftp: Vec<String> = std::mem::take(&mut *said.lock().unwrap())
            .into_iter()
            .filter_map(|command| {
                let (verb, given) = command.split_once(' ')?;
                ["USER", "PASS"].contains(&verb).then(|| given.to_string())
            })
            .collect();
        let ftp: Vec<String> = ftp.chunks(2).map(|login| login.join(":")).collect();
        (ftp, std::mem::take(&mut *asked.lock().unwrap()))
    };
    let anonymous = "anonymous:ftp@example.com";
    write(&home.join(".netrc"), "machine other login no password no\nmachine 127.0.0.1\n  login someone\n  password s3cret\n");
    om(&["all"]);
    for file in ["wget.obo", "wget-piped.obo", "curl-netrc.obo", "curl-n.obo", "curl.obo", "given.obo"] {
        assert_eq!(std::fs::read(root.join(file)).unwrap(), RDO, "{file}");
    }
    let someone = "someone:s3cret";
    let (ftp, http) = logins();
    assert_eq!(ftp, [someone, someone, someone, someone, anonymous, "given:pw"]);
    let login = " Authorization=Basic c29tZW9uZTpzM2NyZXQ=";
    assert_eq!(http, ["GET /a.txt".to_string(), format!("GET /a.txt{login}")]);

    // An HTTP server is given the login once it asks, as wget 1.21.4 gives it: by an
    // address that redirects there, too, and for the user a URL names.
    om(&["locked"]);
    for file in ["wget-locked.txt", "wget-moved.txt", "wget-locked-piped.txt", "wget-user.txt"] {
        assert_eq!(std::fs::read(root.join(file)).unwrap(), b"locked\n", "{file}");
    }
    let (_, http) = logins();
    let (asks, given) = ("GET /locked.txt".to_string(), format!("GET /locked.txt{login}"));
    assert_eq!(
        http,
        [&asks, &given, &"GET /moved.txt".to_string(), &asks, &given, &asks, &given, &asks, &given].map(String::clone)
    );
    let refused = |target: &str, netrc: &str| {
        write(&home.join(".netrc"), netrc);
        let _ = std::fs::remove_file(root.join(target));
        let mut cmd = bin();
        for name in PROXY_VARIABLES {
            cmd.env_remove(name);
        }
        let out = cmd.args(["make", target, "-C"]).arg(&root).env("HOME", &home).output().unwrap();
        let said = String::from_utf8_lossy(&out.stderr).into_owned();
        assert!(!out.status.success() && !root.join(target).exists() && said.contains("401"), "{target}: {netrc}\n{said}");
        logins().1.len()
    };
    let own = "machine 127.0.0.1 login someone password s3cret\n";
    assert_eq!(refused("curl-locked.txt", own), 1);
    for (target, netrc) in [
        ("wget-locked.txt", "machine other login someone password s3cret\n"),
        ("wget-locked.txt", "default login someone password s3cret\n"),
        ("wget-locked.txt", "machine 127.0.0.1 login someone\n"),
        ("wget-user.txt", "machine 127.0.0.1 login another password s3cret\n"),
    ] {
        assert_eq!(refused(target, netrc), 1, "{target}: {netrc}");
    }

    let none = ([anonymous, anonymous, anonymous, anonymous, anonymous, "given:pw"], ["GET /a.txt", "GET /a.txt"]);
    write(&home.join(".netrc"), "machine other login no password no\n");
    om(&["-B", "all"]);
    let (ftp, http) = logins();
    assert_eq!((ftp.as_slice(), http.as_slice()), (&none.0.map(String::from)[..], &none.1.map(String::from)[..]));
    std::fs::remove_file(home.join(".netrc")).unwrap();
    om(&["-B", "all"]);
    let (ftp, http) = logins();
    assert_eq!((ftp.as_slice(), http.as_slice()), (&none.0.map(String::from)[..], &none.1.map(String::from)[..]));

    for dir in [&root, &home, &stash] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// The two files of the import seed's pattern half, and the term file beside a
/// table, are targets a run may ask for by name (#475): each is made with what it
/// is made from and nothing else, is left alone where it is up to date, and holds
/// what GNU Make 4.3 with ROBOT 1.9.10 and dosdp-tools 0.19.3 writes
/// (`tests/fixtures/pattern-seed/make`). With patterns kept, the terms are those of
/// the definitions as they stand, and `pattern_owl_seed.txt` has no rule. The first
/// is asked for with the Makefile too, and the rest from the plan alone.
#[test]
fn the_pattern_half_of_the_import_seed_is_made_by_name() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let fixture = fixtures.join("pattern-seed");
    let recorded = |name: &str| std::fs::read_to_string(fixture.join("make").join(name)).unwrap();
    const ALL: &str = "tmp/all_pattern_terms.txt";
    const OWL_SEED: &str = "tmp/pattern_owl_seed.txt";
    const TERMS: &str = "../patterns/data/default/part.txt";
    const MADE: [&str; 5] =
        [ALL, OWL_SEED, TERMS, "../patterns/pattern.owl", "../patterns/data/default/part.ofn"];
    // A query's rows have no order of their own.
    let sorted = |text: &str| {
        let mut lines: Vec<String> = text.split_inclusive('\n').map(str::to_string).collect();
        lines.sort();
        lines
    };
    let om = |ont: &Path, args: &[&str]| {
        let out = bin().arg("make").args(args).arg("-C").arg(ont).output().unwrap();
        (out.status.success(), String::from_utf8_lossy(&out.stderr).into_owned())
    };
    let made = |ont: &Path| -> Vec<&str> { MADE.into_iter().filter(|f| ont.join(f).exists()).collect() };
    let read = |ont: &Path, name: &str| std::fs::read_to_string(ont.join(name)).unwrap();
    let old = |seconds: u64| std::time::SystemTime::now() - std::time::Duration::from_secs(seconds);
    let laid_out = |name: &str| -> PathBuf {
        let root = scratch(&format!("pattern_seed_{name}"));
        copy_tree(&fixture.join("src"), &root.join("src"));
        dated(&root, old(3600));
        root.join("src/ontology")
    };
    let all_are_made = |ont: &Path, how: &str| {
        let (ok, said) = om(ont, &[ALL]);
        assert!(ok, "{how}:\n{said}");
        assert_eq!(made(ont), [ALL, OWL_SEED, TERMS, "../patterns/pattern.owl"], "{how}");
        assert_eq!(read(ont, ALL), recorded("all_pattern_terms.txt"), "{how}");
        assert_eq!(read(ont, TERMS), recorded("part.txt"), "{how}");
        assert_eq!(sorted(&read(ont, OWL_SEED)), sorted(&recorded("pattern_owl_seed.txt")), "{how}");
    };

    // With the Makefile, which the plan is then written from.
    let ont = laid_out("makefile");
    let standard = fixtures.join("odk-1.6.1/dosdp-default");
    std::fs::copy(standard.join("Makefile"), ont.join("Makefile")).unwrap();
    std::fs::copy(standard.join("config.yaml"), ont.join("pats-odk.yaml")).unwrap();
    write(&ont.join("pats.Makefile"), "");
    all_are_made(&ont, "with the Makefile");
    let (ok, said) = om(&ont, &["--plan-only", "--regenerate"]);
    assert!(ok, "the build did not plan:\n{said}");
    let plan = std::fs::read_to_string(ont.join("../../owlmake.yaml")).unwrap();
    let _ = std::fs::remove_dir_all(ont.join("../.."));
    let laid_out = |name: &str| -> PathBuf {
        let ont = laid_out(name);
        write(&ont.join("../../owlmake.yaml"), &plan);
        ont
    };

    let ont = laid_out("all");
    let targets = list_targets(&ont);
    for name in [ALL, OWL_SEED] {
        assert!(targets.lines().any(|t| t == name), "`{name}` is not listed:\n{targets}");
    }
    all_are_made(&ont, "from the plan alone");
    // Up to date, and then with a row more in the table.
    dated(&ont.join("../.."), old(1800));
    let when = |name: &str| std::fs::metadata(ont.join(name)).unwrap().modified().unwrap();
    let before = [ALL, OWL_SEED, TERMS].map(when);
    let (ok, said) = om(&ont, &[ALL]);
    assert!(ok && said.contains("is up to date"), "{said}");
    assert_eq!([ALL, OWL_SEED, TERMS].map(when), before, "a file that is up to date was made again");
    let table = ont.join("../patterns/data/default/part.tsv");
    write(&table, &(std::fs::read_to_string(&table).unwrap() + "http://example.org/T_3\tUBERON:0000955\n"));
    let (ok, said) = om(&ont, &[ALL]);
    assert!(ok, "{said}");
    assert_eq!(when(OWL_SEED), before[1], "`{OWL_SEED}` is not made from a table");
    for name in [ALL, TERMS] {
        assert!(read(&ont, name).contains("http://example.org/T_3\n"), "`{name}` lacks the new row");
    }
    let _ = std::fs::remove_dir_all(ont.join("../.."));

    for (goal, files) in [(OWL_SEED, &[OWL_SEED, "../patterns/pattern.owl"][..]), (TERMS, &[TERMS])] {
        let ont = laid_out("one");
        let (ok, said) = om(&ont, &[goal]);
        assert!(ok, "{said}");
        assert_eq!(made(&ont), files, "`{goal}`");
        let _ = std::fs::remove_dir_all(ont.join("../.."));
    }

    // With patterns kept.
    let ont = laid_out("kept");
    let (ok, said) = om(&ont, &[ALL, "PAT=false"]);
    assert!(!ok && said.contains("definitions.owl"), "made from no definitions:\n{said}");
    std::fs::copy(fixture.join("definitions.owl"), ont.join("../patterns/definitions.owl")).unwrap();
    let (ok, said) = om(&ont, &[ALL, "PAT=false"]);
    assert!(ok, "{said}");
    assert_eq!(made(&ont), [ALL], "under `PAT=false`");
    assert_eq!(sorted(&read(&ont, ALL)), sorted(&recorded("all_pattern_terms.kept.txt")));
    let (ok, said) = om(&ont, &[OWL_SEED, "PAT=false"]);
    assert!(!ok && said.contains(OWL_SEED), "`{OWL_SEED}` was made under `PAT=false`:\n{said}");
    let _ = std::fs::remove_dir_all(ont.join("../.."));

    // With no pattern there is nothing in either file.
    let ont = laid_out("none");
    for file in ["dosdp-patterns/part.yaml", "dosdp-patterns/lone.yaml", "data/default/part.tsv"] {
        std::fs::remove_file(ont.join("../patterns").join(file)).unwrap();
    }
    let (ok, said) = om(&ont, &[ALL]);
    assert!(ok, "{said}");
    assert_eq!((read(&ont, ALL).as_str(), read(&ont, OWL_SEED).as_str()), ("", ""), "with no pattern");
    let _ = std::fs::remove_dir_all(ont.join("../.."));
}

/// Each pattern product is made by its own rule (#502, #506, #507): a module with the
/// others of its folder and not the definitions, the definitions when a module is
/// newer, `pattern.owl` from the templates though none has a table yet, and
/// `patterns` by the recipe the plan has for it, which checks the templates first.
/// What each command writes is what GNU Make 4.3 with the tools of ODK 1.6.1 wrote
/// for it.
#[test]
fn each_pattern_product_is_made_by_its_own_rule() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    const PART: &str = "../patterns/data/default/part.ofn";
    const LONE: &str = "../patterns/data/default/lone.ofn";
    const PATTERN: &str = "../patterns/pattern.owl";
    const DEFINITIONS: &str = "../patterns/definitions.owl";
    const CHECKED: &str = "tmp/pattern_schema_checks";
    const PREPROCESSED: &str = "tmp/pats-preprocess.owl";
    const ALL_TERMS: &str = "tmp/all_pattern_terms.txt";
    const SEED: &str = "tmp/seed.txt";
    const WATCHED: [&str; 8] = [PART, LONE, PATTERN, DEFINITIONS, CHECKED, PREPROCESSED, ALL_TERMS, SEED];
    let old = |seconds: u64| std::time::SystemTime::now() - std::time::Duration::from_secs(seconds);
    // Which of the files a command writes.
    let writes = |ont: &Path, args: &[&str]| -> (bool, Vec<&str>, String) {
        let when = || WATCHED.map(|name| std::fs::metadata(ont.join(name)).and_then(|m| m.modified()).ok());
        let before = when();
        // A file written now is newer than any there is.
        std::thread::sleep(std::time::Duration::from_millis(20));
        let out = bin().arg("make").args(args).arg("-C").arg(ont).output().unwrap();
        let written = WATCHED.into_iter().zip(before.iter().zip(when())).filter(|(_, (was, is))| **was != *is);
        let said = String::from_utf8_lossy(&out.stderr).into_owned();
        (out.status.success(), written.map(|(name, _)| name).collect(), said)
    };
    let source = scratch("pattern_rules");
    copy_tree(&fixtures.join("pattern-seed/src"), &source.join("src"));
    let standard = fixtures.join("odk-1.6.1/dosdp-default");
    let ont = source.join("src/ontology");
    std::fs::copy(standard.join("Makefile"), ont.join("Makefile")).unwrap();
    std::fs::copy(standard.join("config.yaml"), ont.join("pats-odk.yaml")).unwrap();
    write(&ont.join("pats.Makefile"), "");
    let out = bin().args(["make", "--plan-only", "--regenerate", "-C"]).arg(&ont).output().unwrap();
    assert!(out.status.success(), "the build did not plan:\n{}", String::from_utf8_lossy(&out.stderr));
    for file in ["Makefile", "pats-odk.yaml", "pats.Makefile"] {
        std::fs::remove_file(ont.join(file)).unwrap();
    }
    let laid_out = |tables: bool| -> PathBuf {
        let root = scratch("pattern_rules_tree");
        copy_tree(&source, &root);
        let tables_dir = root.join("src/patterns/data/default");
        match tables {
            true => write(&tables_dir.join("lone.tsv"), "defined_class\tbearer\nhttp://example.org/Q_1\tPATO:0000001\n"),
            false => std::fs::remove_file(tables_dir.join("part.tsv")).unwrap(),
        }
        dated(&root, old(3600));
        root.join("src/ontology")
    };

    // One after another in one tree, with a file made new between some.
    let ont = laid_out(true);
    let steps: [(&str, &[&str], &[&str]); 9] = [
        ("", &[PART], &[PART, LONE, PREPROCESSED]),
        ("", &[PART], &[]),
        ("", &[DEFINITIONS], &[DEFINITIONS]),
        ("", &[LONE, DEFINITIONS], &[]),
        ("../patterns/data/default/lone.tsv", &[PART], &[PART, LONE]),
        ("../patterns/dosdp-patterns/lone.yaml", &[LONE, DEFINITIONS], &[PART, LONE, DEFINITIONS]),
        ("", &["-W", "../patterns/data/default/part.tsv", PART], &[PART, LONE]),
        ("", &["patterns"], &[PATTERN, DEFINITIONS, CHECKED]),
        ("", &["patterns"], &[]),
    ];
    for (touched, args, made) in steps {
        if !touched.is_empty() {
            std::thread::sleep(std::time::Duration::from_millis(20));
            let file = std::fs::OpenOptions::new().write(true).open(ont.join(touched)).unwrap();
            file.set_times(std::fs::FileTimes::new().set_modified(std::time::SystemTime::now())).unwrap();
        }
        let (ok, written, said) = writes(&ont, args);
        assert!(ok, "{args:?}:\n{said}");
        assert_eq!(written, made, "`om make {}` after touching `{touched}`:\n{said}", args.join(" "));
    }
    // The definitions hold every module, under a prefix that is theirs.
    let definitions = std::fs::read_to_string(ont.join(DEFINITIONS)).unwrap();
    for line in ["Prefix(:=<http://purl.obolibrary.org/obo/pats/patterns/definitions.owl#>)", "http://example.org/Q_1", "http://example.org/T_1"] {
        assert!(definitions.contains(line), "the definitions lack `{line}`:\n{definitions}");
    }

    // A product the run takes as new (`--assume-new`) is not made, but by `-B`. What it
    // needs is, and what needs it is made again.
    let taken_as_new = |ont: &Path, args: &[&str], can: bool, made: &[&str]| {
        let (ok, written, said) = writes(ont, args);
        assert_eq!((ok, &written[..]), (can, made), "`om make {}`:\n{said}", args.join(" "));
    };
    taken_as_new(&ont, &["-W", DEFINITIONS, DEFINITIONS], true, &[]);
    taken_as_new(&ont, &["-W", PART, DEFINITIONS], true, &[DEFINITIONS]);
    taken_as_new(&ont, &["-B", "-W", DEFINITIONS, DEFINITIONS], true, &[PART, LONE, DEFINITIONS, PREPROCESSED]);
    // Where it is not there, what opens it fails. A term file is one of several that
    // `cat` reads, and the rest are written.
    const TERMS: &str = "../patterns/data/default/part.txt";
    for (taken, goal, can, made) in [
        (PART, PART, true, &[PREPROCESSED][..]),
        (PART, DEFINITIONS, true, &[PART, LONE, DEFINITIONS, PREPROCESSED]),
        (DEFINITIONS, DEFINITIONS, true, &[PART, LONE, PREPROCESSED]),
        (PREPROCESSED, PART, false, &[]),
        (PATTERN, "tmp/pattern_owl_seed.txt", false, &[]),
        ("tmp/pattern_owl_seed.txt", ALL_TERMS, true, &[PATTERN, ALL_TERMS]),
        (TERMS, ALL_TERMS, true, &[PATTERN, ALL_TERMS]),
    ] {
        let ont = laid_out(true);
        taken_as_new(&ont, &["-W", taken, goal], can, made);
        assert!(taken != TERMS || !ont.join(TERMS).exists(), "a term file taken as new was made");
    }

    // With no table yet.
    let ont = laid_out(false);
    for (args, made) in [(&[PATTERN][..], &[PATTERN][..]), (&[DEFINITIONS], &[]), (&["dosdp"], &[CHECKED])] {
        let (ok, written, said) = writes(&ont, args);
        assert!(ok, "{args:?}:\n{said}");
        assert_eq!(written, made, "`om make {}` with no table:\n{said}", args.join(" "));
    }
    let (ok, _, said) = writes(&laid_out(false), &[PATTERN, "PAT=false"]);
    assert!(!ok && said.contains(PATTERN), "a `pattern.owl` that is not there was kept:\n{said}");
    // A seed made with patterns kept, as `refresh-imports` makes it, is made again of
    // the terms of the patterns by a build that generates them (#502).
    let ont = laid_out(true);
    std::fs::copy(fixtures.join("pattern-seed/definitions.owl"), ont.join(DEFINITIONS)).unwrap();
    let (ok, written, said) = writes(&ont, &[SEED, "PAT=false"]);
    assert!(ok, "{said}");
    assert_eq!(written, [PREPROCESSED, ALL_TERMS, SEED], "{said}");
    let (ok, written, said) = writes(&ont, &[SEED]);
    assert!(ok, "{said}");
    assert_eq!(written, [PART, LONE, PATTERN, DEFINITIONS, ALL_TERMS, SEED], "{said}");
    let seed = std::fs::read_to_string(ont.join(SEED)).unwrap();
    for term in ["http://example.org/lone.yaml", "http://example.org/Q_1"] {
        assert!(seed.contains(term), "the seed lacks `{term}`:\n{seed}");
    }

    // Under `-k` a table the generator cannot read leaves the rest of what the seed needs
    // made, as GNU Make 4.4.1 with the tools of ODK 1.7 does: the terms of the templates.
    let ont = laid_out(true);
    write(&ont.join("../patterns/data/default/lone.tsv"), "no_class\tbearer\nnone\tnone\n");
    for (args, made) in [(&[ALL_TERMS][..], &[][..]), (&["-k", ALL_TERMS], &[PATTERN])] {
        let (ok, written, said) = writes(&ont, args);
        assert!(!ok, "a table with no class was read:\n{said}");
        assert_eq!(written, made, "`om make {}`:\n{said}", args.join(" "));
    }
    assert!(ont.join("tmp/pattern_owl_seed.txt").exists());

    // The import seed has the terms of the templates.
    let ont = laid_out(false);
    std::fs::copy(fixtures.join("pattern-seed/definitions.owl"), ont.join(DEFINITIONS)).unwrap();
    let (ok, written, said) = writes(&ont, &[SEED]);
    assert!(ok, "{said}");
    assert_eq!(written, [PATTERN, PREPROCESSED, ALL_TERMS, SEED], "{said}");
    let seed = std::fs::read_to_string(ont.join(SEED)).unwrap();
    assert!(seed.contains("http://example.org/lone.yaml"), "the seed lacks a template's terms:\n{seed}");
    for root in [ont.join("../.."), source] {
        let _ = std::fs::remove_dir_all(root);
    }
}

/// `patterns` is a target like any other: a repository that has one of its own and
/// runs no DOSDP pipeline, as MONDO does, has that one built, and one that has none
/// is told there is no rule.
#[test]
fn a_target_called_patterns_is_the_repositorys_own() {
    let root = scratch("own_patterns");
    let ont = root.join("src/ontology");
    write(&ont.join("Makefile"), "all: x.txt\n\nx.txt:\n\techo x > $@\n\n.PHONY: patterns\npatterns: matches.txt\n\nmatches.txt:\n\techo matched > $@\n");
    let om = |args: &[&str]| {
        let out = bin().arg("make").args(args).arg("-C").arg(&ont).output().unwrap();
        (out.status.success(), String::from_utf8_lossy(&out.stderr).into_owned())
    };
    assert!(om(&["--plan-only", "--regenerate"]).0, "the build did not plan");
    for alone in [false, true] {
        if alone {
            std::fs::remove_file(ont.join("Makefile")).unwrap();
            std::fs::remove_file(ont.join("matches.txt")).unwrap();
        }
        let (ok, said) = om(&["patterns"]);
        assert!(ok, "{said}");
        assert_eq!(std::fs::read_to_string(ont.join("matches.txt")).unwrap_or_default(), "matched\n", "{said}");
        let (ok, said) = om(&["dosdp"]);
        assert!(!ok && said.contains("no rule to make target `dosdp`"), "{said}");
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// A recipe may ask `robot` for its version or its help, or name no command it
/// has, on a line of its own, after the options its launcher holds, or inside a
/// shell line. From the plan alone each target is what the same Makefile makes
/// with ROBOT 1.9.10: the version the plan emulates, status 0 for help, and
/// status 1 for a word that is no command, which is never a target to build.
#[test]
fn a_plan_only_repo_asks_robot_for_its_version_and_its_help() {
    let root = scratch("robot_questions");
    write(
        &root.join("Makefile"),
        "ROBOT = robot --catalog catalog-v001.xml\n\
         all: version.txt options.txt looped.txt word.txt help.txt command.txt unknown.txt unknown-help.txt\n\n\
         version.txt:\n\trobot --version > $@\n\
         options.txt:\n\t$(ROBOT) --version > $@\n\
         looped.txt:\n\tfor x in 1 2; do robot -V; done > $@\n\
         word.txt:\n\trobot version | cat > $@\n\
         help.txt:\n\tfor x in 1; do robot help > /dev/null || exit 1; done; echo helped > $@\n\
         command.txt:\n\t$(ROBOT) help merge > /dev/null && echo helped > $@\n\
         unknown.txt:\n\trobot nosuch > /dev/null 2>&1; echo $$? > $@\n\
         unknown-help.txt:\n\trobot help nosuch > /dev/null 2>&1; echo $$? > $@\n",
    );
    write(&root.join("catalog-v001.xml"), "<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\"/>\n");
    let om = |args: &[&str]| {
        let out = bin().arg("make").args(args).current_dir(&root).output().unwrap();
        assert!(out.status.success(), "{args:?}:\n{}", String::from_utf8_lossy(&out.stderr));
    };
    om(&["--plan-only", "--regenerate"]);
    let plan = std::fs::read_to_string(root.join("owlmake.yaml")).unwrap();
    write(&root.join("owlmake.yaml"), &format!("emulate_robot_version: 1.9.10\n{plan}"));
    std::fs::remove_file(root.join("Makefile")).unwrap();
    om(&["all"]);
    for (file, text) in [
        ("version.txt", "ROBOT version 1.9.10\n"),
        ("options.txt", "ROBOT version 1.9.10\n"),
        ("looped.txt", "ROBOT version 1.9.10\nROBOT version 1.9.10\n"),
        ("word.txt", "ROBOT version 1.9.10\n"),
        ("help.txt", "helped\n"),
        ("command.txt", "helped\n"),
        ("unknown.txt", "1\n"),
        ("unknown-help.txt", "1\n"),
    ] {
        assert_eq!(std::fs::read_to_string(root.join(file)).unwrap(), text, "{file}");
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// The rule of a file the run takes as new (`--assume-new`) makes what the file is
/// made from and does not run: whether the file is there or not, as a goal and on
/// the way to one, and what needs it is made again. A file with no rule may be
/// taken as new without being there. Each line leaves what GNU Make 4.3 leaves.
#[test]
fn a_file_taken_as_new_is_not_made_and_what_needs_it_is() {
    let root = scratch("taken_as_new");
    write(
        &root.join("Makefile"),
        "all: c.txt\n\
         a.txt:\n\techo a > $@\n\
         b.txt: a.txt\n\tcat a.txt > $@ || echo without > $@\n\
         c.txt: b.txt\n\techo c > $@\n\
         s.txt: src.txt\n\techo s > $@\n\
         after.txt: | a.txt\n\techo after > $@\n\
         .PHONY: said\n\
         said:\n\techo said\n\
         p.txt: said\n\techo p > $@\n",
    );
    let om = |args: &[&str]| {
        let out = bin().arg("make").args(args).current_dir(&root).output().unwrap();
        assert!(out.status.success(), "{args:?}:\n{}", String::from_utf8_lossy(&out.stderr));
    };
    om(&["--plan-only", "--regenerate"]);
    std::fs::remove_file(root.join("Makefile")).unwrap();
    let files = ["a.txt", "b.txt", "c.txt", "s.txt", "after.txt", "p.txt"];
    for (there, args, leaves) in [
        ("", "-W a.txt a.txt", ""),
        ("", "-W a.txt c.txt", "b=without c=c"),
        ("", "-W b.txt b.txt", "a=a"),
        ("", "-W b.txt c.txt", "a=a c=c"),
        ("", "-W c.txt all", "a=a b=a"),
        ("", "-W src.txt s.txt", "s=s"),
        ("", "-W said p.txt", "p=p"),
        ("", "-W a.txt after.txt", "after=after"),
        ("", "-k -W a.txt c.txt after.txt", "b=without c=c after=after"),
        ("b.txt c.txt", "-W b.txt c.txt", "a=a b=old c=c"),
        ("b.txt c.txt", "-W b.txt b.txt", "a=a b=old c=old"),
        ("a.txt b.txt c.txt", "-W a.txt c.txt", "a=old b=old c=c"),
        ("a.txt b.txt c.txt", "-W ./b.txt c.txt", "a=old b=old c=c"),
        ("a.txt b.txt c.txt", "-W c.txt c.txt", "a=old b=old c=old"),
        ("a.txt after.txt", "-W a.txt after.txt", "a=old after=old"),
        ("s.txt", "-W src.txt s.txt", "s=s"),
    ] {
        for file in files {
            let _ = std::fs::remove_file(root.join(file));
        }
        for file in there.split_whitespace() {
            write(&root.join(file), "old\n");
        }
        om(&args.split(' ').collect::<Vec<_>>());
        let left: Vec<String> = files
            .iter()
            .filter_map(|f| {
                let text = std::fs::read_to_string(root.join(f)).ok()?;
                Some(format!("{}={}", f.trim_end_matches(".txt"), text.trim_end()))
            })
            .collect();
        assert_eq!(left.join(" "), leaves, "with [{there}], make {args}");
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// A step names terms by the built-in prefix map its command has when it is run by
/// hand, unless the plan states a release, and then by the map of that release: the
/// one of ROBOT 1.9.11 for ODK 1.7, and the one of ROBOT 1.9.10 for ODK 1.6.1. They
/// give `FMA:7088` to two terms. Both are held to what those two releases write of the
/// same ontology, with the Makefile and from the plan alone.
#[test]
fn a_step_names_terms_by_the_prefix_map_of_the_release_the_plan_states() {
    let root = scratch("steps-prefix-map");
    let current = "ID,IRI\n\
                   CHEMINF:000001,http://semanticscience.org/resource/CHEMINF_000001\n\
                   FMA:7088,http://purl.org/sig/ont/fma/7088\n\
                   obo:FMA_7088,http://purl.obolibrary.org/obo/FMA_7088\n";
    let robot_1_9_10 = "ID,IRI\n\
                   FMA:7088,http://purl.obolibrary.org/obo/FMA_7088\n\
                   http://purl.org/sig/ont/fma/7088,http://purl.org/sig/ont/fma/7088\n\
                   http://semanticscience.org/resource/CHEMINF_000001,http://semanticscience.org/resource/CHEMINF_000001\n";
    let odk = |release: &str| {
        format!("ODK_VERSION_MAKEFILE = {release}\nANNOTATE_ONTOLOGY_VERSION = annotate -V http://example.org/v\n")
    };
    let sig = "http://purl.org/sig/ont/fma/";
    let obo = "http://purl.obolibrary.org/obo/FMA_";
    for (stated, table, fma) in
        [(String::new(), current, sig), (odk("v1.7"), current, sig), (odk("v1.6.1"), robot_1_9_10, obo)]
    {
        let _ = std::fs::remove_dir_all(&root);
        write(
            &root.join("e.ofn"),
            "Prefix(:=<http://example.org/>)\n\
             Ontology(<http://example.org/e>\n\
             Declaration(Class(<http://purl.org/sig/ont/fma/7088>))\n\
             Declaration(Class(<http://purl.obolibrary.org/obo/FMA_7088>))\n\
             Declaration(Class(<http://semanticscience.org/resource/CHEMINF_000001>))\n\
             )\n",
        );
        write(
            &root.join("Makefile"),
            &format!(
                "{stated}all: o.csv p.json f.ofn\n\
                 o.csv: e.ofn\n\trobot export -i $< --header \"ID|IRI\" --export $@\n\
                 p.json:\n\trobot export-prefixes --output $@\n\
                 f.ofn: e.ofn\n\trobot filter -i $< --term FMA:7088 -o $@\n"
            ),
        );
        for how in ["with the Makefile", "from the plan alone"] {
            if how == "from the plan alone" {
                let out = bin().args(["make", "--plan-only", "--regenerate", "-C"]).arg(&root).output().unwrap();
                assert!(out.status.success(), "{stated}{}", String::from_utf8_lossy(&out.stderr));
                std::fs::remove_file(root.join("Makefile")).unwrap();
                for made in ["o.csv", "p.json", "f.ofn"] {
                    std::fs::remove_file(root.join(made)).unwrap();
                }
            }
            let out = bin().args(["make", "all", "-C"]).arg(&root).output().unwrap();
            assert!(out.status.success(), "{stated}{how}:\n{}", String::from_utf8_lossy(&out.stderr));
            let made = |name: &str| std::fs::read_to_string(root.join(name)).unwrap();
            assert_eq!(made("o.csv"), table, "{stated}{how}");
            assert!(made("p.json").contains(&format!("\"FMA\" : \"{fma}\"")), "{stated}{how}:\n{}", made("p.json"));
            assert!(made("f.ofn").contains(&format!("Declaration(Class(<{fma}7088>))")), "{stated}{how}:\n{}", made("f.ofn"));
        }
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// `export-prefixes` in a chain writes the prefixes of its own command line, whatever
/// the commands around it work on: they go on from one another as if it did not stand
/// there. A line of it alone takes no ontology from the target's prerequisites. The lines
/// and what each writes are ROBOT 1.9.11's, with the Makefile and from the plan alone.
#[test]
fn a_recipe_writes_prefixes_among_other_ontology_commands() {
    let root = scratch("prefixes-in-a-chain");
    let ontology = |classes: &str| {
        format!("Prefix(:=<http://example.org/>)\nOntology(<http://example.org/a>\n{classes})\n")
    };
    // The target, its recipe, the prefix file among what it writes, and the prefix that
    // file gives `http://example.org/`, where it gives one.
    let cases = [
        ("p.json", "robot merge -i a.ofn export-prefixes -o $@", "p.json", None),
        ("p.json", "robot export-prefixes -o $@", "p.json", None),
        ("p.json", "robot merge -i a.ofn export-prefixes > $@", "p.json", None),
        ("p.json", "robot merge -i a.ofn export-prefixes --add-prefix 'ex: http://example.org/' -o $@", "p.json", Some("ex")),
        ("p.json", "robot --prefix 'ex: http://example.org/' merge -i a.ofn export-prefixes -o $@", "p.json", Some("ex")),
        ("p.json", "robot merge -i a.ofn --prefix 'ex: http://example.org/' export-prefixes -o $@", "p.json", None),
        ("p.json", "robot merge -i a.ofn export-prefixes -o first.json export-prefixes -o $@", "p.json", None),
        ("o.ofn", "robot merge -i a.ofn export-prefixes -o p.json remove --term http://example.org/B -o $@", "p.json", None),
        ("o.ofn", "robot export-prefixes -o p.json remove -i a.ofn --term http://example.org/B -o $@", "p.json", None),
        ("o.ofn", "robot remove -i a.ofn --term http://example.org/B -o $@ export-prefixes -o p.json", "p.json", None),
    ];
    for (goal, recipe, prefixes, bound) in cases {
        let _ = std::fs::remove_dir_all(&root);
        write(
            &root.join("a.ofn"),
            &ontology("Declaration(Class(<http://example.org/A>))\nDeclaration(Class(<http://example.org/B>))\n"),
        );
        write(&root.join("Makefile"), &format!("{goal}: a.ofn\n\t{recipe}\n"));
        for how in ["with the Makefile", "from the plan alone"] {
            if how == "from the plan alone" {
                let out = bin().args(["make", "--plan-only", "--regenerate", "-C"]).arg(&root).output().unwrap();
                assert!(out.status.success(), "{recipe}:\n{}", String::from_utf8_lossy(&out.stderr));
                for gone in ["Makefile", goal, prefixes] {
                    let _ = std::fs::remove_file(root.join(gone));
                }
            }
            let out = bin().args(["make", goal, "-C"]).arg(&root).output().unwrap();
            assert!(out.status.success(), "{recipe}, {how}:\n{}", String::from_utf8_lossy(&out.stderr));
            let context = std::fs::read_to_string(root.join(prefixes)).unwrap();
            assert!(context.contains("\"GO\" : \"http://purl.obolibrary.org/obo/GO_\""), "{recipe}, {how}:\n{context}");
            let named = context.lines().find_map(|line| line.trim().strip_suffix(": \"http://example.org/\""));
            assert_eq!(named.map(|name| name.trim().trim_matches('"')), bound, "{recipe}, {how}:\n{context}");
            if goal == "o.ofn" {
                let made = std::fs::read_to_string(root.join(goal)).unwrap();
                let holds = |class: &str| made.contains(&format!("Declaration(Class(<http://example.org/{class}>))"));
                assert_eq!((holds("A"), holds("B")), (true, false), "{recipe}, {how}:\n{made}");
            }
        }
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// A recipe whose ontology command writes the target writes it whatever the target is
/// called, in the format the line names. Where neither the line nor the target's name
/// gives a format the target fails, as the command does by hand. Which lines write the
/// file is as ROBOT 1.9.11 has it, with the Makefile and from the plan alone.
#[test]
fn a_recipe_writes_its_ontology_to_a_target_of_any_name() {
    let root = scratch("target-of-any-name");
    let cases = [
        ("o.txt", &["convert -i a.ofn -f ofn -o o.txt"][..], true),
        ("o.tmp", &["convert -i a.ofn -f obo -o o.tmp"], true),
        ("o", &["convert -i a.ofn -f ttl -o o"], true),
        ("o.v1", &["merge -i a.ofn annotate --ontology-iri http://example.org/n convert -f owl -o o.v1"], true),
        ("o.txt", &["convert -i a.ofn -f ofn -o o.txt", "annotate -i o.txt -V http://example.org/v convert -f ofn -o o.txt"], true),
        ("o.txt", &["convert -i a.ofn -o o.txt"], false),
        ("o.txt", &["merge -i a.ofn -o o.txt"], false),
        ("o", &["reason -i a.ofn -o o"], false),
    ];
    for (goal, lines, writes) in cases {
        let _ = std::fs::remove_dir_all(&root);
        write(
            &root.join("a.ofn"),
            "Prefix(:=<http://example.org/>)\nOntology(<http://example.org/a>\n\
             Declaration(Class(:A))\nDeclaration(Class(:B))\nSubClassOf(:A :B)\n)\n",
        );
        let recipe: String = lines.iter().map(|line| format!("\trobot {line}\n")).collect();
        write(&root.join("Makefile"), &format!("b.ofn: {goal}\n\trobot convert -i $< -o $@\n{goal}: a.ofn\n{recipe}"));
        let by_hand = lines.iter().all(|line| bin().args(line.split(' ')).current_dir(&root).output().unwrap().status.success());
        assert_eq!(by_hand, writes, "{lines:?}");
        let expected = std::fs::read(root.join(goal)).ok();
        for how in ["with the Makefile", "from the plan alone", "from the plan alone, with -i"] {
            for made in [goal, "b.ofn"] {
                let _ = std::fs::remove_file(root.join(made));
            }
            if how == "from the plan alone" {
                let out = bin().args(["make", "--plan-only", "--regenerate", "-C"]).arg(&root).output().unwrap();
                assert!(out.status.success(), "{lines:?}:\n{}", String::from_utf8_lossy(&out.stderr));
                std::fs::remove_file(root.join("Makefile")).unwrap();
            }
            if writes {
                let said = bin().args(["make", "-n", goal, "-C"]).arg(&root).output().unwrap();
                let said = String::from_utf8_lossy(&said.stdout).into_owned();
                assert!(said.lines().last().is_some_and(|line| line.ends_with(&format!(" --output {goal}"))), "{lines:?}, {how}:\n{said}");
            }
            let goes_on = how.ends_with("-i");
            let out = bin().args(["make", "b.ofn"]).args(goes_on.then_some("-i")).arg("-C").arg(&root).output().unwrap();
            let said = String::from_utf8_lossy(&out.stderr);
            assert_eq!(out.status.success(), writes || goes_on, "{lines:?}, {how}:\n{said}");
            assert_eq!(std::fs::read(root.join(goal)).ok(), expected, "{lines:?}, {how}:\n{said}");
            assert_eq!(root.join("b.ofn").exists(), writes, "{lines:?}, {how}:\n{said}");
        }
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// What `goal` of `recipe` leaves in `root` over `a.ofn`: the files of `names`, built with
/// the Makefile and then from the plan alone.
fn left_by_a_query(root: &Path, goal: &str, recipe: &str, names: &[&str]) -> [Vec<String>; 2] {
    let _ = std::fs::remove_dir_all(root);
    for (name, text) in [
        ("a.ofn", "Ontology(<http://e.org/a>\nDeclaration(Class(<http://e.org/A>))\n)\n"),
        ("some.rq", "SELECT ?s WHERE { ?s ?p ?o }\n"),
        ("add.ru", "INSERT DATA { <http://e.org/B> a <http://www.w3.org/2002/07/owl#Class> }\n"),
        ("Makefile", &format!("{goal}: a.ofn\n\t{recipe}\n")),
    ] {
        write(&root.join(name), text);
    }
    ["with the Makefile", "from the plan alone"].map(|how| {
        if how == "from the plan alone" {
            let out = bin().args(["make", "--plan-only", "--regenerate", "-C"]).arg(root).output().unwrap();
            assert!(out.status.success(), "{recipe}:\n{}", String::from_utf8_lossy(&out.stderr));
            std::fs::remove_file(root.join("Makefile")).unwrap();
        }
        let out = bin().args(["make", goal, "-C"]).arg(root).output().unwrap();
        assert!(out.status.success(), "{recipe}, {how}:\n{}", String::from_utf8_lossy(&out.stderr));
        let left = names.iter().filter(|name| root.join(name).exists()).map(|name| name.to_string()).collect();
        names.iter().for_each(|name| drop(std::fs::remove_file(root.join(name))));
        left
    })
}

/// A recipe's `query --queries` writes into the directory the build runs in where the
/// folder it names is a variable that is empty, as it does under GNU Make with ROBOT
/// 1.9.11.
#[test]
fn a_recipes_query_writes_into_a_folder_whose_name_is_empty() {
    let root = scratch("query-folder-with-an-empty-name");
    for given in ["--output-dir \"$(NONE)\"", "--output-dir ''", "--output-dir \"$(NONE)\" --format csv", "-O '' -f csv"] {
        let recipe = format!("robot query -i $< --queries some.rq {given}");
        assert_eq!(left_by_a_query(&root, "some.csv", &recipe, &["some.csv"]), [["some.csv"]; 2], "{recipe}");
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// A recipe's `query` writes the ontology to its `-o` after an update, and where it only
/// asks queries writes their results alone: the target it names there is not made. As
/// under GNU Make with ROBOT 1.9.11.
#[test]
fn a_recipes_query_writes_the_ontology_only_after_an_update() {
    let root = scratch("query-output");
    let ask = "robot query -i $< --query some.rq s.csv -o";
    let cases = [
        ("x.ofn", format!("{ask} $@"), &["s.csv"][..]),
        ("s.csv", format!("{ask} x.ofn"), &["s.csv"]),
        ("x.ofn", format!("{ask} y.ofn convert -o $@"), &["s.csv", "x.ofn"]),
        ("x.ofn", "robot merge -i $< query --query some.rq s.csv -o $@".to_string(), &["s.csv"]),
        ("x.ofn", "robot query -i $< --queries some.rq -o $@".to_string(), &["some.csv"]),
        ("x.ofn", "robot query -i $< --update add.ru -o $@".to_string(), &["x.ofn"]),
        ("s.csv", "robot query -i $< --update add.ru -o x.ofn query --query some.rq $@ -o y.ofn".to_string(), &["s.csv", "x.ofn"]),
    ];
    for (goal, recipe, left) in cases {
        let made = left_by_a_query(&root, goal, &recipe, &["s.csv", "some.csv", "x.ofn", "y.ofn"]);
        assert_eq!(made, [left; 2], "{recipe}");
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// A target is there as its ontology command wrote it when a later command of the recipe
/// fails, on the same line or on another, to see what failed. With `.DELETE_ON_ERROR` it
/// is not. As GNU Make 4.4.1 has it with ROBOT 1.9.11, with the Makefile and from the
/// plan alone.
#[test]
fn a_target_written_before_a_command_fails_is_left_as_it_was_written() {
    let root = scratch("written-before-a-failure");
    let finds = "verify --queries some.rq --output-dir .";
    let cases = [
        ("o.ofn", format!("robot merge -i a.ofn -o o.ofn {finds}"), ""),
        ("o.obo", format!("robot merge -i a.ofn -o o.obo {finds}"), ""),
        ("o.txt", "robot convert -i a.ofn -f ofn -o o.txt\n\tfalse".to_string(), ""),
        ("o.ofn", "robot merge -i a.ofn -o o.ofn report --fail-on INFO --output r.tsv".to_string(), ""),
        ("o.ofn", "robot merge -i a.ofn -o o.ofn reason --reasoner NONE -o o.ofn".to_string(), ""),
        ("o.ofn", "robot merge -i a.ofn -o o.ofn && test -f none".to_string(), ""),
        ("o.ofn", "robot merge -i a.ofn -o o.ofn\n\tcp none.ofn o.ofn".to_string(), ""),
        ("o.ofn", format!("robot merge -i a.ofn -o o.ofn {finds}"), ".DELETE_ON_ERROR:\n"),
        ("o.ofn", format!("robot merge -i a.ofn {finds} annotate --ontology-iri http://example.org/n -o o.ofn"), ""),
    ];
    for (goal, recipe, says) in cases {
        let _ = std::fs::remove_dir_all(&root);
        write(
            &root.join("a.ofn"),
            "Prefix(:=<http://example.org/>)\nOntology(<http://example.org/a>\nDeclaration(Class(:A))\n)\n",
        );
        write(&root.join("some.rq"), "SELECT ?s WHERE { ?s ?p ?o }\n");
        // What the first command writes, by hand.
        let written = recipe.starts_with(&format!("robot merge -i a.ofn -o {goal}")) || recipe.contains("convert");
        let format = goal.rsplit('.').next().unwrap().replace("txt", "ofn");
        let by_hand = bin().args(["convert", "-i", "a.ofn", "-f", &format, "-o", "by.hand"]).current_dir(&root).output().unwrap();
        assert!(by_hand.status.success(), "{}", String::from_utf8_lossy(&by_hand.stderr));
        let expected = (written && says.is_empty()).then(|| std::fs::read(root.join("by.hand")).unwrap());
        write(&root.join("Makefile"), &format!("{says}{goal}: a.ofn\n\t{recipe}\n"));
        for how in ["with the Makefile", "from the plan alone"] {
            if how == "from the plan alone" {
                let _ = std::fs::remove_file(root.join(goal));
                let out = bin().args(["make", "--plan-only", "--regenerate", "-C"]).arg(&root).output().unwrap();
                assert!(out.status.success(), "{recipe}:\n{}", String::from_utf8_lossy(&out.stderr));
                std::fs::remove_file(root.join("Makefile")).unwrap();
            }
            let out = bin().args(["make", goal, "-C"]).arg(&root).output().unwrap();
            let said = String::from_utf8_lossy(&out.stderr);
            assert!(!out.status.success(), "{says}{recipe}, {how}:\n{said}");
            assert!(std::fs::read(root.join(goal)).ok() == expected, "{says}{recipe}, {how}:\n{said}");
        }
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// The left side of a `diff` is the ontology the command before it hands on, whatever
/// the line says of one: `--left`, `--left-iri` and `--left-catalog` are not read, so
/// that what they name need not be there. A `diff` that opens the line reads them. What
/// each line reports is what ROBOT 1.9.11 does, by hand, in a recipe and from the plan
/// alone.
#[test]
fn a_diff_compares_the_ontology_it_is_handed() {
    let root = scratch("diff-in-a-chain");
    let over_a = "2 axioms in left ontology but not in right ontology:\n\
                  - Declaration(Class(<http://example.org/A>))\n\
                  - OntologyID(OntologyIRI(<http://example.org/a>) VersionIRI(<null>))\n\n\
                  2 axioms in right ontology but not in left ontology:\n\
                  + Declaration(Class(<http://example.org/B>))\n\
                  + OntologyID(OntologyIRI(<http://example.org/b>) VersionIRI(<null>))\n";
    let same = "Ontologies are identical\n";
    let cases = [
        ("merge -i a.ofn diff --left b.ofn --right b.ofn -o o.txt", over_a),
        ("merge -i a.ofn diff --left b.ofn --right a.ofn -o o.txt", same),
        ("merge -i a.ofn diff --right b.ofn -o o.txt", over_a),
        ("merge -i a.ofn diff --left none.ofn --left-catalog none.xml --right b.ofn -o o.txt", over_a),
        ("merge -i a.ofn diff --left-iri http://none.invalid/a.ofn --right a.ofn -o o.txt", same),
        ("merge -i a.ofn diff --left b.ofn --right a.ofn -o d.txt diff --left b.ofn --right b.ofn -o o.txt", over_a),
        ("diff --left a.ofn --right b.ofn -o o.txt", over_a),
        ("export-prefixes -o p.json diff --left b.ofn --right b.ofn -o o.txt", same),
    ];
    for (line, report) in cases {
        let _ = std::fs::remove_dir_all(&root);
        for (file, class) in [("a", "A"), ("b", "B")] {
            write(
                &root.join(format!("{file}.ofn")),
                &format!("Ontology(<http://example.org/{file}>\nDeclaration(Class(<http://example.org/{class}>))\n)\n"),
            );
        }
        write(&root.join("Makefile"), &format!("o.txt: a.ofn b.ofn\n\trobot {}\n", line.replace("o.txt", "$@")));
        for how in ["by hand", "with the Makefile", "from the plan alone"] {
            let _ = std::fs::remove_file(root.join("o.txt"));
            if how == "from the plan alone" {
                let out = bin().args(["make", "--plan-only", "--regenerate", "-C"]).arg(&root).output().unwrap();
                assert!(out.status.success(), "{line}:\n{}", String::from_utf8_lossy(&out.stderr));
                std::fs::remove_file(root.join("Makefile")).unwrap();
            }
            let args: Vec<&str> = if how == "by hand" { line.split(' ').collect() } else { vec!["make", "o.txt"] };
            let out = bin().args(args).current_dir(&root).output().unwrap();
            assert!(out.status.success(), "{line}, {how}:\n{}", String::from_utf8_lossy(&out.stderr));
            assert_eq!(std::fs::read_to_string(root.join("o.txt")).unwrap(), report, "{line}, {how}");
        }
    }
    // A report that says where each side was read from does not say `--left`.
    let args = "merge -i a.ofn diff --left b.ofn --right b.ofn -f markdown -o o.txt";
    let out = bin().args(args.split(' ')).current_dir(&root).output().unwrap();
    assert!(out.status.success(), "{args}:\n{}", String::from_utf8_lossy(&out.stderr));
    let report = std::fs::read_to_string(root.join("o.txt")).unwrap();
    assert_eq!(report.matches("b.ofn").count(), 1, "{args}:\n{report}");
    let _ = std::fs::remove_dir_all(&root);
}

/// The files of `--queries` are every word up to the next option, a command's name
/// included, so a command that follows them has another option before it. Which lines
/// fail, and what the others write, is as ROBOT 1.9.11 has it, by hand, in a recipe and
/// from the plan alone.
#[test]
fn the_files_of_queries_are_every_word_up_to_the_next_option() {
    let root = scratch("queries-then-a-command");
    let cases = [
        ("verify -i a.ofn --queries none.rq export --header ID --export o.csv", false),
        ("verify -i a.ofn --queries none.rq convert -o o.ofn", false),
        ("verify -i a.ofn -q none.rq convert -o o.ofn", false),
        ("query -i a.ofn --queries none.rq convert -o o.ofn", false),
        ("verify -i a.ofn --queries none.rq --output-dir . export --header ID --export o.csv", true),
        ("verify --queries none.rq -i a.ofn convert -o o.ofn", true),
        ("query -i a.ofn --queries none.rq --output-dir . convert -o o.ofn", true),
        // A query file of the same name as a command.
        ("verify -i a.ofn --queries none.rq reduce --output-dir . convert -o o.ofn", true),
    ];
    for (line, runs) in cases {
        let file = line.rsplit(' ').next().unwrap();
        let _ = std::fs::remove_dir_all(&root);
        write(&root.join("a.ofn"), "Ontology(<http://example.org/a>\nDeclaration(Class(<http://example.org/A>))\n)\n");
        for query in ["none.rq", "reduce"] {
            write(&root.join(query), "SELECT ?s WHERE { ?s a <http://example.org/nothing> }\n");
        }
        write(&root.join("Makefile"), &format!("{file}: a.ofn none.rq\n\trobot {}\n", line.replace(file, "$@")));
        for how in ["by hand", "with the Makefile", "from the plan alone"] {
            let _ = std::fs::remove_file(root.join(file));
            if how == "from the plan alone" {
                let out = bin().args(["make", "--plan-only", "--regenerate", "-C"]).arg(&root).output().unwrap();
                assert!(out.status.success(), "{line}:\n{}", String::from_utf8_lossy(&out.stderr));
                std::fs::remove_file(root.join("Makefile")).unwrap();
            }
            let args: Vec<&str> = if how == "by hand" { line.split(' ').collect() } else { vec!["make", file] };
            let out = bin().args(args).current_dir(&root).output().unwrap();
            let said = String::from_utf8_lossy(&out.stderr);
            assert_eq!(out.status.success(), runs, "{line}, {how}:\n{said}");
            assert_eq!(root.join(file).exists(), runs, "{line}, {how}:\n{said}");
            if how == "by hand" && !runs {
                assert!(said.contains("is read as a query file, and there is none of that name"), "{line}:\n{said}");
            }
            if runs {
                let written = std::fs::read_to_string(root.join(file)).unwrap();
                assert!(written.contains("http://example.org/A"), "{line}, {how}:\n{written}");
            }
        }
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// A recipe may start a make in a directory that has a Makefile of its own (`cd diffs &&
/// make all`). That is a build of its own, with a plan file of its own beside it, which is
/// written with the plan of the build that starts it: each builds what its directory says,
/// with its Makefile in the tree and without it, as GNU Make does. Where such a directory
/// says nothing, a make started there is refused, and does not build the repository's plan.
#[test]
fn a_make_started_in_another_directory_builds_what_that_directory_says() {
    let repository = |name: &str| {
        let root = scratch(name);
        std::fs::create_dir_all(root.join(".git")).unwrap();
        let ont = root.join("src/ontology");
        write(&ont.join("a.ref"), "a\n");
        write(
            &ont.join("Makefile"),
            "ODK_VERSION_MAKEFILE = v1.7\n\
             .PHONY: all report\n\
             all: report\n\
             x.txt:\n\techo x > $@\n\
             report: x.txt\n\tcd diffs && make all\n\t$(MAKE) -C ../../tables WHO=me totals.txt\n",
        );
        write(
            &ont.join("diffs/Makefile"),
            "FROM = ..\n\
             all: diff.txt\n\
             diff.txt: $(FROM)/x.txt $(wildcard ../*.ref)\n\tcat $^ > $@\n\tcd ../../../tables && $(MAKE) deep.txt\n",
        );
        // A release a workflow installs for something else is none of the build's.
        let installs = "run: curl -L https://raw.githubusercontent.com/ontodev/robot/v1.9.7/bin/robot -o robot\n";
        write(&root.join(".github/workflows/agent.yml"), installs);
        write(&root.join("tables/Makefile"), "WHO = none\n%.txt:\n\techo $* of $(WHO) > $@\n");
        root
    };
    let made = ["src/ontology/x.txt", "src/ontology/diffs/diff.txt", "tables/totals.txt", "tables/deep.txt"];
    let read = |root: &Path| made.map(|file| std::fs::read_to_string(root.join(file)).unwrap_or_default());
    let clean = |root: &Path| made.iter().for_each(|file| std::fs::remove_file(root.join(file)).unwrap_or(()));
    let run = |root: &Path, args: &[&str]| {
        let out = bin().arg("make").args(args).current_dir(root.join("src/ontology")).output().unwrap();
        (out.status.success(), String::from_utf8_lossy(&out.stderr).into_owned())
    };

    let by_make = repository("elsewhere-make");
    let out = Command::new("make").current_dir(by_make.join("src/ontology")).env_remove("MAKEFLAGS").output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let expected = read(&by_make);
    assert_eq!(expected, ["x\n", "x\na\n", "totals of me\n", "deep of none\n"]);

    let root = repository("elsewhere-om");
    let (ok, said) = run(&root, &["--regenerate", "--plan-only"]);
    assert!(ok, "{said}");
    for dir in ["", "src/ontology/diffs", "tables"] {
        assert!(root.join(dir).join("owlmake.yaml").is_file(), "`{dir}` has no plan file:\n{said}");
    }
    // It follows the release the repository's own build does, whose recipe starts it.
    let of_diffs = || std::fs::read_to_string(root.join("src/ontology/diffs/owlmake.yaml")).unwrap();
    let written = of_diffs();
    assert!(written.contains("emulate_odk_version: 1.7.0") && !written.contains("1.9.7"), "{written}");
    let (ok, said) = run(&root, &[]);
    assert!(ok && read(&root) == expected, "with the Makefiles: {:?}\n{said}", read(&root));

    clean(&root);
    std::fs::remove_file(root.join("src/ontology/Makefile")).unwrap();
    let again = bin().args(["make", "--regenerate", "--plan-only"]).current_dir(root.join("src/ontology/diffs")).output().unwrap();
    assert!(again.status.success() && of_diffs() == written, "{}\n{}", String::from_utf8_lossy(&again.stderr), of_diffs());
    for dir in ["src/ontology/diffs", "tables"] {
        std::fs::remove_file(root.join(dir).join("Makefile")).unwrap();
    }
    let (ok, said) = run(&root, &[]);
    assert!(ok && read(&root) == expected, "without them: {:?}\n{said}", read(&root));

    clean(&root);
    std::fs::remove_file(root.join("src/ontology/diffs/owlmake.yaml")).unwrap();
    let (ok, said) = run(&root, &[]);
    assert!(!ok && said.contains("a make a recipe starts builds what its own directory says"), "{said}");
    // A person may still name a target of the repository from any folder of it.
    for from in ["src/ontology/diffs", ""] {
        let out = bin().args(["make", "x.txt"]).current_dir(root.join(from)).output().unwrap();
        assert!(out.status.success(), "{from}: {}", String::from_utf8_lossy(&out.stderr));
    }

    // Where neither is there, nor its Makefile, no plan states a build of the root.
    let root = scratch("elsewhere-nothing");
    write(&root.join("src/ontology/Makefile"), "all:\n\tcd ../.. && make x.txt\nx.txt:\n\techo ontology > $@\n");
    let (ok, said) = run(&root, &[]);
    assert!(!ok && said.contains("no plan states a build of"), "{said}");
    assert!(!root.join("src/ontology/x.txt").exists(), "{said}");
}

/// A build in a directory below another may name that one's files by the path `pwd` prints
/// (`$(realpath $(HERE)/../../)/unmerge.ofn`). Its plan file says where they are from its own
/// directory, so it builds what GNU Make does with every Makefile gone. A rule for a pattern
/// that starts a build in the directory its name gives has a plan file written for each there
/// is, whether or not a rule names it.
#[test]
fn a_build_names_the_files_of_a_directory_above_it() {
    let repository = |name: &str| {
        let root = scratch(name);
        std::fs::create_dir_all(root.join(".git")).unwrap();
        let ont = root.join("src/ontology");
        let ontology = |classes: &[&str]| {
            let declared: String = classes.iter().map(|c| format!("Declaration(Class(<http://example.org/{c}>))\n")).collect();
            format!("Prefix(owl:=<http://www.w3.org/2002/07/owl#>)\nOntology(<http://example.org/o>\n{declared})\n")
        };
        write(&ont.join("unmerge.ofn"), &ontology(&["B"]));
        write(&ont.join("Makefile"), "build-%:\n\tcd sources/$* && make all -B\nall: build-one\n");
        write(&ont.join("sources/one/source.ofn"), &ontology(&["A", "B"]));
        write(
            &ont.join("sources/two/Makefile"),
            "all: ../one/fourth.txt\n../one/fourth.txt:\n\tbasename $(shell pwd) > $@\n",
        );
        write(
            &ont.join("sources/one/Makefile"),
            "HERE := $(shell pwd)\n\
             ONT_DIR := $(realpath $(HERE)/../../)\n\
             all: first.ofn second.ofn third.txt\n\
             first.ofn: source.ofn\n\trobot unmerge -i source.ofn -i $(ONT_DIR)/unmerge.ofn -o $@\n\
             second.ofn: source.ofn\n\trobot merge -i $(ONT_DIR)/unmerge.ofn -i $(realpath $(CURDIR)/..)/one/$< -o $@\n\
             third.txt: source.ofn\n\tcat $(ONT_DIR)/unmerge.ofn > $@\n",
        );
        root
    };
    let read = |root: &Path| {
        ["first.ofn", "second.ofn", "third.txt", "fourth.txt"].map(|f| std::fs::read_to_string(root.join("src/ontology/sources/one").join(f)).unwrap_or_default())
    };

    // GNU Make runs owlmake's ontology command as `robot`.
    let by_make = repository("above-make");
    write(&by_make.join("bin/robot"), &format!("#!/bin/sh\nexec '{}' \"$@\"\n", env!("CARGO_BIN_EXE_om")));
    let made = Command::new("chmod").args(["+x"]).arg(by_make.join("bin/robot")).status().unwrap();
    assert!(made.success());
    let path = format!("{}:{}", by_make.join("bin").display(), std::env::var("PATH").unwrap());
    let out = Command::new("make").args(["build-one", "build-two"]).current_dir(by_make.join("src/ontology")).env("PATH", path).env_remove("MAKEFLAGS").output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let expected = read(&by_make);
    assert!(expected[0].contains("/A>") && !expected[0].contains("/B>") && expected[1].contains("/B>") && expected[3] == "two\n", "{expected:?}");

    let root = repository("above-om");
    let run = |args: &[&str]| {
        let out = bin().arg("make").args(args).current_dir(root.join("src/ontology")).output().unwrap();
        assert!(out.status.success(), "{args:?}\n{}", String::from_utf8_lossy(&out.stderr));
    };
    run(&["--regenerate", "--plan-only"]);
    let plan = std::fs::read_to_string(root.join("src/ontology/sources/one/owlmake.yaml")).unwrap();
    assert!(plan.contains("../../unmerge.ofn"), "{plan}");
    for makefile in ["Makefile", "sources/one/Makefile", "sources/two/Makefile"] {
        std::fs::remove_file(root.join("src/ontology").join(makefile)).unwrap();
    }
    run(&["build-one", "build-two"]);
    assert_eq!(read(&root), expected, "{plan}");
}

/// A build that fails removes the files that it made only on the way to others, as one that
/// succeeds does, whether what failed is released (`ASSETS`) or not. The files it leaves,
/// and what is in them, are those GNU Make leaves, with the Makefile and from the plan
/// alone. No recipe starts once another has failed, in a run of several at once either.
#[test]
fn a_build_that_fails_removes_what_it_made_on_the_way() {
    let by_patterns = "%.mid: %.tmp\n\tcat $< > $@\n%.tmp: %.src\n\tcat $< > $@\n";
    let cases = [
        ("one.owl", "one.owl: a.mid b.mid\n\tfalse\n"),
        ("one.owl", "one.owl: a.mid b.mid\n\tcat $^ > $@\n\tfalse\n"),
        ("one.txt", "one.txt: a.mid b.mid\n\tfalse\n"),
        ("one.owl two.owl", "one.owl: a.mid\n\tfalse\ntwo.owl: b.mid\n\tcat $< > $@\n"),
        ("one.owl two.owl", "one.owl: a.mid\n\tcat $< > $@\ntwo.owl: b.mid\n\tfalse\n"),
        ("-k one.owl two.owl", "one.owl: a.mid\n\tfalse\ntwo.owl: b.mid\n\tcat $< > $@\n"),
        ("two.owl", "two.owl: one.owl b.mid\n\tcat $^ > $@\none.owl: a.mid\n\tfalse\n"),
        ("a.tmp one.owl", "one.owl: a.mid b.mid\n\tfalse\n"),
        ("one.owl", ".PRECIOUS: %.tmp\none.owl: a.mid\n\tfalse\n"),
        ("one.owl", ".SECONDARY: a.tmp\none.owl: a.mid b.mid\n\tfalse\n"),
        ("one.owl", "one.owl: a.mid old.mid\n\tfalse\n"),
        ("one.owl", "one.owl: a.mid b.odd\n\tcat $^ > $@\n%.odd: %.tmp\n\techo half > $@\n\tfalse\n"),
        ("-j4 one.txt", "one.txt: slow.txt b.odd\n\tcat $^ > $@\nslow.txt: a.slow\n\tcat $< > $@\n%.slow: %.src\n\tsleep 1; cat $< > $@\n%.odd:\n\tfalse\n"),
    ];
    let root = scratch("fails-on-the-way");
    let repository = |makefile: &str| {
        let _ = std::fs::remove_dir_all(&root);
        for source in ["a.src", "b.src", "old.src", "old.tmp"] {
            write(&root.join(source), &format!("{source}\n"));
        }
        write(&root.join("Makefile"), makefile);
    };
    let left = || -> Vec<(String, String)> {
        let files = std::fs::read_dir(&root).unwrap().map(|f| f.unwrap().path());
        let mut files: Vec<_> = files
            .map(|f| (f.file_name().unwrap().to_string_lossy().into_owned(), std::fs::read_to_string(&f).unwrap()))
            .filter(|(name, _)| !["Makefile", "owlmake.yaml"].contains(&name.as_str()))
            .collect();
        files.sort();
        files
    };
    for (goals, rules) in cases {
        let makefile = format!("ASSETS = one.owl two.owl\n{rules}{by_patterns}");
        let run = |mut command: Command| {
            let out = command.args(goals.split(' ')).current_dir(&root).env_remove("MAKEFLAGS").output().unwrap();
            assert!(!out.status.success(), "{goals}\n{rules}");
            (left(), String::from_utf8_lossy(&out.stderr).into_owned())
        };
        repository(&makefile);
        let (expected, _) = run(Command::new("make"));
        let om = || {
            let mut om = bin();
            om.arg("make");
            om
        };
        repository(&makefile);
        let (made, said) = run(om());
        assert_eq!(made, expected, "{goals}\n{rules}\n{said}");
        repository(&makefile);
        let out = bin().args(["make", "--plan-only", "--regenerate"]).current_dir(&root).output().unwrap();
        assert!(out.status.success(), "{rules}\n{}", String::from_utf8_lossy(&out.stderr));
        std::fs::remove_file(root.join("Makefile")).unwrap();
        let (made, said) = run(om());
        assert_eq!(made, expected, "from the plan alone: {goals}\n{rules}\n{said}");
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// The plan file at the root of a repository is that of its `src/ontology`. A Makefile that
/// stands there besides is another build, which has a plan file named after it, and what it
/// makes is not taken for a target of the other's name. A person who names no file builds
/// the repository's own from the root.
#[test]
fn a_makefile_at_the_root_beside_src_ontology_has_a_plan_file_of_its_own() {
    let repository = |name: &str| {
        let root = scratch(name);
        std::fs::create_dir_all(root.join(".git")).unwrap();
        write(&root.join("Makefile"), "WHO = root\nx.txt: y.txt\n\techo $(WHO) > $@\n\t$(MAKE) z.txt\n%.txt:\n\techo $* > $@\n");
        write(
            &root.join("src/ontology/Makefile"),
            "all:\n\tcd ../.. && make x.txt\n\t$(MAKE) -C ../.. WHO=me again.txt\nx.txt:\n\techo ontology > $@\n",
        );
        root
    };
    let files = ["x.txt", "y.txt", "z.txt", "again.txt", "src/ontology/x.txt"];
    let read = |root: &Path| files.map(|file| std::fs::read_to_string(root.join(file)).ok());
    let run = |root: &Path, dir: &str, args: &[&str]| {
        let out = bin().arg("make").args(args).current_dir(root.join(dir)).output().unwrap();
        (out.status.success(), String::from_utf8_lossy(&out.stderr).into_owned())
    };
    let by_make = repository("root-beside-make");
    let out = Command::new("make").current_dir(by_make.join("src/ontology")).env_remove("MAKEFLAGS").output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let expected = read(&by_make);
    assert_eq!(expected.clone().map(Option::unwrap_or_default), ["root\n", "y\n", "z\n", "again\n", ""]);

    let root = repository("root-beside-om");
    let (ok, said) = run(&root, "src/ontology", &[]);
    assert!(ok && read(&root) == expected, "with the Makefiles and no plan file: {:?}\n{said}", read(&root));
    let (ok, said) = run(&root, "src/ontology", &["--regenerate", "--plan-only"]);
    assert!(ok, "{said}");
    let of_the_root = std::fs::read_to_string(root.join("Makefile.owlmake.yaml")).unwrap();
    assert!(of_the_root.contains("build_file: Makefile\n"), "{of_the_root}");
    for file in ["Makefile", "src/ontology/Makefile", "x.txt", "y.txt", "z.txt", "again.txt"] {
        std::fs::remove_file(root.join(file)).unwrap();
    }
    let (ok, said) = run(&root, "src/ontology", &[]);
    assert!(ok && read(&root) == expected, "from the plans alone: {:?}\n{said}", read(&root));

    // Named with `-f`, it is what a person builds too.
    let (ok, said) = run(&root, "", &["-f", "Makefile", "more.txt"]);
    assert!(ok && std::fs::read_to_string(root.join("more.txt")).unwrap() == "more\n", "{said}");
    let (ok, said) = run(&root, "", &["x.txt"]);
    assert!(ok && std::fs::read_to_string(root.join("src/ontology/x.txt")).unwrap() == "ontology\n", "{said}");
}

/// A build that a make names by a file (`-f`) is one of a plan file, and of the one it says it
/// is: two files of one name in two folders have one each, and so has what is read from both.
/// Each other thing `-f` may be given is refused by name.
#[test]
fn a_build_no_plan_file_states_is_refused_where_a_make_names_it() {
    let root = scratch("named_builds");
    let makes = "all:\n\t$(MAKE) -f a/x.mk x.txt\n\t$(MAKE) -f b/x.mk x.txt\n\t$(MAKE) -f a/x.mk -f b/x.mk both.txt\n";
    write(&root.join("Makefile"), makes);
    write(&root.join("a/x.mk"), "BY = a\nx.txt:\n\techo a > $@\n");
    write(&root.join("b/x.mk"), "x.txt: made-by-b\n\techo b > $@\nmade-by-b:\n\techo b > $@\nboth.txt:\n\techo $(BY) > $@\n");
    let run = |args: &[&str]| {
        let out = bin().arg("make").args(args).current_dir(&root).output().unwrap();
        (out.status.success(), String::from_utf8_lossy(&out.stderr).into_owned())
    };
    let (ok, said) = run(&["--regenerate", "--plan-only"]);
    assert!(ok && !said.contains("no plan file states"), "{said}");
    for file in ["Makefile", "a/x.mk", "b/x.mk"] {
        std::fs::remove_file(root.join(file)).unwrap();
    }
    let (ok, said) = run(&[]);
    let read = |file: &str| std::fs::read_to_string(root.join(file)).unwrap_or_default();
    assert!(ok && [read("x.txt"), read("made-by-b"), read("both.txt")] == ["b\n", "b\n", "a\n"], "{said}");
    std::fs::remove_file(root.join("x.txt")).unwrap();
    let (ok, said) = run(&["-f", "a/x.mk", "x.txt"]);
    assert!(ok && read("x.txt") == "a\n", "{said}");
    for (args, refusal) in [
        (&["-f", "none.mk", "x.txt"][..], "none.mk.owlmake.yaml"),
        (&["-f", "b/x.mk", "-f", "a/x.mk", "x.txt"], "b+x.mk,a+x.mk.owlmake.yaml"),
    ] {
        let (ok, said) = run(args);
        assert!(!ok && said.contains(refusal), "{args:?}: {said}");
    }
    // One that has another's name is not taken for the build of that name.
    std::fs::rename(root.join("a+x.mk.owlmake.yaml"), root.join("owlmake.yaml")).unwrap();
    let (ok, said) = run(&["x.txt"]);
    assert!(!ok && said.contains("the plan file of that one is called a+x.mk.owlmake.yaml"), "{said}");
}

/// The values that a repository's scripts give a make are stated by the plan of the build that
/// make is for: not by this one's where the make names another file or another directory. A
/// make that a recipe of that build starts has them as well, and the plan of the build it is
/// for states them beside its own.
#[test]
fn a_plan_states_the_values_a_script_gives_a_make_of_its_own_build() {
    let root = scratch("values_of_scripts");
    std::fs::create_dir_all(root.join(".git")).unwrap();
    let rules = "PARTS = a.txt\nout.txt: $(PARTS) every.in\n\tcat $^ > $@\n";
    let ont = root.join("src/ontology");
    write(&ont.join("Makefile"), &format!("{rules}\t$(MAKE) -f sub.mk\n"));
    write(&ont.join("sub.mk"), &rules.replace("out", "sub"));
    write(&ont.join("alone.mk"), &rules.replace("out", "alone"));
    let release = "make PARTS=b.txt\nmake -f Makefile PARTS=c.txt\nmake -f sub.mk PARTS=d.txt\nmake -C other PARTS=e.txt\n\
                   make -f alone.mk PARTS=i.txt\n\
                   make -C ../other PARTS=f.txt\n";
    write(&ont.join("release.sh"), release);
    write(&root.join("release.sh"), "make -C src/ontology PARTS=g.txt\nmake -f src/ontology/Makefile PARTS=h.txt\n");
    write(&ont.join("every.in"), "every");
    for name in ["a", "b", "c", "d", "e", "f", "g", "h", "i"] {
        write(&ont.join(format!("{name}.txt")), name);
    }
    let om = |args: &[&str]| {
        let out = bin().arg("make").args(args).current_dir(&ont).output().unwrap();
        assert!(out.status.success(), "{args:?}\n{}", String::from_utf8_lossy(&out.stderr));
    };
    om(&["--regenerate", "--plan-only"]);
    om(&["-f", "alone.mk", "--regenerate", "--plan-only"]);
    let given = |plan: &str| -> Vec<String> {
        let plan: serde_yaml::Value = serde_yaml::from_str(&std::fs::read_to_string(root.join(plan)).unwrap()).unwrap();
        let sets = plan["recipe_assignments"].as_sequence().cloned().unwrap_or_default();
        let mut given: Vec<String> = sets.iter().map(|set| set["PARTS"].as_str().unwrap().to_string()).collect();
        given.sort();
        given
    };
    assert_eq!(given("owlmake.yaml"), ["b.txt", "c.txt", "g.txt", "h.txt"]);
    assert_eq!(given("src/ontology/sub.mk.owlmake.yaml"), ["b.txt", "c.txt", "d.txt", "g.txt", "h.txt"]);
    assert_eq!(given("src/ontology/alone.mk.owlmake.yaml"), ["i.txt"]);
    // And the plans alone build what the make that hands a value on does.
    ["Makefile", "sub.mk", "alone.mk", "release.sh"].iter().for_each(|file| std::fs::remove_file(ont.join(file)).unwrap());
    om(&["PARTS=b.txt"]);
    for made in ["out.txt", "sub.txt"] {
        assert_eq!(std::fs::read_to_string(ont.join(made)).unwrap(), "bevery", "{made}");
    }
}

/// **The acceptance test applied to a build that is not at the top of its checkout.**
///
/// A repository may keep a project in a folder of its own, laid out as the ODK lays one out
/// (`ODK/src/ontology`) or not (`tools`). The plan of each stands in the project it is of,
/// and says of the project's own files where they are, so each builds from it alone.
#[test]
fn a_project_in_a_folder_of_its_repository_builds_from_its_plan_alone() {
    let root = scratch("projects_in_folders");
    std::fs::create_dir_all(root.join(".git")).unwrap();
    for (project, dir) in [("ODK", "ODK/src/ontology"), ("tools", "tools")] {
        let dir = root.join(dir);
        write(&dir.join("Makefile"), "out.txt: parts/in.txt\n\tcat parts/in.txt > $@\n\techo of $(MAKELEVEL) >> $@\n");
        write(&dir.join("parts/in.txt"), &format!("{project}\n"));
        let om = |args: &[&str]| {
            let out = bin().arg("make").args(args).current_dir(&dir).output().unwrap();
            assert!(out.status.success(), "{project}: {args:?}\n{}", String::from_utf8_lossy(&out.stderr));
        };
        om(&["--regenerate", "--plan-only"]);
        assert!(root.join(project).join("owlmake.yaml").is_file(), "the plan of `{project}` stands in it");
        std::fs::remove_file(dir.join("Makefile")).unwrap();
        om(&["out.txt"]);
        assert_eq!(std::fs::read_to_string(dir.join("out.txt")).unwrap(), format!("{project}\nof 0\n"));
    }
    assert!(!root.join("owlmake.yaml").exists(), "the checkout holds a plan of no project");
    let _ = std::fs::remove_dir_all(&root);
}

/// The IRIs a build leaves out of its imports (`exclude_iri_patterns`) are left out of the
/// module cut from all of them merged. A module of one import has what its recipe gives it,
/// as in OGMS and OMRSE, which name terms of their own that way and merge no imports.
#[test]
fn a_module_of_one_import_keeps_what_the_merged_import_leaves_out() {
    let root = scratch("excluded_from_the_merged_import");
    let ont = root.join("src/ontology");
    write(&ont.join("tiny-edit.owl"), "Ontology(<http://purl.obolibrary.org/obo/tiny.owl>)\n");
    write(&root.join("src/sparql/terms.sparql"), "SELECT DISTINCT ?term WHERE { ?term a ?kind . FILTER(isIRI(?term)) }\n");
    let term = "http://purl.obolibrary.org/obo/TINY_0000001";
    write(&ont.join("imports/ro_terms.txt"), &format!("{term}\n"));
    for mirror in ["mirror/ro.owl", "mirror/merged.owl"] {
        let text = format!("Ontology(<http://purl.obolibrary.org/obo/ro.owl>\nDeclaration(Class(<{term}>))\n)\n");
        write(&ont.join(mirror), &text);
    }
    for (merging, module, kept) in
        [("", "imports/ro_import.owl", true), ("  use_base_merging: true\n", "imports/merged_import.owl", false)]
    {
        write(
            &root.join("owlmake.yaml"),
            &format!(
                "id: tiny\nimport_group:\n{merging}  exclude_iri_patterns: [\"<http://purl.obolibrary.org/obo/TINY_*>\"]\n  \
                 products:\n  - id: ro\n"
            ),
        );
        let om = |args: &[&str]| {
            let out = bin().args(["make", module, "MIR=false"]).args(args).arg("-C").arg(&ont).output().unwrap();
            assert!(out.status.success(), "{module}:\n{}", String::from_utf8_lossy(&out.stderr));
            String::from_utf8_lossy(&out.stdout).to_string()
        };
        let said = om(&["-n"]);
        assert_eq!(!said.contains("TINY_*"), kept, "what a dry run says of `{module}`:\n{said}");
        om(&[]);
        let made = std::fs::read_to_string(ont.join(module)).unwrap();
        assert_eq!(made.contains("TINY_0000001"), kept, "`{module}`:\n{made}");
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// A release artefact may have the version in its name, which a plan states with a reference
/// (`tiny_table_{version}.csv`). A run asks for it by the name it has under the run's
/// version, alone or beside another, and a release makes it with the rest.
#[test]
fn a_release_artefact_named_with_the_version_is_made_by_that_name() {
    let root = scratch("artefact_named_with_the_version");
    let ont = root.join("src/ontology");
    write(
        &ont.join("tiny-edit.owl"),
        "Ontology(<http://purl.obolibrary.org/obo/tiny.owl>\n\
         Declaration(Class(<http://purl.obolibrary.org/obo/TINY_0000001>))\n)\n",
    );
    write(
        &root.join("owlmake.yaml"),
        "id: tiny\nrelease_artefacts: [base]\nexport_formats: [owl]\ntargets:\n\
         - {target: all_assets, needs: [\"tiny_table_{version}.csv\"], extends: true}\n\
         - target: tiny_table_{version}.csv\n  input: tiny-base.owl\n  \
         needs: [tiny-base.owl]\n  steps:\n  \
         - {op: owlmake-cli, command: export, args: [--input, tiny-base.owl, --header, ID, --export, \"tiny_table_{version}.csv\"]}\n  \
         artefact: true\n",
    );
    let table = |version: &str| ont.join(format!("tiny_table_{version}.csv"));
    let om = |goals: &[&str], version: &str| {
        let version = format!("VERSION={version}");
        let out = bin().arg("make").args(goals).args([version.as_str(), "-C"]).arg(&ont).output().unwrap();
        assert!(out.status.success(), "{goals:?}:\n{}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).to_string()
    };
    let said = om(&["-n", "prepare_release"], "2026-01-03");
    assert!(said.contains("--export tiny_table_2026-01-03.csv"), "a release makes it:\n{said}");
    for (version, goals) in
        [("2026-01-01", vec!["tiny_table_2026-01-01.csv"]), ("2026-01-02", vec!["tiny.owl", "tiny_table_2026-01-02.csv"])]
    {
        om(&goals, version);
        let made = std::fs::read_to_string(table(version)).unwrap_or_default();
        assert!(made.contains("TINY:0000001") || made.contains("TINY_0000001"), "{goals:?} wrote {made:?}");
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// The templates of the patterns are files a build may make: the standard build of ODK 1.7
/// downloads those its `external.txt` lists under `MIR=true`, and makes the modules of what it
/// downloaded. So does a run that asks for the definitions, or for the prototype of the
/// patterns, and nothing else, for the templates no table fills in too. Under `MIR=false` the
/// ones there are stand.
#[test]
fn the_templates_a_build_downloads_are_made_before_the_modules() {
    const TEMPLATE: &str = "pattern_name: part_of_x\n\
         pattern_iri: http://purl.obolibrary.org/obo/cl/patterns/part_of_x.yaml\n\
         classes:\n  cell: CL:0000000\n\
         relations:\n  part_of: BFO:0000050\n\
         vars:\n  part: \"'cell'\"\n\
         name:\n  text: \"%s cell, as downloaded\"\n  vars: [part]\n\
         equivalentTo:\n  text: \"'cell' and ('part_of' some %s)\"\n  vars: [part]\n";
    let root = scratch("templates_downloaded");
    let ont = root.join("src/ontology");
    pattern_fixture(&root, "http://127.0.0.1:9/uberon.owl");
    let from = format!("http://127.0.0.1:{}", serve(TEMPLATE));
    let templates = root.join("src/patterns/dosdp-patterns");
    write(&templates.join("external.txt"), &format!("{from}/part_of_x.yaml\n{from}/not_used.yaml\n"));
    let stated = std::fs::read_to_string(root.join("owlmake.yaml")).unwrap();
    std::fs::write(root.join("owlmake.yaml"), format!("standard_build: odk-1.7\n{stated}")).unwrap();
    let as_it_was = TEMPLATE.replace(", as downloaded", "");
    for product in ["definitions.owl", "pattern.owl"] {
        for (mirrors, downloaded) in [("MIR=false", false), ("MIR=true", true)] {
            for template in ["part_of_x.yaml", "not_used.yaml"] {
                write(&templates.join(template), &as_it_was);
            }
            // What says when each was last downloaded.
            let _ = std::fs::remove_dir_all(ont.join("tmp"));
            let goal = format!("../patterns/{product}");
            let out = bin().args(["make", "-B", &goal, "IMP=false", mirrors, "-C"]).arg(&ont).output().unwrap();
            let said = String::from_utf8_lossy(&out.stderr);
            assert!(out.status.success(), "{product}, {mirrors}:\n{said}");
            let made = std::fs::read_to_string(root.join("src/patterns").join(product)).unwrap();
            assert_eq!(made.contains("cell, as downloaded"), downloaded, "{product}, {mirrors}:\n{said}\n{made}");
            let unused = std::fs::read_to_string(templates.join("not_used.yaml")).unwrap();
            assert_eq!(unused == TEMPLATE, downloaded, "{product}, {mirrors}: a template no table fills in\n{said}");
        }
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// The pattern definitions are made for an artefact that needs them. A mapping set that is
/// released, asked for by name, is made from the ontology it is read out of, and the
/// definitions of the repository stay as they are.
#[test]
fn an_artefact_that_needs_no_definitions_is_made_without_them() {
    let root = scratch("artefact_without_definitions");
    let ont = root.join("src/ontology");
    pattern_fixture(&root, "http://127.0.0.1:9/uberon.owl");
    let stated = std::fs::read_to_string(root.join("owlmake.yaml")).unwrap();
    let mappings = "use_mappings: true\nsssom_mappingset_group:\n  products:\n  - {id: cl, maintenance: manual, release_mappings: true}\n";
    write(&root.join("src/mappings/cl.sssom.tsv"), "subject_id\tpredicate_id\tobject_id\n");
    std::fs::write(root.join("owlmake.yaml"), format!("{stated}{mappings}")).unwrap();
    let definitions = root.join("src/patterns/definitions.owl");
    let om = |goal: &str| {
        let out = bin().args(["make", goal, "IMP=false", "-C"]).arg(&ont).output().unwrap();
        assert!(out.status.success(), "{goal}:\n{}", String::from_utf8_lossy(&out.stderr));
    };
    om("../mappings/cl.sssom.tsv");
    assert!(!definitions.exists(), "a mapping set was asked for, and the definitions were made");
    om("cl-base.owl");
    assert!(definitions.is_file(), "the base artefact needs the definitions");
    let _ = std::fs::remove_dir_all(&root);
}

/// The rule for the pattern definitions may merge more than the modules owlmake generates: ZP's
/// merges the labels of the patterns its classes match, made on the way from modules in a
/// folder of their own, which that folder's rules make. Each is made first and merged, and the
/// definitions are made again where one is newer.
#[test]
fn what_else_the_pattern_definitions_are_merged_of_is_made_and_merged() {
    let root = scratch("definitions_merged_with_more");
    let ont = root.join("src/ontology");
    pattern_fixture(&root, "http://127.0.0.1:9/uberon.owl");
    std::fs::remove_file(root.join("owlmake.yaml")).unwrap();
    write(
        &ont.join("Makefile"),
        "SRC = cl-edit.owl\nPATTERNDIR = ../patterns\n\
         TABLES = $(wildcard $(PATTERNDIR)/data/default/*.tsv)\n\
         MODULES = $(TABLES:%.tsv=%.ofn)\n\
         FOUND = $(patsubst %.tsv,%.ofn,$(wildcard $(PATTERNDIR)/data/found/*.tsv))\n\
         cl.owl: $(SRC) $(PATTERNDIR)/definitions.owl\n\
         \trobot merge $(addprefix -i ,$^) -o $@\n\
         $(MODULES): $(SRC) $(TABLES)\n\
         \tdosdp-tools generate --infile=$(PATTERNDIR)/data/default --template=$(PATTERNDIR)/dosdp-patterns \
         --batch-patterns=\"$(notdir $(TABLES:%.tsv=%))\" --ontology=$< --obo-prefixes=true --outfile=$(PATTERNDIR)/data/default\n\
         $(PATTERNDIR)/data/found/%.ofn: $(PATTERNDIR)/data/found/%.tsv\n\
         \trobot template --prefix 'X: http://x.org/' --template $< -o $@\n\
         tmp/found.owl: $(FOUND)\n\
         \tmkdir -p tmp && robot merge $(addprefix -i ,$^) -o $@\n\
         $(PATTERNDIR)/definitions.owl: $(MODULES) tmp/found.owl\n\
         \trobot merge $(addprefix -i ,$^) annotate --ontology-iri http://x.org/definitions.owl -o definitions.ofn && \
         mv definitions.ofn $@\n",
    );
    let table = root.join("src/patterns/data/found/labels.tsv");
    write(&table, "ID\tLabel\nID\tLABEL\nX:1\tfound first\n");
    let om = |args: &[&str]| {
        let out = bin().arg("make").args(args).arg("-C").arg(&ont).output().unwrap();
        assert!(out.status.success(), "{args:?}:\n{}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    om(&["--regenerate", "--plan-only"]);
    std::fs::remove_file(ont.join("Makefile")).unwrap();
    let definitions = root.join("src/patterns/definitions.owl");
    let said = om(&["-n", "../patterns/definitions.owl"]);
    assert!(said.contains("--input tmp/found.owl"), "the dry run merges the modules alone:\n{said}");
    assert!(!definitions.exists(), "a dry run made the definitions");
    om(&["../patterns/definitions.owl"]);
    let made = std::fs::read_to_string(&definitions).unwrap();
    assert!(made.contains("CL_1000001") && made.contains("found first"), "{made}");
    write(&table, "ID\tLabel\nID\tLABEL\nX:1\tfound later\n");
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
    std::fs::File::options().append(true).open(&table).unwrap().set_modified(later).unwrap();
    om(&["../patterns/definitions.owl"]);
    let made = std::fs::read_to_string(&definitions).unwrap();
    assert!(made.contains("CL_1000001") && made.contains("found later") && !made.contains("found first"), "{made}");
    let _ = std::fs::remove_dir_all(&root);
}

/// The address of a download may be a word that says it is to be given one
/// (`TEMPLATE_URL = NO_TEMPLATE_URL_PROVIDED`, MAxO's). The run gives it, with the scheme or
/// without, as wget takes either; a run that gives none is told by the word that no such
/// host is there.
#[test]
fn a_run_gives_the_address_a_download_has_a_word_for() {
    let root = scratch("address_of_the_run");
    write(
        &root.join("Makefile"),
        "TEMPLATE_URL = NO_TEMPLATE_URL_PROVIDED\nmerged.txt: template.tsv\n\tcat $< > $@\n\
         template.tsv:\n\twget \"$(TEMPLATE_URL)\" -O $@\n",
    );
    let om = |args: &[&str]| bin().arg("make").args(args).current_dir(&root).output().unwrap();
    assert!(om(&["--regenerate", "--plan-only"]).status.success());
    std::fs::remove_file(root.join("Makefile")).unwrap();
    let there = format!("127.0.0.1:{}/a.tsv", serve("a template\n"));
    for given in [format!("TEMPLATE_URL=http://{there}"), format!("TEMPLATE_URL={there}")] {
        let out = om(&["merged.txt", &given]);
        assert!(out.status.success(), "{given}:\n{}", String::from_utf8_lossy(&out.stderr));
        assert_eq!(std::fs::read_to_string(root.join("merged.txt")).unwrap(), "a template\n", "{given}");
        ["merged.txt", "template.tsv"].iter().for_each(|file| std::fs::remove_file(root.join(file)).unwrap());
    }
    assert!(om(&["-n", "merged.txt"]).status.success(), "a dry run downloads nothing");
    let none = om(&["merged.txt"]);
    let said = String::from_utf8_lossy(&none.stderr);
    assert!(!none.status.success() && said.contains("NO_TEMPLATE_URL_PROVIDED"), "{said}");
    assert!(!root.join("template.tsv").exists(), "a download that failed left a file");
    let _ = std::fs::remove_dir_all(&root);
}

/// A rule may have its target made in every run by needing a phony name that nothing makes
/// (`.PHONY: .FORCE`). So may the rule of the pattern modules.
#[test]
fn a_phony_name_nothing_makes_has_the_pattern_modules_made_in_every_run() {
    let root = scratch("modules_made_in_every_run");
    let ont = root.join("src/ontology");
    pattern_fixture(&root, "http://127.0.0.1:9/uberon.owl");
    std::fs::remove_file(root.join("owlmake.yaml")).unwrap();
    write(
        &ont.join("Makefile"),
        "PATTERNDIR = ../patterns\n.PHONY: .FORCE\nhello:\n\techo hello\n\
         $(PATTERNDIR)/definitions.owl: $(PATTERNDIR)/data/default/part_of_x.ofn\n\
         \trobot merge $(addprefix -i , $^) -o $@\n\
         $(PATTERNDIR)/data/default/%.ofn: $(PATTERNDIR)/data/default/%.tsv $(PATTERNDIR)/dosdp-patterns/%.yaml cl-edit.owl .FORCE\n\
         \tdosdp-tools generate --infile=$< --template=$(PATTERNDIR)/dosdp-patterns/$*.yaml --ontology=cl-edit.owl \
         --obo-prefixes=true --outfile=$@\n",
    );
    let om = |args: &[&str]| {
        let out = bin().arg("make").args(args).arg("-C").arg(&ont).output().unwrap();
        assert!(out.status.success(), "{args:?}:\n{}", String::from_utf8_lossy(&out.stderr));
    };
    om(&["--regenerate", "--plan-only"]);
    std::fs::remove_file(ont.join("Makefile")).unwrap();
    let module = root.join("src/patterns/data/default/part_of_x.ofn");
    let made = || std::fs::metadata(&module).unwrap().modified().unwrap();
    om(&["../patterns/definitions.owl"]);
    let first = made();
    om(&["../patterns/definitions.owl"]);
    assert!(made() > first, "the module was not made again");
    let _ = std::fs::remove_dir_all(&root);
}

/// A release artefact may be asked for in short, by what it is or by its format (`base`,
/// `json`). A target of the repository's own that is called so is that target, as in GENO,
/// which has one called `json`.
#[test]
fn a_target_called_as_an_artefact_is_in_short_is_that_target() {
    let root = scratch("target_called_as_a_format");
    let ont = root.join("src/ontology");
    write(&ont.join("tiny-edit.owl"), "Ontology(<http://purl.obolibrary.org/obo/tiny.owl>)\n");
    write(&root.join("src/sparql/terms.sparql"), "SELECT ?term WHERE { ?term a ?kind }\n");
    let om = |goal: &str| {
        let out = bin().args(["make", goal, "IMP=false", "MIR=false", "-C"]).arg(&ont).output().unwrap();
        assert!(out.status.success(), "{goal}:\n{}", String::from_utf8_lossy(&out.stderr));
    };
    let options = "id: tiny\nrelease_artefacts: [base]\nexport_formats: [owl, json]\n";
    let own = "targets:\n- target: json\n  steps:\n  - {op: print, message: own, dst: out.txt}\n";
    write(&root.join("owlmake.yaml"), &format!("{options}{own}"));
    om("json");
    assert_eq!(std::fs::read_to_string(ont.join("out.txt")).unwrap(), "own\n");
    assert!(!ont.join("tiny.json").exists(), "a release artefact was made in place of the target asked for");
    write(&root.join("owlmake.yaml"), options);
    om("json");
    assert!(ont.join("tiny.json").is_file(), "with no target of that name it is the artefact");
    let _ = std::fs::remove_dir_all(&root);
}

/// The recipe of a mirror, or of a module, may ask a switch whether to do anything
/// (`if [ $(IMP_LARGE) = true ]; then …; fi`), and does nothing in a run that turns it off:
/// a mirror that is not there is no failure, and a module stays as it was, there or not. The
/// mirror is never put in its place. Each run is what GNU Make 4.3 makes of the line.
#[test]
fn a_recipe_that_asks_a_switch_leaves_the_mirror_and_the_module_alone() {
    let repository = |name: &str, module: bool, mirror: bool| {
        let root = scratch(name);
        std::fs::create_dir_all(root.join(".git")).unwrap();
        let ont = root.join("src/ontology");
        write(&ont.join("x-edit.owl"), "Ontology(<http://x/x>)\n");
        write(&ont.join("x-odk.yaml"), "id: x\nimport_group:\n  products:\n    - {id: pr, is_large: true}\n    - {id: go}\n");
        let upstream = "Prefix(:=<http://x/>)\nOntology(<http://x/pr> Declaration(Class(:A)) Declaration(Class(:B)) \
                        Declaration(Class(:Unrelated)) SubClassOf(:A :B))\n";
        write(&ont.join("up/pr.ofn"), upstream);
        write(&ont.join("tmp/README"), "");
        write(&ont.join("mirror/README"), "");
        for id in ["pr", "go"] {
            write(&ont.join(format!("imports/{id}_terms.txt")), "http://x/A\n");
        }
        if module {
            write(&ont.join("imports/pr_import.owl"), "as it was\n");
        }
        if mirror {
            write(&ont.join("mirror/pr.owl"), upstream);
        }
        write(
            &ont.join("Makefile"),
            "IMP = true # imports\nMIR = true\nIMP_LARGE = true\nROBOT = robot\n\
             .PHONY: all mirror-pr mirror-go\nall: imports/pr_import.owl\n\
             mirror-pr:\n\tif [ $(MIR) = true ] && [ $(IMP) = true ] && [ $(IMP_LARGE) = true ]; then \
             $(ROBOT) convert -i up/pr.ofn -o $@.tmp.owl && mv $@.tmp.owl tmp/$@.owl; fi\n\
             mirror-go:\n\tif [ $(MIR) = true ] && [ $(IMP) = true ]; then \
             $(ROBOT) convert -i up/pr.ofn -o $@.tmp.owl && mv $@.tmp.owl tmp/$@.owl; fi\n\
             mirror/%.owl: mirror-%\n\tif [ $(IMP) = true ] && [ -f tmp/mirror-$*.owl ]; then cp tmp/mirror-$*.owl $@; fi\n\
             .PRECIOUS: mirror/%.owl\n\
             imports/pr_import.owl: mirror/pr.owl imports/pr_terms.txt\n\tif [ $(IMP) = true ] && [ $(IMP_LARGE) = true ]; then \
             $(ROBOT) extract -i $< -T imports/pr_terms.txt --force true --method BOT convert --format ofn --output $@; fi\n\
             imports/%_import.owl: mirror/%.owl imports/%_terms.txt\n\tif [ $(IMP) = true ]; then \
             $(ROBOT) extract -i $< -T imports/$*_terms.txt --force true --method BOT convert --format ofn --output $@; fi\n",
        );
        root
    };
    // What each file is after the run: not there, as it was, the module, or the whole mirror.
    let state = |file: PathBuf| match std::fs::read_to_string(file) {
        Err(_) => "none",
        Ok(text) if text == "as it was\n" => "old",
        Ok(text) if text.contains("Unrelated") => "all of it",
        Ok(text) if text.contains("http://x/A") || text.contains(":A") => "module",
        Ok(_) => "something else",
    };
    let runs = [
        ("all", "module", "all of it", "none"),
        ("all IMP_LARGE=false", "old", "none", "none"),
        ("-B all IMP_LARGE=false", "old", "none", "none"),
        ("mirror/pr.owl IMP_LARGE=false", "old", "none", "none"),
        ("all IMP=false", "old", "none", "none"),
        ("imports/go_import.owl IMP_LARGE=false", "old", "none", "module"),
        ("imports/go_import.owl IMP=false", "old", "none", "none"),
    ];
    let om = |root: &Path, line: &str| {
        let out = bin().arg("make").args(line.split(' ')).arg("-C").arg(root.join("src/ontology")).output().unwrap();
        (out.status.success(), String::from_utf8_lossy(&out.stderr).into_owned())
    };
    let planned = repository("recipe_that_asks_a_switch_planned", false, false);
    let (ok, said) = om(&planned, "--regenerate --plan-only");
    assert!(ok, "{said}");
    for (module, mirror) in [(false, false), (true, false), (false, true)] {
        for (line, pr, of_pr, go) in runs {
            let root = repository("recipe_that_asks_a_switch", module, mirror);
            let ont = root.join("src/ontology");
            for file in ["Makefile", "x-odk.yaml"] {
                std::fs::remove_file(ont.join(file)).unwrap();
            }
            std::fs::copy(planned.join("owlmake.yaml"), root.join("owlmake.yaml")).unwrap();
            let expected = [
                if pr == "old" && !module { "none" } else { pr },
                if of_pr == "none" && mirror { "all of it" } else { of_pr },
                go,
            ];
            let (ok, said) = om(&root, line);
            let made = ["imports/pr_import.owl", "mirror/pr.owl", "imports/go_import.owl"].map(|f| state(ont.join(f)));
            assert!(ok && made == expected, "`{line}`, module {module}, mirror {mirror}: {made:?}, not {expected:?}\n{said}");
            let _ = std::fs::remove_dir_all(&root);
        }
    }
    let _ = std::fs::remove_dir_all(&planned);
}

/// A build of pattern targets alone makes nothing by itself, and its plan is written and said
/// like any other. A run that names no target has none to make.
#[test]
fn a_plan_of_pattern_targets_alone_is_written() {
    let root = scratch("pattern_targets_alone");
    write(&root.join("a.y"), "a\n");
    write(&root.join("Makefile"), "%.x: %.y\n\tcat $< > $@\n");
    let written = bin().current_dir(&root).args(["make", "--regenerate", "--plan-only"]).output().unwrap();
    let said = String::from_utf8_lossy(&written.stderr).into_owned();
    assert_eq!(written.status.code(), Some(0), "{said}");
    std::fs::remove_file(root.join("Makefile")).unwrap();
    let run = |args: &[&str]| bin().current_dir(&root).arg("make").args(args).output().unwrap();
    assert_eq!(run(&["--plan-only"]).status.code(), Some(0));
    let named = run(&["a.x"]);
    assert_eq!(named.status.code(), Some(0), "{}", String::from_utf8_lossy(&named.stderr));
    assert_eq!(std::fs::read_to_string(root.join("a.x")).unwrap(), "a\n");
    let none = run(&[]);
    assert_eq!(none.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&none.stderr).contains("names no default targets"));
    let _ = std::fs::remove_dir_all(&root);
}

/// The names of a release are targets of a build that states them, and of no other. In a
/// repository whose Makefile has neither `all` nor `prepare_release`, every way to ask for
/// one is refused by the name that was asked for, and makes nothing. A build that has
/// `prepare_release` alone has no `prepare_release_fast`.
#[test]
fn the_names_of_a_release_are_refused_where_the_plan_has_none() {
    let root = scratch("names-of-a-release");
    let ont = root.join("src/ontology");
    write(
        &ont.join("x-edit.ofn"),
        "Prefix(owl:=<http://www.w3.org/2002/07/owl#>)\nOntology(<http://example.org/x.owl>\n\
         Declaration(Class(<http://example.org/X_1>)))\n",
    );
    let makefile = "ONT = x\nrelease: x.owl\n.PHONY: release\nx.owl: x-edit.ofn\n\trobot convert -i $< -o $@\n";
    let om = |args: &[&str]| bin().args(args).current_dir(&ont).output().unwrap();
    let refused = |args: &[&str], name: &str| {
        let ran = om(args);
        let said = String::from_utf8_lossy(&ran.stderr).into_owned();
        assert!(!ran.status.success(), "{args:?} went to its end:\n{said}");
        assert!(said.contains(&format!("no rule to make target `{name}`")), "{args:?}: {said}");
        assert!(!ont.join("x.owl").exists() && !root.join("x.owl").exists(), "{args:?} made a file");
    };
    let every_way = |names: &[&str]| {
        for name in names {
            refused(&["make", name], name);
            refused(&["make", "-n", name], name);
            // `om prepare_release` and `om prepare-release` are one command of its own.
            let asked = if *name == "prepare-release" { "prepare_release" } else { name };
            refused(&[name], asked);
        }
    };
    let names = ["all", "prepare_release", "prepare-release", "prepare_release_fast", "prepare-release-fast"];

    write(&ont.join("Makefile"), makefile);
    every_way(&names);
    let planned = om(&["make", "--regenerate", "--plan-only"]);
    assert!(planned.status.success(), "{}", String::from_utf8_lossy(&planned.stderr));
    std::fs::remove_file(ont.join("Makefile")).unwrap();
    every_way(&names);

    let both = format!("{makefile}prepare_release: x.owl\n\tcp x.owl ../..\n.PHONY: prepare_release\n");
    write(&ont.join("Makefile"), &both);
    let planned = om(&["make", "--regenerate", "--plan-only"]);
    assert!(planned.status.success(), "{}", String::from_utf8_lossy(&planned.stderr));
    std::fs::remove_file(ont.join("Makefile")).unwrap();
    every_way(&["all", "prepare_release_fast", "prepare-release-fast"]);
    let built = om(&["prepare-release"]);
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    assert!(root.join("x.owl").exists() && ont.join("x.owl").exists());
}

/// What needs a target that failed fails with it, whichever path of the run comes to it
/// next, and is not made of the file an earlier run left: a mirror, one a phony name
/// fetches, one that needs the mirror of another import or a file that failed, and a check
/// of a roll-up. Under `-k` whatever else a target needs is made all the same. The recipes
/// that run, and the status of the run, are those of GNU Make 4.3, with one job and with
/// four.
#[test]
fn what_needs_a_failed_target_fails_on_every_path() {
    let makefile = "MIR = true\n\
                    IMPORTS = a b c d\n\
                    all: a1.txt a2.txt imports/a_import.owl\n\
                    .PHONY: all mirror-b chk ok qc wrap\n\
                    mirror/a.owl: a.src\n\techo a >> log.txt\n\tfalse\n\
                    mirror-b:\n\techo b >> log.txt\n\tfalse\n\
                    mirror/b.owl: mirror-b\n\tif [ -f tmp/mirror-b.owl ]; then cp tmp/mirror-b.owl $@; fi\n\
                    mirror/c.owl: bad.txt good.txt\n\techo c >> log.txt\n\
                    mirror/d.owl: d.src mirror/a.owl\n\techo d >> log.txt\n\
                    bad.txt: a.src\n\techo bad >> log.txt\n\tfalse\n\
                    good.txt: a.src\n\techo good >> log.txt\n\
                    imports/a_import.owl: mirror/a.owl\n\techo A >> log.txt\n\
                    imports/b_import.owl: mirror/b.owl\n\techo B >> log.txt\n\
                    imports/d_import.owl: mirror/d.owl\n\techo D >> log.txt\n\
                    imports/c_import.owl: mirror/c.owl\n\techo C >> log.txt\n\
                    a1.txt a2.txt: mirror/a.owl\n\techo $@ >> log.txt\n\
                    b1.txt b2.txt: mirror/b.owl\n\techo $@ >> log.txt\n\
                    d1.txt: mirror/d.owl\n\techo $@ >> log.txt\n\
                    c1.txt: mirror/c.owl\n\techo $@ >> log.txt\n\
                    chk:\n\techo chk >> log.txt\n\tfalse\n\
                    ok:\n\techo ok >> log.txt\n\
                    qc: chk ok\n\t@echo finished\n\
                    wrap: qc\n\techo wrap >> log.txt\n\
                    x.owl: mirror/a.owl\n\techo x >> log.txt\n\
                    y.txt: chk\n\techo y >> log.txt\n";
    let runs: [(&[&str], &str); 21] = [
        (&["d1.txt", "a1.txt"], "a"),
        (&["a1.txt", "d1.txt", "imports/d_import.owl"], "a"),
        (&["mirror/d.owl", "d1.txt"], "a"),
        (&["a1.txt", "a2.txt"], "a"),
        (&["a1.txt", "imports/a_import.owl"], "a"),
        (&["imports/a_import.owl", "a1.txt"], "a"),
        (&["mirror/a.owl", "a1.txt"], "a"),
        (&["mirror/a.owl", "mirror/a.owl", "a2.txt"], "a"),
        (&["x.owl", "a1.txt", "imports/a_import.owl"], "a"),
        (&["all", "x.owl"], "a"),
        (&["b1.txt", "b2.txt"], "b"),
        (&["mirror-b", "b1.txt", "imports/b_import.owl"], "b"),
        (&["mirror/b.owl", "b1.txt"], "b"),
        (&["mirror/b.owl", "mirror-b"], "b"),
        (&["imports/b_import.owl", "b1.txt"], "b"),
        (&["c1.txt", "imports/c_import.owl"], "bad good"),
        (&["chk", "qc", "wrap"], "chk ok"),
        (&["qc", "wrap"], "chk ok"),
        (&["wrap", "qc"], "chk ok"),
        (&["y.txt", "wrap"], "chk ok"),
        (&[], "a"),
    ];
    let laid = scratch("failed_on_every_path");
    write(&laid.join("Makefile"), makefile);
    let out = bin().args(["make", "--plan-only", "--regenerate", "-C"]).arg(&laid).output().unwrap();
    assert!(out.status.success(), "the build did not plan:\n{}", String::from_utf8_lossy(&out.stderr));
    std::fs::remove_file(laid.join("Makefile")).unwrap();
    // The mirrors and the modules of an earlier run, which are older than the sources.
    for id in ["a", "b", "c", "d"] {
        write(&laid.join(format!("mirror/{id}.owl")), "");
        write(&laid.join(format!("imports/{id}_import.owl")), "");
    }
    write(&laid.join("tmp/.keep"), "");
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
    let ran = |args: &[&str], jobs: &str| {
        let root = scratch(&format!("failed_on_every_path-{}{jobs}", args.join("-").replace('/', "_")));
        copy_tree(&laid, &root);
        dated(&root, old);
        ["a.src", "d.src"].iter().for_each(|name| write(&root.join(name), ""));
        let out = bin().args(["make", "-k", jobs]).args(args).arg("-C").arg(&root).output().unwrap();
        let log = std::fs::read_to_string(root.join("log.txt")).unwrap_or_default();
        let mut log: Vec<&str> = log.lines().collect();
        log.sort();
        let said = String::from_utf8_lossy(&out.stderr).into_owned();
        let _ = std::fs::remove_dir_all(&root);
        (out.status.success(), log.join(" "), said)
    };
    let ran = &ran;
    std::thread::scope(|threads| {
        for some in runs.chunks(6) {
            threads.spawn(move || {
                for (args, made) in some {
                    for jobs in ["-j1", "-j4"] {
                        let (ok, log, said) = ran(args, jobs);
                        assert_eq!((ok, log.as_str()), (false, *made), "om make -k {jobs} {}:\n{said}", args.join(" "));
                    }
                }
            });
        }
    });
}

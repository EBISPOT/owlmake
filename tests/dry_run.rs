//! `om make -n`: what a build would do, printed and not done.
//!
//! What GNU Make says of the same build is what `tests/plan_time.rs` holds a dry run
//! to, over every fixture there: by what the lines do, however each is written. Here are the
//! ones held to it word for word, and what owlmake makes by its own engines, which a
//! recipe stands for and does not state, and what a dry run is to the runs around it.

mod scratch;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn scratch(name: &str) -> PathBuf {
    let dir = scratch::dir().join(name);
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn om(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_om")).args(args).current_dir(dir).env("OWLMAKE_TIMESTAMPS", "0").output().unwrap()
}

fn out(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn err(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

/// Every file and folder under `dir`, with when each file was written.
fn tree(dir: &Path) -> Vec<(PathBuf, Option<std::time::SystemTime>)> {
    let mut found = Vec::new();
    let mut folders = vec![dir.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap().flatten() {
            let path = entry.path();
            let written = entry.metadata().ok().filter(|m| m.is_file()).and_then(|m| m.modified().ok());
            if path.is_dir() {
                folders.push(path.clone());
            }
            found.push((path, written));
        }
    }
    found.sort();
    found
}

/// Run `om make -n ARGS` in `dir`, which it leaves as it was, and give what it printed.
fn dry_run(dir: &Path, args: &[&str]) -> String {
    let root = dir.ancestors().find(|d| d.join("owlmake.yaml").is_file()).unwrap_or(dir);
    let before = tree(root);
    let said = om(dir, &[&["make", "-n"], args].concat());
    assert!(said.status.success(), "om make -n {args:?}:\n{}{}", out(&said), err(&said));
    assert_eq!(tree(root), before, "om make -n {args:?} changed the tree\n{}{}", out(&said), err(&said));
    out(&said)
}

/// Move an ODK fixture's build out of the tree, once its plan file is written: the
/// repository a dry run is of holds the file alone.
fn odk_repository(test: &str, name: &str, id: &str) -> PathBuf {
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/odk-1.6.1").join(name);
    let root = scratch(test);
    let ont = root.join("src/ontology");
    write(&ont.join(format!("{id}-edit.owl")), &format!("Ontology(<http://purl.obolibrary.org/obo/{id}.owl>)\n"));
    write(&ont.join(format!("{id}.Makefile")), "");
    std::fs::copy(from.join("Makefile"), ont.join("Makefile")).unwrap();
    std::fs::copy(from.join("config.yaml"), ont.join(format!("{id}-odk.yaml"))).unwrap();
    let planned = om(&ont, &["make", "--regenerate", "--plan-only"]);
    assert!(planned.status.success(), "{}", err(&planned));
    for file in ["Makefile".to_string(), format!("{id}.Makefile"), format!("{id}-odk.yaml")] {
        std::fs::remove_file(ont.join(file)).unwrap();
    }
    root
}

/// The pattern modules and the seed lists are made by owlmake's own engine, and are said
/// in the commands that make them: one `generate` for the tables of a folder, the
/// definitions merged from the modules, one `terms` for each table. A table that is no
/// newer than its module is not generated again.
#[test]
fn the_pattern_products_are_said_in_the_commands_that_make_them() {
    let root = odk_repository("pattern-products", "dosdp-default", "pats");
    let ont = root.join("src/ontology");
    for name in ["alpha", "beta"] {
        write(&root.join(format!("src/patterns/dosdp-patterns/{name}.yaml")), &format!("pattern_name: {name}\n"));
        write(&root.join(format!("src/patterns/data/default/{name}.tsv")), "defined_class\nX:1\n");
    }
    let said = dry_run(&ont, &["../patterns/definitions.owl", "tmp/seed.txt", "TODAY=2026-01-02"]);
    assert_eq!(
        said,
        "robot --catalog catalog-v001.xml convert --input pats-edit.owl --format ofn --output tmp/pats-preprocess.owl\n\
         dosdp-tools generate --catalog=catalog-v001.xml --infile=../patterns/data/default/ \
         --template=../patterns/dosdp-patterns --ontology=tmp/pats-preprocess.owl --obo-prefixes=true \
         --outfile=../patterns/data/default --batch-patterns=\"alpha beta\"\n\
         robot --catalog catalog-v001.xml merge --input ../patterns/data/default/alpha.ofn \
         --input ../patterns/data/default/beta.ofn annotate \
         --ontology-iri http://purl.obolibrary.org/obo/pats/patterns/definitions.owl \
         --version-iri http://purl.obolibrary.org/obo/pats/releases/2026-01-02/patterns/definitions.owl \
         --annotation owl:versionInfo 2026-01-02 --output ../patterns/definitions.owl\n\
         robot --catalog catalog-v001.xml remove --input tmp/pats-preprocess.owl --select imports --trim false merge \
         --input ../patterns/definitions.owl --output tmp/merged-pats-edit.ofn\n\
         robot --catalog catalog-v001.xml query --input tmp/merged-pats-edit.ofn --format --csv \
         --query ../sparql/terms.sparql tmp/pre_seed.txt\n\
         dosdp-tools terms --infile=../patterns/data/default/alpha.tsv \
         --template=../patterns/dosdp-patterns/alpha.yaml --obo-prefixes=true \
         --outfile=../patterns/data/default/alpha.txt\n\
         dosdp-tools terms --infile=../patterns/data/default/beta.tsv \
         --template=../patterns/dosdp-patterns/beta.yaml --obo-prefixes=true \
         --outfile=../patterns/data/default/beta.txt\n\
         dosdp-tools prototype --obo-prefixes=true --template=../patterns/dosdp-patterns \
         --outfile=../patterns/pattern.owl\n\
         robot --catalog catalog-v001.xml query --input ../patterns/pattern.owl --format csv --use-graphs true \
         --query ../sparql/terms.sparql tmp/pattern_owl_seed.txt\n\
         cat ../patterns/data/default/alpha.txt ../patterns/data/default/beta.txt tmp/pattern_owl_seed.txt | sort | \
         uniq > tmp/all_pattern_terms.txt\n\
         mkdir -p tmp\n\
         cat tmp/pre_seed.txt tmp/all_pattern_terms.txt | sort | uniq > tmp/seed.txt\n"
    );
}

/// Each pattern product is a goal of its own, said with what it is made from and no more.
/// A file of a product's name in another folder is no product.
#[test]
fn each_pattern_product_is_said_by_its_own_name() {
    let root = odk_repository("each-pattern-product", "dosdp-default", "pats");
    let ont = root.join("src/ontology");
    let prototype = "dosdp-tools prototype --obo-prefixes=true --template=../patterns/dosdp-patterns \
                     --outfile=../patterns/pattern.owl\n";
    let query = "robot --catalog catalog-v001.xml query --input ../patterns/pattern.owl --format csv --use-graphs true \
                 --query ../sparql/terms.sparql tmp/pattern_owl_seed.txt\n";
    let terms = "dosdp-tools terms --infile=../patterns/data/default/alpha.tsv \
                 --template=../patterns/dosdp-patterns/alpha.yaml --obo-prefixes=true \
                 --outfile=../patterns/data/default/alpha.txt\n";
    write(&root.join("src/patterns/dosdp-patterns/alpha.yaml"), "pattern_name: alpha\n");
    assert_eq!(dry_run(&ont, &["../patterns/pattern.owl"]), prototype);
    write(&root.join("src/patterns/data/default/alpha.tsv"), "defined_class\nX:1\n");
    assert_eq!(dry_run(&ont, &["../patterns/pattern.owl"]), prototype);
    assert_eq!(dry_run(&ont, &["tmp/pattern_owl_seed.txt"]), format!("{prototype}{query}"));
    assert_eq!(dry_run(&ont, &["../patterns/data/default/alpha.txt"]), terms);
    assert_eq!(
        dry_run(&ont, &["../patterns/data/default/alpha.ofn"]),
        "robot --catalog catalog-v001.xml convert --input pats-edit.owl --format ofn --output tmp/pats-preprocess.owl\n\
         dosdp-tools generate --catalog=catalog-v001.xml --infile=../patterns/data/default/ \
         --template=../patterns/dosdp-patterns --ontology=tmp/pats-preprocess.owl --obo-prefixes=true \
         --outfile=../patterns/data/default --batch-patterns=alpha\n"
    );
    assert_eq!(
        dry_run(&ont, &["tmp/all_pattern_terms.txt"]),
        format!(
            "{terms}{prototype}{query}cat ../patterns/data/default/alpha.txt tmp/pattern_owl_seed.txt | sort | uniq > \
             tmp/all_pattern_terms.txt\n"
        )
    );
    for elsewhere in ["pattern.owl", "reports/definitions.owl", "tmp/alpha.txt", "reports/all_pattern_terms.txt"] {
        let refused = om(&ont, &["make", "-n", elsewhere]);
        assert!(!refused.status.success(), "{elsewhere}: {}", out(&refused));
        assert_eq!(out(&refused), "", "{elsewhere}");
    }
    // Nor as what another target needs: nothing makes it, and nothing is said.
    let file = root.join("owlmake.yaml");
    let stated = std::fs::read_to_string(&file).unwrap();
    assert!(!stated.contains("\ntargets:"), "{stated}");
    for need in ["reports/definitions.owl", "tmp/alpha.ofn", "pattern.owl"] {
        let own = format!(
            "targets:\n- target: own.txt\n  needs: [{need}]\n  steps:\n  \
             - {{op: shell, command: touch own.txt}}\n"
        );
        write(&file, &format!("{stated}{own}"));
        let refused = om(&ont, &["make", "-n", "own.txt"]);
        assert_eq!(out(&refused), "", "{need}");
        let why = format!("own.txt: no rule to make target `{need}`, needed by `own.txt`");
        assert!(!refused.status.success() && err(&refused).contains(&why), "{need}: {}", err(&refused));
    }
}

const EMPTY: &str = "Ontology(<http://example.org/x.owl>)\n";

/// A repository whose imports are the ones `entries` states, and whose plan file is all
/// its build.
fn with_imports(name: &str, merged: bool, entries: &str) -> PathBuf {
    let root = scratch(name);
    let ont = root.join("src/ontology");
    write(&ont.join("x-edit.ofn"), EMPTY);
    write(&ont.join("terms/a.txt"), "http://example.org/a/A_1\n");
    write(&ont.join("terms/c.txt"), "http://example.org/c/C_1\n");
    let merging = "ontology_iri: http://example.org/x.owl\nuse_base_merging: true\nmerged_import: imports/merged_import.owl\n\
                   exclude_iri_patterns: [\"<http://example.org/BAD_*>\"]\n";
    write(
        &root.join("owlmake.yaml"),
        &format!(
            "use_builtin_rules: false\nid: x\nversion: '1'\nedit_file: x-edit.ofn\n{}imports:\n{entries}\
             refresh_groups:\n\
             - {{name: mirrors, flag: MIR, targets: [mirror/a.owl], default: keep}}\n\
             - {{name: imports, flag: IMP, targets: [imports/{}], default: keep}}\n",
            if merged { merging } else { "" },
            if merged { "merged_import.owl" } else { "a_import.owl" },
        ),
    );
    ont
}

/// A mirror that is a download is said as the download, one that has a recipe of its own
/// by that recipe and the copy that puts what it stages in place, and a module by its
/// pipeline over the mirror. What a run has said it would make is there for whatever
/// needs it after that, and is said once.
#[test]
fn a_mirror_and_the_module_cut_from_it_are_said_once_and_in_order() {
    let module = "  output: imports/a_import.owl\n\
                  \x20 steps:\n\
                  \x20 - {op: extract, method: BOT, term_files: [terms/a.txt]}\n\
                  \x20 - {op: annotate, ontology_iri: 'http://example.org/x/imports/a_import.owl'}\n";
    let ont = with_imports("download", false, &format!("- id: a\n  source: http://example.org/a.owl\n{module}"));
    let extract = "robot extract --input mirror/a.owl --method BOT --term-file terms/a.txt annotate \
                   --ontology-iri http://example.org/x/imports/a_import.owl --output imports/a_import.owl\n";
    assert_eq!(
        dry_run(&ont, &["mirror/a.owl", "imports/a_import.owl", "mirror/a.owl"]),
        format!("mkdir -p mirror\ncurl http://example.org/a.owl -o mirror/a.owl\n{extract}")
    );
    // A run that keeps the mirror that is there says the module alone.
    write(&ont.join("mirror/a.owl"), EMPTY);
    assert_eq!(dry_run(&ont, &["imports/a_import.owl"]), extract);

    let recipe = "  mirror_steps:\n\
                  \x20 - {op: fetch, url: 'http://example.org/a.owl', dst: tmp/a-download.owl, create_dirs: true}\n\
                  \x20 - {op: remove-terms, axioms: [external], base_iri: ['http://example.org/a/']}\n";
    let ont = with_imports("staged", false, &format!("- id: a\n  source: http://example.org/a.owl\n{module}{recipe}"));
    assert_eq!(
        dry_run(&ont, &["imports/a_import.owl"]),
        format!(
            "mkdir -p mirror\n\
             curl -L --create-dirs http://example.org/a.owl -o tmp/a-download.owl\n\
             robot remove --input tmp/a-download.owl --base-iri http://example.org/a/ --axioms external \
             --output tmp/mirror-a.owl\n\
             if ! cmp -s tmp/mirror-a.owl mirror/a.owl; then cp tmp/mirror-a.owl mirror/a.owl; fi\n{extract}"
        )
    );
}

/// The one module of a build that merges its imports is made by owlmake's own engine: it
/// is said as the merge of the mirrors, and of the module the repository holds of an
/// import nothing fetches, and what is done to them.
#[test]
fn the_merged_import_is_said_as_what_makes_it() {
    let entry = |id: &str, product: &str| {
        format!(
            "- id: {id}\n  source: http://example.org/{id}.owl\n  output: imports/{id}_import.owl\n\
             \x20 steps: [{{op: extract, method: BOT, term_files: [terms/{id}.txt]}}]\n\
             \x20 product: {{id: {id}, {product}}}\n"
        )
    };
    let entries = entry("a", "mirror_from: 'http://example.org/a.owl'") + &entry("c", "mirror_type: custom");
    let ont = with_imports("merged", true, &entries);
    write(&ont.join("imports/c_import.owl"), EMPTY);
    assert_eq!(
        dry_run(&ont, &["imports/merged_import.owl", "--rebuild", "imports"]),
        "mkdir -p mirror\n\
         curl http://example.org/a.owl -o mirror/a.owl\n\
         robot merge --input mirror/a.owl --input imports/c_import.owl extract --method BOT --term-file terms/a.txt \
         --term-file terms/c.txt remove --select \"<http://example.org/BAD_*>\" odk:normalize --subset-decls true \
         --synonym-decls true repair --invalid-references false --merge-axiom-annotations true annotate \
         --ontology-iri http://example.org/x/imports/merged_import.owl \
         --version-iri http://example.org/x/releases/1/imports/merged_import.owl --annotation owl:versionInfo 1 \
         convert --format ofn --output imports/merged_import.owl\n"
    );
    // One the run takes as new is left as it is, and what it is made from is said.
    assert_eq!(
        dry_run(&ont, &["-W", "imports/merged_import.owl", "imports/merged_import.owl"]),
        "mkdir -p mirror\ncurl http://example.org/a.owl -o mirror/a.owl\n"
    );
    // A term list nothing makes stops a dry run where it stops a build.
    std::fs::remove_file(ont.join("terms/a.txt")).unwrap();
    let stopped = om(&ont, &["make", "-n", "imports/merged_import.owl", "--rebuild", "imports"]);
    assert!(!stopped.status.success());
    assert!(
        err(&stopped).contains("no rule to make target `terms/a.txt`, needed by `imports/merged_import.owl`"),
        "{}",
        err(&stopped)
    );
}

/// A release is said to the last of it: the artefacts, each once. Once it is made a dry run
/// has nothing to say, and where a source is newer it says what a build makes again. A name
/// the plan has no target of is refused, as a build refuses it.
#[test]
fn a_dry_run_says_what_is_left_to_do() {
    let root = scratch("release");
    let ont = root.join("src/ontology");
    write(&ont.join("x-edit.ofn"), EMPTY);
    write(
        &root.join("owlmake.yaml"),
        "use_builtin_rules: false\n\
         id: x\n\
         version: '1'\n\
         edit_file: x-edit.ofn\n\
         default_targets: [x.owl, x.obo]\n\
         targets:\n\
         - target: x.owl\n\
         \x20 input: x-edit.ofn\n\
         \x20 needs: [x-edit.ofn]\n\
         \x20 steps: [{op: reason, reasoner: ELK}]\n\
         \x20 artefact: true\n\
         - target: x.obo\n\
         \x20 input: x.owl\n\
         \x20 needs: [x.owl]\n\
         \x20 steps: [{op: convert, format: obo, check: false}]\n\
         \x20 artefact: true\n",
    );
    let owl = "robot reason --input x-edit.ofn --reasoner ELK --output x.owl\n";
    let obo = "robot convert --input x.owl --format obo --check false --output x.obo\n";
    assert_eq!(dry_run(&ont, &[]), format!("{owl}{obo}"));
    let refused = om(&ont, &["make", "-n", "all"]);
    assert!(!refused.status.success());
    assert!(err(&refused).contains("no rule to make target `all`"), "{}", err(&refused));
    assert_eq!(out(&refused), "");
    assert_eq!(dry_run(&ont, &["x.obo"]), format!("{owl}{obo}"));

    let built = om(&ont, &["make", "x.obo"]);
    assert!(built.status.success(), "{}", err(&built));
    let said = om(&ont, &["make", "-n", "x.obo"]);
    assert_eq!(out(&said), "");
    assert!(err(&said).contains("make: `x.obo` is up to date"), "{}", err(&said));
    assert_eq!(dry_run(&ont, &["-B", "x.obo"]), format!("{owl}{obo}"));

    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(60);
    std::fs::File::open(ont.join("x-edit.ofn")).unwrap().set_modified(later).unwrap();
    assert_eq!(dry_run(&ont, &["x.obo"]), format!("{owl}{obo}"));
}

/// A build leaves in `--output-dir` a release file that is here and that it does not make
/// again. A dry run leaves nothing there.
#[test]
fn a_dry_run_leaves_nothing_in_the_output_directory() {
    let root = scratch("output_dir");
    let ont = root.join("src/ontology");
    write(&ont.join("x-edit.ofn"), EMPTY);
    write(&ont.join("x.owl"), EMPTY);
    write(
        &root.join("owlmake.yaml"),
        "use_builtin_rules: false\n\
         id: x\n\
         version: '1'\n\
         edit_file: x-edit.ofn\n\
         default_targets: [x.owl]\n\
         targets:\n\
         - target: x.owl\n\
         \x20 input: x-edit.ofn\n\
         \x20 needs: [x-edit.ofn]\n\
         \x20 steps: [{op: convert}]\n\
         \x20 when: [imports]\n\
         \x20 artefact: true\n",
    );
    let args = ["--keep", "imports", "x.owl", "--output-dir", "../../out"];
    assert_eq!(dry_run(&ont, &args), "");
    let built = om(&ont, &[&["make"], &args[..]].concat());
    assert!(built.status.success() && root.join("out/x.owl").is_file(), "{}", err(&built));
}

/// `-n` by each of its names, and handed down by the make that starts this one, which is
/// how a recipe's own makes come by it. It builds nothing, so it does not go with what
/// writes the plan file.
#[test]
fn a_dry_run_is_asked_for_as_make_is() {
    let dir = scratch("asked");
    write(&dir.join("in.txt"), "one\n");
    write(&dir.join("Makefile"), "out.txt: in.txt\n\tcp in.txt out.txt\n\t$(MAKE) more.txt\nmore.txt:\n\techo more > $@\n");
    let says = "cp in.txt out.txt\nmake more.txt\necho more > more.txt\n";
    for flag in ["-n", "--dry-run", "--just-print", "--recon", "-nk"] {
        let said = om(&dir, &["make", flag, "out.txt"]);
        assert_eq!((said.status.code(), out(&said).as_str()), (Some(0), says), "{flag}\n{}", err(&said));
    }
    let handed = Command::new(env!("CARGO_BIN_EXE_om"))
        .args(["make", "out.txt"])
        .env("MAKEFLAGS", "n")
        .current_dir(&dir)
        .output()
        .unwrap();
    assert_eq!(out(&handed), says, "{}", err(&handed));
    let refused = om(&dir, &["make", "-n", "--regenerate"]);
    assert!(!refused.status.success() && err(&refused).contains("--regenerate"), "{}", err(&refused));
    assert!(!dir.join("out.txt").exists() && !dir.join("more.txt").exists() && !dir.join("owlmake.yaml").exists());
}

/// A copy of what `tests/fixtures/plan-time/NAME` is a repository of, with its plan alone.
fn plan_time_repository(name: &str) -> PathBuf {
    let fixture = plan_time_fixture(name);
    let dir = scratch(name);
    std::fs::create_dir_all(&dir).unwrap();
    for file in std::fs::read_dir(fixture.join("tree")).unwrap().map(|entry| entry.unwrap().path()).filter(|path| path.is_file()) {
        std::fs::copy(&file, dir.join(file.file_name().unwrap())).unwrap();
    }
    let planned = om(&dir, &["make", "--regenerate", "--plan-only"]);
    assert!(planned.status.success(), "{name}: {}", err(&planned));
    std::fs::remove_file(dir.join("Makefile")).unwrap();
    dir
}

fn plan_time_fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/plan-time").join(name)
}

/// A line is said as `make -n` says it, word for word where the plan holds the line as it is
/// written: without the `@`, `-` or `+` it opens with, which a variable may give it, with the
/// `|| true` it ends with, and with what a make would do in its turn behind the line of that
/// make, where the line names it as `$(MAKE)` or opens with a `+`. A make named by the value
/// of another variable, or by its name, is said and not gone into. A line whose commands do
/// nothing, or nothing but print, is said as well.
#[test]
fn a_line_is_said_as_make_says_it() {
    for name in ["dry-run-of-marked-lines", "makes-a-dry-run-goes-into", "lines-that-only-print"] {
        let recorded = std::fs::read_to_string(plan_time_fixture(name).join("dry-run")).unwrap();
        let (status, make_says) = recorded.split_once('\n').unwrap();
        assert_eq!(status, "exit 0", "{name}");
        let dir = plan_time_repository(name);
        let goal = std::fs::read_to_string(plan_time_fixture(name).join("targets")).unwrap_or("out.txt".into());
        assert_eq!(dry_run(&dir, &[goal.trim()]), make_says, "{name}");
        // Of a make that the line names by its name there is no more to say.
        let run = om(&dir, &["make", "-n", goal.trim()]);
        assert!(!err(&run).contains("is not printed"), "{name}: {}", err(&run));
    }
}

/// A target whose recipe is nothing but makes that a dry run goes into is as those leave it:
/// they say what they would make. One whose recipe is a make it does not go into is taken for
/// made, as by any other line, so what needs it is said too.
#[test]
fn a_target_made_by_a_make_that_is_not_gone_into_is_taken_for_made() {
    for make in ["$(MAKE)", "make", "$(FAST)"] {
        let dir = scratch(&format!("not-gone-into-{}", make.trim_matches(['$', '(', ')'])));
        let makefile = format!(
            "FAST = $(MAKE) X=1\nout.txt: way.txt\n\tcp way.txt out.txt\nway.txt: in.txt\n\t{make} nothing\n\
             nothing:\n\t@echo nothing\n.PHONY: nothing\n"
        );
        write(&dir.join("Makefile"), &makefile);
        let start = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
        for (at, file) in ["way.txt", "out.txt", "in.txt"].iter().enumerate() {
            write(&dir.join(file), file);
            let when = start + std::time::Duration::from_secs(at as u64);
            std::fs::File::options().write(true).open(dir.join(file)).unwrap().set_modified(when).unwrap();
        }
        let of_make = Command::new("make").args(["-n", "--no-print-directory", "out.txt"]).env_remove("MAKEFLAGS").current_dir(&dir).output();
        let of_make = of_make.expect("running GNU Make, which this test compares a dry run with");
        assert_eq!(dry_run(&dir, &["out.txt"]), out(&of_make), "{make}\n{}", err(&of_make));
    }
}

/// A module whose own recipe removes the file it stages is said to remove it once.
#[test]
fn a_stage_file_a_recipe_removes_is_said_to_go_once() {
    let steps = |last: &str| {
        format!(
            "- id: a\n  source: http://example.org/a.owl\n  output: imports/a_import.owl\n  steps:\n\
             \x20 - {{op: extract, method: BOT, term_files: [terms/a.txt]}}\n\
             \x20 - {{op: write, output: imports/a_import.owl.tmp.owl}}\n\
             \x20 - {{op: annotate, ontology_iri: 'http://example.org/x/imports/a_import.owl'}}\n\
             \x20 - {{op: write, output: imports/a_import.owl}}\n{last}"
        )
    };
    let removes = "  - {op: remove-file, paths: [imports/a_import.owl.tmp.owl], force: true}\n";
    for (last, says) in [(removes, "rm -f imports/a_import.owl.tmp.owl"), ("", "rm imports/a_import.owl.tmp.owl")] {
        let ont = with_imports("stage-removed", false, &steps(last));
        let plan = ont.parent().unwrap().parent().unwrap().join("owlmake.yaml");
        let stated = std::fs::read_to_string(&plan).unwrap();
        write(&plan, &format!("{stated}transient_targets: [imports/a_import.owl.tmp.owl]\n"));
        write(&ont.join("mirror/a.owl"), EMPTY);
        let said = dry_run(&ont, &["imports/a_import.owl"]);
        let removed: Vec<&str> = said.lines().filter(|line| line.starts_with("rm ")).collect();
        assert_eq!(removed, [says], "{said}");
    }
}

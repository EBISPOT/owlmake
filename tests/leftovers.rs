//! What a run leaves on disk: the files its steps make, and none of its own,
//! under the repository or under the temporary directory.
//!
//! Each test plans a small repository from its Makefile, moves the Makefile out
//! of the tree, runs with a temporary directory of its own and lists both.

mod scratch;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const MAKEFILE: &str = r#"
ROBOT = robot

all: x.owl

mid.owl: in.ofn
	$(ROBOT) convert -i $< -o $@

x.owl: mid.owl
	$(ROBOT) annotate -i $< --ontology-iri http://example.org/x.owl -o $@

# A line only a shell can run.
shelled.txt:
	for x in a b; do echo $$x; done | sort > $@

# A command that reads the ontology the one before it made, in a process of its own.
report.tsv: x.owl
	$(ROBOT) merge -i $< report --fail-on none -o $@

# A document staged in functional syntax and moved onto the one it replaces.
.PHONY: staged
staged: x.owl
	$(ROBOT) convert -i $< -f ofn -o edit.owl.ofn && mv edit.owl.ofn edit.owl

# A functional document of the repository's own, named after the one it is made from.
tmp/x.owl.ofn: x.owl
	$(ROBOT) convert -i $< -f ofn -o $@

# A make, and then a script that names one of the commands owlmake serves.
nested.txt:
	for x in shelled.txt; do $(MAKE) $$x && sh convert.sh && cat $$x copy.obo > $@; done

.PHONY: slow
slow: x.owl
	echo $$HOME > started; sleep 60

.PHONY: clean
clean:
	rm -f x.owl mid.owl shelled.txt copy.obo nested.txt report.tsv edit.owl started; rm -rf tmp
"#;

/// A repository and a temporary directory of a test's own.
struct Tree {
    base: PathBuf,
    root: PathBuf,
    temp: PathBuf,
}

impl Tree {
    /// The repository of [`MAKEFILE`], planned, with its Makefile gone.
    fn planned(test: &str) -> Tree {
        let base = scratch::dir().join(test);
        let _ = std::fs::remove_dir_all(&base);
        let tree = Tree { root: base.join("repo"), temp: base.join("temp"), base };
        std::fs::create_dir_all(&tree.root).unwrap();
        std::fs::create_dir_all(&tree.temp).unwrap();
        std::fs::write(tree.root.join("Makefile"), MAKEFILE).unwrap();
        std::fs::write(
            tree.root.join("in.ofn"),
            "Prefix(:=<http://example.org/>)\nOntology(<http://example.org/in.owl>\n\
             Declaration(Class(:A))\nDeclaration(Class(:B))\nSubClassOf(:A :B)\n)\n",
        )
        .unwrap();
        std::fs::write(tree.root.join("convert.sh"), "robot convert -i in.ofn -f obo -o copy.obo\n").unwrap();
        tree.runs(&["--plan-only", "--regenerate"]);
        std::fs::remove_file(tree.root.join("Makefile")).unwrap();
        assert_eq!(tree.holds(), names(&[]), "writing the plan left files");
        tree
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut om = Command::new(env!("CARGO_BIN_EXE_om"));
        om.arg("make").args(args).current_dir(&self.root).env("TMPDIR", &self.temp);
        om
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command(args).output().unwrap()
    }

    /// Run `args`, which succeeds.
    fn runs(&self, args: &[&str]) {
        let out = self.run(args);
        assert!(out.status.success(), "om make {args:?}:\n{}", String::from_utf8_lossy(&out.stderr));
    }

    /// Every file and directory under the repository beside what it opened
    /// with, and everything under the temporary directory.
    fn holds(&self) -> BTreeSet<String> {
        fn walk(top: &Path, dir: &Path, named: &str, out: &mut BTreeSet<String>) {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                out.insert(format!("{named}{}", path.strip_prefix(top).unwrap().display()));
                if path.is_dir() {
                    walk(top, &path, named, out);
                }
            }
        }
        let mut out = BTreeSet::new();
        walk(&self.root, &self.root, "", &mut out);
        out.retain(|f| !["in.ofn", "convert.sh", "owlmake.yaml"].contains(&f.as_str()));
        walk(&self.temp, &self.temp, "temp:", &mut out);
        out
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

fn names(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|n| n.to_string()).collect()
}

/// A line a shell runs leaves nothing in the temporary directory, one that
/// starts another make included: the make removes what is its own, and the line
/// goes on with the commands owlmake serves it.
#[test]
fn a_run_leaves_nothing_in_the_temporary_directory() {
    let tree = Tree::planned("temp");
    tree.runs(&["shelled.txt"]);
    assert_eq!(tree.holds(), names(&["shelled.txt"]));
    tree.runs(&["-B", "nested.txt"]);
    assert_eq!(tree.holds(), names(&["copy.obo", "nested.txt", "shelled.txt"]));
    let nested = std::fs::read_to_string(tree.root.join("nested.txt")).unwrap();
    assert!(nested.starts_with("a\nb\nformat-version: 1.2\n"), "{nested}");
}

/// A build leaves the files its targets name, and `clean` leaves none.
#[test]
fn a_build_leaves_what_its_targets_name() {
    let tree = Tree::planned("targets");
    tree.runs(&["report.tsv", "x.owl"]);
    assert_eq!(tree.holds(), names(&["mid.owl", "report.tsv", "x.owl"]));
    tree.runs(&["clean"]);
    assert_eq!(tree.holds(), names(&[]));
}

/// A functional-syntax document a step writes is one file, whatever it is
/// called and whether or not a later command moves it.
#[test]
fn a_functional_document_has_nothing_beside_it() {
    let tree = Tree::planned("functional");
    tree.runs(&["staged", "tmp/x.owl.ofn"]);
    assert_eq!(tree.holds(), names(&["edit.owl", "mid.owl", "tmp", "tmp/x.owl.ofn", "x.owl"]));
}

/// A step reads the file it names and no copy an earlier build made of it. With
/// `mid.owl` gone and not to be made (`--assume-new`), `x.owl` cannot be: GNU
/// Make 4.3 with ROBOT 1.9.10 exits 2 and writes nothing, and so does owlmake,
/// whether or not a build came before.
#[test]
fn a_file_that_is_gone_is_not_read_from_an_earlier_build() {
    let tree = Tree::planned("gone");
    let without_mid = |how: &str| {
        let out = tree.run(&["--assume-new=mid.owl", "tmp/x.owl.ofn"]);
        assert_eq!(out.status.code(), Some(2), "{how}:\n{}", String::from_utf8_lossy(&out.stderr));
        assert_eq!(tree.holds(), names(&[]), "{how}");
    };
    without_mid("before any build");
    tree.runs(&["tmp/x.owl.ofn"]);
    tree.runs(&["clean"]);
    without_mid("after a build");
}

/// A run that is killed removes nothing, and the next one removes what it left:
/// `clean` leaves the tree as it was. A run in progress keeps what it works
/// with while others come and go.
#[cfg(unix)]
#[test]
fn what_a_killed_run_left_goes_with_the_next() {
    use std::os::unix::process::CommandExt;
    let tree = Tree::planned("killed");
    let mut slow = tree.command(&["slow"]);
    slow.stderr(std::process::Stdio::null()).process_group(0);
    let mut slow = slow.spawn().unwrap();
    let waited = std::time::Instant::now();
    while !tree.root.join("started").exists() {
        assert!(waited.elapsed().as_secs() < 60, "the build did not reach its shell line");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let own = |held: &BTreeSet<String>| -> Vec<String> {
        held.iter().filter(|f| f.contains("owlmake-") && !f.contains('/')).cloned().collect()
    };
    let working = own(&tree.holds());
    assert_eq!(working.len(), 2, "the run works in one directory of each kind: {working:?}");
    tree.runs(&["shelled.txt"]);
    assert_eq!(own(&tree.holds()), working, "another run took what a run in progress works with");

    let group = format!("-{}", slow.id());
    assert!(Command::new("kill").args(["-9", "--", &group]).status().unwrap().success());
    slow.wait().unwrap();
    assert_eq!(own(&tree.holds()), working, "a killed run removes nothing");
    tree.runs(&["clean"]);
    assert_eq!(tree.holds(), names(&[]));
}

/// The working files of a test go with the thread it ran on, those of one that failed
/// too, and no other thread is given its folder.
#[test]
fn a_test_leaves_none_of_its_working_files() {
    let own = scratch::dir();
    for fails in [false, true] {
        let thread = std::thread::spawn(move || {
            let folder = scratch::dir();
            std::fs::create_dir_all(folder.join("repo/tmp")).unwrap();
            std::fs::write(folder.join("repo/tmp/x.ofn"), "Ontology()").unwrap();
            if fails {
                std::panic::resume_unwind(Box::new(folder));
            }
            folder
        });
        let folder = match thread.join() {
            Ok(folder) => folder,
            Err(thrown) => *thrown.downcast::<PathBuf>().unwrap(),
        };
        assert_ne!(folder, own);
        assert!(!folder.exists(), "{} is still there", folder.display());
    }
    assert!(own.is_dir());
}

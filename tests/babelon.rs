//! `om babelon` against the `babelon` of ODK 1.7: what it prints and the files it writes for
//! the command lines of `tests/fixtures/babelon/commands.txt`, which
//! `scripts/gen_babelon_fixture.sh` records. Where nothing is emulated a text that reads
//! `None` is one, which `tests/emulation.rs` has more of.

mod scratch;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/babelon")
}

/// What the Makefile of the fixture makes.
const MADE_BY_THE_BUILD: [&str; 6] = ["line.owl", "line.json", "loop.owl", "merged.ofn", "merged.owl", "read.ofn"];

/// The files of the fixture in a folder of its own.
fn files(name: &str) -> PathBuf {
    let dir = scratch::dir().join(name);
    std::fs::create_dir_all(&dir).unwrap();
    for file in std::fs::read_dir(fixture()).unwrap().flatten().filter(|file| file.path().is_file()) {
        std::fs::copy(file.path(), dir.join(file.file_name())).unwrap();
    }
    dir
}

const ODK_1_7: &[&str] = &["__emulate-robot-version=1.9.11", "__emulate-odk-version=1.7.0"];

fn babelon(dir: &Path, line: &str) -> Output {
    babelon_as(&[], dir, line)
}

fn babelon_as(emulated: &[&str], dir: &Path, line: &str) -> Output {
    let mut om = Command::new(env!("CARGO_BIN_EXE_om"));
    om.current_dir(dir).args(emulated).arg("babelon").args(line.split(' ')).output().unwrap()
}

/// The lines of the file `name` of `dir`.
fn lines(dir: &Path, name: &str) -> Vec<String> {
    std::fs::read_to_string(dir.join(name)).unwrap().lines().map(str::to_string).collect()
}

/// The subjects of a Turtle document with those that have no IRI, the last of it, in the
/// order of their text: `babelon` has them in another order each time.
fn with_axioms_in_order(document: &str) -> String {
    let (unnamed, named): (Vec<&str>, Vec<&str>) = document.split("\n\n").partition(|subject| subject.starts_with("[]"));
    let sorted: std::collections::BTreeSet<&str> = unnamed.iter().copied().collect();
    assert_eq!(sorted.len(), unnamed.len(), "two axioms alike");
    named.into_iter().chain(sorted).collect::<Vec<_>>().join("\n\n")
}

#[test]
fn each_command_writes_what_babelon_does() {
    let wrong = other_than_recorded(ODK_1_7, "recorded");
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Without emulation the one other file is that of the table with a `None` among its texts.
#[test]
fn nothing_emulated_loses_no_text() {
    let other = other_than_recorded(&[], "not-emulated");
    assert!(matches!(&other[..], [one] if one.starts_with("again.babelon.tsv:")), "{}", other.join("\n"));
    let table = lines(&scratch::dir().join("not-emulated"), "again.babelon.tsv");
    assert!(table.contains(&"\tNone\tHP:0000004\trdfs:label\tja\tx\tCANDIDATE\t".to_string()), "{table:#?}");
}

/// Each file that is not as `babelon` wrote it, by its name, with both texts.
fn other_than_recorded(emulated: &[&str], of: &str) -> Vec<String> {
    let dir = files(of);
    let recorded = fixture().join("recorded");
    let mut wrong = Vec::new();
    for (n, line) in std::fs::read_to_string(fixture().join("commands.txt")).unwrap().lines().enumerate() {
        let ran = babelon_as(emulated, &dir, line);
        assert!(ran.status.success(), "babelon {line}: {}", String::from_utf8_lossy(&ran.stderr));
        std::fs::write(dir.join(format!("{}.txt", n + 1)), ran.stdout).unwrap();
    }
    for file in std::fs::read_dir(recorded).unwrap().flatten() {
        let name = file.file_name().into_string().unwrap();
        if MADE_BY_THE_BUILD.contains(&name.as_str()) {
            continue;
        }
        let text = |path: PathBuf| std::fs::read_to_string(path).unwrap_or_default();
        let (mut ours, mut theirs) = (text(dir.join(&name)), text(file.path()));
        if name.ends_with(".owl") {
            (ours, theirs) = (with_axioms_in_order(&ours), with_axioms_in_order(&theirs));
        }
        if ours != theirs {
            wrong.push(format!("{name}:\nowlmake  {ours:?}\nrecorded {theirs:?}"));
        }
    }
    wrong
}

/// A unit in a group, the text of an element inside a value, and a term whose name has
/// another length than HPO's are all in the tables.
#[test]
fn every_unit_of_a_file_is_in_the_tables() {
    let dir = files("left-out");
    assert!(babelon(&dir, "parse left-out.xliff -o x.babelon.tsv").status.success());
    assert_eq!(
        lines(&dir, "x.babelon.tsv")[1..],
        [
            "en\tnl\tHP:0000001\trdfs:label\tAll\tAlle\tCANDIDATE",
            "en\tnl\tHP:0000002\trdfs:label\ta b c\teen twee drie\tCANDIDATE",
            "en\tnl\tHP:0000003\trdfs:label\tin a group\tin een groep\tCANDIDATE",
            "en\tnl\tMONDO:0000001\trdfs:label\tdisease\tziekte\tCANDIDATE",
        ]
    );
    assert_eq!(lines(&dir, "x.synonyms.tsv")[2..], ["MONDO:0000001\taandoening\tCANDIDATE"]);
    assert!(babelon(&dir, "parse one.xliff -o one.babelon.tsv").status.success());
    assert_eq!(lines(&dir, "one.babelon.tsv").len(), 2);
}

/// The synonyms have a file of their own whatever the table is called.
#[test]
fn the_synonyms_are_beside_a_table_of_any_name() {
    let dir = files("beside");
    assert!(babelon(&dir, "parse units.xliff -o units.babelon.tsv").status.success());
    assert!(babelon(&dir, "parse units.xliff -o nl.tsv").status.success());
    assert_eq!(lines(&dir, "nl.tsv"), lines(&dir, "units.babelon.tsv"));
    assert_eq!(lines(&dir, "nl.synonyms.tsv"), lines(&dir, "units.synonyms.tsv"));
}

/// What cannot be done fails, says why, and leaves no file.
#[test]
fn a_command_that_cannot_be_done_fails_by_name() {
    let dir = files("fails");
    for (line, says) in [
        ("parse no-target.xliff -o x.babelon.tsv", "the unit `HP_0000002_label` has no `target`"),
        ("parse no-text.xliff -o x.babelon.tsv", "the unit `HP_0000002_label` has no text in its `target`"),
        ("parse no-unit.xliff -o x.babelon.tsv", "it has no `trans-unit`"),
        ("parse units.obo -o x.babelon.tsv", "`units.obo` is no `.xliff` file"),
        ("statistics units.xliff", "the table has no column `source_language`"),
        ("convert no-source.babelon.tsv -t json -o x.babelon.tsv", "row 1 has no `source_language`"),
        ("convert no-such-status.babelon.tsv -t owl -o x.babelon.tsv", "`DONE` is no `translation_status` (row 1)"),
        ("convert no-language.babelon.tsv -t owl -o x.babelon.tsv", "the `translation_language` of row 1 is no tag of a language: `n_l`"),
        ("convert translated.babelon.tsv -t ttl -o x.babelon.tsv", "`ttl` is none of the formats it writes (json, owl)"),
        ("convert convert.babelon.tsv -t json --drop-unknown-columns false -o x.babelon.tsv", "babelon has no column `my_notes`"),
        (
            "-q translate to-translate.babelon.tsv -o x.babelon.tsv",
            "1 of its 3 rows have no translation, the first the rdfs:label of HP:0000003 (`Short`). A translation service \
             would be asked for them (OpenAI, model `gpt-4`), which owlmake does not do",
        ),
        (
            "translate translated.babelon.tsv --update-existing true --model deepl -o x.babelon.tsv",
            "9 of its 9 rows are to be translated again, the first the rdfs:label of HP:0000001 (`All`). A translation \
             service would be asked for them (DeepL, model `deepl`), which owlmake does not do",
        ),
    ] {
        let ran = babelon(&dir, line);
        let error = String::from_utf8_lossy(&ran.stderr);
        assert!(!ran.status.success(), "babelon {line}");
        assert!(error.contains(says), "babelon {line}: {error}");
        assert!(!dir.join("x.babelon.tsv").exists() && !dir.join("x.synonyms.tsv").exists(), "babelon {line}");
    }
}

/// `babelon` takes its options as a recipe spells them: `-q` ahead of the command, as the
/// standard build has it, `True` for one that is on, and `-t` for the format.
#[test]
fn a_line_of_a_recipe_runs_as_it_is_written() {
    let dir = files("spelling");
    let merge = "-q merge translated.babelon.tsv --drop-unknown-columns True --sort-tables false -o merged.tsv";
    let ran = babelon_as(ODK_1_7, &dir, merge);
    assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stderr));
    assert_eq!(lines(&dir, "merged.tsv"), lines(&fixture().join("recorded"), "again.babelon.tsv"));
    let ran = babelon(&dir, "-vvv convert convert.babelon.tsv -t json -o table.json");
    assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stderr));
    assert!(lines(&dir, "table.json")[0].starts_with('{'));
}

/// A recipe's `babelon convert` writes what the command does, whether it is a line of its own
/// or started by a loop, and a command after it works on the ontology it wrote.
#[test]
fn a_build_makes_of_a_table_what_make_does() {
    let dir = files("recipe");
    let ran = Command::new(env!("CARGO_BIN_EXE_om")).current_dir(&dir).args(["make", "all"]).output().unwrap();
    assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stderr));
    let mut wrong = Vec::new();
    for made in MADE_BY_THE_BUILD {
        let read = |dir: &Path| {
            let text = std::fs::read_to_string(dir.join(made)).unwrap();
            if matches!(made, "line.owl" | "loop.owl") { with_axioms_in_order(&text) } else { text }
        };
        let (ours, theirs) = (read(&dir), read(&fixture().join("recorded")));
        if ours != theirs {
            wrong.push(format!("{made}:\nowlmake\n{ours}\nrecorded\n{theirs}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

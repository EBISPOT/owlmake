//! `om babelon` against the `babelon` of ODK 1.7: what it prints and the files it writes for
//! the command lines of `tests/fixtures/babelon/commands.txt`, which
//! `scripts/gen_babelon_fixture.sh` records.

mod scratch;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/babelon")
}

/// The files of the fixture in a folder of its own.
fn files(name: &str) -> PathBuf {
    let dir = scratch::dir().join(name);
    std::fs::create_dir_all(&dir).unwrap();
    for file in std::fs::read_dir(fixture()).unwrap().flatten().filter(|file| file.path().is_file()) {
        std::fs::copy(file.path(), dir.join(file.file_name())).unwrap();
    }
    dir
}

fn babelon(dir: &Path, line: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_om")).current_dir(dir).arg("babelon").args(line.split(' ')).output().unwrap()
}

/// The lines of the file `name` of `dir`.
fn lines(dir: &Path, name: &str) -> Vec<String> {
    std::fs::read_to_string(dir.join(name)).unwrap().lines().map(str::to_string).collect()
}

#[test]
fn each_command_writes_what_babelon_does() {
    let dir = files("recorded");
    let recorded = fixture().join("recorded");
    let mut wrong = Vec::new();
    for (n, line) in std::fs::read_to_string(fixture().join("commands.txt")).unwrap().lines().enumerate() {
        let ran = babelon(&dir, line);
        assert!(ran.status.success(), "babelon {line}: {}", String::from_utf8_lossy(&ran.stderr));
        std::fs::write(dir.join(format!("{}.txt", n + 1)), ran.stdout).unwrap();
    }
    for file in std::fs::read_dir(recorded).unwrap().flatten() {
        let name = file.file_name().into_string().unwrap();
        let (ours, theirs) = (std::fs::read(dir.join(&name)).ok(), std::fs::read(file.path()).ok());
        if ours != theirs {
            let text = |bytes: Option<Vec<u8>>| bytes.map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
            wrong.push(format!("{name}:\nowlmake  {:?}\nrecorded {:?}", text(ours), text(theirs)));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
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
        (
            "-q translate to-translate.babelon.tsv -o x.babelon.tsv",
            "1 of its 3 rows have no translation, the first the rdfs:label of HP:0000003 (`Short`). A translation service \
             would be asked for them (OpenAI, model `gpt-4`), which owlmake does not do",
        ),
        (
            "translate translated.babelon.tsv --update-existing true --model deepl -o x.babelon.tsv",
            "8 of its 9 rows are to be translated again, the first the rdfs:label of HP:0000001 (`All`). A translation \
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
    let ran = babelon(&dir, "-q merge translated.babelon.tsv --drop-unknown-columns True --sort-tables false -o merged.tsv");
    assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stderr));
    assert_eq!(lines(&dir, "merged.tsv"), lines(&fixture().join("recorded"), "again.babelon.tsv"));
    let ran = babelon(&dir, "-vvv convert translated.babelon.tsv -t json -o table.json");
    assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stderr));
    assert!(lines(&dir, "table.json")[0].starts_with('{'));
}

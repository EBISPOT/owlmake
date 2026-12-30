//! What owlmake writes for an input a tool spoils: the correct result, and the tool's own
//! where it emulates a release whose tool has the fault.
//!
//! `tests/fixtures/emulation/commands.txt` holds a command on each line, as
//! `RELEASES|FILE|COMMAND`, where `-` is no release. What the tools of a release made of it
//! is in `odk-RELEASE`, as `scripts/gen_emulation_fixture.sh` records it, and `owlmake`
//! holds the correct result. A file that is not there is one the command fails to write.
//!
//! `tests/fixtures/hermit-chains` has what ROBOT's HermiT finds of more ontologies with
//! property chains, as `scripts/gen_hermit_chains.sh` records it.

use std::path::{Path, PathBuf};
use std::process::Command;

mod scratch;

const RELEASES: [(&str, &str); 3] = [
    ("1.6", "__emulate-robot-version=1.9.8 __emulate-odk-version=1.6.0"),
    ("1.6.1", "__emulate-robot-version=1.9.10 __emulate-odk-version=1.6.1"),
    ("1.7", "__emulate-robot-version=1.9.11 __emulate-odk-version=1.7.0"),
];

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/emulation")
}

struct Case {
    releases: Vec<String>,
    file: String,
    command: String,
}

fn cases() -> Vec<Case> {
    let lines = std::fs::read_to_string(fixture().join("commands.txt")).unwrap();
    let releases = |named: &str| named.split(' ').filter(|release| *release != "-").map(String::from).collect();
    let case = |line: &str| {
        let [named, file, command] = line.splitn(3, '|').collect::<Vec<_>>()[..] else { panic!("{line}") };
        Case {
            releases: releases(named),
            file: file.into(),
            command: command.into(),
        }
    };
    lines.lines().map(case).collect()
}

/// What `case` writes with owlmake's own commands in the place of the tools, or what it
/// says where it fails.
fn written(case: &Case, of: &str, emulated: &str) -> Result<String, String> {
    let dir = scratch::dir().join(format!("emulation-{of}")).join(&case.file);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for input in std::fs::read_dir(fixture().join("inputs")).unwrap() {
        let input = input.unwrap().path();
        std::fs::copy(&input, dir.join(input.file_name().unwrap())).unwrap();
    }
    let command = match case.command.split_once(' ') {
        Some(("robot", rest)) => rest.to_string(),
        Some(("sssom-cli", rest)) => format!("sssom transform {rest}"),
        _ => case.command.clone(),
    };
    let om = env!("CARGO_BIN_EXE_om");
    let ran = Command::new("bash")
        .args(["-c", &format!("rm -f {}; {om} {emulated} {command}", case.file)])
        .current_dir(&dir)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&ran.stderr).into_owned();
    match ran.status.success() {
        true => Ok(std::fs::read_to_string(dir.join(&case.file)).unwrap()),
        false if emulated.is_empty() && dir.join(&case.file).exists() => panic!("`{}` left a file:\n{said}", case.command),
        false => Err(said),
    }
}

fn recorded(of: &str, case: &Case) -> Option<String> {
    std::fs::read_to_string(fixture().join(of).join(&case.file)).ok()
}

/// Under the emulation of a release each command writes the bytes the release's tool does,
/// and refuses what the tool refuses.
#[test]
fn an_emulated_release_has_the_faults_of_its_tools() {
    let mut wrong = Vec::new();
    for case in cases() {
        for (release, emulated) in RELEASES.iter().filter(|(r, _)| case.releases.iter().any(|of| of == r)) {
            if written(&case, release, emulated).ok() != recorded(&format!("odk-{release}"), &case) {
                wrong.push(format!("{} of ODK {release}: `{}`", case.file, case.command));
            }
        }
    }
    assert!(wrong.is_empty(), "not what the tool writes:\n{}", wrong.join("\n"));
}

/// Without emulation each command writes the correct result, which is none of the tools'.
/// The two files with a character XML has not are refused, by the character, and so is a
/// mapping set whose header states a key twice, by the key.
#[test]
fn nothing_emulated_has_none_of_the_faults() {
    let mut wrong = Vec::new();
    for case in cases() {
        let written = written(&case, "none", "");
        if let Err(said) = &written {
            let named = ["no XML document can hold the character U+0001", "duplicate entry with key \"A\""];
            assert!(named.iter().any(|named| said.contains(named)), "`{}`: {said}", case.command);
        }
        let written = written.ok();
        if written != recorded("owlmake", &case) {
            wrong.push(format!("{}: `{}`\n{}", case.file, case.command, written.clone().unwrap_or_default()));
        }
        let faulty = |release: &&String| written == recorded(&format!("odk-{release}"), &case);
        wrong.extend(case.releases.iter().filter(faulty).map(|of| format!("{}, which is what ODK {of} writes", case.file)));
    }
    assert!(wrong.is_empty(), "not the correct result:\n{}", wrong.join("\n"));
}

/// HermiT finds what ROBOT's does of each ontology under the emulation of a release, and more
/// without: ROBOT's loses a relation of every one but the one whose property has the name it
/// loses nothing by.
#[test]
fn hermit_loses_what_robots_does_of_property_chains() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/hermit-chains");
    let dir = scratch::dir().join("hermit-chains");
    std::fs::create_dir_all(&dir).unwrap();
    let mut wrong = Vec::new();
    let mut names: Vec<_> =
        std::fs::read_dir(fixture.join("ontologies")).unwrap().map(|file| file.unwrap().file_name()).collect();
    names.sort();
    assert!(names.len() > 1);
    for name in names {
        let robots = std::fs::read_to_string(fixture.join("robot").join(&name)).unwrap();
        let found = |emulated: &str| {
            let made = dir.join(&name);
            let ran = Command::new(env!("CARGO_BIN_EXE_om"))
                .args(emulated.split_whitespace())
                .args(["reason", "-r", "hermit", "--axiom-generators"])
                .args(["SubClass EquivalentClass ClassAssertion PropertyAssertion", "-i"])
                .arg(fixture.join("ontologies").join(&name))
                .arg("-o")
                .arg(&made)
                .output()
                .unwrap();
            assert!(ran.status.success(), "{name:?}: {}", String::from_utf8_lossy(&ran.stderr));
            std::fs::read_to_string(made).unwrap()
        };
        let others = RELEASES.iter().filter(|(_, emulated)| found(emulated) != robots);
        wrong.extend(others.map(|(of, _)| format!("{name:?} of ODK {of}")));
        if (found("") == robots) != (name == "disease-location.ofn") {
            wrong.push(format!("{name:?} without emulation"));
        }
    }
    assert!(wrong.is_empty(), "not what HermiT finds:\n{}", wrong.join("\n"));
}

/// The statements of a document in functional syntax, a line for each, but for what a
/// reader of an OBO file makes of its lines itself: the id of a frame, and the properties
/// its tags name.
fn statements(document: &str) -> std::collections::BTreeSet<String> {
    let made = |line: &str| {
        line.starts_with("AnnotationAssertion(oio:id ")
            || line.starts_with("Annotation(oio:hasOBOFormatVersion ")
            || line.starts_with("AnnotationAssertion(rdfs:label oio:")
            || line.starts_with("AnnotationAssertion(rdfs:label <http://purl.obolibrary.org/obo/IAO_0100001> ")
            || ["oio:", "rdfs:", "owl:"].iter().any(|ns| line.starts_with(&format!("Declaration(AnnotationProperty({ns}")))
    };
    let mut statements = std::collections::BTreeSet::new();
    for line in document.lines() {
        let mut line = line.replace("<http://www.geneontology.org/formats/oboInOwl#", "<oio:");
        while let Some(at) = line.find("<oio:") {
            let end = at + line[at..].find('>').unwrap();
            line = format!("{}{}{}", &line[..at], &line[at + 1..end], &line[end + 1..]);
        }
        let is_statement = line.ends_with(')') && !["#", "Prefix(", ")"].iter().any(|other| line.starts_with(other));
        if is_statement && !made(&line) {
            let unnamed = line.split(' ').map(|word| match word.starts_with("_:") {
                true => format!("_:x{}", ")".repeat(word.matches(')').count())),
                false => word.to_string(),
            });
            statements.insert(unnamed.collect::<Vec<_>>().join(" "));
        }
    }
    statements
}

/// An OBO file says what the ontology it is written of says: reading it gives the
/// statements back. Two kinds come back as others that say the same: a class below an `and`
/// is below each part of it, and a definition that a view relation does not let stand is the
/// two subclass statements it consists of.
#[test]
fn an_obo_file_reads_back_as_its_ontology() {
    let om = env!("CARGO_BIN_EXE_om");
    let dir = scratch::dir().join("obo-read-back");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let convert = |from: &Path, to: &str| {
        let to = dir.join(to);
        let ran = Command::new(om).args(["convert", "-i"]).arg(from).arg("-o").arg(&to).output().unwrap();
        assert!(ran.status.success(), "{}: {}", from.display(), String::from_utf8_lossy(&ran.stderr));
        std::fs::read_to_string(to).unwrap()
    };
    let mut wrong = Vec::new();
    let mut inputs = 0;
    for input in std::fs::read_dir(fixture().join("inputs")).unwrap() {
        let input = input.unwrap().path();
        let name = input.file_name().unwrap().to_str().unwrap().to_string();
        if !name.starts_with("obo-") || name == "obo-two-labels.ofn" {
            continue;
        }
        inputs += 1;
        let of_the_ontology = statements(&convert(&input, &name));
        convert(&input, &name.replace(".ofn", ".obo"));
        let of_the_file = statements(&convert(&dir.join(name.replace(".ofn", ".obo")), &format!("read-{name}")));
        let lost: Vec<&String> = of_the_ontology.difference(&of_the_file).collect();
        let gained: Vec<&String> = of_the_file.difference(&of_the_ontology).collect();
        let as_two = match name.as_str() {
            "obo-only-in-an-and.ofn" | "obo-only-and-some.ofn" => "SubClassOf(",
            "obo-view-other-form.ofn" | "obo-view-other-relation.ofn" => "EquivalentClasses(",
            _ => "",
        };
        let same = match (lost.as_slice(), gained.as_slice()) {
            ([], []) => as_two.is_empty(),
            ([one], [a, b]) if !as_two.is_empty() => {
                one.starts_with(as_two) && a.starts_with("SubClassOf(") && b.starts_with("SubClassOf(")
            }
            _ => false,
        };
        if !same {
            wrong.push(format!("{name}: lost {lost:#?}, gained {gained:#?}"));
        }
    }
    assert!(inputs > 20, "{inputs}");
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// An ontology that has no OBO file, as one with two labels of a class has none, leaves
/// none. The tools leave an empty one.
#[test]
fn a_refused_obo_file_is_not_there() {
    let om = env!("CARGO_BIN_EXE_om");
    let dir = scratch::dir().join("obo-refused");
    std::fs::create_dir_all(&dir).unwrap();
    let written = dir.join("two-labels.obo");
    for (emulated, left) in std::iter::once(("", None)).chain(RELEASES.iter().map(|(_, args)| (*args, Some(0)))) {
        std::fs::write(&written, "format-version: 1.2\n").unwrap();
        let ran = Command::new(om)
            .args(emulated.split_whitespace())
            .args(["convert", "-i"])
            .arg(fixture().join("inputs/obo-two-labels.ofn"))
            .arg("-o")
            .arg(&written)
            .output()
            .unwrap();
        assert!(!ran.status.success() && String::from_utf8_lossy(&ran.stderr).contains("multiple name tags"));
        assert_eq!(std::fs::metadata(&written).ok().map(|file| file.len()), left, "{emulated:?}");
    }
}

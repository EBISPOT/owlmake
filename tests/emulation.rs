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
/// The two files with a character XML has not are refused, by the character, a mapping set
/// whose header states a key twice, by the key, an OBO file with a date there is not, by the
/// date, an `rdfs:Class` under `--strict`, by the statement, and a denied mapping in a format
/// that cannot deny one, by the mapping.
#[test]
fn nothing_emulated_has_none_of_the_faults() {
    let mut wrong = Vec::new();
    for case in cases() {
        let written = written(&case, "none", "");
        if let Err(said) = &written {
            let named = [
                "no XML document can hold the character U+0001",
                "duplicate entry with key \"A\"",
                "<http://example.org/B> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> <http://www.w3.org/2000/01/rdf-schema#Class>.",
                "the header date is no date of the form dd:MM:yyyy HH:mm: 32:13:2020 10:11",
                "OntoPortal JSON cannot say that a mapping is denied, as X:3 rdfs:subClassOf Y:4 is",
            ];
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

/// A build writes what the command alone does, from a plan that states the release and
/// from one that states none.
#[test]
fn a_build_does_what_its_plan_emulates() {
    let cases: Vec<Case> = cases().into_iter().filter(|case| case.command.starts_with("robot ")).collect();
    let of_release = |(release, emulated): &(&str, &'static str)| {
        let stated = emulated.replace("__", "").replace(' ', "\n").replace('-', "_").replace('=', ": ");
        (Some(release.to_string()), stated + "\n")
    };
    let mut wrong = Vec::new();
    for (release, stated) in RELEASES.iter().map(of_release).chain([(None, String::new())]) {
        let of = release.as_ref().map_or("owlmake".to_string(), |release| format!("odk-{release}"));
        let dir = scratch::dir().join(format!("emulation-build-{of}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for input in std::fs::read_dir(fixture().join("inputs")).unwrap() {
            let input = input.unwrap().path();
            std::fs::copy(&input, dir.join(input.file_name().unwrap())).unwrap();
        }
        let made: Vec<&Case> =
            cases.iter().filter(|case| release.as_ref().is_none_or(|release| case.releases.contains(release))).collect();
        let targets: Vec<&str> = made.iter().map(|case| case.file.as_str()).collect();
        let mut makefile = format!("all: {}\n", targets.join(" "));
        for case in &made {
            makefile += &format!("\n{}:\n\t{}\n", case.file, case.command);
        }
        std::fs::write(dir.join("Makefile"), makefile).unwrap();
        let om = |args: &[&str]| Command::new(env!("CARGO_BIN_EXE_om")).args(args).current_dir(&dir).output().unwrap();
        let planned = om(&["make", "--plan-only", "--regenerate"]);
        assert!(planned.status.success(), "{}", String::from_utf8_lossy(&planned.stderr));
        std::fs::remove_file(dir.join("Makefile")).unwrap();
        let plan = std::fs::read_to_string(dir.join("owlmake.yaml")).unwrap();
        std::fs::write(dir.join("owlmake.yaml"), stated + &plan).unwrap();
        let ran = om(&["make", "-k"]);
        // `Error: 2 target(s) failed: control.owl, control.owx`.
        let said = String::from_utf8_lossy(&ran.stderr).into_owned();
        let failed = said.lines().find_map(|line| line.split_once(" target(s) failed: ")).map_or("", |(_, all)| all);
        for case in made {
            let written = match failed.split(", ").any(|target| target == case.file) {
                true => None,
                false => std::fs::read_to_string(dir.join(&case.file)).ok(),
            };
            if written != recorded(&of, case) {
                wrong.push(format!("{} of {of}: `{}`", case.file, case.command));
            }
        }
        if !wrong.is_empty() {
            wrong.push(said);
        }
    }
    assert!(wrong.is_empty(), "not what the command writes:\n{}", wrong.join("\n"));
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

fn om(arguments: &str, dir: &Path) -> std::process::Output {
    let om = env!("CARGO_BIN_EXE_om");
    Command::new("bash").args(["-c", &format!("{om} {arguments}")]).current_dir(dir).output().unwrap()
}

/// The differences `om diff` finds between the ontology `from` and the OBO file `obo` read
/// back, but for what the reader of any OBO file states of its own accord: the id of each
/// frame, the version of the format, the labels of the format's own properties, and
/// declarations. One is lost where the ontology written of the OBO file has none for the
/// entity. An unnamed individual has another label in each document.
fn differences(from: &Path, obo: &Path) -> Vec<String> {
    let compared = om(&format!("diff --left {} --right {}", from.display(), obo.display()), from.parent().unwrap());
    let said = String::from_utf8(compared.stdout).unwrap().replace("^^xsd:string", "").replace("http://purl.obolibrary.org/obo/", "");
    assert!(said.contains("axioms in left ontology") || said.contains("identical"), "{said}");
    let label = |line: &str| match line.find("_:genid") {
        Some(at) => {
            let after = line[at + 7..].trim_start_matches(|c: char| c.is_ascii_digit());
            format!("{}_:x{after}", &line[..at])
        }
        None => line.to_string(),
    };
    let (mut lost, mut added): (Vec<String>, Vec<String>) = Default::default();
    for line in said.lines() {
        match line.split_at(line.len().min(2)) {
            ("- ", axiom) => lost.push(label(axiom)),
            ("+ ", axiom) => added.push(label(axiom)),
            _ => {}
        }
    }
    let of_the_reader = |axiom: &String| {
        axiom.starts_with("Declaration(")
            || axiom.contains("#hasOBOFormatVersion> \"1.2\"")
            || axiom.starts_with("AnnotationAssertion(<http://www.geneontology.org/formats/oboInOwl#id> ")
            || axiom.starts_with("AnnotationAssertion(rdfs:label <http://www.geneontology.org/formats/oboInOwl#")
            || axiom.starts_with("AnnotationAssertion(rdfs:label <IAO_0")
    };
    let kept: Vec<String> = lost.iter().filter(|axiom| added.contains(axiom)).cloned().collect();
    let again = obo.with_extension("back.ofn");
    assert!(om(&format!("convert -i {} -o {}", obo.display(), again.display()), obo.parent().unwrap()).status.success());
    let again = std::fs::read_to_string(again).unwrap().replace("http://purl.obolibrary.org/obo/", "");
    // The prefixes of the OBO file are those of the ontology written of it, which has an entity
    // by its short name.
    let prefixes = again.lines().filter_map(|line| line.strip_prefix("Prefix(")?.strip_suffix(">)")?.split_once(":=<"));
    let prefixes: Vec<(&str, &str)> = prefixes.filter(|(prefix, _)| !prefix.is_empty()).collect();
    let short = |axiom: &str, (prefix, namespace): &(&str, &str)| {
        axiom.replace(&format!("(<{namespace}"), &format!("({prefix}:")).replace(">))", "))")
    };
    let declared = |axiom: &str| {
        let names: Vec<String> = prefixes.iter().map(|prefix| short(axiom, prefix)).chain([axiom.to_string()]).collect();
        axiom.starts_with("Declaration(") && again.lines().any(|line| names.iter().any(|name| name == line))
    };
    let lost = lost.into_iter().filter(|axiom| !kept.contains(axiom) && !declared(axiom)).map(|axiom| format!("- {axiom}"));
    let added = added.into_iter().filter(|axiom| !kept.contains(axiom) && !of_the_reader(axiom)).map(|axiom| format!("+ {axiom}"));
    lost.chain(added).collect()
}

/// Without emulation an OBO file reads back as the ontology it was written from. An `and` a
/// class is below is there as the statements of its parts, and a carriage return as the line
/// break OBO has. An `alt_id:` says that the term is merged into the one that has it, of a term
/// that the ontology says one half of that too.
#[test]
fn an_obo_file_reads_back_as_what_it_was_written_from() {
    let mut wrong = Vec::new();
    for case in cases().iter().filter(|case| case.file.starts_with("obo-") && case.file.ends_with(".obo")) {
        if written(case, "back", "").is_err() {
            continue;
        }
        let dir = scratch::dir().join("emulation-back").join(&case.file);
        let from = fixture().join("inputs").join(case.file.replace(".obo", ".ofn"));
        let expected: &[&str] = match case.file.as_str() {
            "obo-only-in-an-and.obo" => &[
                "- SubClassOf(<X_2> ObjectIntersectionOf(ObjectSomeValuesFrom(<R_1> <X_1>) ObjectAllValuesFrom(<R_1> <X_3>)))",
                "+ SubClassOf(<X_2> ObjectAllValuesFrom(<R_1> <X_3>))",
                "+ SubClassOf(<X_2> ObjectSomeValuesFrom(<R_1> <X_1>))",
            ],
            "obo-only-and-some.obo" => &[
                "- SubClassOf(<X_2> ObjectIntersectionOf(ObjectSomeValuesFrom(<R_1> <X_1>) ObjectAllValuesFrom(<R_1> <X_1>)))",
                "+ SubClassOf(<X_2> ObjectAllValuesFrom(<R_1> <X_1>))",
                "+ SubClassOf(<X_2> ObjectSomeValuesFrom(<R_1> <X_1>))",
            ],
            "obo-parts.obo" => &[
                "- SubClassOf(<X_4> ObjectIntersectionOf(ObjectSomeValuesFrom(<R_1> <X_2>) ObjectAllValuesFrom(<R_1> <X_2>)))",
                "+ SubClassOf(<X_4> ObjectAllValuesFrom(<R_1> <X_2>))",
                "+ SubClassOf(<X_4> ObjectSomeValuesFrom(<R_1> <X_2>))",
            ],
            "obo-merged.obo" => &[
                "+ AnnotationAssertion(<IAO_0000231> <X_3> <IAO_0000227>)",
                "+ AnnotationAssertion(<IAO_0100001> <X_3> <X_1>)",
                "+ AnnotationAssertion(<http://www.geneontology.org/formats/oboInOwl#hasAlternativeId> <X_1> \"X:2\")",
                "+ AnnotationAssertion(owl:deprecated <X_3> \"true\"^^xsd:boolean)",
            ],
            "obo-return.obo" => &[
                "- AnnotationAssertion(rdfs:comment <X_1> \"first\r\\nsecond\")",
                "+ AnnotationAssertion(rdfs:comment <X_1> \"first\\nsecond\")",
            ],
            _ => &[],
        };
        let differences = differences(&from, &dir.join(&case.file));
        if differences != expected {
            wrong.push(format!("{}:\n{}", case.file, differences.join("\n")));
        }
    }
    assert!(wrong.is_empty(), "what is read back is another ontology:\n{}", wrong.join("\n"));
}

/// Without emulation every line of an OBO file is in the ontology read from it, and so in the
/// file that is written again.
#[test]
fn an_obo_file_keeps_its_lines() {
    let dir = scratch::dir().join("emulation-lines");
    std::fs::create_dir_all(&dir).unwrap();
    for name in ["read-descriptions.obo", "read-relation.obo", "read-metadata.obo", "read-no-description.obo"] {
        let input = fixture().join("inputs").join(name);
        let ran = om(&format!("convert -i {} -o {name}", input.display()), &dir);
        assert!(ran.status.success(), "{name}: {}", String::from_utf8_lossy(&ran.stderr));
        let again = std::fs::read_to_string(dir.join(name)).unwrap();
        let again: Vec<&str> = again.lines().map(|line| line.split(" ! ").next().unwrap()).collect();
        for line in std::fs::read_to_string(&input).unwrap().lines() {
            assert!(again.contains(&line), "{name} has lost `{line}`:\n{}", again.join("\n"));
        }
    }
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

/// What is written in Manchester syntax, Turtle and OWL/XML without emulation reads back as
/// the ontology it was written of, each statement with its annotations. An address with a
/// space in it reads back with a `%20`.
#[test]
fn what_nothing_emulated_writes_reads_back() {
    let axioms = |of: &Path| {
        let out = scratch::dir().join("emulation-read-back.ofn");
        let ran = Command::new(env!("CARGO_BIN_EXE_om")).args(["convert", "-i"]).arg(of).arg("-o").arg(&out).output().unwrap();
        assert!(ran.status.success(), "{}: {}", of.display(), String::from_utf8_lossy(&ran.stderr));
        // A document of these syntaxes declares the entities of the vocabulary it uses.
        let of_the_vocabulary = ["(AnnotationProperty(rdfs:", "(Datatype(rdf:"];
        let is_an_axiom = |line: &&str| {
            line.starts_with(|c: char| c.is_ascii_uppercase())
                && !line.starts_with("Prefix(")
                && !of_the_vocabulary.iter().any(|entity| line.contains(entity))
        };
        let document = std::fs::read_to_string(out).unwrap().replace("/a b>", "/a%20b>").replace("/b c>", "/b%20c>");
        document.lines().filter(is_an_axiom).map(String::from).collect::<Vec<_>>()
    };
    for file in [
        "manchester-annotations.omn",
        "manchester-inverse.omn",
        "manchester-individuals.omn",
        "addresses.omn",
        "addresses.owx",
        "addresses.ttl",
    ] {
        let input = fixture().join("inputs").join(file).with_extension("ofn");
        assert_eq!(axioms(&fixture().join("owlmake").join(file)), axioms(&input), "{file}");
    }
}

/// What a format has no place for is named: how many axioms of which kind, and the first.
#[test]
fn what_a_format_has_no_place_for_is_named() {
    for (input, output, said) in [
        ("graph-definitions.ofn", "json", "leaves out 4 axiom(s): 4 EquivalentClasses (first: EquivalentClasses(<http://example.org/A> "),
        ("graph-parents.ofn", "json", "leaves out a part of 1 axiom(s) (first: SubClassOf(<http://example.org/D> "),
        ("graph-labels.ofn", "json", "leaves out the language or the datatype of 7 value(s)"),
        ("graph-inverse.ofn", "json", "leaves out 1 axiom(s): 1 ObjectPropertyDomain (first: ObjectPropertyDomain(ObjectInverseOf("),
        ("addresses.ofn", "ttl", "cannot hold the address <http://example.org/b c>; it is written as <http://example.org/b%20c>"),
    ] {
        let out = scratch::dir().join(format!("emulation-named.{output}"));
        let input = fixture().join("inputs").join(input);
        let ran = Command::new(env!("CARGO_BIN_EXE_om")).args(["convert", "-i"]).arg(&input).arg("-o").arg(&out).output().unwrap();
        let stderr = String::from_utf8_lossy(&ran.stderr);
        assert!(ran.status.success() && stderr.contains(said), "{}: {stderr}", input.display());
    }
}

/// Functional syntax has no way to state a language whose tag is none, so the text stands in
/// the OBO file without it, and the run says so.
#[test]
fn a_language_that_is_none_is_left_off_its_text() {
    let dir = scratch::dir().join("emulation-no-language");
    std::fs::create_dir_all(&dir).unwrap();
    let of = |language: &str| format!("<rdfs:comment xml:lang=\"{language}\">in {language}</rdfs:comment>");
    let document = format!(
        "<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" xmlns:owl=\"http://www.w3.org/2002/07/owl#\" \
         xmlns:rdfs=\"http://www.w3.org/2000/01/rdf-schema#\">\n<owl:Ontology rdf:about=\"http://purl.obolibrary.org/obo/x.owl\"/>\n\
         <owl:Class rdf:about=\"http://purl.obolibrary.org/obo/X_1\">{}{}</owl:Class>\n</rdf:RDF>\n",
        of("25 C"),
        of("en")
    );
    std::fs::write(dir.join("x.owl"), document).unwrap();
    let ran = om("convert -i x.owl --check false -o x.obo && {om} convert -i x.obo -o y.ofn".replace("{om}", env!("CARGO_BIN_EXE_om")).as_str(), &dir);
    let said = String::from_utf8_lossy(&ran.stderr);
    assert!(ran.status.success(), "{said}");
    assert!(said.contains("1 statements have a text in a language whose name is none"), "{said}");
    let read = std::fs::read_to_string(dir.join("y.ofn")).unwrap();
    for text in ["\"in 25 C\")", "\"in en\"@en)"] {
        assert!(read.contains(text), "{text}:\n{read}");
    }
}

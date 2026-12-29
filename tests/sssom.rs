//! End-to-end tests for the `owlmake sssom` command line.
//!
//! These exercise the real binary the way a repo's mapping scripts invoke it:
//! parse/convert round-trips, the table operations (sort, filter, annotate,
//! merge, invert, dedupe, remove, diff, split), validation, and the JSON/OWL
//! serialisations.

mod scratch;

use std::io::Write;
use std::process::{Command, Stdio};

const BIN: &str = env!("CARGO_BIN_EXE_om");

/// A minimal but representative SSSOM/TSV file with an embedded metadata header.
const SAMPLE: &str = "\
# curie_map:
#   HP: http://purl.obolibrary.org/obo/HP_
#   MP: http://purl.obolibrary.org/obo/MP_
#   skos: http://www.w3.org/2004/02/skos/core#
# license: https://creativecommons.org/publicdomain/zero/1.0/
# mapping_set_id: https://example.org/set1
subject_id\tpredicate_id\tobject_id\tmapping_justification\tconfidence
HP:0000010\tskos:exactMatch\tMP:0000010\tsemapv:LexicalMatching\t0.8
HP:0000020\tskos:exactMatch\tMP:0000020\tsemapv:LexicalMatching\t0.9
HP:0000010\tskos:exactMatch\tMP:0000010\tsemapv:ManualMappingCuration\t0.5
";

fn run(args: &[&str], input: Option<&str>) -> (String, String, i32) {
    let mut cmd = Command::new(BIN);
    cmd.args(args).stdout(Stdio::piped()).stderr(Stdio::piped());
    if input.is_some() {
        cmd.stdin(Stdio::piped());
    }
    let mut child = cmd.spawn().expect("spawn");
    if let Some(inp) = input {
        child.stdin.take().unwrap().write_all(inp.as_bytes()).unwrap();
    }
    let out = child.wait_with_output().unwrap();
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
        out.status.code().unwrap_or(-1),
    )
}

/// Write a temp file, return its path.
fn tmp(name: &str, content: &str) -> std::path::PathBuf {
    let dir = scratch::dir().join("sssom");
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join(name);
    std::fs::write(&p, content).unwrap();
    p
}

/// Each command of `sssom-commands` writes the bytes recorded for it. Those of
/// `commands.tsv` are what sssom 0.4.22 writes: the columns of a set in the schema's order, whichever of the schema's they
/// are; an inverted set's new columns behind its own, and a merged set's in the order the
/// sets bring them; a merged set that is one of its own and not the first; and the
/// prefixes a set uses and no others where mappings are removed or split.
///
/// A build that emulates an earlier release writes what the sssom of that release does: the
/// namespaces `parse` gives the prefixes the lists of the releases differ in, the inverse
/// of `rdfs:subClassOf`, and the header's characters outside ASCII.
///
/// `diff` has its rows in an order of its own, and they are compared sorted.
#[test]
fn the_set_commands_write_what_is_recorded_of_them() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sssom-commands");
    let read = |path: &std::path::Path| std::fs::read_to_string(path).unwrap_or_else(|e| format!("{e}\n"));
    let sorted = |text: String| {
        let rows = text.rfind("\n# ").map_or(0, |i| i + 1 + text[i + 1..].find('\n').unwrap() + 1);
        let (header, table) = text.split_at(rows);
        let (columns, rows) = table.split_once('\n').unwrap_or((table, ""));
        let mut rows: Vec<&str> = rows.lines().collect();
        rows.sort_unstable();
        format!("{header}{columns}\n{}\n", rows.join("\n"))
    };
    let releases: [(&str, &str, &[&str]); 3] = [
        ("odk-1.7", "commands.tsv", &[]),
        (
            "odk-1.6.1",
            "commands-odk-1.6.1.tsv",
            &["__emulate-robot-version=1.9.10", "__emulate-odk-version=1.6.1"],
        ),
        ("odk-1.6", "commands-odk-1.6.tsv", &["__emulate-robot-version=1.9.8", "__emulate-odk-version=1.6.0"]),
    ];
    let commands = releases.iter().flat_map(|(release, list, emulated)| {
        let lines: Vec<String> = read(&dir.join(list)).lines().map(str::to_string).collect();
        lines.into_iter().map(move |line| (*release, *emulated, line))
    });
    let mut wrong = Vec::new();
    for (release, emulated, line) in commands {
        let (name, command) = line.split_once('\t').unwrap();
        let split = name.starts_with("split-");
        let out = scratch::dir().join(format!("sssom-commands-{release}-{name}{}", if split { "" } else { ".tsv" }));
        let _ = std::fs::remove_dir_all(&out);
        let run = Command::new(BIN)
            .args(emulated)
            .arg("sssom")
            .args(command.split(' '))
            .arg(if split { "-d" } else { "-o" })
            .arg(&out)
            .current_dir(&dir)
            .output()
            .unwrap();
        assert!(run.status.success(), "{release} {command}: {}", String::from_utf8_lossy(&run.stderr));
        let recorded = dir.join(release);
        let mut pairs = vec![(out.clone(), recorded.join(format!("{name}.tsv")))];
        if split {
            let files = |dir: &std::path::Path| {
                let mut names: Vec<_> = std::fs::read_dir(dir).unwrap().map(|f| f.unwrap().file_name()).collect();
                names.sort();
                names
            };
            assert_eq!(files(&out), files(&recorded.join(name)), "{command}: the files it writes");
            pairs = files(&out).iter().map(|f| (out.join(f), recorded.join(name).join(f))).collect();
        }
        for (written, recorded) in pairs {
            let texts = [&written, &recorded].map(|path| read(path));
            let [ours, theirs] = if name.starts_with("diff-") { texts.map(sorted) } else { texts };
            if ours != theirs {
                wrong.push(format!("{release} {command}: compare {} and {}", recorded.display(), written.display()));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A mapping whose prefix nobody declares is refused where mappings are removed, and a
/// removed mapping is the one the other set has, not its negation.
#[test]
fn remove_refuses_an_undeclared_prefix_and_keeps_a_mapping_another_set_denies() {
    let of = |rows: &str| {
        format!(
            "#curie_map:\n#  X: http://example.org/x_\n#  Y: http://example.org/y_\n\
             subject_id\tpredicate_id\tobject_id\tpredicate_modifier\tmapping_justification\n{rows}"
        )
    };
    let set = tmp("remove-from.sssom.tsv", &of("X:1\tskos:exactMatch\tY:1\t\tsemapv:LexicalMatching\n"));
    let denied = tmp("remove-denied.sssom.tsv", &of("X:1\tskos:exactMatch\tY:1\tNot\tsemapv:LexicalMatching\n"));
    let undeclared = tmp("remove-undeclared.sssom.tsv", &of("X:1\tskos:exactMatch\tW:1\t\tsemapv:LexicalMatching\n"));
    let remove = |set: &std::path::Path| {
        run(&["sssom", "remove", set.to_str().unwrap(), "--remove-map", denied.to_str().unwrap()], None)
    };
    let (out, err, code) = remove(&set);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("X:1\tskos:exactMatch\tY:1"), "{out}");
    let (_, err, code) = remove(&undeclared);
    assert_eq!(code, 1);
    assert!(err.contains("undeclared prefix in CURIE: W"), "{err}");
}

/// Each file of a split set declares the prefixes its mappings use in any column, and those
/// the header uses.
#[test]
fn a_split_set_declares_every_prefix_it_uses() {
    let set = tmp(
        "split-declares.sssom.tsv",
        "#curie_map:\n#  X: http://example.org/x_\n#  Y: http://example.org/y_\n#  Z: http://example.org/z_\n\
         #  orcid: https://orcid.org/\n#creator_id:\n#- orcid:1\n\
         subject_id\tpredicate_id\tobject_id\tmapping_justification\tauthor_id\n\
         X:1\tskos:exactMatch\tY:1\tsemapv:LexicalMatching\torcid:2\n\
         X:1\tskos:exactMatch\tZ:1\tsemapv:LexicalMatching\torcid:2\n",
    );
    let out = scratch::dir().join("sssom-split-declares");
    let (_, err, code) = run(&["sssom", "split", set.to_str().unwrap(), "-d", out.to_str().unwrap()], None);
    assert_eq!(code, 0, "{err}");
    let part = std::fs::read_to_string(out.join("x_exactmatch_y.sssom.tsv")).unwrap();
    assert!(part.contains("#   orcid: https://orcid.org/\n"), "{part}");
    assert!(!part.contains("#   Z:"), "{part}");
}

/// `None` in a table is a cell without a value. The label of a node of a graph is what the
/// graph says it is.
#[test]
fn a_null_marker_is_one_in_a_table_alone() {
    let table = tmp(
        "null-marker.sssom.tsv",
        "subject_id\tsubject_label\tpredicate_id\tobject_id\tmapping_justification\n\
         X:1\tNone\tskos:exactMatch\tY:1\tsemapv:LexicalMatching\n",
    );
    let graph = tmp(
        "null-marker.json",
        r#"{"graphs": [{"id": "g", "edges": [], "nodes": [{"id": "http://purl.obolibrary.org/obo/GO_1",
            "lbl": "None", "meta": {"xrefs": [{"val": "HP:1"}]}}]}]}"#,
    );
    let (out, err, code) = run(&["sssom", "convert", table.to_str().unwrap()], None);
    assert_eq!(code, 0, "{err}");
    assert!(!out.contains("None"), "{out}");
    let (out, err, code) = run(&["sssom", "parse", graph.to_str().unwrap(), "-I", "obographs-json"], None);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("GO:1\tNone\t"), "{out}");
}

/// A cell holds a separator, a quotation mark or a line break in quotes, and is read back
/// as it was; a quotation mark that nothing closes is text.
#[test]
fn a_quoted_cell_is_read_and_written() {
    let set = tmp(
        "quoted.sssom.tsv",
        "subject_id\tsubject_label\tpredicate_id\tobject_id\tmapping_justification\tcomment\n\
         X:1\t\"tab\there\"\tskos:exactMatch\tY:1\tsemapv:LexicalMatching\t\"two\nlines \"\"of\"\" it\"\n\
         X:2\t\"open\tskos:exactMatch\tY:2\tsemapv:LexicalMatching\t\n",
    );
    let (json, err, code) = run(&["sssom", "convert", set.to_str().unwrap(), "-O", "json"], None);
    assert_eq!(code, 0, "{err}");
    let json: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(json["mappings"][0]["subject_label"], "tab\there");
    assert_eq!(json["mappings"][0]["comment"], "two\nlines \"of\" it");
    assert_eq!(json["mappings"][1]["subject_label"], "\"open");
    let (table, _, _) = run(&["sssom", "convert", set.to_str().unwrap()], None);
    assert!(table.contains("X:1\t\"tab\there\"\t"), "{table}");
    assert!(table.contains("\t\"two\nlines \"\"of\"\" it\"\n"), "{table}");
    assert!(table.contains("X:2\t\"\"\"open\"\t"), "{table}");
}

#[test]
fn convert_roundtrip_tsv() {
    let f = tmp("a.sssom.tsv", SAMPLE);
    let (out, err, rc) = run(&["sssom", "convert", f.to_str().unwrap()], None);
    assert_eq!(rc, 0, "stderr: {err}");
    // Header preserved (as `# ` YAML), and the records survive.
    assert!(out.contains("# mapping_set_id: https://example.org/set1"), "{out}");
    assert!(out.contains("# curie_map:"), "{out}");
    assert!(out.contains("subject_id\tpredicate_id\tobject_id"), "{out}");
    assert!(out.contains("HP:0000010\tskos:exactMatch\tMP:0000010"), "{out}");
}

#[test]
fn convert_to_json() {
    let f = tmp("b.sssom.tsv", SAMPLE);
    let (out, err, rc) = run(&["sssom", "convert", "-O", "json", f.to_str().unwrap()], None);
    assert_eq!(rc, 0, "stderr: {err}");
    let v: serde_json::Value = serde_json::from_str(&out).expect("valid json");
    assert_eq!(v["mapping_set_id"], "https://example.org/set1");
    assert!(v["mappings"].as_array().unwrap().len() == 3, "{out}");
    assert!(v["curie_map"]["HP"].is_string());
}

#[test]
fn convert_to_owl_turtle() {
    let f = tmp("c.sssom.tsv", SAMPLE);
    let (out, err, rc) = run(&["sssom", "convert", "-O", "owl", f.to_str().unwrap()], None);
    assert_eq!(rc, 0, "stderr: {err}");
    assert!(out.contains("owl:Axiom"), "{out}");
    assert!(out.contains("owl:annotatedSource"), "{out}");
    // Hydrated direct triple present in OWL mode.
    assert!(out.contains("HP:0000010 skos:exactMatch MP:0000010"), "{out}");
}

#[test]
fn sort_orders_rows_and_columns() {
    let f = tmp("d.sssom.tsv", SAMPLE);
    let (out, err, rc) = run(&["sssom", "sort", f.to_str().unwrap()], None);
    assert_eq!(rc, 0, "stderr: {err}");
    let body: Vec<&str> = out.lines().filter(|l| !l.starts_with('#')).collect();
    // First data row after header should be the lowest subject/object/justification.
    assert!(body[0].starts_with("subject_id"), "header first: {out}");
    assert!(body[1].starts_with("HP:0000010"), "{out}");
}

#[test]
fn filter_by_predicate_and_confidence() {
    let f = tmp("e.sssom.tsv", SAMPLE);
    let (out, err, rc) = run(
        &["sssom", "filter", "--object-id", "MP:0000020", f.to_str().unwrap()],
        None,
    );
    assert_eq!(rc, 0, "stderr: {err}");
    let rows = out.lines().filter(|l| l.starts_with("HP:")).count();
    assert_eq!(rows, 1, "{out}");
    assert!(out.contains("HP:0000020"), "{out}");
}

#[test]
fn annotate_sets_metadata() {
    let f = tmp("f.sssom.tsv", SAMPLE);
    let (out, err, rc) = run(
        &["sssom", "annotate", "--mapping-set-title", "My Mappings", f.to_str().unwrap()],
        None,
    );
    assert_eq!(rc, 0, "stderr: {err}");
    assert!(out.contains("# mapping_set_title: My Mappings"), "{out}");
}

/// A text a YAML 1.1 reader would take for a date, a truth value or a number
/// is written in single quotes in the header, and any other text as it is.
/// The expected lines are what `sssom annotate` 0.4.16 (ODK v1.6) writes for
/// these options.
#[test]
fn annotate_quotes_a_text_that_would_read_as_another_value() {
    let f = tmp("dated.sssom.tsv", SAMPLE);
    let (out, err, rc) = run(
        &[
            "sssom", "annotate", "--mapping_date", "2026-12-19", "--mapping_set_title", "yes",
            "--mapping_set_version", "1.10", f.to_str().unwrap(),
        ],
        None,
    );
    assert_eq!(rc, 0, "stderr: {err}");
    for line in [
        "# license: https://creativecommons.org/publicdomain/zero/1.0/\n",
        "# mapping_date: '2026-12-19'\n",
        "# mapping_set_id: https://example.org/set1\n",
        "# mapping_set_title: 'yes'\n",
        "# mapping_set_version: '1.10'\n",
    ] {
        assert!(out.contains(line), "no line `{}` in:\n{out}", line.trim_end());
    }
}

/// Every command that writes a set declares the six prefixes built into SSSOM, whose
/// namespaces a `curie_map` does not change, and writes the rows in order. The expected
/// text is what `sssom` 0.4.18 (ODK v1.6.1) writes for each of these commands.
#[test]
fn a_written_set_declares_the_built_in_prefixes() {
    let set = |curie_map: &str| {
        format!(
            "#curie_map:\n{curie_map}#license: https://example.org/lic\n#mapping_set_id: https://example.org/a\n\
             subject_id\tpredicate_id\tobject_id\tmapping_justification\tconfidence\n\
             X:2\tskos:broadMatch\tY:2\tsemapv:LexicalMatching\t0.5\n\
             X:1\tskos:exactMatch\tY:1\tsemapv:ManualMappingCuration\t0.9\n"
        )
    };
    let own = "#  X: http://example.org/x_\n#  Y: http://example.org/y_\n";
    let expected = "\
# curie_map:
#   X: http://example.org/x_
#   Y: http://example.org/y_
#   owl: http://www.w3.org/2002/07/owl#
#   rdf: http://www.w3.org/1999/02/22-rdf-syntax-ns#
#   rdfs: http://www.w3.org/2000/01/rdf-schema#
#   semapv: https://w3id.org/semapv/vocab/
#   skos: http://www.w3.org/2004/02/skos/core#
#   sssom: https://w3id.org/sssom/
# license: https://example.org/lic
# mapping_set_id: https://example.org/a
VERSIONsubject_id\tpredicate_id\tobject_id\tmapping_justification\tconfidence
X:1\tskos:exactMatch\tY:1\tsemapv:ManualMappingCuration\t0.9
X:2\tskos:broadMatch\tY:2\tsemapv:LexicalMatching\t0.5
";
    let redefined = format!("{own}#  skos: http://example.org/skos#\n");
    for (name, curie_map) in [("own", own), ("redefined", redefined.as_str())] {
        let f = tmp(&format!("built-in-{name}.sssom.tsv"), &set(curie_map));
        for (command, version) in [
            (&["annotate", "--mapping_set_version", "1"][..], "# mapping_set_version: '1'\n"),
            (&["convert"][..], ""),
            (&["dedupe"][..], ""),
            (&["sort"][..], ""),
            (&["parse"][..], ""),
        ] {
            let mut args = vec!["sssom"];
            args.extend(command);
            args.push(f.to_str().unwrap());
            let (out, err, rc) = run(&args, None);
            assert_eq!(rc, 0, "{command:?} {name}: {err}");
            assert_eq!(out, expected.replace("VERSION", version), "{command:?} {name}");
        }
    }
}

#[test]
fn dedupe_keeps_highest_confidence() {
    let f = tmp("g.sssom.tsv", SAMPLE);
    let (out, err, rc) = run(&["sssom", "dedupe", f.to_str().unwrap()], None);
    assert_eq!(rc, 0, "stderr: {err}");
    // The duplicate HP:0000010→MP:0000010 (0.8 vs 0.5) collapses to one row.
    let rows = out.matches("HP:0000010\tskos:exactMatch\tMP:0000010").count();
    assert_eq!(rows, 1, "{out}");
    assert!(out.contains("\t0.8"), "kept higher confidence: {out}");
}

#[test]
fn invert_swaps_subject_object() {
    let f = tmp("h.sssom.tsv", SAMPLE);
    let (out, err, rc) =
        run(&["sssom", "invert", "--no-merge-inverted", f.to_str().unwrap()], None);
    assert_eq!(rc, 0, "stderr: {err}");
    // exactMatch is symmetric, so inverted rows have MP as subject.
    assert!(out.contains("MP:0000010\tskos:exactMatch\tHP:0000010"), "{out}");
    assert!(out.contains("semapv:MappingInversion"), "{out}");
}

#[test]
fn validate_clean_file_passes() {
    let f = tmp("i.sssom.tsv", SAMPLE);
    let (_out, _err, rc) = run(&["sssom", "validate", f.to_str().unwrap()], None);
    assert_eq!(rc, 0);
}

#[test]
fn validate_detects_missing_required() {
    let bad = "subject_id\tobject_id\nHP:1\tMP:1\n";
    let f = tmp("bad.sssom.tsv", bad);
    let (_out, err, rc) = run(&["sssom", "validate", f.to_str().unwrap()], None);
    assert_eq!(rc, 1, "should fail validation");
    assert!(err.contains("predicate_id") || err.contains("mapping_justification"), "{err}");
}

#[test]
fn merge_unions_sets() {
    let a = tmp("m1.sssom.tsv", SAMPLE);
    let b = "\
# mapping_set_id: https://example.org/set2
subject_id\tpredicate_id\tobject_id\tmapping_justification
HP:0000030\tskos:exactMatch\tMP:0000030\tsemapv:LexicalMatching
";
    let bf = tmp("m2.sssom.tsv", b);
    let (out, err, rc) =
        run(&["sssom", "merge", a.to_str().unwrap(), bf.to_str().unwrap()], None);
    assert_eq!(rc, 0, "stderr: {err}");
    assert!(out.contains("HP:0000030"), "{out}");
    assert!(out.contains("HP:0000020"), "{out}");
}

#[test]
fn remove_drops_listed_mappings() {
    let f = tmp("r1.sssom.tsv", SAMPLE);
    let rm = "\
subject_id\tpredicate_id\tobject_id\tmapping_justification
HP:0000020\tskos:exactMatch\tMP:0000020\tsemapv:LexicalMatching
";
    let rmf = tmp("rm.sssom.tsv", rm);
    let (out, err, rc) = run(
        &["sssom", "remove", "--remove-map", rmf.to_str().unwrap(), f.to_str().unwrap()],
        None,
    );
    assert_eq!(rc, 0, "stderr: {err}");
    assert!(!out.contains("HP:0000020"), "removed: {out}");
    assert!(out.contains("HP:0000010"), "kept: {out}");
}

#[test]
fn split_writes_per_prefix_files() {
    let f = tmp("s1.sssom.tsv", SAMPLE);
    let dir = scratch::dir().join("sssom-split");
    let (_out, err, rc) = run(
        &["sssom", "split", "-d", dir.to_str().unwrap(), f.to_str().unwrap()],
        None,
    );
    assert_eq!(rc, 0, "stderr: {err}");
    let produced = std::fs::read_dir(&dir).unwrap().count();
    assert!(produced >= 1, "expected at least one split file");
}

#[test]
fn rewire_collapses_equivalent_iris() {
    // A tiny Turtle ontology where MONDO:1 subClassOf MONDO:2, plus an equivalence
    // mapping DOID:1 == MONDO:1. Rewiring should replace DOID:1 with MONDO:1.
    let onto = "\
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
@prefix MONDO: <http://purl.obolibrary.org/obo/MONDO_> .
@prefix DOID: <http://purl.obolibrary.org/obo/DOID_> .
DOID:1 a owl:Class ; rdfs:subClassOf MONDO:2 .
";
    let of = tmp("onto.ttl", onto);
    let maps = "\
# curie_map:
#   MONDO: http://purl.obolibrary.org/obo/MONDO_
#   DOID: http://purl.obolibrary.org/obo/DOID_
# mapping_set_id: https://example.org/eq
subject_id\tpredicate_id\tobject_id\tmapping_justification
DOID:1\towl:equivalentClass\tMONDO:1\tsemapv:ManualMappingCuration
";
    let mf = tmp("eq.sssom.tsv", maps);
    let (out, err, rc) = run(
        &[
            "sssom",
            "rewire",
            "-O",
            "owl",
            "-m",
            mf.to_str().unwrap(),
            of.to_str().unwrap(),
        ],
        None,
    );
    assert_eq!(rc, 0, "stderr: {err}");
    // DOID_1 has been rewired to MONDO_1 in the serialized ontology.
    assert!(out.contains("MONDO_1"), "expected MONDO_1 in output: {out}");
    assert!(!out.contains("DOID_1"), "DOID_1 should be gone: {out}");
}

#[test]
fn xref_extract_from_ontology() {
    // An OBO term carrying an xref becomes an oboInOwl:hasDbXref annotation, which
    // xref-extract turns into a SSSOM mapping with the mapped predicate.
    let obo = "\
format-version: 1.2

[Term]
id: ZFA:0000001
name: thing
xref: UBERON:0000001

[Term]
id: ZFA:0000002
name: other
xref: GO:0000002
";
    let of = tmp("x.obo", obo);
    let out = tmp("xrefs.sssom.tsv", "");
    let (_o, err, rc) = run(
        &[
            // The colon form is the only entry point: these three commands take
            // the global options, so they live on the chain path and not in the
            // standalone SSSOM CLI.
            "sssom:xref-extract",
            "-i",
            of.to_str().unwrap(),
            "--mapping-file",
            out.to_str().unwrap(),
            "--map-prefix-to-predicate",
            "UBERON http://w3id.org/semapv/vocab/crossSpeciesExactMatch",
        ],
        None,
    );
    assert_eq!(rc, 0, "stderr: {err}");
    let written = std::fs::read_to_string(&out).unwrap();
    // Only the UBERON xref is mapped (GO is not in the prefix→predicate map).
    assert!(written.contains("UBERON:0000001"), "{written}");
    assert!(written.contains("crossSpeciesExactMatch"), "{written}");
    assert!(!written.contains("GO:0000002"), "GO xref should be skipped: {written}");
}

#[test]
fn xref_extract_without_a_prefix_map_extracts_nothing() {
    // `XrefExtractor.extract` skips an xref whose prefix has no predicate mapped
    // to it unless `--all-xrefs` was given:
    //   if (!prefixToPredicateMap.containsKey(parts[0]) && !includeGeneric) continue;
    // …with `includeGeneric = line.hasOption("all-xrefs")`. So a bare
    // `sssom:xref-extract -i x.obo` writes an EMPTY mapping set, and `--all-xrefs`
    // is what falls back to `oboInOwl:hasDbXref`.
    let obo = "format-version: 1.2\n\n[Term]\nid: ZFA:0000003\nxref: UBERON:0000003\n";
    let of = tmp("y.obo", obo);
    let out = tmp("xrefs2.sssom.tsv", "");
    let (_o, err, rc) = run(
        &["sssom:xref-extract", "-i", of.to_str().unwrap(), "--mapping-file", out.to_str().unwrap()],
        None,
    );
    assert_eq!(rc, 0, "stderr: {err}");
    assert!(!std::fs::read_to_string(&out).unwrap().contains("UBERON:0000003"));

    let out2 = tmp("xrefs3.sssom.tsv", "");
    let (_o, err, rc) = run(
        &[
            "sssom:xref-extract",
            "-i",
            of.to_str().unwrap(),
            "--all-xrefs",
            "--mapping-file",
            out2.to_str().unwrap(),
        ],
        None,
    );
    assert_eq!(rc, 0, "stderr: {err}");
    let written = std::fs::read_to_string(&out2).unwrap();
    assert!(written.contains("UBERON:0000003"), "{written}");
    assert!(written.contains("hasDbXref"), "{written}");
}

/// An ontology whose cross-references collide: `FMA:1`, `FMA:3`, `MA:10`,
/// `ZFA:7` and `XAO:2` are each claimed by more than one class.
const COLLIDING_XREFS: &str = r#"Prefix(:=<http://purl.obolibrary.org/obo/>)
Prefix(o:=<http://www.geneontology.org/formats/oboInOwl#>)
Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)
Ontology(<http://purl.obolibrary.org/obo/uberon.owl>
Annotation(o:treat-xrefs-as-equivalent "FMA")
Annotation(o:treat-xrefs-as-equivalent "MA")
Annotation(o:treat-xrefs-as-is_a "ZFA")
Annotation(o:treat-xrefs-as-has-subclass "XAO")
Declaration(Class(:UBERON_0000001))
Declaration(Class(:UBERON_0000002))
Declaration(Class(:UBERON_0000003))
Declaration(Class(:UBERON_0000004))
Declaration(Class(:UBERON_0000005))
Declaration(Class(:UBERON_0000006))
AnnotationAssertion(rdfs:label :UBERON_0000001 "one")
AnnotationAssertion(rdfs:label :UBERON_0000002 "two")
AnnotationAssertion(rdfs:label :UBERON_0000003 "three")
AnnotationAssertion(rdfs:label :UBERON_0000004 "four")
AnnotationAssertion(rdfs:label :UBERON_0000005 "five")
AnnotationAssertion(o:hasDbXref :UBERON_0000001 "FMA:1")
AnnotationAssertion(o:hasDbXref :UBERON_0000002 "FMA:1")
AnnotationAssertion(o:hasDbXref :UBERON_0000003 "FMA:1")
AnnotationAssertion(o:hasDbXref :UBERON_0000003 "FMA:3")
AnnotationAssertion(o:hasDbXref :UBERON_0000004 "FMA:3")
AnnotationAssertion(o:hasDbXref :UBERON_0000004 "FMA:4")
AnnotationAssertion(o:hasDbXref :UBERON_0000001 "MA:10")
AnnotationAssertion(o:hasDbXref :UBERON_0000005 "MA:10")
AnnotationAssertion(o:hasDbXref :UBERON_0000005 "MA:11")
AnnotationAssertion(o:hasDbXref :UBERON_0000002 "ZFA:7")
AnnotationAssertion(o:hasDbXref :UBERON_0000006 "ZFA:7")
AnnotationAssertion(o:hasDbXref :UBERON_0000006 "XAO:2")
AnnotationAssertion(o:hasDbXref :UBERON_0000003 "XAO:2")
AnnotationAssertion(o:hasDbXref :UBERON_0000004 "XAO:9")
)
"#;

#[test]
fn xref_extract_drops_duplicates_and_reports_them_under_verbose() {
    // Expected output is ROBOT 1.9.10's with the sssom 1.10.0 plugin (ODK
    // v1.6.1), the same three times over.
    let of = tmp("colliding.ofn", COLLIDING_XREFS);
    let out = tmp("colliding.sssom.tsv", "");
    let (log, err, rc) = run(
        &[
            "merge",
            "-i",
            of.to_str().unwrap(),
            "--collapse-import-closure",
            "false",
            "sssom:xref-extract",
            "--mapping-file",
            out.to_str().unwrap(),
            "-v",
            "--drop-duplicates",
            "--prefix",
            "FMA:   http://purl.org/sig/ont/fma/fma",
        ],
        None,
    );
    assert_eq!(rc, 0, "stderr: {err}");
    // `ZFA` is declared by no row: its one cross-reference was a duplicate.
    assert_eq!(
        std::fs::read_to_string(&out).unwrap(),
        "#curie_map:\n\
         #  FMA: http://purl.org/sig/ont/fma/fma\n\
         #  MA: http://purl.obolibrary.org/obo/MA_\n\
         #  UBERON: http://purl.obolibrary.org/obo/UBERON_\n\
         #  XAO: http://purl.obolibrary.org/obo/XAO_\n\
         #mapping_set_id: http://purl.obolibrary.org/obo/uberon/mappings.sssom.tsv\n\
         #license: https://w3id.org/sssom/license/all-rights-reserved\n\
         #subject_source: http://purl.obolibrary.org/obo/uberon.owl\n\
         subject_id\tsubject_label\tpredicate_id\tobject_id\tmapping_justification\tmapping_cardinality\n\
         UBERON:0000004\tfour\tskos:exactMatch\tFMA:4\tsemapv:UnspecifiedMatching\t1:n\n\
         UBERON:0000004\tfour\tskos:narrowMatch\tXAO:9\tsemapv:UnspecifiedMatching\t1:n\n\
         UBERON:0000005\tfive\tskos:exactMatch\tMA:11\tsemapv:UnspecifiedMatching\t1:n\n"
    );
    // Each line is `<date> <time> WARN  <logger> - <message>`; the clock and the
    // duration are all that may differ.
    let lines: Vec<String> = log
        .lines()
        .map(|l| {
            let rest = l.splitn(3, ' ').nth(2).unwrap_or(l);
            match rest.find(" took ") {
                Some(i) => format!("{} took N seconds", &rest[..i]),
                None => rest.to_string(),
            }
        })
        .collect();
    let ignored = "WARN  org.incenp.obofoundry.sssom.robot.XrefExtractCommand - Cross-reference ignored:";
    assert_eq!(
        lines,
        [
            format!("{ignored} ZFA:7 mapped to UBERON:0000002, UBERON:0000006"),
            format!("{ignored} XAO:2 mapped to UBERON:0000003, UBERON:0000006"),
            format!("{ignored} FMA:3 mapped to UBERON:0000004, UBERON:0000003"),
            format!("{ignored} MA:10 mapped to UBERON:0000001, UBERON:0000005"),
            format!("{ignored} FMA:1 mapped to UBERON:0000002, UBERON:0000003, UBERON:0000001"),
            "WARN  org.obolibrary.robot.CommandManager - Subcommand Timing: sssom:xref-extract took N seconds"
                .to_string(),
        ]
    );

    // With no `treat-xrefs-as-*` declaration nothing is extracted, and the set
    // still states a licence and the four required columns, but no source.
    let bare: String = COLLIDING_XREFS.lines().filter(|l| !l.starts_with("Annotation(")).map(|l| format!("{l}\n")).collect();
    let of = tmp("bare.ofn", &bare);
    let out = tmp("bare.sssom.tsv", "");
    let (_log, err, rc) = run(
        &["merge", "-i", of.to_str().unwrap(), "sssom:xref-extract", "--mapping-file", out.to_str().unwrap()],
        None,
    );
    assert_eq!(rc, 0, "stderr: {err}");
    assert_eq!(
        std::fs::read_to_string(&out).unwrap(),
        "#mapping_set_id: http://purl.obolibrary.org/obo/uberon/mappings.sssom.tsv\n\
         #license: https://w3id.org/sssom/license/all-rights-reserved\n\
         subject_id\tpredicate_id\tobject_id\tmapping_justification\n"
    );
}

#[test]
fn parse_predicate_filter() {
    let f = tmp("p1.sssom.tsv", SAMPLE);
    let (out, err, rc) = run(
        &[
            "sssom",
            "parse",
            "-F",
            "skos:exactMatch",
            f.to_str().unwrap(),
        ],
        None,
    );
    assert_eq!(rc, 0, "stderr: {err}");
    assert!(out.contains("HP:0000010"), "{out}");
}

// ── the remaining subcommands ────────────────────────────────────────────────

#[test]
fn diff_tags_unique_and_common() {
    // SAMPLE has the (HP:10,MP:10) and (HP:20,MP:20) pairs; set2 shares (HP:10,MP:10)
    // and adds (HP:30,MP:30). diff keys on the unordered (subject,object) pair.
    let a = tmp("diff_a.sssom.tsv", SAMPLE);
    let b = "\
# mapping_set_id: https://example.org/set2
subject_id\tpredicate_id\tobject_id\tmapping_justification\tconfidence
HP:0000010\tskos:exactMatch\tMP:0000010\tsemapv:LexicalMatching\t0.7
HP:0000030\tskos:exactMatch\tMP:0000030\tsemapv:LexicalMatching\t0.6
";
    let bf = tmp("diff_b.sssom.tsv", b);
    let (out, err, rc) =
        run(&["sssom", "diff", a.to_str().unwrap(), bf.to_str().unwrap()], None);
    assert_eq!(rc, 0, "stderr: {err}");
    // A `comment` column tags each row's provenance.
    assert!(out.contains("comment"), "comment column present: {out}");
    assert!(out.contains("COMMON_TO_BOTH"), "shared pair tagged: {out}");
    assert!(out.contains("UNIQUE_1"), "HP:0000020 only in A: {out}");
    assert!(out.contains("UNIQUE_2") && out.contains("HP:0000030"), "HP:0000030 only in B: {out}");
}

#[test]
fn partition_splits_into_components() {
    // SAMPLE's two disjoint pairs (HP:10↔MP:10, HP:20↔MP:20) are separate cliques.
    let f = tmp("part.sssom.tsv", SAMPLE);
    let dir = scratch::dir().join("sssom-part");
    let (_o, err, rc) = run(
        &["sssom", "partition", "-d", dir.to_str().unwrap(), f.to_str().unwrap()],
        None,
    );
    assert_eq!(rc, 0, "stderr: {err}");
    let files: Vec<_> = std::fs::read_dir(&dir).unwrap().filter_map(|e| e.ok()).collect();
    assert_eq!(files.len(), 2, "two connected components → two partition files");
}

#[test]
fn cliquesummary_lists_cliques() {
    let f = tmp("clq.sssom.tsv", SAMPLE);
    let (out, err, rc) = run(&["sssom", "cliquesummary", f.to_str().unwrap()], None);
    assert_eq!(rc, 0, "stderr: {err}");
    assert!(out.starts_with("clique_id\tsize\tmembers"), "header: {out}");
    // Two cliques, each of size 2 (a subject + its object).
    let rows: Vec<&str> = out.lines().skip(1).filter(|l| !l.is_empty()).collect();
    assert_eq!(rows.len(), 2, "{out}");
    assert!(rows.iter().all(|r| r.contains("\t2\t")), "each clique has 2 members: {out}");
    assert!(out.contains("HP:0000010") && out.contains("MP:0000010"), "members listed: {out}");
}

#[test]
fn crosstab_tabulates_counts() {
    let f = tmp("xt.sssom.tsv", SAMPLE);
    // No categories in SAMPLE, so tabulate over subject/object ids directly.
    let (out, err, rc) = run(
        &["sssom", "crosstab", "-f", "subject_id", "object_id", f.to_str().unwrap()],
        None,
    );
    assert_eq!(rc, 0, "stderr: {err}");
    assert!(out.starts_with("subject_id\t"), "row-field header: {out}");
    assert!(out.contains("MP:0000010"), "object_id as a column: {out}");
    // (HP:0000010, MP:0000010) occurs twice in SAMPLE.
    let hp10 = out.lines().find(|l| l.starts_with("HP:0000010")).expect("HP:0000010 row");
    assert!(hp10.contains('2'), "duplicate pair counted twice: {hp10}");
}

#[test]
fn correlations_runs_like_crosstab() {
    let f = tmp("corr.sssom.tsv", SAMPLE);
    let (out, err, rc) = run(
        &["sssom", "correlations", "-f", "subject_id", "object_id", f.to_str().unwrap()],
        None,
    );
    assert_eq!(rc, 0, "stderr: {err}");
    assert!(out.starts_with("subject_id\t"), "{out}");
}

#[test]
fn reconcile_prefixes_rewrites_synonyms() {
    let f = tmp("rec.sssom.tsv", SAMPLE);
    // Map the alias prefix `MP` onto the canonical `MOUSE`.
    let cfg = "\
prefix_synonyms:
  MP: MOUSE
prefixes:
  MOUSE: http://purl.obolibrary.org/obo/MP_
";
    let cfgf = tmp("reconcile.yaml", cfg);
    let (out, err, rc) = run(
        &["sssom", "reconcile-prefixes", "-p", cfgf.to_str().unwrap(), f.to_str().unwrap()],
        None,
    );
    assert_eq!(rc, 0, "stderr: {err}");
    assert!(out.contains("MOUSE:0000010"), "object CURIE reconciled: {out}");
    assert!(!out.contains("MP:0000010"), "old prefix gone from data: {out}");
}

#[test]
fn convert_to_fhir_json() {
    let f = tmp("fhir.sssom.tsv", SAMPLE);
    let (out, err, rc) =
        run(&["sssom", "convert", "-O", "fhir_json", f.to_str().unwrap()], None);
    assert_eq!(rc, 0, "stderr: {err}");
    let v: serde_json::Value = serde_json::from_str(&out).expect("valid json");
    assert_eq!(v["resourceType"], "ConceptMap");
    let elems = v["group"][0]["element"].as_array().expect("elements");
    assert!(elems.iter().any(|e| e["code"] == "HP:0000010"), "{out}");
    // skos:exactMatch maps to FHIR equivalence "equivalent".
    assert!(
        elems.iter().any(|e| e["target"][0]["equivalence"] == "equivalent"),
        "{out}"
    );
}

#[test]
fn convert_to_ontoportal_json() {
    let f = tmp("op.sssom.tsv", SAMPLE);
    let (out, err, rc) =
        run(&["sssom", "convert", "-O", "ontoportal_json", f.to_str().unwrap()], None);
    assert_eq!(rc, 0, "stderr: {err}");
    let v: serde_json::Value = serde_json::from_str(&out).expect("valid json array");
    let arr = v.as_array().expect("array");
    assert!(!arr.is_empty(), "{out}");
    // CURIEs are expanded to full IRIs in the `classes` pair.
    assert!(
        arr.iter().any(|m| m["classes"]
            .as_array()
            .map(|c| c.iter().any(|x| x == "http://purl.obolibrary.org/obo/HP_0000010"))
            .unwrap_or(false)),
        "{out}"
    );
}

#[test]
fn parse_obographs_json() {
    // `from_obographs` keeps an edge only when its predicate is one of the seven
    // `DEFAULT_MAPPING_PROPERTIES`, compared as a full IRI — obographs writes
    // `is_a` or an IRI, never a CURIE — and every id is compressed through the
    // converter, so the rows carry CURIEs and not the IRIs that went in.
    let json = r#"{"graphs":[{"nodes":[{"id":"http://purl.obolibrary.org/obo/HP_0000001","lbl":"All"}],"edges":[{"sub":"http://purl.obolibrary.org/obo/HP_0000001","pred":"http://www.w3.org/2004/02/skos/core#exactMatch","obj":"http://purl.obolibrary.org/obo/MP_0000001"},{"sub":"http://purl.obolibrary.org/obo/HP_0000001","pred":"is_a","obj":"http://purl.obolibrary.org/obo/HP_0000000"}]}]}"#;
    let f = tmp("og.json", json);
    let (out, err, rc) = run(
        &["sssom", "parse", "-I", "obographs-json", f.to_str().unwrap()],
        None,
    );
    assert_eq!(rc, 0, "stderr: {err}");
    assert!(out.contains("HP:0000001"), "subject: {out}");
    assert!(out.contains("MP:0000001"), "object: {out}");
    assert!(out.contains("skos:exactMatch"), "mapping predicate: {out}");
    // A node's own `lbl` becomes `subject_label`.
    assert!(out.contains("All"), "subject label: {out}");
    // `is_a` reads as rdfs:subClassOf, which is not a mapping predicate.
    assert!(!out.contains("HP:0000000"), "is_a edge skipped: {out}");
}

#[test]
fn parse_alignment_xml() {
    let xml = "\
<?xml version=\"1.0\"?>
<rdf:RDF><Alignment><map><Cell>
<entity1 rdf:resource=\"http://example.org/A\"/>
<entity2 rdf:resource=\"http://example.org/B\"/>
<relation>=</relation><measure>0.95</measure>
</Cell></map></Alignment></rdf:RDF>
";
    let f = tmp("align.xml", xml);
    let (out, err, rc) = run(
        &["sssom", "parse", "-I", "alignment-api-xml", f.to_str().unwrap()],
        None,
    );
    assert_eq!(rc, 0, "stderr: {err}");
    assert!(out.contains("http://example.org/A"), "subject: {out}");
    assert!(out.contains("http://example.org/B"), "object: {out}");
    assert!(out.contains("skos:exactMatch"), "= → exactMatch: {out}");
    assert!(out.contains("0.95"), "measure → confidence: {out}");
}

// ── SSSOM 1.1 conformance ─────────────────────────────────────────────────────

/// A fully conformant (1.0-feature) set: required set slots + a clean mapping.
const CLEAN: &str = "\
# curie_map:
#   HP: http://purl.obolibrary.org/obo/HP_
#   MP: http://purl.obolibrary.org/obo/MP_
# license: https://creativecommons.org/publicdomain/zero/1.0/
# mapping_set_id: https://example.org/set1
subject_id\tpredicate_id\tobject_id\tmapping_justification
HP:0000010\tskos:exactMatch\tMP:0000010\tsemapv:LexicalMatching
";

fn validate(content: &str, name: &str) -> (String, i32) {
    let f = tmp(name, content);
    let (_o, err, rc) = run(&["sssom", "validate", f.to_str().unwrap()], None);
    (err, rc)
}

#[test]
fn conformance_clean_set_passes() {
    let (_e, rc) = validate(CLEAN, "conf_clean.sssom.tsv");
    assert_eq!(rc, 0);
}

#[test]
fn conformance_rejects_missing_license() {
    let no_license = CLEAN.replace("# license: https://creativecommons.org/publicdomain/zero/1.0/\n", "");
    let (err, rc) = validate(&no_license, "conf_nolicense.sssom.tsv");
    assert_eq!(rc, 1);
    assert!(err.contains("license"), "{err}");
}

#[test]
fn conformance_rejects_bad_justification() {
    let bad = CLEAN.replace("semapv:LexicalMatching", "semapv:Bogus");
    let (err, rc) = validate(&bad, "conf_just.sssom.tsv");
    assert_eq!(rc, 1);
    assert!(err.contains("mapping_justification"), "{err}");
}

#[test]
fn conformance_rejects_bad_entity_type() {
    let bad = CLEAN
        .replace(
            "subject_id\tpredicate_id\tobject_id\tmapping_justification",
            "subject_id\tpredicate_id\tobject_id\tmapping_justification\tsubject_type",
        )
        .replace(
            "HP:0000010\tskos:exactMatch\tMP:0000010\tsemapv:LexicalMatching",
            "HP:0000010\tskos:exactMatch\tMP:0000010\tsemapv:LexicalMatching\towl klass",
        );
    let (err, rc) = validate(&bad, "conf_type.sssom.tsv");
    assert_eq!(rc, 1);
    assert!(err.contains("subject_type"), "{err}");
}

#[test]
fn conformance_rejects_confidence_out_of_range() {
    let bad = CLEAN
        .replace(
            "subject_id\tpredicate_id\tobject_id\tmapping_justification",
            "subject_id\tpredicate_id\tobject_id\tmapping_justification\tconfidence",
        )
        .replace(
            "HP:0000010\tskos:exactMatch\tMP:0000010\tsemapv:LexicalMatching",
            "HP:0000010\tskos:exactMatch\tMP:0000010\tsemapv:LexicalMatching\t1.5",
        );
    let (err, rc) = validate(&bad, "conf_conf.sssom.tsv");
    assert_eq!(rc, 1);
    assert!(err.contains("confidence"), "{err}");
}

#[test]
fn conformance_rejects_self_contradictory_version() {
    let bad = CLEAN.replace("# license:", "# sssom_version: '1.0'\n# license:");
    let (err, rc) = validate(&bad, "conf_v10.sssom.tsv");
    assert_eq!(rc, 1);
    assert!(err.contains("self-contradictory"), "{err}");
}

#[test]
fn conformance_rejects_undeclared_1_1_version() {
    // record_id is a 1.1 feature, so the set MUST declare sssom_version: 1.1.
    let bad = CLEAN
        .replace(
            "subject_id\tpredicate_id\tobject_id\tmapping_justification",
            "subject_id\tpredicate_id\tobject_id\tmapping_justification\trecord_id",
        )
        .replace(
            "HP:0000010\tskos:exactMatch\tMP:0000010\tsemapv:LexicalMatching",
            "HP:0000010\tskos:exactMatch\tMP:0000010\tsemapv:LexicalMatching\tex:rec1",
        );
    let (err, rc) = validate(&bad, "conf_undeclared.sssom.tsv");
    assert_eq!(rc, 1);
    assert!(err.contains("1.1"), "{err}");
}

#[test]
fn conformance_accepts_literal_mapping() {
    // object is a bare literal: object_type=rdfs literal, object_label carries it,
    // object_id may be omitted entirely.
    let lit = "\
# curie_map:
#   HP: http://purl.obolibrary.org/obo/HP_
# license: https://creativecommons.org/publicdomain/zero/1.0/
# mapping_set_id: https://example.org/lit
subject_id\tpredicate_id\tobject_type\tobject_label\tmapping_justification
HP:0000010\tskos:exactMatch\trdfs literal\tsome free text\tsemapv:LexicalMatching
";
    let (err, rc) = validate(lit, "conf_literal.sssom.tsv");
    assert_eq!(rc, 0, "{err}");
}

#[test]
fn conformance_rejects_review_without_reviewer() {
    let bad = "\
# license: https://creativecommons.org/publicdomain/zero/1.0/
# mapping_set_id: https://example.org/rev
# sssom_version: '1.1'
subject_id\tpredicate_id\tobject_id\tmapping_justification\treview_date
HP:0000010\tskos:exactMatch\tMP:0000010\tsemapv:LexicalMatching\t2020-01-01
";
    let f = tmp("conf_review.sssom.tsv", bad);
    // HP/MP not declared here; isolate the cross-field check.
    let (_o, err, rc) = run(
        &["sssom", "validate", "--validation-types", "crossfield", f.to_str().unwrap()],
        None,
    );
    assert_eq!(rc, 1);
    assert!(err.contains("reviewer"), "{err}");
}

#[test]
fn conformance_rejects_extension_slot_collision() {
    let bad = "\
# license: https://creativecommons.org/publicdomain/zero/1.0/
# mapping_set_id: https://example.org/ext
# extension_definitions:
#   - slot_name: subject_id
#     property: http://example.org/p
subject_id\tpredicate_id\tobject_id\tmapping_justification
HP:0000010\tskos:exactMatch\tMP:0000010\tsemapv:LexicalMatching
";
    let f = tmp("conf_ext.sssom.tsv", bad);
    let (_o, err, rc) = run(
        &["sssom", "validate", "--validation-types", "extension", f.to_str().unwrap()],
        None,
    );
    assert_eq!(rc, 1);
    assert!(err.contains("collides"), "{err}");
}

#[test]
fn conformance_rejects_partial_record_id() {
    let bad = "\
# license: https://creativecommons.org/publicdomain/zero/1.0/
# mapping_set_id: https://example.org/rid
# sssom_version: '1.1'
subject_id\tpredicate_id\tobject_id\tmapping_justification\trecord_id
HP:0000010\tskos:exactMatch\tMP:0000010\tsemapv:LexicalMatching\tex:r1
HP:0000020\tskos:exactMatch\tMP:0000020\tsemapv:LexicalMatching\t
";
    let f = tmp("conf_rid.sssom.tsv", bad);
    let (_o, err, rc) = run(
        &["sssom", "validate", "--validation-types", "record_id", f.to_str().unwrap()],
        None,
    );
    assert_eq!(rc, 1);
    assert!(err.contains("all-or-none"), "{err}");
}

#[test]
fn convert_never_declares_a_version_the_set_did_not() {
    // A set is written at the version it DECLARES. Carrying a 1.1 slot —
    // `record_id` on a record, `mapping_set_confidence` on the set — is a fact
    // about the data and not an instruction to the writer, so an undeclared set
    // stays undeclared through a convert.
    let f = tmp(
        "conf_writever.sssom.tsv",
        "\
# license: https://creativecommons.org/publicdomain/zero/1.0/
# mapping_set_confidence: 0.9
# mapping_set_id: https://example.org/w
subject_id\tpredicate_id\tobject_id\tmapping_justification\trecord_id
HP:0000010\tskos:exactMatch\tMP:0000010\tsemapv:LexicalMatching\tex:r1
",
    );
    let (out, err, rc) = run(&["sssom", "convert", f.to_str().unwrap()], None);
    assert_eq!(rc, 0, "{err}");
    assert!(!out.contains("sssom_version"), "no version invented: {out}");
    // A declaration that IS there survives, and so do the slots it licenses.
    let g = tmp(
        "conf_writever_declared.sssom.tsv",
        "\
# license: https://creativecommons.org/publicdomain/zero/1.0/
# mapping_set_confidence: 0.9
# mapping_set_id: https://example.org/w3
# sssom_version: \"1.1\"
subject_id\tpredicate_id\tobject_id\tmapping_justification\trecord_id
HP:0000010\tskos:exactMatch\tMP:0000010\tsemapv:LexicalMatching\tex:r1
",
    );
    let (out, err, rc) = run(&["sssom", "convert", g.to_str().unwrap()], None);
    assert_eq!(rc, 0, "{err}");
    assert!(out.contains("sssom_version: '1.1'"), "declaration survives: {out}");
    assert!(out.contains("record_id"), "and the slots it licenses: {out}");
}

#[test]
fn multivalued_pipe_escaping_round_trips_through_json() {
    // author_label is multivalued; one element contains a literal pipe (\|).
    let f = tmp(
        "conf_escape.sssom.tsv",
        "\
# license: https://creativecommons.org/publicdomain/zero/1.0/
# mapping_set_id: https://example.org/esc
subject_id\tpredicate_id\tobject_id\tmapping_justification\tauthor_label
HP:0000010\tskos:exactMatch\tMP:0000010\tsemapv:LexicalMatching\tSmith\\|Jones|Doe
",
    );
    let (out, err, rc) = run(&["sssom", "convert", "-O", "json", f.to_str().unwrap()], None);
    assert_eq!(rc, 0, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).expect("valid json");
    let labels = v["mappings"][0]["author_label"].as_array().expect("array");
    // The escaped pipe is one element "Smith|Jones", not two.
    assert_eq!(labels.len(), 2, "{out}");
    assert_eq!(labels[0], "Smith|Jones", "{out}");
    assert_eq!(labels[1], "Doe", "{out}");
}

#[test]
fn conformance_typed_extension_value() {
    let header = "\
# curie_map:
#   HP: http://purl.obolibrary.org/obo/HP_
#   MP: http://purl.obolibrary.org/obo/MP_
# license: https://creativecommons.org/publicdomain/zero/1.0/
# mapping_set_id: https://example.org/ext
# extension_definitions:
#   - slot_name: ext_score
#     property: http://example.org/score
#     type_hint: xsd:integer
subject_id\tpredicate_id\tobject_id\tmapping_justification\text_score
";
    // Non-integer extension value fails the type_hint check.
    let bad = format!("{header}HP:0000010\tskos:exactMatch\tMP:0000010\tsemapv:LexicalMatching\tnotnum\n");
    let f = tmp("ext_bad.sssom.tsv", &bad);
    let (_o, err, rc) = run(
        &["sssom", "validate", "--validation-types", "extension", f.to_str().unwrap()],
        None,
    );
    assert_eq!(rc, 1);
    assert!(err.contains("ext_score") && err.contains("xsd:integer"), "{err}");
    // A valid integer passes the full check.
    let good = format!("{header}HP:0000010\tskos:exactMatch\tMP:0000010\tsemapv:LexicalMatching\t42\n");
    let (_e, rc2) = validate(&good, "ext_good.sssom.tsv");
    assert_eq!(rc2, 0);
}

#[test]
fn conformance_structure_rejects_stray_comment() {
    let bad = format!("{CLEAN}# a stray comment after the table\n");
    let f = tmp("struct_stray.sssom.tsv", &bad);
    let (_o, err, rc) = run(
        &["sssom", "validate", "--validation-types", "structure", f.to_str().unwrap()],
        None,
    );
    assert_eq!(rc, 1);
    assert!(err.contains("stray"), "{err}");
}

#[test]
fn conformance_structure_rejects_blank_line_in_header() {
    let bad = "\
# license: https://creativecommons.org/publicdomain/zero/1.0/

# mapping_set_id: https://example.org/s
subject_id\tpredicate_id\tobject_id\tmapping_justification
HP:0000010\tskos:exactMatch\tMP:0000010\tsemapv:LexicalMatching
";
    let f = tmp("struct_blank.sssom.tsv", bad);
    let (_o, err, rc) = run(
        &["sssom", "validate", "--validation-types", "structure", f.to_str().unwrap()],
        None,
    );
    assert_eq!(rc, 1);
    assert!(err.contains("blank line"), "{err}");
}

#[test]
fn conformance_structure_rejects_bom() {
    let bad = format!("\u{feff}{CLEAN}");
    let f = tmp("struct_bom.sssom.tsv", &bad);
    let (_o, err, rc) = run(
        &["sssom", "validate", "--validation-types", "structure", f.to_str().unwrap()],
        None,
    );
    assert_eq!(rc, 1);
    assert!(err.contains("BOM"), "{err}");
}

#[test]
fn convert_canonical_prunes_prefixes_rounds_and_sorts() {
    let f = tmp(
        "canon.sssom.tsv",
        "\
# curie_map:
#   HP: http://purl.obolibrary.org/obo/HP_
#   MP: http://purl.obolibrary.org/obo/MP_
#   UNUSED: http://example.org/u_
#   skos: http://www.w3.org/2004/02/skos/core#
# license: https://creativecommons.org/publicdomain/zero/1.0/
# mapping_set_id: https://example.org/c
subject_id\tpredicate_id\tobject_id\tmapping_justification\tconfidence
HP:0000020\tskos:exactMatch\tMP:0000020\tsemapv:LexicalMatching\t0.123456
HP:0000010\tskos:exactMatch\tMP:0000010\tsemapv:LexicalMatching\t0.9
",
    );
    let (out, err, rc) = run(&["sssom", "convert", "--canonical", f.to_str().unwrap()], None);
    assert_eq!(rc, 0, "{err}");
    // Unused and built-in prefixes are dropped from the curie_map.
    assert!(!out.contains("UNUSED"), "unused prefix dropped: {out}");
    assert!(!out.contains("#   skos:"), "built-in prefix dropped: {out}");
    assert!(out.contains("HP:"), "used prefix kept: {out}");
    // Floats rounded to <=3 decimals.
    assert!(out.contains("0.123") && !out.contains("0.123456"), "rounded: {out}");
    // Records sorted lexicographically (HP:0000010 before HP:0000020).
    let i10 = out.find("HP:0000010").unwrap();
    let i20 = out.find("HP:0000020").unwrap();
    assert!(i10 < i20, "rows sorted: {out}");
}

/// A rule written as `FILTER { action; action; }` applies its body.
///
/// The block form is how UBERON's bridge rulesets are written, and its body is a
/// list of bare ACTIONS — no `->` of their own. Reading the body as a ruleset
/// dropped every statement in it, leaving a rule that matched and did nothing:
/// the Xenopus life-stage bridge came out with none of its annotations or
/// equivalences. `%{subject_label}` names the mapping set's own column, and the
/// subject need not be in the ontology at all.
#[test]
fn inject_applies_a_rule_block() {
    let ont = tmp(
        "block.ofn",
        "Prefix(obo:=<http://purl.obolibrary.org/obo/>)\n\
         Ontology(<http://x.org/block>\n\
         Declaration(Class(obo:XAO_1000000))\n\
         Declaration(Class(obo:XAO_0000437))\n\
         SubClassOf(obo:XAO_0000437 obo:XAO_1000000)\n\
         )\n",
    );
    let map = tmp(
        "block.sssom.tsv",
        "#curie_map:\n\
         #  UBERON: http://purl.obolibrary.org/obo/UBERON_\n\
         #  XAO: http://purl.obolibrary.org/obo/XAO_\n\
         #  semapv: https://w3id.org/semapv/vocab/\n\
         subject_id\tsubject_label\tpredicate_id\tobject_id\tmapping_justification\n\
         UBERON:0000071\tdeath stage\tsemapv:crossSpeciesExactMatch\tXAO:0000437\tsemapv:UnspecifiedMatching\n",
    );
    let rules = tmp(
        "block.rules",
        "prefix BFO: <http://purl.obolibrary.org/obo/BFO_>\n\
         prefix NCBITaxon: <http://purl.obolibrary.org/obo/NCBITaxon_>\n\
         prefix UBERON: <http://purl.obolibrary.org/obo/UBERON_>\n\
         prefix XAO: <http://purl.obolibrary.org/obo/XAO_>\n\
         prefix IAO: <http://purl.obolibrary.org/obo/IAO_>\n\
         declare(BFO:0000066, /type=\"object_property\");\n\
         declare(NCBITaxon:8353);\n\
         subject==UBERON:* predicate==semapv:crossSpeciesExactMatch is_a(%{object_id}, XAO:1000000) -> {\n\
         \x20   annotate(%{object_id}, IAO:0000589, \"%{subject_label} (xenopus)\");\n\
         \x20   create_axiom(\"%object_id EquivalentTo: %subject_id and (BFO:0000066 some NCBITaxon:8353)\");\n\
         }\n",
    );
    let out = tmp("block-out.ofn", "");
    let (_, err, code) = run(
        &[
            "sssom:inject",
            "-i",
            ont.to_str().unwrap(),
            "--sssom",
            map.to_str().unwrap(),
            "--ruleset",
            rules.to_str().unwrap(),
            "-o",
            out.to_str().unwrap(),
        ],
        None,
    );
    assert_eq!(code, 0, "inject failed: {err}");
    let text = std::fs::read_to_string(&out).unwrap();
    assert!(
        text.contains("\"death stage (xenopus)\""),
        "the block's annotate() did not run, or %{{subject_label}} did not resolve:\n{text}"
    );
    assert!(
        text.contains("EquivalentClasses"),
        "the block's create_axiom() did not run:\n{text}"
    );
}

/// A rule's template keeps text that is not ASCII as written around the slots it
/// fills: the annotation reads `stade de décès — xénope`.
#[test]
fn inject_keeps_template_text_that_is_not_ascii() {
    let ont = tmp(
        "accents.ofn",
        "Prefix(obo:=<http://purl.obolibrary.org/obo/>)\n\
         Ontology(<http://x.org/accents>\n\
         Declaration(Class(obo:XAO_0000437))\n\
         )\n",
    );
    let map = tmp(
        "accents.sssom.tsv",
        "#curie_map:\n\
         #  UBERON: http://purl.obolibrary.org/obo/UBERON_\n\
         #  XAO: http://purl.obolibrary.org/obo/XAO_\n\
         #  semapv: https://w3id.org/semapv/vocab/\n\
         subject_id\tsubject_label\tpredicate_id\tobject_id\tmapping_justification\n\
         UBERON:0000071\tstade de décès\tsemapv:crossSpeciesExactMatch\tXAO:0000437\tsemapv:UnspecifiedMatching\n",
    );
    let rules = tmp(
        "accents.rules",
        "prefix UBERON: <http://purl.obolibrary.org/obo/UBERON_>\n\
         prefix XAO: <http://purl.obolibrary.org/obo/XAO_>\n\
         prefix IAO: <http://purl.obolibrary.org/obo/IAO_>\n\
         subject==UBERON:* predicate==semapv:crossSpeciesExactMatch -> {\n\
         \x20   annotate(%{object_id}, IAO:0000589, \"%{subject_label} — xénope\");\n\
         }\n",
    );
    let out = tmp("accents-out.ofn", "");
    let (_, err, code) = run(
        &[
            "sssom:inject",
            "-i",
            ont.to_str().unwrap(),
            "--sssom",
            map.to_str().unwrap(),
            "--ruleset",
            rules.to_str().unwrap(),
            "-o",
            out.to_str().unwrap(),
        ],
        None,
    );
    assert_eq!(code, 0, "inject failed: {err}");
    let text = std::fs::read_to_string(&out).unwrap();
    assert!(text.contains("\"stade de décès — xénope\""), "the template's own text changed:\n{text}");
}

/// The answers a file of `scripts/gen_sssom_plugin_fixture.sh` holds, each after a line
/// `==> N <==`.
fn recorded(name: &str) -> Vec<String> {
    let text = std::fs::read_to_string(fixtures().join(name)).unwrap();
    text.split_inclusive('\n').fold(Vec::new(), |mut answers, line| {
        match line.starts_with("==> ") {
            true => answers.push(String::new()),
            false => answers.last_mut().unwrap().push_str(line),
        }
        answers
    })
}

fn fixtures() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sssom-plugin")
}

/// The words of a line of options, where text in double quotes is one.
fn words(line: &str) -> Vec<String> {
    line.split('"')
        .enumerate()
        .flat_map(|(at, part)| match at % 2 {
            0 => part.split_whitespace().map(str::to_string).collect(),
            _ => vec![part.to_string()],
        })
        .collect()
}

/// Run `om` among the fixtures with `args` and `-o written`: what it writes there, or
/// `refused` where it fails and says why.
fn answer(args: &[String], option: &str, written: &std::path::Path) -> String {
    let out = Command::new(BIN).current_dir(fixtures()).args(args).arg(option).arg(written).output().unwrap();
    match out.status.success() {
        true => std::fs::read_to_string(written).unwrap().trim_end_matches('\n').to_string() + "\n",
        false => {
            assert!(!out.stderr.is_empty(), "{args:?} fails and says nothing");
            "refused\n".to_string()
        }
    }
}

/// Hold `om` to the recorded answers to each line of `NAME.txt`, which `made` gives for the
/// number of a line and its text.
fn holds_to(name: &str, made: impl Fn(usize, &str) -> String + Sync) {
    let asked = std::fs::read_to_string(fixtures().join(format!("{name}.txt"))).unwrap();
    let asked: Vec<&str> = asked.lines().collect();
    let answers = recorded(&format!("{name}.out"));
    assert_eq!(asked.len(), answers.len(), "{name}: an answer to each line");
    let next = std::sync::atomic::AtomicUsize::new(0);
    let wrong = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| loop {
                let at = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some(line) = asked.get(at) else { break };
                let given = made(at, line);
                if given != answers[at] {
                    wrong.lock().unwrap().push(format!("{}: {line}\n--- recorded\n{}--- given\n{given}", at + 1, answers[at]));
                }
            });
        }
    });
    let wrong = wrong.into_inner().unwrap();
    assert!(wrong.is_empty(), "{name}: {} of {} differ\n{}", wrong.len(), asked.len(), wrong.join("\n"));
}

/// The filters, the actions, the placeholders and the variables of a ruleset, one ruleset
/// to a line, on mappings of every kind of predicate.
#[test]
fn rules_make_what_the_plugin_makes_of_them() {
    let prefixes = std::fs::read_to_string(fixtures().join("prefixes.rules")).unwrap();
    let made = |at: usize, line: &str| {
        let rules = tmp(&format!("line-{at}.rules"), &format!("{prefixes}{line}\n"));
        let args = words("sssom:inject -i terms.ofn --sssom set.sssom.tsv --ruleset");
        let args: Vec<String> = args.into_iter().chain([rules.to_str().unwrap().to_string()]).collect();
        answer(&args, "-o", &tmp(&format!("rules-{at}.ofn"), ""))
    };
    let nothing = made(0, "subject==EX:9 -> stop();");
    holds_to("rules", |at, line| match made(at, line) {
        added if at == 0 || added == "refused\n" => added,
        added => added.split_inclusive('\n').filter(|l| !nothing.split_inclusive('\n').any(|n| n == *l)).collect(),
    });
}

#[test]
fn inject_rename_and_xref_extract_take_every_option() {
    let file = |name: &str, at: usize, start: &str| tmp(&format!("{name}-{at}.ofn"), start);
    holds_to("inject", |at, line| {
        answer(&words(&format!("sssom:inject {line}")), "-o", &file("inject", at, ""))
    });
    holds_to("rename", |at, line| {
        answer(&words(&format!("sssom:rename -i renamed.ofn {line}")), "-o", &file("rename", at, ""))
    });
    let old = std::fs::read_to_string(fixtures().join("old.sssom.tsv")).unwrap();
    holds_to("xref-extract", |at, line| {
        let args = words(&format!("sssom:xref-extract -i xrefs.ofn {line}"));
        answer(&args, "--mapping-file", &file("xref-extract", at, &old))
    });
}

/// `sssom-cli` with the arguments on each line, as a shell gives them to it.
#[test]
fn sssom_cli_writes_what_its_rules_leave() {
    let files = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sssom-cli");
    holds_to("../sssom-cli/cases", |_, line| {
        let command = format!("'{BIN}' sssom transform {line}");
        let out = Command::new("sh").args(["-c", &command]).current_dir(&files).output().unwrap();
        match out.status.success() {
            true => String::from_utf8(out.stdout).unwrap(),
            false => {
                assert!(!out.stderr.is_empty(), "{line} fails and says nothing");
                "refused\n".to_string()
            }
        }
    });
}

/// What `sssom-cli` is given and cannot do is refused by name, and nothing a rule or a set
/// says is lost.
#[test]
fn sssom_cli_loses_nothing_it_is_given() {
    let files = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sssom-cli");
    let transform = |args: &[&str]| {
        let out = Command::new(BIN).current_dir(&files).args(["sssom", "transform"]).args(args).output().unwrap();
        let text = |bytes: Vec<u8>| String::from_utf8(bytes).unwrap();
        (out.status.success(), text(out.stdout), text(out.stderr))
    };
    for (args, why) in [
        (["sites.sssom.tsv", "-p", "-R", "subject==EX:1 -> replace(\"comment\", \"a\", \"b\")"].as_slice(), "replace("),
        (&["sites.sssom.tsv", "-p", "-R", "subject==EX:* -> annotate(%{subject_id}, rdfs:label, \"x\")"], "no ontology"),
        (&["sites.sssom.tsv", "-p", "-R", "!exists(%{subject_id}) -> stop()"], "no ontology"),
        (&["sites.sssom.tsv", "-R", "subject==EX:1 -> include()"], "the prefix `EX` is not declared"),
        (&["sites.sssom.tsv", "-p", "-R", "object==FX:* -> assign(\"mapping_date\", \"%{subject_label}\")"], "`one` is no value of `mapping_date`"),
        (&["undeclared.sssom.tsv"], "prefixes that are not declared: EX"),
        (&["sites.sssom.tsv", "--output-format", "json"], "--output-format"),
        (&["sites.sssom.tsv", "--no-sorting"], "--no-sorting"),
        (&["anatomy.sssom.tsv", "--update-from-ontology", "anatomy.obo:labels"], "`labels`"),
    ] {
        let (done, written, said) = transform(args);
        assert!(!done && written.is_empty() && said.contains(why), "{args:?}\n{said}");
    }
    // A variable has the value a rule gives it in the text of a slot too.
    let (_, written, _) = transform(&[
        "many.sssom.tsv", "-p", "-a", "-R", "subject==EX:1 -> set_var(\"V\", \"hello\")", "-R",
        "subject==* -> assign(\"comment\", \"v=%{V}\")",
    ]);
    assert_eq!(written.matches("v=hello\n").count(), 2, "{written}");
    // A text that a plain YAML scalar would make no value of is quoted.
    let nothing = tmp(
        "nothing.sssom.tsv",
        "#mapping_set_id: http://x.org/set\n#mapping_set_title: \"null\"\n#mapping_set_version: \"~\"\n#license: http://x.org/l\n\
         #comment: \"a\\nb \\\"c\\\"\"\n\
         subject_id\tpredicate_id\tobject_id\tmapping_justification\n",
    );
    let (_, written, _) = transform(&[nothing.to_str().unwrap()]);
    for line in ["#mapping_set_title: \"null\"\n", "#mapping_set_version: \"~\"\n", "#comment: \"a\\nb \\\"c\\\"\"\n"] {
        assert!(written.contains(line), "{line}{written}");
    }
}

/// Where the plugin loses what a ruleset or a set says, `om` keeps it, and what neither can
/// read is refused by name.
#[test]
fn a_ruleset_loses_nothing_it_says() {
    let prefixes = std::fs::read_to_string(fixtures().join("prefixes.rules")).unwrap();
    let inject = |name: &str, rules: &str, options: &str| {
        let rules = tmp(&format!("{name}.rules"), &format!("{prefixes}{rules}\n"));
        let written = tmp(&format!("{name}-said.ofn"), "");
        let args = words(&format!("sssom:inject -i terms.ofn --sssom set.sssom.tsv {options} --ruleset"));
        let out = Command::new(BIN).current_dir(fixtures()).args(args).arg(rules).arg("-o").arg(&written).output();
        let out = out.unwrap();
        (std::fs::read_to_string(&written).unwrap(), String::from_utf8_lossy(&out.stderr).into_owned())
    };
    for (rules, made) in [
        // A number is compared by its value,
        ("confidence==0.50 -> annotate(%{subject_id}, OIO:p, \"half\");", "OIO:p <http://x.org/EX_2> \"half\""),
        // and one that is there needs no default.
        ("subject==EX:2 -> annotate(%{subject_id}, OIO:p, \"%{confidence|default(none)}\");", "OIO:p <http://x.org/EX_2> \"0.5\""),
        // A datatype may be named by a CURIE,
        ("subject==EX:1 -> annotate(%{subject_id}, OIO:p, \"5\", /type=\"xsd:integer\");", "OIO:p <http://x.org/EX_1> \"5\"^^xsd:integer"),
        // and the text a variable is given may have placeholders.
        ("set_var(\"V\", \"of %{subject_id|short}\"); subject==EX:1 -> annotate(%{subject_id}, OIO:p, \"%{V}\");", "OIO:p <http://x.org/EX_1> \"of EX:1\""),
        ("subject==EX:1 { subject==* -> set_var(\"V\", \"b\"); subject==* -> annotate(%{subject_id}, OIO:p, \"%{V}\"); }", "OIO:p <http://x.org/EX_1> \"b\""),
    ] {
        let (written, said) = inject("said", rules, "");
        let made = made.replace("OIO:", "oio:");
        assert!(written.contains(&made), "{rules}\n{said}\n{written}");
    }
    for (rules, options, why) in [
        ("subject==ZZ:1 -> stop();", "", "`ZZ:1`: the prefix `ZZ` is not declared"),
        ("subject==EX:1 stop();", "", "`subject==EX:1 stop()` is no rule"),
        ("subject_id==EX:1 -> stop();", "", "a filter cannot compare `subject_id`"),
        ("nearly(%{subject_id}) -> stop();", "", "owlmake has no filter `nearly(%{subject_id})`"),
        ("subject==EX:1 -> annotate(%{subject_id}, OIO:p, \"%{hash}\");", "", "owlmake does not compute `hash`"),
        ("subject==EX:1 -> stop();", "--only-subject EX:", "sssom:inject has no option `--only-subject`"),
        ("subject==EX:1 -> stop();", "--only-subject-in EX", "--only-subject-in"),
    ] {
        let (written, said) = inject("refused", rules, options);
        assert!(written.is_empty() && said.contains(why), "{rules} {options}\n{said}");
    }
    let undeclared = tmp(
        "undeclared.sssom.tsv",
        "#mapping_set_id: http://x.org/set\n#license: http://x.org/l\n\
         subject_id\tpredicate_id\tobject_id\tmapping_justification\nQQ:1\tskos:exactMatch\tQQ:2\tsemapv:LexicalMatching\n",
    );
    let (_, said, code) = run(&["sssom:inject", "--create", "--hasdbxref", "-s", undeclared.to_str().unwrap()], None);
    assert!(code != 0 && said.contains("prefixes that are not declared: QQ"), "{said}");
}

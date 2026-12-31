//! `kgx transform` against the kgx of each ODK release: the nodes and the edges it writes for
//! the OBO graphs of `tests/fixtures/kgx`, whose commands are in `commands.txt`.
//!
//! `scripts/gen_kgx_fixture.sh` records the files. The UUID of an edge is left out of both
//! sides, since each run gives it another.

mod scratch;

use std::path::Path;
use std::process::Command;

/// `om` that writes as ODK `odk` with ROBOT `robot`, against the files of `recorded`.
fn holds_to(recorded: &str, robot: &str, odk: &str) {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/kgx");
    let out = scratch::dir();
    let uuid = regex::Regex::new("(?m)^urn:uuid:[0-9a-f-]+").unwrap();
    let mut wrong = Vec::new();
    for line in std::fs::read_to_string(fixture.join("commands.txt")).unwrap().lines() {
        let (name, graphs) = line.split_once(' ').unwrap();
        let ran = Command::new(env!("CARGO_BIN_EXE_om"))
            .current_dir(&fixture)
            .args([format!("__emulate-robot-version={robot}"), format!("__emulate-odk-version={odk}")])
            .args(["kgx", "transform", "--input-format", "obojson", "--output-format", "tsv", "--output"])
            .arg(out.join(name))
            .args(graphs.split(' '))
            .output()
            .unwrap();
        assert!(ran.status.success(), "{name}: {}", String::from_utf8_lossy(&ran.stderr));
        for kind in ["nodes", "edges"] {
            let file = format!("{name}_{kind}.tsv");
            let ours = std::fs::read_to_string(out.join(&file)).unwrap();
            let ours = uuid.replace_all(&ours, "urn:uuid:");
            let theirs = std::fs::read_to_string(fixture.join(recorded).join(&file)).unwrap();
            if ours == theirs {
                continue;
            }
            wrong.push(format!("{file}, {} lines and {} recorded:", ours.lines().count(), theirs.lines().count()));
            for (ours, theirs) in ours.lines().zip(theirs.lines()).filter(|(ours, theirs)| ours != theirs) {
                wrong.push(format!("  owlmake  {ours}\n  recorded {theirs}"));
            }
        }
    }
    assert!(wrong.is_empty(), "as ODK {recorded}:\n{}", wrong.join("\n"));
}

#[test]
fn a_graph_is_transformed_as_in_odk_1_6() {
    holds_to("1.6", "1.9.8", "1.6.0");
}

#[test]
fn a_graph_is_transformed_as_in_odk_1_6_1() {
    holds_to("1.6.1", "1.9.10", "1.6.1");
}

#[test]
fn a_graph_is_transformed_as_in_odk_1_7() {
    holds_to("1.7", "1.9.11", "1.7.0");
}

/// The options have the letters they have in kgx, and a format owlmake does not write is
/// refused by name, with no file made.
#[test]
fn a_line_with_short_options_is_read_as_kgx_reads_it() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/kgx");
    let out = scratch::dir().join("short");
    let transform = |format: &str| {
        let mut om = Command::new(env!("CARGO_BIN_EXE_om"));
        om.current_dir(&fixture).args(["kgx", "transform", "-i", "obojson", "-f", format, "-o"]).arg(&out).arg("nodes.json");
        om.output().unwrap()
    };
    let refused = transform("jsonl");
    let error = String::from_utf8_lossy(&refused.stderr);
    assert!(!refused.status.success() && error.contains("only --output-format tsv is implemented (got `jsonl`)"), "{error}");
    let nodes = out.with_file_name("short_nodes.tsv");
    assert!(!nodes.exists() && !out.with_file_name("short_nodes.jsonl").exists());
    let ran = transform("tsv");
    assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stderr));
    assert_eq!(std::fs::read(nodes).unwrap(), std::fs::read(fixture.join("1.7/nodes_nodes.tsv")).unwrap());
}

/// Two relations between the same two terms are two edges, one that is stated twice is one,
/// and a text has its backslashes.
#[test]
fn a_graph_loses_no_relation_and_no_text() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/kgx");
    let out = scratch::dir().join("whole");
    let mut om = Command::new(env!("CARGO_BIN_EXE_om"));
    om.current_dir(&fixture).args(["kgx", "transform", "-i", "obojson", "-f", "tsv", "-o"]).arg(&out).arg("relations.json");
    let ran = om.output().unwrap();
    assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stderr));
    let table = |kind: &str| std::fs::read_to_string(out.with_file_name(format!("whole_{kind}.tsv"))).unwrap();
    let edges = table("edges");
    let (columns, edges) = edges.split_once('\n').unwrap();
    let relation = columns.split('\t').position(|column| column == "relation").unwrap();
    let mut relations: Vec<&str> = edges.lines().map(|edge| edge.split('\t').nth(relation).unwrap()).collect();
    relations.sort();
    assert_eq!(relations, ["OBO:R_1", "OBO:R_2", "rdfs:subClassOf"], "{edges}");
    let nodes = table("nodes");
    assert!(nodes.contains(r#"It says \"hi\" and "ho"."#) && nodes.contains(r#"\"uno\""#), "{nodes}");
}

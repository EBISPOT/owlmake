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

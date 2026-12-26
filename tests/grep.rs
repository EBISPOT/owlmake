//! `grep` against GNU grep: the command lines of `tests/fixtures/grep/cases`, each run
//! by `sh` with `om grep` as its `grep`, print, say and answer what
//! `scripts/gen_grep_fixture.sh` recorded of the machine's own.

#![cfg(unix)]

mod gnu;
mod scratch;

use std::path::PathBuf;
use std::process::{Command, Stdio};

#[test]
fn grep_reads_prints_and_answers_as_gnu_grep() {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/grep");
    let bin = scratch::dir().join("grep");
    let path = gnu::path_with("grep", &bin);

    let cases = gnu::recorded(&fixture);
    let mut differ = Vec::new();
    for (line, expected) in &cases {
        let run = Command::new("sh")
            .args(["-c", line])
            .current_dir(fixture.join("files"))
            .env("PATH", &path)
            .env("LC_ALL", "C.UTF-8")
            .stdin(Stdio::null())
            .output()
            .unwrap();
        let mut came_to = String::new();
        for text in String::from_utf8_lossy(&run.stdout).lines() {
            came_to.push_str(&format!(" {text}\n"));
        }
        if let Some(said) = String::from_utf8_lossy(&run.stderr).lines().next() {
            came_to.push_str(&format!("!{said}\n"));
        }
        came_to.push_str(&format!("exit {}\n", run.status.code().unwrap_or(-1)));
        if came_to != *expected {
            differ.push(format!("$ {line}\nGNU grep:\n{expected}owlmake:\n{came_to}"));
        }
    }
    let _ = std::fs::remove_dir_all(&bin);
    assert!(cases.len() > 100, "only {} command lines are recorded", cases.len());
    assert!(differ.is_empty(), "{} of {} command lines differ:\n\n{}", differ.len(), cases.len(), differ.join("\n"));
}

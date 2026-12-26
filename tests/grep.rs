//! `grep` against GNU grep: the command lines of `tests/fixtures/grep/cases`, each run
//! by `sh` with `om grep` as its `grep`, print, say and answer what
//! `scripts/gen_grep_fixture.sh` recorded of the machine's own.

#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const BIN: &str = env!("CARGO_BIN_EXE_om");

/// The command lines recorded in `expect`, each with what it came to: the lines it
/// prints after a blank, the first it says after `!`, and its exit status.
fn recorded(fixture: &Path) -> Vec<(String, String)> {
    let text = std::fs::read_to_string(fixture.join("expect")).unwrap();
    let mut cases: Vec<(String, String)> = Vec::new();
    for line in text.lines() {
        if let Some(command) = line.strip_prefix("$ ") {
            cases.push((command.to_string(), String::new()));
        } else if let Some(more) = line.strip_prefix("> ") {
            let command = &mut cases.last_mut().unwrap().0;
            command.push('\n');
            command.push_str(more);
        } else {
            let came_to = &mut cases.last_mut().unwrap().1;
            came_to.push_str(line);
            came_to.push('\n');
        }
    }
    cases
}

#[test]
fn grep_reads_prints_and_answers_as_gnu_grep() {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/grep");
    let bin = std::env::temp_dir().join(format!("owlmake_grep_{}", std::process::id()));
    std::fs::create_dir_all(&bin).unwrap();
    let grep = bin.join("grep");
    std::fs::write(&grep, format!("#!/bin/sh\nexec '{BIN}' grep \"$@\"\n")).unwrap();
    std::fs::set_permissions(&grep, std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());

    let cases = recorded(&fixture);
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

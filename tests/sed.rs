//! `sed` against GNU sed: the command lines of `tests/fixtures/sed/cases`, each run by `sh`
//! with `om sed` as its `sed` in a copy of the fixture's files, print, say, answer and leave
//! what `scripts/gen_sed_fixture.sh` recorded of the machine's own.

#![cfg(unix)]

mod gnu;
mod scratch;

use std::path::PathBuf;
use std::process::{Command, Stdio};

/// `text` as the fixture has it: what is no character of the text, or is not printed, by its
/// number.
fn shown(text: &[u8]) -> String {
    let mut out = String::new();
    for chunk in text.utf8_chunks() {
        for c in chunk.valid().chars() {
            match c {
                '\t' | '\n' => out.push(c),
                c if c.is_control() => out.push_str(&format!("\\x{:02x}", c as u32)),
                c => out.push(c),
            }
        }
        chunk.invalid().iter().for_each(|byte| out.push_str(&format!("\\x{byte:02x}")));
    }
    out
}

#[test]
fn sed_edits_prints_and_answers_as_gnu_sed() {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sed");
    let work = scratch::dir().join("sed");
    let path = gnu::path_with("sed", &work.join("bin"));
    let files = work.join("files");
    let cases = gnu::recorded(&fixture);
    let mut differ = Vec::new();
    for (line, expected) in &cases {
        let _ = std::fs::remove_dir_all(&files);
        std::fs::create_dir_all(&files).unwrap();
        for file in std::fs::read_dir(fixture.join("files")).unwrap() {
            let file = file.unwrap();
            std::fs::copy(file.path(), files.join(file.file_name())).unwrap();
        }
        let run = Command::new("sh")
            .args(["-c", line])
            .current_dir(&files)
            .env("PATH", &path)
            .env("LC_ALL", "C.UTF-8")
            .stdin(Stdio::null())
            .output()
            .unwrap();
        let mut came_to = String::new();
        for text in shown(&run.stdout).lines() {
            came_to.push_str(&format!(" {text}\n"));
        }
        if run.stdout.last().is_some_and(|last| *last != b'\n') {
            came_to.push_str("(no newline at the end)\n");
        }
        if let Some(said) = String::from_utf8_lossy(&run.stderr).lines().next() {
            came_to.push_str(&format!("!{said}\n"));
        }
        came_to.push_str(&format!("exit {}\n", run.status.code().unwrap_or(-1)));
        if came_to != *expected {
            differ.push(format!("$ {line}\nGNU sed:\n{expected}owlmake:\n{came_to}"));
        }
    }
    let _ = std::fs::remove_dir_all(&work);
    assert!(cases.len() > 500, "only {} command lines are recorded", cases.len());
    assert!(differ.is_empty(), "{} of {} command lines differ:\n\n{}", differ.len(), cases.len(), differ.join("\n"));
}

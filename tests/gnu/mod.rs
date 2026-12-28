//! Command lines whose output, messages and exit status GNU tools were recorded for, and
//! the same lines with owlmake's own under the name of the tool.

use std::os::unix::fs::PermissionsExt;
use std::path::Path;

/// The command lines recorded in `expect`, each with what it came to: the lines it
/// prints after a blank, the first it says after `!`, and its exit status.
pub fn recorded(fixture: &Path) -> Vec<(String, String)> {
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

/// A `PATH` on which `tool` is owlmake's, a program made in the folder `bin`.
pub fn path_with(tool: &str, bin: &Path) -> String {
    std::fs::create_dir_all(bin).unwrap();
    let program = bin.join(tool);
    std::fs::write(&program, format!("#!/bin/sh\nexec '{}' {tool} \"$@\"\n", env!("CARGO_BIN_EXE_om"))).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    format!("{}:{}", bin.display(), std::env::var("PATH").unwrap())
}

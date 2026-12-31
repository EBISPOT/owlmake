//! The makes a repository starts from its own scripts and workflows.
//!
//! A release is often a script beside the build configuration — `./run.sh make
//! prepare_release SHARED_ROBOT_COMMANDS="unmerge -i extra.owl"` — and a workflow has
//! its lines too. A value such a line gives is the repository's, as one in a recipe is,
//! so the plan describes the build under it.

use std::path::{Path, PathBuf};

use super::robot::{split_shell_seq, tokenize};

/// The arguments of every make that the shell scripts in `dirs` and the workflows of
/// `root` start, a script or a workflow after another by name.
pub(super) fn started(root: &Path, dirs: &[&Path]) -> Vec<Vec<String>> {
    let mut files: Vec<PathBuf> = dirs.iter().flat_map(|dir| of_type(dir, &["sh"])).collect();
    files.dedup();
    let mut out: Vec<Vec<String>> = Vec::new();
    let texts = files.iter().filter_map(|file| std::fs::read_to_string(file).ok());
    let workflows = of_type(&root.join(".github/workflows"), &["yaml", "yml"]);
    let steps = workflows.iter().filter_map(|file| std::fs::read_to_string(file).ok()).flat_map(|text| scripts(&text));
    for text in texts.chain(steps) {
        for make in makes(&text) {
            if !out.contains(&make) {
                out.push(make);
            }
        }
    }
    out
}

/// Whether a step of `workflow` runs a make.
pub(super) fn runs_a_make(workflow: &str) -> bool {
    scripts(workflow).iter().any(|script| !makes(script).is_empty())
}

/// The files of a folder with one of these extensions, by name.
fn of_type(dir: &Path, extensions: &[&str]) -> Vec<PathBuf> {
    let is = |path: &PathBuf| path.extension().and_then(|e| e.to_str()).is_some_and(|e| extensions.contains(&e));
    let mut files: Vec<PathBuf> =
        std::fs::read_dir(dir).into_iter().flatten().flatten().map(|entry| entry.path()).filter(is).collect();
    files.sort();
    files
}

/// What the steps of a workflow hand a shell: the text of each `run:`.
fn scripts(workflow: &str) -> Vec<String> {
    fn collect(value: &serde_yaml::Value, out: &mut Vec<String>) {
        match value {
            serde_yaml::Value::Mapping(fields) => {
                for (key, value) in fields {
                    match value.as_str().filter(|_| key.as_str() == Some("run")) {
                        Some(text) => out.push(text.to_string()),
                        None => collect(value, out),
                    }
                }
            }
            serde_yaml::Value::Sequence(items) => items.iter().for_each(|item| collect(item, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    if let Ok(workflow) = super::yaml::document(workflow) {
        collect(&workflow, &mut out);
    }
    out
}

/// The arguments of each make a shell script starts, itself or through a launcher that
/// is handed the command (`./run.sh make …`).
fn makes(script: &str) -> Vec<Vec<String>> {
    let script = script.replace("\\\n", " ");
    let mut out = Vec::new();
    for line in script.lines().map(str::trim).filter(|line| !line.starts_with('#')) {
        for (list, _) in split_shell_seq(line) {
            for command in crate::build::recipe::split_pipe(&list) {
                let words = tokenize(&command);
                let program = |word: &String| Path::new(word).file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
                let is_launcher = |word: &String| program(word).ends_with(".sh") || matches!(program(word).as_str(), "sh" | "bash");
                let sets = |word: &String| crate::plan::Assignment::read(word).is_some();
                let command = words.iter().skip_while(|word| sets(word) || is_launcher(word)).collect::<Vec<_>>();
                if let Some((first, args)) = command.split_first() {
                    if program(first) == "make" {
                        out.push(args.iter().map(|word| word.to_string()).collect());
                    }
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_makes_of_a_script_are_read_with_their_values() {
        let script = "#!/bin/sh\n# make never\nset -e\n./run.sh make all X=\"unmerge -i a.owl\" IMP=false\n\
                      cd src/ontology && make test \\\n  Y=1 | tee log; echo make no\nIMAGE=v1 sh run.sh make\nremake it\n";
        let words = |line: &[&str]| line.iter().map(|word| word.to_string()).collect::<Vec<_>>();
        assert_eq!(
            makes(script),
            [words(&["all", "X=unmerge -i a.owl", "IMP=false"]), words(&["test", "Y=1"]), words(&[])]
        );
    }

    #[test]
    fn the_steps_of_a_workflow_are_scripts() {
        let workflow = "on: push\njobs:\n  qc:\n    steps:\n    - uses: actions/checkout@v4\n    - run: make a X=b\n\
                        \x20   - name: two\n      run: |\n        cd src\n        make c\n";
        assert_eq!(scripts(workflow), ["make a X=b", "cd src\nmake c\n"]);
    }
}

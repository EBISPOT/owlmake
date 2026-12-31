//! `om odk-mapping` — how a command written for the ODK is run with `om` alone.
//!
//! A repository's instructions name the ODK's entry points: `sh run.sh make …`,
//! `robot merge …`, `dosdp-tools generate …`. This prints what each is here, for a person
//! or an agent that has `om` and no ODK, short enough to read whole.
//!
//! What it prints is made of the tables that decide it: the command line
//! ([`crate::cli::Cli`]), the commands of the plugins ([`super::plugins`]), the programs a
//! step is served ([`crate::build::recipe::PROGRAMS`]) and the commands each of those has. A
//! command that is added or renamed there is so here. What is stated here alone is what
//! the ODK has: the commands of ROBOT, the names of the standard targets, and the programs
//! of its image that `om` has nothing for. `tests/odk_mapping.rs` holds those to the image,
//! and runs a command line of each kind both ways.

use std::collections::HashMap;

use crate::build::recipe::PROGRAMS;
use crate::cmd::{kgx, plugins, release_runner, runoak, semsql, validate_id_ranges};

/// The commands of ROBOT 1.9.11.
const ROBOT: &[&str] = &[
    "annotate", "collapse", "convert", "diff", "expand", "explain", "export", "export-prefixes", "extract", "filter",
    "materialize", "measure", "merge", "mirror", "python", "query", "reason", "reduce", "relax", "remove", "rename",
    "repair", "report", "template", "unmerge", "validate-profile", "verify",
];

/// The targets of the standard build that are commands of their own, each with the command.
const TARGETS: &[(&str, &str)] = &[
    ("prepare_release", "prepare-release"),
    ("refresh-imports", "refresh-imports"),
    ("refresh-imports-excluding-large", "refresh-imports --exclude-large"),
    ("all_imports", "all-imports"),
    ("test", "test"),
    ("update_repo", "update-repo"),
];

/// Programs of the ODK's image that a repository's instructions name and `om` has nothing for.
const NOT_HERE: &[&str] = &["riot", "Konclude", "souffle", "cogs", "jfl", "rdftab", "gh", "python3"];

/// Command lines written for the ODK that a command of `om` stands for, beside the programs a
/// step is served, with what there is to know.
const OTHERWISE: &[(&str, &str, &str)] = &[
    ("amm validate_id_ranges.sc FILE", "validate-id-ranges FILE", ""),
    ("odk.py seed ARGS", "seed --id ID", "makes an owlmake.yaml to start from, and nothing else of a repository"),
];

/// A line of the mapping: what is written for the ODK, what runs it here, and what to know.
struct Line {
    odk: String,
    om: String,
    note: String,
}

impl Line {
    fn new(odk: impl Into<String>, om: impl Into<String>, note: impl Into<String>) -> Line {
        Line { odk: odk.into(), om: om.into(), note: note.into() }
    }
}

/// What a program has here, where that is less than it has in the ODK's image.
fn limits(program: &str) -> Option<String> {
    let only = |names: &[&str]| Some(format!("only its {}", names.join(", ")));
    match program {
        "babelon" => only(super::babelon::COMMANDS),
        "dicer-cli" => only(&[validate_id_ranges::DICER_COMMAND]),
        "dosdp" => only(&[crate::dosdp::VALIDATE]),
        "kgx" => only(&[kgx::COMMAND]),
        "runoak" => only(runoak::COMMANDS),
        "semsql" => only(&[semsql::COMMAND]),
        "sssom" => Some(format!("all but its {}", crate::sssom::cli::NOT_RUN.join(", "))),
        "sssom-cli" | "owltools" | "relation-graph" | "j2" | release_runner::NAME => Some("not every option: one it has not is refused by name".into()),
        _ => None,
    }
}

/// `words` as a paragraph under a line of the mapping.
fn paragraph(out: &mut String, text: &str) {
    const WIDTH: usize = 100;
    let mut at = 0;
    for word in text.split_whitespace() {
        let wide = word.chars().count();
        match at {
            0 => out.push_str("  "),
            _ if at + 1 + wide > WIDTH => {
                out.push_str("\n  ");
                at = 0;
            }
            _ => {
                out.push(' ');
                at += 1;
            }
        }
        out.push_str(word);
        at += wide;
    }
    out.push('\n');
}

fn table(out: &mut String, lines: &[Line]) {
    let wide = |of: fn(&Line) -> &String| lines.iter().map(|line| of(line).chars().count()).max().unwrap_or(0);
    let (odk, om) = (wide(|line| &line.odk), wide(|line| &line.om));
    for line in lines {
        out.push_str(format!("  {:odk$}   {:om$}   {}", line.odk, line.om, line.note).trim_end());
        out.push('\n');
    }
}

/// The whole of what the command prints.
pub fn text() -> String {
    let names = crate::cli::command_names();
    let mut out = String::from(
        "How a command written for the ODK is run with `om` alone: on the left what is written, on the\n\
         right what to run. ARGS are the same on both sides.\n",
    );

    out.push_str("\nThe wrapper goes away. What it wraps is run as the lines below have it.\n");
    table(&mut out, &[
        Line::new("sh run.sh COMMAND ARGS", "COMMAND ARGS", "in src/ontology, where run.sh is"),
        Line::new("docker run ... obolibrary/odkfull COMMAND ARGS", "COMMAND ARGS", ""),
    ]);

    out.push_str("\nBuilds, in src/ontology or at the root of the repository. From elsewhere: `om make -C DIR ...`.\n");
    let every = "every target and value: IMP=false MIR=false PAT=false ...";
    let mut builds = vec![Line::new("make TARGET NAME=VALUE", "om make TARGET NAME=VALUE", every)];
    builds.extend(TARGETS.iter().map(|(target, command)| Line::new(format!("make {target}"), format!("om {command}"), "")));
    table(&mut out, &builds);

    out.push_str("\nROBOT. A chain of commands is one line, and the options ahead of its first command stay there.\n");
    let (here, not_here): (Vec<&str>, Vec<&str>) = ROBOT.iter().partition(|command| names.contains_key(**command));
    table(&mut out, &[Line::new("robot COMMAND ARGS", "om COMMAND ARGS", "")]);
    paragraph(&mut out, &format!("COMMAND: {}.", here.join(", ")));
    paragraph(&mut out, &format!("Not in om: {}.", not_here.join(", ")));

    out.push_str("\nThe commands of ROBOT's plugins, alone or in a chain. No plugin is installed.\n");
    table(&mut out, &plugins::commands().map(|word| plugin_line(&word, &names)).collect::<Vec<_>>());

    out.push_str(
        "\nThe other programs of the ODK's images, and the scripts repositories have of it. A line that\n\
         names one by a path, or has `perl` ahead of a script, is the same line.\n",
    );
    let (same, mut others) = programs();
    others.insert(0, Line::new("NAME ARGS", "om NAME ARGS", ""));
    table(&mut out, &others);
    paragraph(&mut out, &format!("NAME: {}.", same.join(", ")));
    paragraph(&mut out, &format!(
        "Not in om, so that a line that runs one needs it on the machine: {}, and any other.",
        NOT_HERE.join(", "),
    ));
    out
}

fn plugin_line(word: &str, names: &HashMap<String, ()>) -> Line {
    let own = plugins::own_name(word, names);
    let or = if own == word { String::new() } else { format!("or om {own} ARGS") };
    Line::new(format!("robot {word} ARGS"), format!("om {word} ARGS"), or)
}

/// The programs a step is served that are neither of the lines above: those that `om` has by
/// their own names, and a line for each of which there is more to say.
fn programs() -> (Vec<&'static str>, Vec<Line>) {
    // `obo-grep` and `simple-pattern-tester` are owlmake's own names for two scripts of
    // repositories, `gmake` is `make`, and `update_repo` is among the targets.
    let said_elsewhere =
        |name: &str| matches!(name, "om" | "make" | "gmake" | "robot" | "obo-grep" | "simple-pattern-tester" | "update_repo");
    let others = PROGRAMS.iter().filter(|(name, _)| !said_elsewhere(name));
    let (mut same, mut lines) = (Vec::new(), Vec::new());
    for (name, given) in others {
        let note = limits(name);
        if name == given && note.is_none() {
            same.push(*name);
        } else {
            lines.push(Line::new(format!("{name} ARGS"), format!("om {given} ARGS"), note.unwrap_or_default()));
        }
    }
    for (odk, om, note) in OTHERWISE {
        let program = odk.split(' ').next().unwrap_or_default();
        lines.push(Line::new(*odk, format!("om {om}"), limits(program).unwrap_or_else(|| note.to_string())));
    }
    (same, lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_that_is_not_here_is_served_to_no_step() {
        for name in NOT_HERE {
            assert!(!crate::build::recipe::serves(name), "a step is served {name}");
        }
    }
}

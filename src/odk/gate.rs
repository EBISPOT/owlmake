//! The one place a command runs while a plan is written.
//!
//! A plan stands in for the build configuration, so a build from it runs each
//! command when the build needs it; writing the plan runs none of them. What
//! a plan cannot leave to a build is its own shape: the names of its targets,
//! their prerequisites, which rules exist, the paths its steps name. Where a
//! command decides one of those, the answer is part of the plan, and the
//! command is run here to get it.
//!
//! Running one takes a [`Structural`], which says what the answer decides and
//! can be made only by the constructors below, one for each thing a plan's
//! shape is made of. So a command cannot be run without a reason of that kind,
//! and every one that is run is reported with it.

use std::path::Path;

/// Why a command is run while a plan is written: what part of the plan's
/// shape its answer decides.
pub(crate) struct Structural {
    decides: String,
}

impl Structural {
    /// The command's output is part of the names of a rule's targets.
    pub(crate) fn target_names(rule: &str) -> Structural {
        Structural { decides: format!("it names the targets of the rule `{}`", rule.trim()) }
    }

    /// The command's output is part of a rule's prerequisites.
    pub(crate) fn prerequisites(rule: &str) -> Structural {
        Structural { decides: format!("it names the prerequisites of `{}`", rule.trim()) }
    }

    /// A conditional tests the command's output, so it decides which rules
    /// and assignments exist.
    pub(crate) fn conditional(operand: &str) -> Structural {
        Structural { decides: format!("the conditional on `{}` tests it", operand.trim()) }
    }

    /// A function takes the output apart, and what it makes of it is part of
    /// the plan: a list walked word by word, a pattern applied to each name.
    pub(crate) fn function(call: &str) -> Structural {
        Structural { decides: format!("`$({})` computes on it", call.trim()) }
    }

    /// The plan states the value of `expression` outside any recipe: a
    /// product's name, a directory, a setting.
    pub(crate) fn plan_value(expression: &str) -> Structural {
        Structural { decides: format!("the plan states what `{}` is", expression.trim()) }
    }

    /// The output is, or is part of, a path a step of `target` names in its
    /// `field`.
    pub(crate) fn step_path(target: &str, field: &str) -> Structural {
        Structural { decides: format!("it names a path in the `{field}` of a step of `{target}`") }
    }

    /// The exit status says whether the build configuration is the one its
    /// generated rules were written for.
    pub(crate) fn configuration_check() -> Structural {
        Structural { decides: "it checks the build configuration against the rules generated from it".to_string() }
    }

    /// What the answer decides, for a message.
    pub(crate) fn decides(&self) -> &str {
        &self.decides
    }
}

/// What `command` prints, as the one line a command substitution gives.
pub(crate) fn output(command: &str, dir: Option<&Path>, why: &Structural) -> String {
    let printed = run(command, dir, why).map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
    crate::build::recipe::substitution_text(&printed.unwrap_or_default())
}

/// Whether `command` exits with success; `None` when no shell could be
/// started to run it.
pub(crate) fn succeeds(command: &str, dir: Option<&Path>, why: &Structural) -> Option<bool> {
    run(command, dir, why).map(|o| o.status.success())
}

/// Run `command` under `sh -c` from `dir`, with the commands owlmake serves
/// itself resolved as a recipe line's are.
fn run(command: &str, dir: Option<&Path>, why: &Structural) -> Option<std::process::Output> {
    status!("make: ran `{command}` while writing the plan: {}", why.decides());
    let exe = crate::build::recipe::owlmake_exe();
    let rewritten = crate::build::recipe::rewrite_tools(command, &exe, "");
    let mut sh = std::process::Command::new("sh");
    sh.arg("-c").arg(&rewritten);
    if let Some(dir) = dir {
        sh.current_dir(dir);
    }
    crate::build::recipe::prepend_tool_path(&mut sh, &exe);
    sh.stdin(std::process::Stdio::null());
    sh.output().ok()
}

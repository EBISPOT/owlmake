//! The targets a build configuration carries for managing itself.
//!
//! A generated configuration has targets about the tooling that generated it, not about
//! the ontology.
//!
//! Some install plugins of the ontology command. owlmake loads none, since every command
//! such a plugin supplies is one of its own, so the reader keeps no rule of theirs: nothing
//! such a rule names is read by the build. A jar is a plugin where the generator's rules
//! install it, and is a file like any other where the repository's own make it; the targets
//! that install them all are left out whoever wrote their rules.
//!
//! Two are about the file the generator wrote, which a plan stands in for: `config_check`
//! compares it with the configuration it was generated from, and `update_repo` has the
//! generator write it again. The reader has each as the standard build has it
//! ([`crate::odk::builtin`]). A rule a repository wrote itself under one of these names, in
//! a file of its own or in a configuration nothing generated, is read as it stands.

use super::*;

/// The targets that provision plugins.
const PLUGINS: &[&str] = &["all_robot_plugins", "custom_robot_plugins", "extra_robot_plugins"];

/// The folder a generated configuration has the ontology command load its plugins from, as
/// its rules name it.
const PLUGINS_FOLDER: &str = "$(ROBOT_PLUGINS_DIRECTORY)/";

/// The recipe of `update_repo`: owlmake's own command, which brings the repository's files
/// into step with its options.
pub(in crate::odk) const UPDATE: &str = "om update-repo";

/// Whether a configuration's `text` is one the generator wrote, as its opening comments or
/// the version it records say.
fn is_generated(text: &str) -> bool {
    let by_its_comments = |line: &str| {
        let said = line.trim_start_matches('#').trim_start().to_ascii_lowercase().replace(' ', "-");
        ["generated-using", "more-information:"].iter().any(|opens| said.starts_with(opens))
            && said.contains("ontology-development-kit")
    };
    text.lines().take_while(|line| line.starts_with('#') || line.trim().is_empty()).any(by_its_comments)
        || text.lines().any(|line| line.starts_with("ODK_VERSION_MAKEFILE"))
}

impl MakeModel {
    /// Read what `read` does as the lines of `text`, a file of the configuration.
    pub(super) fn reading_text<T>(&mut self, text: &str, read: impl FnOnce(&mut MakeModel) -> T) -> T {
        let around = std::mem::replace(&mut self.reads_a_generated_file, is_generated(text));
        let made = read(self);
        self.reads_a_generated_file = around;
        made
    }

    /// Whether the rule being read, for `target`, is one that installs plugins.
    pub(super) fn installs_a_plugin(&self, target: &str) -> bool {
        let is_one = || target.starts_with(PLUGINS_FOLDER) && target.ends_with(".jar");
        PLUGINS.contains(&target) || (self.reads_a_generated_file && is_one())
    }

    /// `recipe`, that of the rule being read for `targets`, as a build from a plan runs it.
    /// Of the generator's own rules, the two about the file it wrote are others there.
    pub(super) fn as_a_plan_has_it(&self, targets: &str, recipe: Vec<String>) -> Vec<String> {
        // What the check says of a configuration that is as it was: the first of its two
        // answers.
        let in_step = |line: &String| {
            let from = line.find("echo \"")?;
            let to = line[from..].find(" ;")?;
            Some(format!("@{}", &line[from..from + to]))
        };
        match targets.trim() {
            "config_check" if self.reads_a_generated_file => match recipe.iter().find_map(in_step) {
                Some(said) => vec![said],
                None => recipe,
            },
            "update_repo" if self.reads_a_generated_file => vec![UPDATE.to_string()],
            _ => recipe,
        }
    }

    /// Whether `target` is a plugin or installs plugins: no target of the build, and nothing
    /// a target waits for.
    pub(in crate::odk) fn is_left_out(&self, target: &str) -> bool {
        PLUGINS.contains(&target) || self.is_a_plugin(target)
    }

    /// Whether `target` is a plugin of the ontology command: a jar of the folder the
    /// configuration has it load its plugins from, which no rule the repository wrote makes.
    /// Any other jar is a file like the rest.
    fn is_a_plugin(&self, target: &str) -> bool {
        let Some((folder, _)) = target.rsplit_once('/').filter(|_| target.ends_with(".jar")) else { return false };
        folder == self.default_of_assigned("ROBOT_PLUGINS_DIRECTORY").trim() && self.rule_for(target).is_none()
    }
}

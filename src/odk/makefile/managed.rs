//! The targets a build configuration carries for managing itself.
//!
//! A generated configuration has targets about the tooling that generated it, not about
//! the ontology.
//!
//! Some provide plugins of the ontology command. owlmake loads none, since it runs the
//! commands of each plugin it knows itself ([`crate::cmd::plugins`]). So the targets
//! that provide them all say which those are, and fail for a plugin owlmake does not know:
//! their recipe is owlmake's `plugins`, with the names the configuration gives. A
//! jar is a plugin where the generator's rules install it: no target of the build, and
//! nothing a target waits for. One a repository has a rule of its own for is a file like any
//! other.
//!
//! Two are about the file the generator wrote, which a plan stands in for: `config_check`
//! compares it with the configuration it was generated from, and `update_repo` has the
//! generator write it again. The reader has each as the standard build has it
//! ([`crate::odk::builtin`]). A rule a repository wrote itself under one of these names, in
//! a file of its own or in a configuration nothing generated, is read as it stands.

use super::*;

/// The targets that provide plugins.
const PLUGINS: &[&str] = &["all_robot_plugins", "custom_robot_plugins", "extra_robot_plugins"];

/// The folder a generated configuration has the ontology command load its plugins from, as
/// its rules name it.
const PLUGINS_FOLDER: &str = "$(ROBOT_PLUGINS_DIRECTORY)/";

/// The recipe of `update_repo`: owlmake's own command, which brings the repository's files
/// into step with its options.
pub(in crate::odk) const UPDATE: &str = "om update-repo";

/// The recipe line of a target that provides plugins, to which the file of each is added.
const PROVIDE: &str = "@om plugins";

/// What `all_robot_plugins` runs: the plugins the generator's image has, and those the
/// repository keeps in a folder of its own.
pub(in crate::odk) const PROVIDE_ALL: &str = "@om plugins kgcl.jar odk.jar sssom.jar --folder ../../plugins";

/// The words a generated rule names every plugin of a folder by, around the folder's
/// pattern.
const EACH_OF: (&str, &str) =
    ("$(foreach plugin,$(notdir $(wildcard ", ")),$(ROBOT_PLUGINS_DIRECTORY)/$(plugin))");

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

    /// Whether the rule being read, for `target`, is one of the generator's that installs a
    /// plugin.
    pub(super) fn installs_a_plugin(&self, target: &str) -> bool {
        self.reads_a_generated_file && target.starts_with(PLUGINS_FOLDER) && target.ends_with(".jar")
    }

    /// `needs`, the prerequisites of the rule being read for `targets`, without the folders
    /// it names every plugin of. What stands for them is a line of `recipe`.
    pub(super) fn without_folders_of_plugins(&self, targets: &str, needs: &str, recipe: &mut Vec<String>) -> String {
        let (opens, closes) = EACH_OF;
        let mut left = needs.to_string();
        while let Some(at) = left.find(opens).filter(|_| PLUGINS.contains(&targets.trim())) {
            let Some(end) = left[at..].find(closes) else { break };
            left.replace_range(at..at + end + closes.len(), "");
            if recipe.first().map(String::as_str) != Some(PROVIDE_ALL) {
                recipe.insert(0, PROVIDE_ALL.to_string());
            }
        }
        left
    }

    /// Have each target that provides plugins name those its rule waits for, now that every
    /// rule is read. A jar a rule of the repository's makes is waited for like any file.
    pub(in crate::odk) fn state_plugins(&mut self) {
        for target in PLUGINS {
            let Some(rule) = self.rules.get(*target) else { continue };
            let is_one = |need: &&String| self.is_a_plugin(need);
            let plugins: Vec<String> = rule.prereqs.iter().chain(&rule.order_only).filter(is_one).cloned().collect();
            if plugins.is_empty() {
                continue;
            }
            let files: Vec<&str> = plugins.iter().filter_map(|jar| jar.rsplit('/').next()).collect();
            let rule = self.rules.get_mut(*target).unwrap();
            rule.prereqs.retain(|need| !plugins.contains(need));
            rule.order_only.retain(|need| !plugins.contains(need));
            rule.recipe.insert(0, format!("{PROVIDE} {}", files.join(" ")));
        }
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

    /// Whether `target` is a plugin or provides plugins, which nothing else waits for.
    pub(in crate::odk) fn is_left_out(&self, target: &str) -> bool {
        PLUGINS.contains(&target) || self.is_a_plugin(target)
    }

    /// Whether `target` is one that provides plugins.
    pub(in crate::odk) fn provides_plugins(target: &str) -> bool {
        PLUGINS.contains(&target)
    }

    /// Whether `target` is a plugin of the ontology command: a jar of the folder the
    /// configuration has it load its plugins from, which no rule the repository wrote makes.
    /// Any other jar is a file like the rest.
    pub(in crate::odk) fn is_a_plugin(&self, target: &str) -> bool {
        let Some((folder, _)) = target.rsplit_once('/').filter(|_| target.ends_with(".jar")) else { return false };
        folder == self.default_of_assigned("ROBOT_PLUGINS_DIRECTORY").trim() && self.rule_for(target).is_none()
    }
}

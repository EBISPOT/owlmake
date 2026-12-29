//! The targets a build configuration carries for managing itself, and the ones a
//! repository writes under their names.
//!
//! A generated configuration has targets about the tooling that generated it, not about
//! the ontology: a banner naming the generator's version, a check that the file is in step
//! with the configuration it was generated from, the generator's help text, its own
//! updater, and the provisioning of reasoner-tool plugins owlmake does not load (every
//! command such a plugin supplies is one of owlmake's own). None of them builds, checks or
//! groups anything, so the standard build has no such targets, and the reader keeps no
//! rule of theirs: nothing such a rule names is read by the build.
//!
//! They are named, not inferred: a rule of any other name that only prints is the
//! repository's decision, and stays. So is a rule under one of these names that the
//! repository wrote itself, in a file of its own or in a configuration nothing generated:
//! `help` is the name many a Makefile prints its own text under. The plugins alone are
//! left out whoever wrote their rules, since no build loads one.

use super::*;

/// The targets about the generated file itself. A repository may have its own of any.
const ABOUT_THE_FILE: &[&str] = &["odkversion", "config_check", "help", "update_repo"];

/// The targets that provision plugins.
const PLUGINS: &[&str] = &["all_robot_plugins", "custom_robot_plugins", "extra_robot_plugins"];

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

/// What a configuration says of the targets [`ABOUT_THE_FILE`].
#[derive(Clone, Debug, Default)]
pub(super) struct Managing {
    /// The file being read is one the generator wrote.
    generated: bool,
    /// Those the repository has rules of its own for.
    own: std::collections::BTreeSet<String>,
    /// The generator's rule for each, which is no part of a build unless the repository
    /// adds to it.
    set_aside: std::collections::BTreeMap<String, Rule>,
    /// The variables of the environment their recipes read, and those of [`PLUGINS`].
    pub(super) read: std::collections::BTreeSet<String>,
}

/// What a generated configuration says of [`ABOUT_THE_FILE`]: the recipe it has for each,
/// and the variables those may read.
pub(in crate::odk) struct AboutTheFile {
    recipes: std::collections::BTreeMap<String, Vec<String>>,
    variables: std::collections::BTreeMap<String, Variable>,
    exported: std::collections::BTreeSet<String>,
}

impl MakeModel {
    /// Read what `read` does as the lines of `text`, a file of the configuration.
    pub(super) fn reading_text<T>(&mut self, text: &str, read: impl FnOnce(&mut MakeModel) -> T) -> T {
        let around = std::mem::replace(&mut self.managing.generated, is_generated(text));
        let made = read(self);
        self.managing.generated = around;
        made
    }

    /// Whether the rule being read, for `target`, is one the configuration keeps for
    /// managing itself: the generator's, or a plugin's.
    pub(super) fn is_for_managing(&self, target: &str) -> bool {
        is_a_plugins(target) || (self.managing.generated && ABOUT_THE_FILE.contains(&target))
    }

    /// Set aside the rule the generator has for `targets`, which `recipe` makes.
    pub(super) fn set_aside(&mut self, targets: &str, recipe: Vec<String>) {
        self.managing.read.extend(recipe.iter().flat_map(|line| environment_references(line)));
        for target in targets.split_whitespace().filter(|target| ABOUT_THE_FILE.contains(target)) {
            let rule = Rule { targets: vec![target.to_string()], recipe: recipe.clone(), ..Rule::default() };
            self.managing.set_aside.insert(target.to_string(), rule);
        }
    }

    /// Take `rule` for the repository's own where it is for one of [`ABOUT_THE_FILE`]. One
    /// that has no recipe adds to the generator's.
    pub(super) fn take_for_its_own(&mut self, rule: &Rule) {
        for target in rule.targets.iter().filter(|target| ABOUT_THE_FILE.contains(&target.as_str())) {
            self.managing.own.insert(target.clone());
            let Some(generators) = self.managing.set_aside.remove(target) else { continue };
            match rule.recipe.is_empty() {
                true => drop(self.rules.insert(target.clone(), generators)),
                false => self.noted.push(gives_another_recipe(target)),
            }
        }
    }

    /// What this configuration, a generated one read without the repository's own rules, says
    /// of the targets [`ABOUT_THE_FILE`].
    pub(in crate::odk) fn about_the_file(self) -> AboutTheFile {
        let exported = self.exports.iter().filter(|(_, exported)| **exported).map(|(name, _)| name.clone()).collect();
        let recipes = self.managing.set_aside.into_iter().map(|(target, rule)| (target, rule.recipe)).collect();
        AboutTheFile { recipes, variables: self.vars.into_iter().collect(), exported }
    }

    /// Take from `generated` what the repository's own rules leave to it of the targets
    /// [`ABOUT_THE_FILE`]: the recipe of one they only add to, and the text a recipe prints
    /// from its environment (`help: ; @echo "$$data"`).
    pub(in crate::odk) fn complete_from(&mut self, generated: &AboutTheFile) {
        for target in self.managing.own.clone() {
            let Some(own) = self.rules.get(&target) else { continue };
            if own.recipe.is_empty() {
                if let Some(recipe) = generated.recipes.get(&target) {
                    let joined = Rule { recipe: recipe.clone(), ..own.clone() };
                    self.rules.insert(target.clone(), joined);
                }
            }
            let mut lines = self.rules.get(&target).map(|rule| rule.recipe.clone()).unwrap_or_default();
            while let Some(line) = lines.pop() {
                let printed: Vec<String> =
                    environment_references(&line).into_iter().filter(|name| generated.exported.contains(name)).collect();
                for name in read_in(&line).into_iter().chain(printed.iter().cloned()) {
                    let Some(variable) = generated.variables.get(&name).filter(|_| !self.vars.contains_key(&name)) else { continue };
                    lines.push(variable.value.clone());
                    self.vars.insert(name, variable.clone());
                }
                printed.iter().for_each(|name| self.export(name));
            }
        }
    }

    /// Whether the repository has a rule of its own for one of [`ABOUT_THE_FILE`].
    pub(in crate::odk) fn has_its_own_about_the_file(&self) -> bool {
        !self.managing.own.is_empty()
    }

    /// Note that the repository's file states `target`.
    pub(in crate::odk) fn states_its_own(&mut self, target: &str) {
        if ABOUT_THE_FILE.contains(&target) {
            self.managing.own.insert(target.to_string());
        }
    }

    /// Whether `target` is one the configuration carries for managing itself, or a plugin:
    /// no target of the build.
    pub(in crate::odk) fn is_left_out(&self, target: &str) -> bool {
        is_a_plugins(target) || (ABOUT_THE_FILE.contains(&target) && !self.managing.own.contains(target))
    }

    /// The names a configuration keeps for managing itself that are no target of the build.
    pub(in crate::odk) fn names_left_out(&self) -> impl Iterator<Item = &'static str> + '_ {
        ABOUT_THE_FILE.iter().chain(PLUGINS).copied().filter(|name| self.is_left_out(name))
    }
}

/// Whether `target` is a plugin, or one of [`PLUGINS`].
fn is_a_plugins(target: &str) -> bool {
    PLUGINS.contains(&target) || target.ends_with(".jar")
}

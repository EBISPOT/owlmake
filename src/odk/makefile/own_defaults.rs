//! What a line that gives a target a default (`x: V ?= 1`) says where the variable has a
//! value already.
//!
//! Such a line gives the target nothing: the variable is found as it is for every target.
//! What the line says besides the value is then said of that one, and so to every recipe.
//! Marked `private`, it hides the variable from them all, and without `export` it is
//! exported no more, though the run's environment or the configuration exports it.
//!
//! A line for one target says so where it is read, which a plan states. A line for a
//! pattern says it once a run comes to the first target it fits, so what a recipe reads
//! would depend on what was made before it, which no plan says: where a recipe reads what
//! the line changes, the plan is refused by name, or a run that gives the variable is.

use super::*;
use crate::plan::HeldInEnvironment;

/// The lines that give a default and say something of a variable the run may give, and what
/// they come to.
#[derive(Clone, Debug, Default)]
pub(super) struct OwnDefaults {
    /// Each line for a pattern, and each for a target where the configuration had not
    /// assigned the variable, with how the line gives it.
    lines: Vec<(String, String, Given)>,
    /// The targets a line gives a default that counts for nothing in this resolution. One
    /// under another value of a variable may give it, so each is a target here too.
    pub(super) named: std::collections::BTreeSet<String>,
    /// The variables that are in the environment of a process only where a command line
    /// gives them.
    pub(super) given_alone: std::collections::BTreeSet<String>,
    /// The variables an `export` names that nothing had given a value: each has the one of
    /// the run's environment or none, and a default below gives it none.
    pub(super) declared: std::collections::BTreeSet<String>,
    /// The variables of which no plan says what comes of a value from a run's environment.
    pub(super) held_in_environment: std::cell::RefCell<std::collections::BTreeMap<String, HeldInEnvironment>>,
}

impl MakeModel {
    /// Take in the line `of: name ?= …`, which says what `how` does.
    pub(super) fn note_a_targets_default(&mut self, of: &str, name: &str, how: Given) {
        // Where a line above gives the names of the pattern the variable, it says how they have
        // that one.
        let gives = |line: &TargetVariable| line.of == of && line.name == name && !line.how.yields;
        if is_pattern(of) && self.target_variables.iter().any(gives) {
            return;
        }
        if is_pattern(of) || !self.has_a_value_for_all(name) {
            self.own_defaults.lines.push((of.to_string(), name.to_string(), how));
            return;
        }
        self.own_defaults.named.insert(of.to_string());
        self.say_whether_private(name, how.private);
        match how.export {
            None if self.keeps_what_is_said_of_exports() => {}
            said => self.say_whether_exported(name, said),
        }
    }

    fn say_whether_private(&mut self, name: &str, private: bool) {
        match private {
            true => self.private.insert(name.to_string()),
            false => self.private.remove(name),
        };
    }

    /// `said` is what a line says of the environments that have the variable `name`; one that
    /// says nothing takes back what was said.
    fn say_whether_exported(&mut self, name: &str, said: Option<bool>) {
        match said {
            Some(true) => {
                self.exports.insert(name.to_string(), true);
                self.own_defaults.given_alone.remove(name);
            }
            // What a line marked `override` assigns stands in no environment.
            _ if self.settled.contains(name) || said == Some(false) => {
                self.exports.insert(name.to_string(), false);
                self.withheld.insert(name.to_string());
            }
            _ => {
                self.exports.remove(name);
                self.own_defaults.given_alone.insert(name.to_string());
            }
        }
    }

    /// Whether the configuration has given `name` a value for every target, `export NAME`
    /// among what does: the variable is then defined, and empty.
    pub(super) fn has_a_value_for_all(&self, name: &str) -> bool {
        !self.undefined.contains(name) && (self.vars.contains_key(name) || self.own_defaults.declared.contains(name))
    }

    /// Hold the plan to a run whose environment does not give the variable `name`
    /// ([`crate::plan::Parameter::held_in_environment`]).
    pub(super) fn hold_in_environment(&self, name: &str, of_what: HeldInEnvironment) {
        let mut held = self.own_defaults.held_in_environment.borrow_mut();
        held.entry(name.to_string()).and_modify(|held| *held = of_what.max(*held)).or_insert(of_what);
    }

    /// Hold the plan to what such lines say, once every line is read. What a line for a
    /// pattern says is so of every recipe that asks where each of those is for a target the
    /// pattern fits.
    pub(in crate::odk) fn hold_what_defaults_say(&mut self) {
        let lines = std::mem::take(&mut self.own_defaults.lines);
        let of_patterns: std::collections::BTreeSet<String> =
            lines.iter().filter(|(of, ..)| is_pattern(of)).map(|(_, name, _)| name.clone()).collect();
        for (of, name, how) in lines {
            if Self::is_run_input(&name) || self.switch_vars.contains(&name) {
                continue;
            }
            // For one target, the variable had no value where the line stands.
            let assigned = is_pattern(&of) && self.has_a_value_for_all(&name);
            let marked = if how.private { "private " } else { "" };
            let is_exported = how.export == Some(true);
            let what = |what: &str| {
                format!(
                    "`{of}: {marked}{name} ?= …`, a default for a variable that has a value: once a run comes to the first \
                     target the line is for, {what}"
                )
            };
            let reads = |line: &String| read_in(line).iter().any(|read| *read == name || self.made_of(read, &name));
            let asks = |line: &String| environment_references(line).contains(&name);
            let (read, all_fit) = self.recipes_that(&reads, &of);
            let in_a_value = self.vars.values().any(|var| asks(&var.value));
            let (asked, all_that_ask_fit) = self.recipes_that(&asks, &of);
            let (asked, all_that_ask_fit) = (asked || in_a_value, all_that_ask_fit && !in_a_value);
            match (assigned, is_pattern(&of)) {
                (true, true) if !read || how.private == self.private.contains(&name) => {}
                (true, true) if all_fit => self.say_whether_private(&name, how.private),
                (true, true) => {
                    self.refuse(what(&format!("whether a recipe is given `{name}` is another thing than before")))
                }
                // Where nothing else gives the variable a value, no recipe but one whose target
                // has its own reads any: a run gives none, or gives one that this line hides. A
                // default for a pattern hides it no more, from the first target it is for on.
                (false, false) if how.private && read && !self.vars.contains_key(&name) && !of_patterns.contains(&name) => {
                    self.say_whether_private(&name, true);
                }
                (_, _) if how.private && read => self.fix_parameter(&name),
                _ => {}
            }
            let exported = self.exports_where_assigned(&name);
            // An `export` below the line for a target has the last word.
            let says_nothing = how.export.is_none() && !is_pattern(&of) && self.keeps_what_is_said_of_exports();
            if !asked || says_nothing || (exported && (is_exported || !is_pattern(&of))) {
                continue;
            }
            if !is_pattern(&of) || all_that_ask_fit {
                // What a run gives the variable is exported as it was, where the line says so.
                if assigned || !is_exported {
                    self.say_whether_exported(&name, how.export);
                } else {
                    self.own_defaults.given_alone.remove(&name);
                }
            } else if assigned && is_exported != exported {
                self.refuse(what(&format!("whether the shell of a recipe has `{name}`, which one reads, is another thing than before")));
            } else if assigned || !is_exported {
                self.hold_in_environment(&name, HeldInEnvironment::Processes);
            }
        }
    }

    /// Whether `is_one` is so of a line of any recipe, and whether each recipe it is so of
    /// is for targets that all fit the pattern `of`.
    fn recipes_that(&self, is_one: &dyn Fn(&String) -> bool, of: &str) -> (bool, bool) {
        let fits = |target: &String| match (around_the_percent(of), around_the_percent(target)) {
            (Some((before, after)), Some((opens, closes))) => opens.starts_with(before) && closes.ends_with(after),
            _ => match_pattern(of, target).is_some(),
        };
        let recipes = || {
            let named = self.rules.iter().map(|(target, rule)| (std::slice::from_ref(target), rule));
            named.chain(self.pattern_rules.iter().map(|rule| (rule.targets.as_slice(), rule)))
        };
        let mut those = recipes().filter(|(_, rule)| rule.recipe.iter().any(is_one)).peekable();
        (those.peek().is_some(), those.all(|(targets, _)| targets.iter().all(fits)))
    }
}

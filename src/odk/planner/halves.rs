//! What is built under other values of the switches, compared between two readings of one
//! configuration.
//!
//! A plan states what a value of a switch makes of a target only where that is not what the
//! target says itself. So two readings that build the same under the value may have it stated
//! in one and not in the other, and which of them they state is no answer. Here each is taken
//! for what it comes to.

use crate::plan::{ArtefactPlan, Branch, BranchOf, GoalCase, SwitchVariables};
use std::collections::{BTreeMap, BTreeSet};

/// Values of switches, by name.
type Values = BTreeMap<String, String>;

/// What a reading builds: under the values of the switches it is made with, and under each set
/// of others it states something of.
#[derive(Clone)]
pub(super) struct Ways<T> {
    alone: T,
    /// In the order the plan says them in: of two that say as much of a run, the first counts.
    under: Vec<(Values, T)>,
}

/// The most sets of values of switches that what a run builds is held against another's
/// under ([`Ways::beside`]).
const MOST_TOGETHER: usize = 64;

impl Ways<Branch> {
    /// Of the target `a`.
    pub(super) fn of_target(a: &ArtefactPlan) -> Ways<Branch> {
        let under = a.branches.iter().filter_map(|b| Some((b.switches()?.clone(), b.clone()))).collect();
        Ways { alone: Branch::of(BranchOf::Switches(Values::new()), a), under }
    }
}

impl Ways<Vec<String>> {
    /// Of a build that names no target, which makes `goal`, and in each of `cases` others.
    pub(super) fn of_goal(goal: &[String], cases: &[GoalCase]) -> Ways<Vec<String>> {
        let under = cases.iter().filter_map(|case| Some((case.switches()?.clone(), case.targets.clone()))).collect();
        Ways { alone: goal.to_vec(), under }
    }
}

impl<T: Clone> Ways<T> {
    /// What it states of `values`.
    fn stated(&self, values: &Values) -> Option<&T> {
        self.under.iter().find(|(named, _)| named == values).map(|(_, what)| what)
    }

    /// What a run that has `values`, and of every other switch the value nothing is stated of,
    /// builds: what is stated of the most of them ([`crate::plan::chosen_by_switches`]).
    fn at(&self, values: &Values) -> &T {
        let answers = |named: &Values| named.iter().all(|(flag, value)| values.get(flag) == Some(value));
        let said = self.under.iter().filter(|(named, _)| answers(named));
        said.rev().max_by_key(|(named, _)| named.len()).map_or(&self.alone, |(_, what)| what)
    }

    /// State `more` of other values of the switches as well.
    pub(super) fn state(&mut self, more: Vec<(Values, T)>) {
        for (values, what) in more {
            if self.stated(&values).is_none() {
                self.under.push((values, what));
            }
        }
    }

    /// The values of switches that this has to state something of for a plan to say what both
    /// build under other values, with what it is: none where it states that as it is. A run is
    /// built by what a plan says of its switches, whatever the cases of its parameters, but for
    /// what it says of some cases beside them ([`Ways::beside`]).
    /// Nothing where the two build something else, by `alike`, under one of those.
    pub(super) fn to_state(&self, other: &Ways<T>, alike: &dyn Fn(&T, &T) -> bool) -> Option<Vec<(Values, T)>> {
        let named: BTreeSet<&Values> = self.under.iter().chain(&other.under).map(|(values, _)| values).collect();
        let is_stated_alike = named.iter().all(|values| self.stated(values).is_some() && other.stated(values).is_some());
        // With several, one that is left out may be what another of them says.
        if !is_stated_alike && named.len() > 1 {
            return None;
        }
        let mut missing = Vec::new();
        for values in named {
            let here = self.stated(values).unwrap_or(&self.alone);
            if !alike(here, other.stated(values).unwrap_or(&other.alone)) {
                return None;
            }
            if self.stated(values).is_none() {
                missing.push((values.clone(), here.clone()));
            }
        }
        Some(missing)
    }

    /// What a plan has to say of the values of switches beside the cases of some parameters,
    /// where runs of those build what this says and the plan states `of_every_run` of the
    /// switches: nothing of a set of values that a run of the cases builds alike by what is said
    /// without it. `None` where there are too many sets to tell.
    pub(super) fn beside(&self, of_every_run: &Ways<T>, alike: &dyn Fn(&T, &T) -> bool) -> Option<Vec<(Values, T)>> {
        // The values of the switches that select what is said of each run: all those that are
        // stated of it, here and there, together.
        let mut sets: BTreeSet<Values> = BTreeSet::new();
        for (values, _) in self.under.iter().chain(&of_every_run.under) {
            let go_together = |set: &&Values| values.iter().all(|(flag, value)| set.get(flag).is_none_or(|there| there == value));
            let joined: Vec<Values> =
                sets.iter().filter(go_together).map(|set| set.iter().chain(values).map(|(f, v)| (f.clone(), v.clone())).collect()).collect();
            sets.extend(joined);
            sets.insert(values.clone());
            if sets.len() > MOST_TOGETHER {
                return None;
            }
        }
        let mut sets: Vec<Values> = sets.into_iter().collect();
        sets.sort_by_key(|values| values.len());
        let mut said = Ways { alone: self.alone.clone(), under: of_every_run.under.clone() };
        let mut beside = Vec::new();
        for values in sets {
            let what = self.at(&values);
            if !alike(said.at(&values), what) {
                said.under.retain(|(named, _)| *named != values);
                said.under.push((values.clone(), what.clone()));
                beside.push((values, what.clone()));
            }
        }
        Some(beside)
    }
}

/// The variables a configuration assigns, by name, with the value of each.
type Assigned = BTreeMap<String, Option<String>>;

/// Whether the values of the switches give the variables of a configuration the same values in
/// two readings, each given as what it assigns and what it states of other values of the
/// switches. What one of them does not state is what it assigns.
pub(super) fn assign_alike(one: (&Assigned, &[SwitchVariables]), other: (&Assigned, &[SwitchVariables])) -> bool {
    let stated = |of: &BranchOf, by: &[SwitchVariables]| by.iter().find(|case| case.of == *of).map(|case| case.assigned.clone());
    let is_stated_alike = one.1.len() == other.1.len() && one.1.iter().all(|case| stated(&case.of, other.1).is_some());
    let is_said_by = |case: &SwitchVariables, (assigned, cases): (&Assigned, &[SwitchVariables])| match stated(&case.of, cases) {
        Some(there) => case.assigned == there,
        None => case.assigned.iter().all(|(name, value)| assigned.get(name) == Some(value)),
    };
    // With several, one that is left out may be what another of them says.
    (is_stated_alike || one.1.len() + other.1.len() == 1)
        && one.1.iter().all(|case| is_said_by(case, other))
        && other.1.iter().all(|case| is_said_by(case, one))
}

/// Whether two branches build a target alike, whatever selects them.
pub(super) fn build_alike(one: &Branch, other: &Branch) -> bool {
    let written = |branch: &Branch| {
        let of = Branch { of: BranchOf::Switches(Values::new()), ..branch.clone() };
        let target = ArtefactPlan { branches: vec![of], ..crate::spec::ArtefactSpec::named("target").into_plan() };
        serde_json::to_string(&crate::spec::ArtefactSpec::from_plan(&target)).ok()
    };
    written(one).is_some_and(|one| written(other) == Some(one))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ways(alone: &str, under: &[(&str, &str)]) -> Ways<String> {
        let values = |named: &str| named.split(' ').map(|flag| (flag.to_string(), "false".to_string())).collect();
        Ways { alone: alone.into(), under: under.iter().map(|(named, what)| (values(named), what.to_string())).collect() }
    }

    /// What a switch gives a variable is compared with what the other reading assigns, where
    /// that states nothing of the switch, and with nothing else.
    #[test]
    fn a_variable_a_switch_assigns_may_be_assigned_without_it() {
        let assigned = |named: &[(&str, &str)]| -> Assigned {
            named.iter().map(|(name, value)| (name.to_string(), Some(value.to_string()))).collect()
        };
        let under = |flag: &str, named: &[(&str, &str)]| SwitchVariables {
            of: BranchOf::switch(flag, "true"),
            assigned: assigned(named),
            fixed: Default::default(),
            inputs: Default::default(),
        };
        let (none, k) = (assigned(&[]), assigned(&[("K", "with")]));
        let fast = [under("FAST", &[("K", "with")])];
        assert!(assign_alike((&none, &fast), (&k, &[])));
        assert!(!assign_alike((&none, &fast), (&assigned(&[("K", "other")]), &[])));
        assert!(!assign_alike((&none, &fast), (&none, &[])));
        // A variable the switch says nothing of is another thing in the two, and no matter here.
        assert!(assign_alike((&none, &fast), (&assigned(&[("M", "m")]), &fast)));
        let two = [under("FAST", &[("K", "with")]), under("SLOW", &[("K", "slow")])];
        assert!(!assign_alike((&none, &two), (&k, &two[1..])));
        assert!(!assign_alike((&none, &two[..1]), (&k, &two[1..])));
    }

    /// What one reading leaves out is what it builds otherwise.
    #[test]
    fn what_is_not_stated_is_what_is_built_otherwise() {
        let said = |here: &Ways<String>, there: &Ways<String>| {
            let missing = here.to_state(there, &|a, b| a == b)?;
            Some(missing.into_iter().map(|(values, what)| (values.into_keys().collect::<Vec<_>>().join(" "), what)).collect::<Vec<_>>())
        };
        // The other builds under the switch what it builds without.
        assert_eq!(said(&ways("none", &[("IMP", "given")]), &ways("given", &[])), Some(vec![]));
        // This one does, and the other does not.
        assert_eq!(said(&ways("none", &[]), &ways("given", &[("IMP", "none")])), Some(vec![("IMP".into(), "none".into())]));
        assert_eq!(said(&ways("none", &[]), &ways("given", &[("IMP", "other")])), None);
        assert_eq!(said(&ways("none", &[]), &ways("given", &[])), Some(vec![]));
        // Of two switches the one left out may be what the other makes it.
        assert_eq!(said(&ways("none", &[("IMP", "given"), ("MIR", "given")]), &ways("given", &[("IMP", "given")])), None);
    }

    /// What runs of some cases build under a switch is stated beside those where the plan says
    /// another thing of the switch, or nothing.
    #[test]
    fn what_other_cases_build_under_a_switch_is_stated_beside_them() {
        let said = |there: &Ways<String>, plan: &Ways<String>| {
            let beside = there.beside(plan, &|a, b| a == b)?;
            Some(beside.into_iter().map(|(values, what)| (values.into_keys().collect::<Vec<_>>().join(" "), what)).collect::<Vec<_>>())
        };
        let of = |named: &str, what: &str| (named.to_string(), what.to_string());
        assert_eq!(said(&ways("a", &[("F", "f")]), &ways("z", &[])), Some(vec![of("F", "f")]));
        assert_eq!(said(&ways("a", &[]), &ways("z", &[("F", "f")])), Some(vec![of("F", "a")]));
        assert_eq!(said(&ways("a", &[("F", "f")]), &ways("z", &[("F", "f")])), Some(vec![]));
        // A run that has both values is built by the first that is said of one of them, or by
        // what is said of the two together.
        assert_eq!(said(&ways("a", &[("F", "f")]), &ways("z", &[("G", "g")])), Some(vec![of("F", "f"), of("G", "a")]));
        assert_eq!(said(&ways("a", &[("G", "f")]), &ways("z", &[("F", "g")])), Some(vec![of("F", "a"), of("G", "f"), of("F G", "f")]));
        assert_eq!(said(&ways("a", &[("F", "f"), ("F G", "fg")]), &ways("z", &[("F", "f")])), Some(vec![of("F G", "fg")]));
        // Too many are told apart by none.
        let flags: Vec<String> = (0..7).map(|n| format!("F{n}")).collect();
        let many: Vec<(&str, &str)> = flags.iter().map(|flag| (flag.as_str(), "f")).collect();
        assert_eq!(said(&ways("a", &many), &ways("z", &[])), None);
    }
}

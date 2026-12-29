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
pub(super) struct Ways<T> {
    alone: T,
    under: BTreeMap<Values, T>,
}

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

/// The variables a configuration assigns, by name, with the value of each.
type Assigned = BTreeMap<String, Option<String>>;

impl Ways<Assigned> {
    /// Of the variables a configuration assigns: `assigned`, and what each of `cases` says of
    /// them under other values.
    pub(super) fn of_variables(assigned: Assigned, cases: &[SwitchVariables]) -> Ways<Assigned> {
        let with = |more: &Assigned| assigned.clone().into_iter().chain(more.clone()).collect();
        let under = cases.iter().filter_map(|case| Some((case.of.switches()?.clone(), with(&case.assigned)))).collect();
        Ways { alone: assigned, under }
    }
}

impl<T: Clone> Ways<T> {
    /// The values of switches that this has to state something of for a plan to say what both
    /// build under other values, with what it is: none where it states that as it is. A run is
    /// built by what a plan says of its switches, whatever the cases of its parameters.
    /// Nothing where the two build something else, by `alike`, under one of those.
    pub(super) fn to_state(&self, other: &Ways<T>, alike: &dyn Fn(&T, &T) -> bool) -> Option<Vec<(Values, T)>> {
        let named: BTreeSet<&Values> = self.under.keys().chain(other.under.keys()).collect();
        let is_stated_alike = named.iter().all(|values| self.under.contains_key(*values) && other.under.contains_key(*values));
        // With several, one that is left out may be what another of them says.
        if !is_stated_alike && named.len() > 1 {
            return None;
        }
        let mut missing = Vec::new();
        for values in named {
            let here = self.under.get(values).unwrap_or(&self.alone);
            if !alike(here, other.under.get(values).unwrap_or(&other.alone)) {
                return None;
            }
            if !self.under.contains_key(values) {
                missing.push((values.clone(), here.clone()));
            }
        }
        Some(missing)
    }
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
}

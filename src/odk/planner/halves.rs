//! What is built under other values of the switches, compared between two readings of one
//! configuration.
//!
//! A plan states what a value of a switch makes of a target only where that is not what the
//! target says itself. So two readings that build the same under the value may have it stated
//! in one and not in the other, and which of them they state is no answer. Here each is taken
//! for what it comes to.

use crate::plan::{ArtefactPlan, Branch, BranchOf, GoalCase, Plan, SwitchVariables};
use std::collections::{BTreeMap, BTreeSet};

/// Values of switches, by name.
type Values = BTreeMap<String, String>;

/// What a reading builds: under the values of the switches it is made with, and under each set
/// of others it states something of.
pub(super) struct Ways<T> {
    alone: T,
    under: BTreeMap<Values, T>,
    /// Those of `under` that the reading states by the group of a switch alone, which keeps the
    /// file there is ([`crate::plan::RefreshGroup`]).
    kept: BTreeSet<Values>,
    /// Whether the reading has it at all.
    is_there: bool,
}

impl Ways<Branch> {
    /// Of the target `a`, which the switches `keeping` keep the file of while they are off.
    /// Of one there is none of, nothing makes it.
    pub(super) fn of_target(a: Option<&ArtefactPlan>, keeping: &[String]) -> Ways<Branch> {
        let of = || BranchOf::Switches(Values::new());
        let missing = with_no_rule(of());
        let Some(a) = a else { return Ways { alone: missing, under: BTreeMap::new(), kept: BTreeSet::new(), is_there: false } };
        let kept: BTreeSet<Values> = keeping.iter().map(|flag| [(flag.clone(), "false".to_string())].into()).collect();
        let mut under: BTreeMap<Values, Branch> = kept.iter().map(|values| (values.clone(), missing.clone())).collect();
        under.extend(a.branches.iter().filter_map(|b| Some((b.switches()?.clone(), b.clone()))));
        Ways { alone: Branch::of(of(), a), under, kept, is_there: true }
    }
}

/// The branch for the runs `of` selects of a target nothing makes in them.
pub(super) fn with_no_rule(of: BranchOf) -> Branch {
    Branch { missing_rule: true, ..Branch::of(of, &crate::spec::ArtefactSpec::named("target").into_plan()) }
}

impl Ways<Vec<String>> {
    /// Of a build that names no target, which makes `goal`, and in each of `cases` others.
    pub(super) fn of_goal(goal: &[String], cases: &[GoalCase]) -> Ways<Vec<String>> {
        let under = cases.iter().filter_map(|case| Some((case.switches()?.clone(), case.targets.clone()))).collect();
        Ways { alone: goal.to_vec(), under, kept: BTreeSet::new(), is_there: true }
    }
}

/// The switches of the groups of `plan` that cover `a`, of those the plan is written with on.
pub(super) fn covering(plan: &Plan, a: &ArtefactPlan) -> Vec<String> {
    let groups = plan.refresh_groups.iter().filter(|group| group.targets.contains(&a.target));
    groups.map(|group| &group.flag).filter(|flag| plan.written_on(flag) == Some(true)).cloned().collect()
}

/// Those of them that keep the file of `a` while they are off, no branch saying what is built
/// then.
pub(super) fn keeping(plan: &Plan, a: &ArtefactPlan) -> Vec<String> {
    let stated = |flag: &str| {
        a.branches.iter().filter_map(Branch::switches).any(|values| values.len() == 1 && values.contains_key(flag))
    };
    covering(plan, a).into_iter().filter(|flag| !stated(flag)).collect()
}

/// What a plan states of something that `here` says the ways of, and each of `others` in the
/// runs it goes with, where the switches do not make one thing of it for all of those runs.
/// For each of the runs all of its ways are stated, and with them what is built with one of
/// the switches `covered` off: the group of each covers the thing in some of the runs, and
/// keeps the file there is in every run nothing says that of.
pub(super) fn run_by_run<T: Clone>(
    here: &Ways<T>,
    others: &[(BranchOf, Ways<T>)],
    covered: &BTreeSet<String>,
) -> Vec<(BranchOf, T)> {
    let off = covered.iter().map(|flag| -> Values { [(flag.clone(), "false".to_string())].into() });
    let off: Vec<Values> = off.collect();
    let not_stated = |ways: &Ways<T>| off.iter().filter(|values| !ways.under.contains_key(*values)).collect::<Vec<_>>();
    let mut out = Vec::new();
    if here.is_there {
        out.extend(not_stated(here).into_iter().map(|values| (BranchOf::Switches(values.clone()), here.alone.clone())));
    }
    for (run, there) in others {
        out.push((run.clone(), there.alone.clone()));
        let mut under = there.under.clone();
        under.extend(not_stated(there).into_iter().map(|values| (values.clone(), there.alone.clone())));
        // What is built whatever its switches are is said of the values another run has a way
        // of its own under.
        if under.is_empty() {
            under.extend(here.under.keys().map(|values| (values.clone(), there.alone.clone())));
        }
        let together = |switches: Values| BranchOf::Together { run: Box::new(run.clone()), switches };
        out.extend(under.into_iter().map(|(values, what)| (together(values), what)));
    }
    out
}

impl<T: Clone> Ways<T> {
    /// The values of switches that this has to state something of for a plan to say what both
    /// build under other values, with what it is: none where it states that as it is. A run is
    /// built by what a plan says of its switches, whatever the cases of its parameters.
    /// Nothing where the two build something else, by `alike`, under one of those, or where one
    /// of them alone has it and states that much of it, or a group keeps it in one.
    pub(super) fn to_state(&self, other: &Ways<T>, alike: &dyn Fn(&T, &T) -> bool) -> Option<Vec<(Values, T)>> {
        if self.is_there != other.is_there {
            let is_plain = |ways: &Ways<T>| ways.under.len() == ways.kept.len();
            return (is_plain(self) && is_plain(other)).then(Vec::new);
        }
        if self.kept != other.kept {
            return None;
        }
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
        let under = under.iter().map(|(named, what)| (values(named), what.to_string())).collect();
        Ways { alone: alone.into(), under, kept: BTreeSet::new(), is_there: true }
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

    /// What the runs of a case build is stated for each switch that another run has a way of
    /// its own under, and for each whose group covers the thing.
    #[test]
    fn the_ways_of_a_case_are_stated_with_its_switches() {
        let case = BranchOf::Parameters(vec![("MODE".into(), crate::plan::Case::Other)]);
        let said = |here: &Ways<String>, there: Ways<String>, covered: &[&str]| -> Vec<String> {
            let covered = covered.iter().map(|flag| flag.to_string()).collect();
            let shown = |of: BranchOf| {
                let flags: Vec<&str> = of.switches_named().iter().flat_map(|values| values.keys()).map(String::as_str).collect();
                format!("{}{}", if of.run().is_some() { "case " } else { "" }, flags.join("+"))
            };
            run_by_run(here, &[(case.clone(), there)], &covered)
                .into_iter()
                .map(|(of, what)| format!("{}: {what}", shown(of).trim_end()))
                .collect()
        };
        let imp = ways("own", &[("IMP", "kept")]);
        assert_eq!(said(&imp, ways("other", &[]), &[]), ["case: other", "case IMP: other"]);
        assert_eq!(said(&imp, ways("other", &[("MIR", "third")]), &[]), ["case: other", "case MIR: third"]);
        // A group keeps what it covers in every run that nothing is said of.
        assert_eq!(
            said(&ways("own", &[]), ways("other", &[]), &["IMP"]),
            ["IMP: own", "case: other", "case IMP: other"]
        );
        let missing = Ways { is_there: false, ..ways("", &[]) };
        assert_eq!(said(&missing, ways("other", &[]), &["IMP"]), ["case: other", "case IMP: other"]);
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

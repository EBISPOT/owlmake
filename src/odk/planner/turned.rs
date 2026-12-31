//! A switch whose value a parameter decides.
//!
//! `V = 1` inside `ifeq ($(X),a)`, `V = 2` in its `else`, and a conditional on `V` below them. A
//! run may name `V` itself, so the plan states what is built under either half of it, whatever
//! `X` is. The build of a run with `X=a` is then the half that `V = 1` selects, and all there is to
//! state of `X` is the value `V` has there ([`Plan::assigned_cases`]).
//!
//! The configuration resolved under that case has `V` at the other value, and so is written the
//! other way round: what is built under `1` is the target, and what is under `2` a branch. Here
//! it is turned round, so that the two resolutions are compared as they are written.

use super::Values;
use crate::plan::{ArtefactPlan, Branch, BranchOf, Plan};

/// Whether `of` is one half of the switch `flag` and nothing else (`Some(true)`), says something
/// of it beside something else (`Some(false)`), or nothing.
fn is_a_half(of: &BranchOf, flag: &str) -> Option<bool> {
    of.switches_named().is_some_and(|values| values.contains_key(flag)).then(|| of.switches().is_some_and(|values| values.len() == 1))
}

/// `plan`, written under one half of the switch `flag`, written under the other, for which `flag`
/// has the value `value`. `other` is the value that the half it was written under goes by. `None`
/// where the plan says more of the switch than what it makes of targets and of variables, each
/// for itself.
fn turned(mut plan: Plan, flag: &str, value: &str, other: &str) -> Option<Plan> {
    let half = BranchOf::switch(flag, other);
    let said_elsewhere = {
        let of_imports = plan.imports.iter().flat_map(|import| import.mirror_branches.iter().map(|branch| &branch.of));
        let of_cases = plan.exported_cases.iter().map(|case| &case.of).chain(plan.transient_target_cases.iter().map(|case| &case.of));
        let of_variables = plan.assigned_cases.iter().map(|case| &case.of);
        of_imports.chain(of_cases).chain(of_variables).any(|of| is_a_half(of, flag).is_some())
            || plan.stops.iter().any(|stop| stop.under.contains_key(flag))
            || plan.captures.iter().any(|(_, capture)| capture.under.contains_key(flag))
            || plan.refresh_groups.iter().any(|group| group.flag == flag && !group.targets.is_empty())
    };
    let targets = plan.artefacts.iter().chain(&plan.prerequisites).chain(&plan.pattern_targets).flat_map(|a| a.branches.iter().map(|b| &b.of));
    let of_goals = plan.default_target_cases.iter().map(|case| &case.of);
    let of_variables = plan.switch_variables.iter().map(|case| &case.of);
    if said_elsewhere || targets.chain(of_goals).chain(of_variables).any(|of| is_a_half(of, flag) == Some(false)) {
        return None;
    }
    let turn = |a: &mut ArtefactPlan| {
        let Some(at) = a.branches.iter().position(|branch| is_a_half(&branch.of, flag).is_some()) else { return };
        let before = Branch::of(half.clone(), a);
        let there = std::mem::replace(&mut a.branches[at], before);
        a.take(there);
    };
    plan.artefacts.iter_mut().chain(&mut plan.prerequisites).chain(&mut plan.pattern_targets).for_each(turn);
    if let Some(goal) = plan.default_target_cases.iter_mut().find(|case| is_a_half(&case.of, flag).is_some()) {
        std::mem::swap(&mut goal.targets, &mut plan.default_targets);
        goal.of = half.clone();
    }
    if let Some(case) = plan.switch_variables.iter_mut().find(|case| is_a_half(&case.of, flag).is_some()) {
        // One that a half alone assigns is stated for that half, and nothing says that the other
        // leaves it out.
        let is_in_both = |name: &String| plan.assigned.contains_key(name);
        if !(case.fixed.is_empty() && case.inputs.is_empty() && case.assigned.keys().all(is_in_both)) {
            return None;
        }
        for (name, there) in &mut case.assigned {
            std::mem::swap(there, plan.assigned.get_mut(name)?);
        }
        case.of = half.clone();
    }
    plan.gating_flags.insert(flag.to_string(), value.to_string());
    Some(plan)
}

/// The value that `plan` states the other half of the switch `flag` by, where it states anything
/// of it.
fn other_half(plan: &Plan, flag: &str) -> Option<String> {
    let of_targets = plan.artefacts.iter().chain(&plan.prerequisites).chain(&plan.pattern_targets).flat_map(|a| a.branches.iter().map(|b| &b.of));
    let of_the_rest = plan.default_target_cases.iter().map(|case| &case.of).chain(plan.switch_variables.iter().map(|case| &case.of));
    let value = |of: &BranchOf| of.switches().filter(|values| values.len() == 1).and_then(|values| values.get(flag)).cloned();
    let mut found = of_targets.chain(of_the_rest).filter_map(value);
    found.next()
}

/// The build of the runs of a case of the parameters, written under the values that the switches
/// have in another plan.
pub(super) struct Turned {
    pub(super) plan: Plan,
    /// The switches it was turned round for, each with the value it has in those runs.
    pub(super) given: Values,
    /// Whether one of them has two halves, which a run may turn.
    pub(super) has_halves: bool,
}

/// `there`, the build of the runs of a case of the parameters, written under the values that the
/// switches have in `plan`, for each that the configuration gives a value of its own in those runs,
/// as `is_assigned` says. `None` where there is none of these, or the plan cannot be written so.
pub(super) fn as_written_under(plan: &Plan, there: Plan, is_assigned: &dyn Fn(&str) -> bool) -> Option<Turned> {
    let another = |(flag, value): (&String, &String)| {
        let here = plan.gating_flags.get(flag).filter(|here| *here != value && is_assigned(flag))?;
        Some((flag.clone(), here.clone(), value.clone()))
    };
    let others: Vec<(String, String, String)> = there.gating_flags.iter().filter_map(another).collect();
    let mut made = Turned { plan: there, given: Values::new(), has_halves: false };
    for (flag, here, value) in others {
        // One told by another text than a word of a switch has no halves, and each case is stated
        // for the value it has there.
        if !plan.switch_words.contains_key(&flag) && !made.plan.switch_words.contains_key(&flag) {
            made.plan.gating_flags.insert(flag.clone(), here);
        } else {
            if plan.turned_on(&flag, &here) == plan.turned_on(&flag, &value) {
                return None;
            }
            let by = other_half(plan, &flag).unwrap_or_else(|| value.clone());
            made.plan = turned(made.plan, &flag, &here, &by)?;
            made.has_halves = true;
        }
        made.given.insert(flag, value);
    }
    (!made.given.is_empty()).then_some(made)
}

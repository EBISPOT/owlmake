//! What the variables of a configuration are for the runs of other cases of its parameters,
//! and for those a recipe gives values.
//!
//! A variable the configuration assigns has the value it is given there, and a plan holds a
//! run to that: a run that names the variable names the same value or is refused. Where a
//! conditional on a parameter gives it the value (`V = 1` inside `ifeq ($(X),a)`), that is
//! another one for another run, so the plan states it for each ([`Plan::assigned_cases`]).
//!
//! [`Plan::assigned_cases`]: crate::plan::Plan::assigned_cases

use super::{MakeModel, Reading};
use crate::plan::{AssignedCase, BranchOf, Case, Plan, SwitchVariables, SwitchWords};
use std::collections::{BTreeMap, BTreeSet};

/// Values of switches, by name.
type Values = BTreeMap<String, String>;

/// The variables a configuration assigns, by name, with the value of each; `None` for one no
/// command line can spell.
pub(super) type Assigned = BTreeMap<String, Option<String>>;

/// The variables that `make` assigns, each with the blank its value ends with where that may show
/// in what is built: two halves that give a variable the same value but for that give it another
/// one each. A plan says so of the ones no step says it of ([`super::blanks`]).
pub(super) fn with_blanks(make: &MakeModel) -> Assigned {
    let shown = make.ending_blanks.borrow();
    let as_it_ends = |(name, value): (String, Option<String>)| {
        let value = value.map(|value| if shown.contains(&name) { make.default_of_assigned(&name) } else { value });
        (name, value)
    };
    make.assigned().into_iter().map(as_it_ends).collect()
}

/// What one reading of a configuration assigns its variables, and under other values of the
/// switches than those it is read under.
#[derive(Clone, Copy)]
pub(super) struct Variables<'a> {
    pub(super) assigned: &'a Assigned,
    pub(super) under: &'a [SwitchVariables],
}

impl<'a> Variables<'a> {
    /// The values of switches it states something under.
    fn sets(self) -> impl Iterator<Item = &'a Values> {
        self.under.iter().filter_map(|case| case.of.switches())
    }

    /// The names of the variables it states a value of.
    pub(super) fn names(self) -> impl Iterator<Item = &'a String> {
        self.assigned.keys().chain(self.under.iter().flat_map(|case| case.assigned.keys()))
    }

    /// The value of the variable `name` in a run that has the switches of `values` so, and
    /// every other as the configuration is read under it.
    fn value(self, name: &str, values: &Values) -> Option<&'a Option<String>> {
        let within = |fewer: &Values| fewer.iter().all(|(flag, value)| values.get(flag) == Some(value));
        let answering: Vec<(&Values, &SwitchVariables)> =
            self.under.iter().filter_map(|case| Some((case.of.switches()?, case))).filter(|(of, _)| within(of)).collect();
        // One that says more of the run stands in the place of one that says less.
        let is_least = |of: &Values| {
            answering.iter().any(|(more, _)| of.len() < more.len() && of.iter().all(|(flag, value)| more.get(flag) == Some(value)))
        };
        let of_the_switches = answering.iter().filter(|(of, _)| !is_least(of)).filter_map(|(_, case)| case.assigned.get(name));
        of_the_switches.last().or_else(|| self.assigned.get(name))
    }

    /// Whether the variable `name` is the same in every run of this reading and of `other`
    /// that has its switches alike.
    pub(super) fn gives_as(self, other: Variables, name: &str) -> bool {
        let is_stated = |of: Variables| of.under.iter().any(|case| case.assigned.contains_key(name));
        let alike = |values: &Values| self.value(name, values) == other.value(name, values);
        alike(&Values::new()) && (!(is_stated(self) || is_stated(other)) || self.sets().chain(other.sets()).all(alike))
    }
}

/// What a plan that says `said` of its variables states of those that `is_one` for the runs
/// `of` selects, in which they are `there`: each that has another value then, and with it the
/// values of the switches it has that one under where that is no other run's.
pub(super) fn stated_for(of: &BranchOf, said: Variables, there: Variables, is_one: &dyn Fn(&str) -> bool) -> Vec<AssignedCase> {
    let mut sets: Vec<Values> = said.sets().chain(there.sets()).cloned().chain([Values::new()]).collect();
    sets.sort_by_key(|values| (values.len(), values.clone()));
    sets.dedup();
    let names: BTreeSet<&String> = there.names().filter(|name| is_one(name)).collect();
    let mut out: Vec<(Values, Assigned)> = Vec::new();
    for values in sets {
        let is_within = |fewer: &Values| fewer.iter().all(|(flag, value)| values.get(flag) == Some(value));
        // What the plan says of such a run already: of the runs of `of` last.
        let stated = |name: &str| {
            let of_the_runs = out.iter().rev().filter(|(fewer, _)| is_within(fewer)).find_map(|(_, assigned)| assigned.get(name));
            of_the_runs.or_else(|| said.value(name, &values))
        };
        let differs = names.iter().filter_map(|name| Some((*name, there.value(name, &values)?)));
        let differs: Assigned =
            differs.filter(|(name, value)| stated(name) != Some(value)).map(|(name, value)| (name.clone(), value.clone())).collect();
        if !differs.is_empty() {
            out.push((values, differs));
        }
    }
    let of = |switches: Values| match switches.is_empty() {
        true => of.clone(),
        false => BranchOf::Together { run: Box::new(of.clone()), switches },
    };
    out.into_iter().map(|(switches, assigned)| AssignedCase { assigned, ..AssignedCase::of(of(switches)) }).collect()
}

/// State in `plan` what its variables are for the runs of each case of its parameters:
/// `readings` are the builds under each choice of those, the one `plan` is written under first,
/// of the configuration as `written` has it, and `told_apart` the variables that are not the same
/// in all of them, each with the parameters it depends on. `cases` gives the cases of those that
/// a reading is of, where some run is, every other parameter being at its default there. Given
/// are the parameters that something stated depends on.
///
/// A variable that the configuration assigns for some runs and leaves to the others is a
/// parameter for those, and under a value a command line gives it, which stands in the place of
/// the assigned one. It is stated for each that it is assigned for, and for no run at all: with
/// its value where that is all it is there, and with none where the environment of a run has a
/// part in it.
#[allow(clippy::type_complexity)]
pub(super) fn state_by_case(
    written: &MakeModel,
    plan: &mut Plan,
    readings: &[Reading],
    told_apart: &[(String, Vec<usize>)],
    cases: &dyn Fn(usize, &[usize]) -> Option<Vec<(String, Case)>>,
) -> BTreeSet<usize> {
    let left_to_some = |name: &String| {
        let is_so_of_some = |is: &dyn Fn(&Reading) -> bool| readings.iter().any(is) && !readings.iter().all(is);
        plan.parameters.contains_key(name)
            && (is_so_of_some(&|reading| reading.assigns.contains(name)) || is_so_of_some(&|reading| reading.alone.contains(name)))
    };
    let left: BTreeSet<&String> = told_apart.iter().map(|(name, _)| name).filter(|name| left_to_some(name)).collect();
    plan.assigned.retain(|name, _| !left.contains(name));
    let here: Assigned = with_blanks(written).into_iter().filter(|(name, _)| plan.assigned.contains_key(name)).collect();
    let said = Variables { assigned: &here, under: &plan.switch_variables };
    // A plan that says what is built for every value a command line gives one holds no run to
    // any ([`crate::plan::Parameter::is_told_by_name`]).
    let is_told = |name: &str| {
        plan.parameters.get(name).is_some_and(|parameter| parameter.is_told_by_name() && parameter.replaced_by_command_line)
    };
    // Those that depend on the same parameters are stated together.
    let mut together: BTreeMap<&Vec<usize>, BTreeSet<&String>> = BTreeMap::new();
    for (name, depends) in told_apart.iter().filter(|(name, _)| !is_told(name)) {
        together.entry(depends).or_default().insert(name);
    }
    let mut deciding = BTreeSet::new();
    let mut out: Vec<AssignedCase> = Vec::new();
    for (depends, names) in together {
        for (reading, cases) in readings.iter().enumerate().filter_map(|(i, reading)| Some((reading, cases(i, depends)?))) {
            let is_replaced = |name: &str| cases.iter().any(|(of, case)| of == name && matches!(case, Case::Replaced(_)));
            let make = reading.make.as_ref().unwrap_or(written);
            // One that nothing reads in these runs, or that keeps its own value there, may be given
            // any. What reads it under another value of a switch is not known here, and which
            // names a pattern target makes otherwise is read once for the readings that give a
            // variable one value.
            let has_halves = !(plan.switch_variables.is_empty() && reading.switch_variables.is_empty() && reading.switches.is_empty());
            let is_read = |name: &str| {
                let as_here = |other: &&Reading| other.assigned.get(name) == reading.assigned.get(name);
                let is_looked_up = |other: &Reading| other.make.as_ref().unwrap_or(written).looks_up(name);
                has_halves || make.looks_up(name) || readings.iter().filter(as_here).any(is_looked_up)
            };
            let is_one = |name: &str| {
                names.contains(&name.to_string()) && !is_replaced(name) && is_read(name) && !make.keeps_its_own(name)
            };
            let of = BranchOf::Parameters(cases.clone());
            let mut stated = stated_for(&of, said, reading.variables(), &is_one);
            // Whether one that a switch gives a value ends with a blank there is not known here,
            // and so no command line spells it.
            let of_a_switch = |name: &String| reading.switch_variables.iter().any(|case| case.assigned.contains_key(name));
            let is_unknown = |name: &String| make.ending_blanks.borrow().contains(name) && of_a_switch(name);
            for case in stated.iter_mut().filter(|case| case.of.switches_named().is_some()) {
                case.assigned.iter_mut().filter(|(name, _)| is_unknown(name)).for_each(|(_, value)| *value = None);
            }
            // One that the run's environment has a part in there is no value a command line
            // names.
            let is_both = |name: &str| plan.parameters.contains_key(name) && !reading.alone.contains(name);
            stated.iter_mut().flat_map(|case| &mut case.assigned).filter(|(name, _)| is_both(name)).for_each(|(_, value)| *value = None);
            // One it assigns and says no value of takes none from a run, but for one that a
            // conditional tests, whose value the plan states as a switch's.
            let is_said = |name: &String| reading.assigned.contains_key(name) || reading.switches.contains_key(name);
            let unsaid = names.iter().filter(|name| left.contains(**name) && reading.assigns.contains(**name) && !is_said(name));
            let mut unsaid: Assigned = unsaid.filter(|name| is_one(name)).map(|name| (name.to_string(), None)).collect();
            // Nor does a run that names a switch without the blank its value ends with have that.
            let with_a_blank = names.iter().filter_map(|name| Some((*name, &reading.switches.get(*name)?.0)));
            let with_a_blank = with_a_blank.filter(|(name, value)| {
                reading.alone.contains(*name) && value.ends_with([' ', '\t']) && make.ending_blanks.borrow().contains(*name)
            });
            unsaid.extend(with_a_blank.map(|(name, value)| (name.clone(), Some(value.clone()))));
            // A switch that the configuration gives another value there is on, or off, by that.
            let given_there = reading.given_there.iter().filter(|(name, _)| names.contains(name));
            unsaid.extend(given_there.map(|(name, value)| (name.clone(), Some(value.clone()))));
            // One that is a switch in other runs and has nothing but a default here is held to
            // that: what its values build is stated for those runs alone. So is one whose default
            // ends with a blank that may show, which is another value without it.
            let is_held = |name: &str| plan.parameters.get(name).is_some_and(|parameter| parameter.fixed);
            let is_a_default = |name: &String| !reading.assigns.contains(name) && make.looks_up(name);
            let is_a_switch = |name: &str| readings.iter().any(|reading| reading.switches.contains_key(name));
            let shown = |name: &str| {
                let default = make.default_of_assigned(name);
                let is_told = |words: SwitchWords| !words.alike(&default, default.trim_end());
                let may_show = make.ending_blanks.borrow().contains(name) || make.told_by_conditionals_alone(name).is_some_and(is_told);
                if may_show { default } else { default.trim_end().to_string() }
            };
            let held = names.iter().filter(|name| is_one(name) && is_held(name) && is_a_default(name));
            let held = held.map(|name| (name.to_string(), shown(name)));
            let fixed: Values = held.filter(|(name, default)| is_a_switch(name) || default.ends_with([' ', '\t'])).collect();
            let told = fixed.keys().filter_map(|name| Some((name.clone(), make.told_by_conditionals_alone(name)?)));
            let told_by: BTreeMap<String, SwitchWords> = told.collect();
            // One that the configuration assigns there and leaves to other runs, with no value
            // stated of it for these.
            let is_stated = |name: &str| {
                let here = |case: &&AssignedCase| case.of == of;
                stated.iter().filter(here).any(|case| matches!(case.assigned.get(name), Some(Some(_))))
            };
            let takes_from_it = |name: &str| plan.parameters.get(name).is_some_and(|p| !p.command_line_only && !p.overrides);
            let environment_ignored: BTreeSet<String> = names
                .iter()
                .filter(|name| left.contains(**name) && reading.alone.contains(**name) && takes_from_it(name) && !is_stated(name))
                .map(|name| name.to_string())
                .collect();
            if !(unsaid.is_empty() && fixed.is_empty() && environment_ignored.is_empty()) {
                let at = stated.iter().position(|case| case.of == of).unwrap_or_else(|| {
                    stated.insert(0, AssignedCase::of(of));
                    0
                });
                stated[at].assigned.extend(unsaid);
                (stated[at].fixed, stated[at].told_by, stated[at].environment_ignored) = (fixed, told_by, environment_ignored);
            }
            if !stated.is_empty() {
                deciding.extend(depends.iter().copied());
            }
            out.extend(stated);
        }
    }
    // One whose values the plan tells by the cases of its parameter may be a switch in the runs it
    // is assigned for. Where the build of those holds its text, a value that is none of theirs is
    // still one that the others may give.
    let is_told_by_case = |name: &str| plan.parameters.get(name).is_some_and(|parameter| !parameter.fixed);
    let is_held_somewhere = |name: &String| {
        let words = readings.iter().filter_map(|reading| reading.switches.get(name)?.1.as_ref());
        words.into_iter().any(|words| !words.held.is_empty())
    };
    for (name, depends) in told_apart.iter().filter(|(name, _)| is_told_by_case(name) && is_held_somewhere(name)) {
        for (reading, cases) in readings.iter().enumerate().filter_map(|(i, reading)| Some((reading, cases(i, depends)?))) {
            if reading.assigns.contains(name) || reading.switches.contains_key(name) {
                continue;
            }
            let of = BranchOf::Parameters(cases);
            let at = out.iter().position(|case| case.of == of).unwrap_or_else(|| {
                out.push(AssignedCase::of(of));
                out.len() - 1
            });
            out[at].left_to_the_run.insert(name.clone());
            deciding.extend(depends.iter().copied());
        }
    }
    plan.assigned_cases.extend(out);
    deciding
}

/// What `plan` states of its variables for a run that a recipe gives `values`, which `of`
/// selects and `there` is the plan of; `here` is what the configuration assigns in a run that
/// is given none ([`with_blanks`]). Those of `values` have what they are given.
///
/// What is stated of such a run stands over what a case of its parameters says. A variable
/// that such a case gives another value there than in `plan` has none a run can name.
pub(super) fn of_a_set(of: &BranchOf, values: &Values, (plan, here): (&Plan, &Assigned), there: &Plan) -> Vec<AssignedCase> {
    let here: Assigned = here.iter().filter(|(name, _)| plan.assigned.contains_key(*name)).map(|(n, v)| (n.clone(), v.clone())).collect();
    let cases = |plan: &Plan, name: &str| -> Vec<(BranchOf, Option<String>)> {
        let stated = plan.assigned_cases.iter().filter_map(|case| Some((case.of.clone(), case.assigned.get(name)?.clone())));
        stated.collect()
    };
    let alike = |name: &str| cases(plan, name) == cases(there, name);
    let by_no_case = |plan: &Plan, name: &str| cases(plan, name).is_empty();
    let said = Variables { assigned: &here, under: &plan.switch_variables };
    let given = Variables { assigned: &there.assigned, under: &there.switch_variables };
    let is_one = |name: &str| !values.contains_key(name);
    // One that a case of the parameters gives another value here and none there has the one it
    // has there whatever the case.
    let nowhere = Assigned::new();
    let unsaid = Variables { assigned: &nowhere, under: &[] };
    let mut out = stated_for(of, said, given, &|name| is_one(name) && by_no_case(plan, name) && by_no_case(there, name));
    out.extend(stated_for(of, unsaid, given, &|name| is_one(name) && !by_no_case(plan, name) && by_no_case(there, name)));
    let in_cases = there.assigned_cases.iter().flat_map(|case| case.assigned.keys());
    let base_differs = |name: &str| here.get(name) != there.assigned.get(name);
    let held: Assigned = in_cases.filter(|name| is_one(name) && (!alike(name) || base_differs(name))).map(|name| (name.clone(), None)).collect();
    if !held.is_empty() {
        out.push(AssignedCase { assigned: held, ..AssignedCase::of(of.clone()) });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assigned(named: &[(&str, &str)]) -> Assigned {
        named.iter().map(|(name, value)| (name.to_string(), Some(value.to_string()))).collect()
    }

    fn under(flags: &str, named: &[(&str, &str)]) -> SwitchVariables {
        let of = flags.split(' ').map(|flag| (flag.to_string(), "false".to_string())).collect();
        SwitchVariables { of: BranchOf::Switches(of), assigned: assigned(named), fixed: Default::default(), inputs: Default::default() }
    }

    /// What is stated of the runs of a case, each thing by the switches it is so under.
    fn said(plan: (&Assigned, &[SwitchVariables]), run: (&Assigned, &[SwitchVariables])) -> Vec<String> {
        let of = BranchOf::Parameters(vec![("X".to_string(), Case::Is("a".to_string()))]);
        let [plan, run] = [plan, run].map(|(assigned, under)| Variables { assigned, under });
        let shown = |case: AssignedCase| {
            let flags: Vec<&str> = case.of.switches_named().iter().flat_map(|values| values.keys()).map(String::as_str).collect();
            let values = case.assigned.iter().map(|(name, value)| format!(" {name}={}", value.as_deref().unwrap_or("?")));
            format!("{}:{}", flags.join("+"), values.collect::<String>())
        };
        stated_for(&of, plan, run, &|_| true).into_iter().map(shown).collect()
    }

    /// The runs of a case are held to the value the variable has in them, and nothing is said
    /// of one that is the same there.
    #[test]
    fn a_case_states_what_has_another_value_in_it() {
        let here = assigned(&[("V", "2"), ("W", "w")]);
        assert_eq!(said((&here, &[]), (&assigned(&[("V", "1"), ("W", "w")]), &[])), [": V=1"]);
        assert!(said((&here, &[]), (&here, &[])).is_empty());
        // One the build reads there alone.
        assert_eq!(said((&assigned(&[]), &[]), (&assigned(&[("V", "1")]), &[])), [": V=1"]);
    }

    /// What a switch makes of a variable stands in the runs of a case too, where nothing in
    /// them makes another of it, and is stated for them where what the case says would stand
    /// over it.
    #[test]
    fn a_case_says_what_the_switches_of_its_runs_make_of_a_variable() {
        let here = assigned(&[("V", "2")]);
        let off = [under("S", &[("V", "3")])];
        let there = assigned(&[("V", "1")]);
        assert_eq!(said((&here, &off), (&there, &off)), [": V=1", "S: V=3"]);
        assert_eq!(said((&here, &off), (&there, &[])), [": V=1"]);
        assert_eq!(said((&here, &off), (&here, &[under("S", &[("V", "4")])])), ["S: V=4"]);
        assert_eq!(said((&here, &[]), (&here, &off)), ["S: V=3"]);
        // Of two switches together, what one of them makes of it stands unless they make another.
        let two = [under("S", &[("V", "3")]), under("S T", &[("V", "5")])];
        assert_eq!(said((&here, &[]), (&there, &two)), [": V=1", "S: V=3", "S+T: V=5"]);
    }

    /// Two readings give a variable alike where it is the same whatever the switches are.
    #[test]
    fn a_variable_is_alike_in_two_readings_under_each_switch() {
        let (none, k) = (assigned(&[]), assigned(&[("K", "with")]));
        let off = [under("S", &[("K", "with")])];
        let alike = |one: (&Assigned, &[SwitchVariables]), other: (&Assigned, &[SwitchVariables])| {
            let [one, other] = [one, other].map(|(assigned, under)| Variables { assigned, under });
            one.gives_as(other, "K")
        };
        assert!(alike((&k, &off), (&k, &[])));
        assert!(!alike((&none, &off), (&k, &[])));
        assert!(!alike((&k, &[under("S", &[("K", "other")])]), (&k, &[])));
        // Another variable is no matter here.
        assert!(alike((&k, &[under("S", &[("M", "m")])]), (&k, &[])));
    }
}

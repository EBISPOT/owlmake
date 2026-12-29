//! The runs a line of the configuration stops (`$(error …)`), as the plan states them.
//!
//! What a line stops is told by where it stands and by what it asks: the conditionals around
//! it, on switches and on parameters, and the value of a parameter in the line itself. The
//! configuration is read on past such a line, so what a run it does not stop builds is told
//! as for any configuration. Here the runs it does stop are told apart from the others: by
//! the case of each parameter and the value of each switch that decides it, all of them
//! together.

use super::super::OdkRepo;
use super::{choices_among, MOST_CASE_COMBINATIONS};
use crate::plan::{BranchOf, Case, Plan, StopCase};
use anyhow::{bail, Result};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

/// The cases of parameters, by name.
type Cases = Vec<(String, Case)>;
/// Values of switches, by name.
type Values = BTreeMap<String, String>;

/// What a line of a configuration stops the build with, under each of the ways it was asked
/// of. The configuration is read once for each.
pub(super) struct Stops<'r> {
    repo: &'r OdkRepo,
    known: RefCell<BTreeMap<(String, Values), Option<String>>>,
    /// The switches that may decide it.
    switches: Vec<String>,
}

/// The most switches whose values a plan states a run stops under together.
const MOST_SWITCHES_THAT_STOP: usize = 3;

impl<'r> Stops<'r> {
    /// Of `repo`, which `plan` was written from.
    pub(super) fn of(repo: &'r OdkRepo, plan: &Plan) -> Result<Stops<'r>> {
        let mut stops = Stops { repo, known: Default::default(), switches: Vec::new() };
        if !stops.are_there() {
            return Ok(stops);
        }
        // One around such a line may decide it, and so may one that another way of reading the
        // configuration shows to.
        let mut all: BTreeSet<&str> = plan.switches();
        all.extend(repo.make.switch_vars.iter().map(String::as_str));
        let here = stops.text(&repo.assumed, &Values::new());
        let decides = |flag: &str| repo.make.may_stop_under.contains(flag) || stops.text(&repo.assumed, &stops.other(&[flag])) != here;
        let switches: Vec<String> = all.into_iter().filter(|flag| decides(flag)).map(str::to_string).collect();
        if switches.len() > MOST_SWITCHES_THAT_STOP {
            let named = switches.iter().map(|flag| format!("`{flag}`")).collect::<Vec<_>>().join(", ");
            bail!("the build configuration stops a build by the values of more switches than a plan states it for: {named}");
        }
        stops.switches = switches;
        Ok(stops)
    }

    /// Whether a line of the configuration may stop a build.
    pub(super) fn are_there(&self) -> bool {
        self.repo.make.may_stop
    }

    /// The other value of each of `flags`, by name.
    fn other(&self, flags: &[&str]) -> Values {
        flags.iter().map(|flag| (flag.to_string(), self.repo.make.other_value(flag))).collect()
    }

    /// Every choice of values of the switches: which of them have the one the plan is not
    /// written under. The plan's own is the first.
    fn values(&self) -> Vec<Values> {
        let chosen = |bits: usize| -> Vec<&str> {
            self.switches.iter().enumerate().filter(|(n, _)| bits & (1 << n) != 0).map(|(_, flag)| flag.as_str()).collect()
        };
        (0..1usize << self.switches.len()).map(|bits| self.other(&chosen(bits))).collect()
    }

    /// What a run of the parameter cases `cases` and with the values `others` of its switches,
    /// each the other one, stops with.
    fn text(&self, cases: &[(String, Case)], others: &Values) -> Option<String> {
        let key = (format!("{cases:?}"), others.clone());
        if let Some(known) = self.known.borrow().get(&key) {
            return known.clone();
        }
        let as_it_is = cases == self.repo.assumed.as_slice();
        let read = if as_it_is { None } else { self.repo.assuming(cases) };
        let stops = match (as_it_is, &read, others.is_empty()) {
            (true, _, true) => self.repo.make.stops(),
            (true, _, false) => self.repo.half(others).and_then(|half| half.make.stops()),
            (false, None, _) => None,
            (false, Some(read), true) => read.make.stops(),
            (false, Some(read), false) => read.half(others).and_then(|half| half.make.stops()),
        };
        self.known.borrow_mut().insert(key, stops.clone());
        stops
    }

    /// Which runs stop, by the parameters `names`, each of which has these `cases` with the one
    /// the plan is written under first, and by the values of the switches. A configuration that
    /// stops every run is refused.
    pub(super) fn table(&self, names: &[&String], cases: &[Vec<Case>]) -> Result<Table> {
        if !self.are_there() {
            return Ok(Table::default());
        }
        let of = |choice: &[usize]| -> Cases {
            choice.iter().enumerate().map(|(p, case)| (names[p].clone(), cases[p][*case].clone())).collect()
        };
        let values = self.values();
        let each = |choice: &[usize]| -> Vec<Option<String>> { values.iter().map(|others| self.text(&of(choice), others)).collect() };
        // The parameters that decide it: one whose case changes what stops, whatever the
        // others found so far are.
        let mut depends: Vec<usize> = Vec::new();
        let choices = loop {
            let Some(choices) = choices_among(cases, &depends) else {
                bail!("the build configuration stops a build by more cases of its parameters together than the {MOST_CASE_COMBINATIONS} a plan states it for");
            };
            let changes = |p: usize| {
                choices.iter().any(|choice| {
                    let here = each(choice);
                    (1..cases[p].len()).any(|case| {
                        let mut other = choice.clone();
                        other[p] = case;
                        each(&other) != here
                    })
                })
            };
            let more: Vec<usize> = (0..names.len()).filter(|p| !depends.contains(p) && changes(*p)).collect();
            if more.is_empty() {
                break choices;
            }
            depends.extend(more);
            depends.sort_unstable();
        };
        let rows: Vec<Row> = choices.into_iter().map(|choice| Row { stops: each(&choice), choice }).collect();
        if rows.iter().all(|row| !row.goes_on()) {
            // A run that gives a value to a parameter such a line asks about may go on, though
            // no case of the parameter is told from another here.
            let assumed = self.repo.assumed.iter().map(|(name, _)| name);
            if let Some(name) = assumed.chain(self.repo.make.stopped_by()).find(|name| !names.contains(name)) {
                bail!("{}", by_a_value_that_decides_more(name));
            }
            let text = rows.iter().flat_map(|row| &row.stops).flatten().next();
            bail!("{}", super::super::makefile::stops_every_build(text.map_or("", String::as_str)));
        }
        Ok(Table { depends, rows })
    }

    /// The choice of parameter cases whose reading says what the runs of `choice` build: that
    /// one, or another that `alike` finds to build the same.
    ///
    /// A run of `choice` may stop under the values of the switches the plan is written under and
    /// go on under others. What the configuration comes to for it under the plan's own is then
    /// built by no run, and is nothing the plan has to state. So where each run of `choice` that
    /// goes on builds what one does that has a parameter of those that decide what stops, or all
    /// of them, at the case the plan is written under, and that goes on under the plan's own
    /// values, the reading of that one is taken.
    pub(super) fn instead_of(
        &self,
        table: &Table,
        choice: &[usize],
        assumed: &dyn Fn(&[usize]) -> Cases,
        alike: &dyn Fn(&OdkRepo, &OdkRepo) -> Result<bool>,
    ) -> Vec<usize> {
        let row_of = |choice: &[usize]| table.rows.iter().find(|row| table.depends.iter().all(|p| row.choice[*p] == choice[*p]));
        let Some(row) = row_of(choice).filter(|row| row.stops[0].is_some()) else {
            return choice.to_vec();
        };
        let with_the_plans_own = |of: &[usize]| {
            let mut other = choice.to_vec();
            of.iter().for_each(|p| other[*p] = 0);
            other
        };
        let others = table.depends.chunks(1).chain([table.depends.as_slice()]).map(with_the_plans_own);
        let goes_on = |other: &Vec<usize>| row_of(other).is_some_and(|row| row.stops[0].is_none());
        let half = |choice: &[usize], others: &Values| -> Option<OdkRepo> {
            let half = self.repo.assuming(&assumed(choice))?.half(others)?;
            Some(OdkRepo { one_half: true, ..half })
        };
        let values = self.values();
        let builds_the_same = |other: &Vec<usize>| {
            let mut going_on = values.iter().zip(&row.stops).filter(|(_, stops)| stops.is_none());
            going_on.all(|(others, _)| match (half(choice, others), half(other, others)) {
                (Some(here), Some(there)) => alike(&here, &there).unwrap_or(false),
                _ => false,
            })
        };
        others.filter(goes_on).find(builds_the_same).unwrap_or_else(|| choice.to_vec())
    }

    /// Have `plan` say which runs stop, which `table` holds for the parameters `names` and their
    /// `cases`.
    pub(super) fn state(&self, plan: &mut Plan, table: &Table, names: &[&String], cases: &[Vec<Case>]) {
        let (depends, table) = (&table.depends, &table.rows);
        // The switches it depends on, of those that may decide it.
        let is_other = |n: usize, at: usize| at & (1 << n) != 0;
        let decides = |n: &usize| table.iter().any(|Row { stops: texts, .. }| (0..texts.len()).any(|at| texts[at] != texts[at ^ (1 << n)]));
        let deciding: Vec<usize> = (0..self.switches.len()).filter(decides).collect();
        let make = &self.repo.make;
        for Row { choice, stops: texts } in table {
            for (at, text) in texts.iter().enumerate() {
                let Some(text) = text.as_ref().filter(|_| (0..self.switches.len()).all(|n| deciding.contains(&n) || !is_other(n, at))) else {
                    continue;
                };
                let under = deciding.iter().map(|n| (&self.switches[*n], make.has_on(&self.switches[*n]) != is_other(*n, at)));
                let under = under.map(|(flag, on)| (flag.clone(), on.to_string())).collect();
                let of = depends.iter().map(|p| (names[*p].clone(), cases[*p][choice[*p]].clone())).collect();
                plan.stops.push(StopCase { of: BranchOf::Parameters(of), under, text: text.clone() });
            }
        }
        // A switch nothing else depends on is one of the plan's by this alone.
        for flag in deciding.iter().map(|n| &self.switches[*n]) {
            if let (false, Some(value)) = (plan.gating_flags.contains_key(flag), make.tested_value(flag)) {
                plan.gating_flags.insert(flag.clone(), value);
            }
            let words = make.switch_words(flag);
            if words != Default::default() {
                plan.switch_words.entry(flag.clone()).or_insert(words);
            }
        }
        // What a switch makes under a value that stops every run is made by none.
        for n in &deciding {
            for other in [false, true] {
                let stops = |row: &Row| (0..row.stops.len()).filter(|at| is_other(*n, *at) == other).all(|at| row.stops[at].is_some());
                if table.iter().all(stops) {
                    leave_out(plan, &self.switches[*n], make.has_on(&self.switches[*n]) != other);
                }
            }
        }
    }
}

/// What is said of a configuration that stops a build by the value of the parameter `name`,
/// where a plan cannot tell the values of that apart.
pub(super) fn by_a_value_that_decides_more(name: &str) -> String {
    format!(
        "the build configuration stops a build by the value of `{name}` (`$(error …)`), and another part of the plan is \
         decided under that value in a way no plan states"
    )
}

/// What the runs of one choice of parameter cases stop with.
struct Row {
    choice: Vec<usize>,
    /// For each choice of values of the switches ([`Stops::values`]).
    stops: Vec<Option<String>>,
}

impl Row {
    /// Whether one of them goes on.
    fn goes_on(&self) -> bool {
        self.stops.iter().any(Option::is_none)
    }
}

/// Which runs of a configuration stop, by the parameters that decide it ([`Stops::table`]).
#[derive(Default)]
pub(super) struct Table {
    /// Those parameters, by their numbers.
    pub(super) depends: Vec<usize>,
    /// Each choice of their cases, every other parameter at its first. None where no line of
    /// the configuration stops a build.
    rows: Vec<Row>,
}

impl Table {
    /// Whether some run goes on whose parameters `which` have the cases they have in `choice`,
    /// whatever cases the others have.
    pub(super) fn leaves(&self, which: &dyn Fn(usize) -> bool, choice: &[usize]) -> bool {
        let is_one = |row: &&Row| self.depends.iter().all(|p| !which(*p) || row.choice[*p] == choice[*p]);
        self.rows.is_empty() || self.rows.iter().filter(is_one).any(Row::goes_on)
    }
}

/// Leave out of `plan` what it says of the runs that have the switch `flag` on, or off, as
/// `on` says: every one of them stops.
fn leave_out(plan: &mut Plan, flag: &str, on: bool) {
    let is_of_one = |of: &BranchOf| {
        of.switches().is_some_and(|values| values.get(flag).is_some_and(|value| crate::plan::is_on(value) == on))
    };
    for a in plan.artefacts.iter_mut().chain(&mut plan.prerequisites).chain(&mut plan.pattern_targets) {
        a.branches.retain(|branch| !is_of_one(&branch.of));
    }
    plan.default_target_cases.retain(|case| !is_of_one(&case.of));
    plan.exported_cases.retain(|case| !is_of_one(&case.of));
    plan.transient_target_cases.retain(|case| !is_of_one(&case.of));
    plan.switch_variables.retain(|case| !is_of_one(&case.of));
    let is_under = |under: &std::collections::BTreeMap<String, String>| under.get(flag).is_some_and(|value| crate::plan::is_on(value) == on);
    plan.captures.retain(|(_, capture)| !is_under(&capture.under));
    let has_a_rule = |a: &crate::plan::ArtefactPlan| !(a.missing_rule && a.branches.is_empty());
    plan.prerequisites.retain(has_a_rule);
    plan.pattern_targets.retain(has_a_rule);
}
